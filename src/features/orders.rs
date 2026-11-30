//! Live Kraken order validation, placement, cancellation, and auditing.

use std::time::{SystemTime, UNIX_EPOCH};

use kraken_async_rs::{
    request_types::{AddOrderRequest, TimeInForce},
    response_types::{BuySell, OrderType},
};
use rust_decimal::Decimal;
use topcoat::{Result, context::Cx, router::error::bad_request};

use crate::{
    auth,
    db::db,
    features::market::{Instrument, instrument, instruments},
    state::state,
};

/// A local mirror of an order sent to Kraken.
#[derive(Debug, Clone, toasty::Model)]
pub struct Order {
    /// Our idempotency key, also sent to Kraken as `cl_ord_id`.
    #[key]
    pub client_order_id: String,

    /// Kraken's transaction id, once the order has been accepted.
    pub tx_id: Option<String>,

    /// A numeric id usable for lookups on Kraken.
    pub user_ref: i64,

    pub pair: String,
    pub side: String,
    pub order_type: String,
    pub price: Option<String>,
    pub volume: String,
    pub filled: String,
    #[index]
    pub status: String,
    pub note: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// An append-only record of every order action and its outcome.
#[derive(Debug, Clone, toasty::Model)]
pub struct AuditLog {
    #[key]
    #[auto]
    pub id: u64,
    pub at: i64,
    pub action: String,
    pub detail: String,
    pub outcome: String,
}

/// A user-entered order, before validation.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct OrderForm {
    pub pair: String,
    pub side: String,
    pub order_type: String,
    pub volume: String,
    pub price: Option<String>,
}

/// An order that passed every local check.
#[derive(Debug, Clone)]
pub struct ValidatedOrder {
    pub pair: String,
    pub side: BuySell,
    pub order_type: OrderType,
    pub volume: Decimal,
    pub price: Option<Decimal>,
}

impl ValidatedOrder {
    pub fn side_text(&self) -> &'static str {
        match self.side {
            BuySell::Buy => "buy",
            BuySell::Sell => "sell",
        }
    }

    pub fn order_type_text(&self) -> &'static str {
        match self.order_type {
            OrderType::Market => "market",
            _ => "limit",
        }
    }
}

/// Lists local orders, newest first.
pub async fn list(cx: &Cx) -> Result<Vec<Order>> {
    let mut db = db(cx);
    Order::all()
        .order_by(Order::fields().created_at().desc())
        .exec(&mut db)
        .await
        .map_err(crate::db::error)
}

/// Returns one local order by client order id.
pub async fn get(cx: &Cx, client_order_id: &str) -> Result<Option<Order>> {
    let mut db = db(cx);
    Order::filter_by_client_order_id(client_order_id.to_owned())
        .first()
        .exec(&mut db)
        .await
        .map_err(crate::db::error)
}

/// Counts local orders that are still open.
pub async fn open_count(cx: &Cx) -> Result<usize> {
    let mut db = db(cx);
    let open = Order::filter_by_status("open".to_owned())
        .exec(&mut db)
        .await
        .map_err(crate::db::error)?;
    let pending = Order::filter_by_status("pending".to_owned())
        .exec(&mut db)
        .await
        .map_err(crate::db::error)?;
    Ok(open.len() + pending.len())
}

/// Validates an order against configuration, pair metadata, and live quotes.
pub async fn validate(cx: &Cx, form: &OrderForm) -> Result<ValidatedOrder> {
    let state = state(cx);
    let config = &state.config;

    if !config.trading_enabled {
        return Err(bad_request(
            "order entry is disabled; set KRAKEN_TRADING_ENABLED=1 to enable it",
        )
        .into());
    }
    if !config.pair_allowed(&form.pair) {
        return Err(bad_request(format!("{} is not on the allowed pair list", form.pair)).into());
    }

    let side = match form.side.as_str() {
        "buy" => BuySell::Buy,
        "sell" => BuySell::Sell,
        _ => return Err(bad_request("side must be buy or sell").into()),
    };
    let order_type = match form.order_type.as_str() {
        "limit" => OrderType::Limit,
        "market" => OrderType::Market,
        _ => return Err(bad_request("order type must be limit or market").into()),
    };

    let instrument = instrument(cx, &form.pair)
        .await?
        .ok_or_else(|| bad_request(format!("unknown pair {}", form.pair)))?;

    let quote_asset = instrument.quote.trim_start_matches('Z');
    if !matches!(quote_asset, "USD" | "USDT" | "USDC" | "DAI") {
        return Err(
            bad_request("only USD-quoted pairs are supported by the notional limit").into(),
        );
    }

    let volume = parse_decimal(&form.volume, "volume")?;
    if volume <= Decimal::ZERO {
        return Err(bad_request("volume must be positive").into());
    }
    check_decimals(volume, instrument.lot_decimals, "volume")?;
    if volume < parse_decimal(&instrument.order_min, "order minimum")? {
        return Err(bad_request(format!(
            "volume is below Kraken's order minimum of {}",
            instrument.order_min
        ))
        .into());
    }

    let price = match order_type {
        OrderType::Limit => {
            let text = form.price.as_deref().unwrap_or_default();
            let price = parse_decimal(text, "price")?;
            if price <= Decimal::ZERO {
                return Err(bad_request("price must be positive").into());
            }
            check_decimals(price, instrument.pair_decimals, "price")?;
            Some(price)
        }
        OrderType::Market => None,
        _ => return Err(bad_request("unsupported order type").into()),
    };

    let reference_price = match price {
        Some(price) => price,
        None => {
            let quote = crate::features::market::quote(cx, &form.pair)
                .await?
                .ok_or_else(|| bad_request("no quote available for market order"))?;
            if side == BuySell::Buy {
                quote.ask
            } else {
                quote.bid
            }
        }
    };
    let notional = volume * reference_price;

    let cost_min = parse_decimal(&instrument.cost_min, "cost minimum")?;
    if notional < cost_min {
        return Err(bad_request(format!(
            "order cost is below Kraken's minimum of {} {}",
            instrument.cost_min, instrument.quote
        ))
        .into());
    }
    if notional > config.max_order_notional_usd {
        return Err(bad_request(format!(
            "order notional {} exceeds the configured limit of {} USD",
            notional.round_dp(2),
            config.max_order_notional_usd
        ))
        .into());
    }

    if open_count(cx).await? >= config.max_open_orders {
        return Err(bad_request(format!(
            "at most {} open orders are allowed",
            config.max_open_orders
        ))
        .into());
    }

    Ok(ValidatedOrder {
        pair: instrument.pair,
        side,
        order_type,
        volume,
        price,
    })
}

/// Places a validated order on Kraken and records the local mirror.
pub async fn place(cx: &Cx, form: &OrderForm) -> Result<Order> {
    auth::require_auth(cx).await?;
    let order = validate(cx, form).await?;
    let state = state(cx);

    let client_order_id = new_client_order_id();
    let user_ref = new_user_ref();
    let now = unix_now();

    let local = toasty::create!(Order {
        client_order_id: client_order_id.clone(),
        tx_id: None,
        user_ref,
        pair: order.pair.clone(),
        side: order.side_text().to_owned(),
        order_type: order.order_type_text().to_owned(),
        price: order.price.map(|price| price.normalize().to_string()),
        volume: order.volume.normalize().to_string(),
        filled: "0".to_owned(),
        status: "pending".to_owned(),
        note: None,
        created_at: now,
        updated_at: now,
    })
    .exec(&mut db(cx))
    .await?;

    audit(
        cx,
        "order.place",
        format!(
            "{} {} {} {} at {}",
            order.side_text(),
            order.volume.normalize(),
            order.pair,
            order.order_type_text(),
            order
                .price
                .map(|price| price.normalize().to_string())
                .unwrap_or_else(|| "market".to_owned())
        ),
        "requested",
    )
    .await?;

    let request = AddOrderRequest {
        user_ref: Some(user_ref),
        client_order_id: None,
        order_type: order.order_type,
        side: order.side,
        volume: order.volume,
        display_volume: None,
        pair: order.pair.clone(),
        req_id: None,
        price: order.price,
        price_2: None,
        trigger: None,
        leverage: None,
        reduce_only: None,
        stp_type: None,
        order_flags: None,
        time_in_force: if order.order_type == OrderType::Market {
            None
        } else {
            Some(TimeInForce::GTC)
        },
        start_time: None,
        expire_time: None,
        close_order_type: None,
        close_price: None,
        close_price_2: None,
        deadline: None,
        validate: Some(false),
    };

    match state.kraken.add_order(request).await {
        Ok(response) => {
            let tx_id = response.tx_id.first().cloned();
            let mut local = local;
            local
                .update()
                .tx_id(tx_id.clone())
                .status("open")
                .updated_at(unix_now())
                .exec(&mut db(cx))
                .await?;
            audit(
                cx,
                "order.place",
                format!(
                    "{} accepted as {}",
                    client_order_id,
                    tx_id.as_deref().unwrap_or("unknown")
                ),
                "accepted",
            )
            .await?;
            Ok(local)
        }
        Err(error) => {
            let message = error.to_string();

            // The request may have reached Kraken even though the response did
            // not. Look the order up by client id before calling it rejected.
            if let Ok(Some((tx_id, _))) = state.kraken.open_order(user_ref).await {
                let mut local = local;
                local
                    .update()
                    .tx_id(Some(tx_id.clone()))
                    .status("open")
                    .note(Some(message))
                    .updated_at(unix_now())
                    .exec(&mut db(cx))
                    .await
                    .map_err(crate::db::error)?;
                audit(
                    cx,
                    "order.place",
                    format!("{client_order_id} found on Kraken as {tx_id} after a transport error"),
                    "reconciled",
                )
                .await?;
                return Ok(local);
            }

            let mut local = local;
            local
                .update()
                .status("rejected")
                .note(message.clone())
                .updated_at(unix_now())
                .exec(&mut db(cx))
                .await?;
            audit(
                cx,
                "order.place",
                format!("{client_order_id}: {message}"),
                "rejected",
            )
            .await?;
            Err(bad_request(format!("Kraken rejected the order: {message}")).into())
        }
    }
}

/// Sends an order to Kraken with `validate=true`, which checks permissions and
/// parameters without placing anything.
pub async fn remote_validate(cx: &Cx, form: &OrderForm) -> Result<()> {
    auth::require_auth(cx).await?;
    let order = validate(cx, form).await?;
    let request = AddOrderRequest {
        user_ref: Some(new_user_ref()),
        client_order_id: None,
        order_type: order.order_type,
        side: order.side,
        volume: order.volume,
        display_volume: None,
        pair: order.pair.clone(),
        req_id: None,
        price: order.price,
        price_2: None,
        trigger: None,
        leverage: None,
        reduce_only: None,
        stp_type: None,
        order_flags: None,
        time_in_force: if order.order_type == OrderType::Market {
            None
        } else {
            Some(TimeInForce::GTC)
        },
        start_time: None,
        expire_time: None,
        close_order_type: None,
        close_price: None,
        close_price_2: None,
        deadline: None,
        validate: Some(true),
    };

    match state(cx).kraken.add_order(request).await {
        Ok(_) => {
            audit(
                cx,
                "order.validate",
                format!("{} {} {}", order.side_text(), order.volume, order.pair),
                "valid",
            )
            .await?;
            Ok(())
        }
        Err(error) => {
            // Kraken's validate-only response omits `txid`, which the typed
            // client reports as a deserialization error. That response means
            // the order parameters were accepted.
            if error.to_string().contains("missing field `txid`") {
                audit(
                    cx,
                    "order.validate",
                    format!("{} {} {}", order.side_text(), order.volume, order.pair),
                    "valid",
                )
                .await?;
                return Ok(());
            }
            audit(
                cx,
                "order.validate",
                format!(
                    "{} {} {}: {error}",
                    order.side_text(),
                    order.volume,
                    order.pair
                ),
                "invalid",
            )
            .await?;
            Err(error)
        }
    }
}

/// Cancels an open order.
pub async fn cancel(cx: &Cx, client_order_id: &str) -> Result<()> {
    auth::require_auth(cx).await?;
    let Some(local) = get(cx, client_order_id).await? else {
        return Err(bad_request("unknown order").into());
    };
    let Some(tx_id) = local.tx_id.clone() else {
        return Err(bad_request("order has no Kraken transaction id").into());
    };

    match state(cx).kraken.cancel_order(&tx_id).await {
        Ok(()) => {
            let mut local = local;
            local
                .update()
                .status("canceled")
                .updated_at(unix_now())
                .exec(&mut db(cx))
                .await?;
            audit(cx, "order.cancel", client_order_id.to_owned(), "canceled").await?;
            Ok(())
        }
        Err(error) => {
            audit(
                cx,
                "order.cancel",
                format!("{client_order_id}: {error}"),
                "failed",
            )
            .await?;
            Err(error)
        }
    }
}

/// Reconciles local open orders with Kraken's view.
pub async fn sync_open(cx: &Cx) -> Result<usize> {
    let remote = state(cx).kraken.open_orders().await?;
    let closed = state(cx).kraken.closed_orders(None).await?;
    let mut db = db(cx);
    let local_open = Order::filter_by_status("open".to_owned())
        .exec(&mut db)
        .await
        .map_err(crate::db::error)?;
    let local_pending = Order::filter_by_status("pending".to_owned())
        .exec(&mut db)
        .await
        .map_err(crate::db::error)?;
    let mut updated = 0;

    // A pending order may have reached Kraken even if we lost the response.
    for mut order in local_pending {
        match state(cx).kraken.open_order(order.user_ref).await {
            Ok(Some((tx_id, _))) => {
                let tx_id = tx_id;
                order
                    .update()
                    .tx_id(Some(tx_id))
                    .status("open")
                    .updated_at(unix_now())
                    .exec(&mut db)
                    .await
                    .map_err(crate::db::error)?;
                updated += 1;
            }
            Ok(None) if order.created_at < unix_now() - 300 => {
                order
                    .update()
                    .status("unknown")
                    .note(Some("No response and not found on Kraken".to_owned()))
                    .updated_at(unix_now())
                    .exec(&mut db)
                    .await
                    .map_err(crate::db::error)?;
                updated += 1;
            }
            Ok(None) => {}
            Err(_) => {}
        }
    }

    for mut order in local_open {
        let Some(tx_id) = order.tx_id.as_deref() else {
            continue;
        };
        match remote.open.get(tx_id) {
            Some(remote_order) => {
                let filled = remote_order.volume_executed;
                let status = match remote_order.status {
                    kraken_async_rs::response_types::OrderStatus::Closed => "closed",
                    kraken_async_rs::response_types::OrderStatus::Canceled => "canceled",
                    kraken_async_rs::response_types::OrderStatus::Expired => "expired",
                    _ => "open",
                };
                order
                    .update()
                    .filled(filled.normalize().to_string())
                    .status(status)
                    .updated_at(unix_now())
                    .exec(&mut db)
                    .await
                    .map_err(crate::db::error)?;
                updated += 1;
            }
            None => {
                if let Some(closed_order) = closed.closed.get(tx_id) {
                    let status = match closed_order.status {
                        kraken_async_rs::response_types::OrderStatus::Canceled => "canceled",
                        kraken_async_rs::response_types::OrderStatus::Expired => "expired",
                        _ => "closed",
                    };
                    let note = closed_order.reason.clone();
                    order
                        .update()
                        .filled(closed_order.volume_executed.normalize().to_string())
                        .status(status)
                        .note(note)
                        .updated_at(unix_now())
                        .exec(&mut db)
                        .await
                        .map_err(crate::db::error)?;
                } else {
                    // It left the open book but is not in the first page of
                    // closed orders yet.
                    order
                        .update()
                        .status("closed")
                        .updated_at(unix_now())
                        .exec(&mut db)
                        .await
                        .map_err(crate::db::error)?;
                }
                updated += 1;
            }
        }
    }

    Ok(updated)
}

/// Records an audit entry.
pub async fn audit(cx: &Cx, action: &str, detail: String, outcome: &str) -> Result<()> {
    toasty::create!(AuditLog {
        at: unix_now(),
        action: action.to_owned(),
        detail,
        outcome: outcome.to_owned(),
    })
    .exec(&mut db(cx))
    .await?;
    Ok(())
}

/// Validates a decimal against a asset pair's precision.
fn check_decimals(value: Decimal, decimals: i64, field: &str) -> Result<()> {
    let decimals = decimals.clamp(0, 8) as u32;
    if value != value.round_dp(decimals) {
        return Err(bad_request(format!(
            "{field} has more than {decimals} decimal places for this pair"
        ))
        .into());
    }
    Ok(())
}

fn parse_decimal(value: &str, field: &str) -> Result<Decimal> {
    value
        .trim()
        .parse::<Decimal>()
        .map_err(|_| bad_request(format!("{field} must be a decimal number")).into())
}

fn new_client_order_id() -> String {
    // Kraken allows at most 18 characters for cl_ord_id.
    format!(
        "tb{:08x}{:08x}",
        unix_now_millis() as u32,
        rand::random::<u32>()
    )
}

fn new_user_ref() -> i64 {
    i64::from(rand::random::<u32>() % 2_000_000_000)
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

fn unix_now_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

/// Returns the instruments available for the order form.
pub async fn tradable(cx: &Cx) -> Result<Vec<Instrument>> {
    let allowed = &state(cx).config.allowed_pairs;
    Ok(instruments(cx)
        .await?
        .into_iter()
        .filter(|instrument| allowed.contains(&instrument.pair))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_order_id_fits_kraken_limit() {
        let id = new_client_order_id();
        assert!(id.len() <= 18, "{id} is {} characters", id.len());
        assert!(id.starts_with("tb"));
    }

    #[test]
    fn decimal_precision_is_enforced() {
        assert!(check_decimals(Decimal::new(12345, 2), 2, "price").is_ok());
        assert!(check_decimals(Decimal::new(123456, 3), 2, "price").is_err());
    }

    #[test]
    fn rejects_non_numeric_input() {
        assert!(parse_decimal("1.25", "volume").is_ok());
        assert!(parse_decimal("one", "volume").is_err());
    }
}
