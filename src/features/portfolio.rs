//! Balances, holdings, and a simple average-cost PnL view.

use std::collections::HashMap;

use kraken_async_rs::response_types::BuySell;
use rust_decimal::Decimal;
use topcoat::{Result, context::Cx};

use crate::{
    features::market::{instruments, quote},
    state::state,
};

/// One non-zero asset balance, optionally valued in USD.
#[derive(Debug, Clone)]
pub struct Holding {
    pub asset: String,
    pub amount: Decimal,
    pub value_usd: Option<Decimal>,
    pub pair: Option<String>,
    pub last_price: Option<Decimal>,
}

/// The account's balances and their approximate USD value.
#[derive(Debug, Clone)]
pub struct Portfolio {
    pub holdings: Vec<Holding>,
    pub total_usd: Decimal,
}

/// Average-cost profit and loss for one pair.
#[derive(Debug, Clone)]
pub struct PairPnl {
    pub pair: String,
    pub quantity: Decimal,
    pub average_cost: Decimal,
    pub realized: Decimal,
    pub unrealized: Option<Decimal>,
}

/// Returns non-zero balances, valued through USD or USDT pairs where possible.
pub async fn balances(cx: &Cx) -> Result<Portfolio> {
    let balances = state(cx).kraken.balances().await?;
    let instruments = instruments(cx).await?;
    let mut holdings = Vec::new();
    let mut total = Decimal::ZERO;

    for (raw_asset, amount) in balances {
        if amount.is_zero() {
            continue;
        }
        let asset = normalize_asset(&raw_asset);
        let valuation = valuation_pair(cx, &asset, &instruments).await?;

        let (value_usd, pair, last_price) = match valuation {
            Some((pair, price)) => {
                let value = amount * price;
                (Some(value), Some(pair), Some(price))
            }
            None if is_usd_like(&asset) => (Some(amount), None, Some(Decimal::ONE)),
            None => (None, None, None),
        };

        if let Some(value) = value_usd {
            total += value;
        }

        holdings.push(Holding {
            asset,
            amount,
            value_usd,
            pair,
            last_price,
        });
    }

    holdings.sort_by_key(|a| std::cmp::Reverse(a.value_usd));
    Ok(Portfolio {
        holdings,
        total_usd: total.round_dp(2),
    })
}

/// Computes average-cost PnL from Kraken's recent trade history.
///
/// Kraken pages trade history 50 trades at a time; this reads the first page,
/// which is enough for a dashboard summary.
pub async fn pnl(cx: &Cx) -> Result<Vec<PairPnl>> {
    let history = state(cx).kraken.trades(None).await?;
    let instruments = instruments(cx).await?;
    let pair_names: HashMap<&str, &str> = instruments
        .iter()
        .map(|instrument| (instrument.kraken_key.as_str(), instrument.pair.as_str()))
        .collect();

    let mut trades: Vec<_> = history.trades.into_iter().collect();
    trades.sort_by(|a, b| a.1.time.total_cmp(&b.1.time));

    struct State {
        quantity: Decimal,
        cost_basis: Decimal,
        realized: Decimal,
    }

    let mut by_pair: HashMap<String, State> = HashMap::new();
    for (_, trade) in trades {
        let pair = pair_names
            .get(trade.pair.as_str())
            .map(|pair| (*pair).to_owned())
            .unwrap_or_else(|| trade.pair.clone());
        let state = by_pair.entry(pair).or_insert(State {
            quantity: Decimal::ZERO,
            cost_basis: Decimal::ZERO,
            realized: Decimal::ZERO,
        });

        match trade.side {
            BuySell::Buy => {
                state.quantity += trade.volume;
                state.cost_basis += trade.cost + trade.fee;
            }
            BuySell::Sell => {
                if state.quantity.is_zero() {
                    continue;
                }
                let average = state.cost_basis / state.quantity;
                let sold = trade.volume.min(state.quantity);
                state.realized += trade.cost - trade.fee - average * sold;
                state.quantity -= sold;
                state.cost_basis -= average * sold;
            }
        }
    }

    let mut result = Vec::new();
    for (pair, state) in by_pair {
        let average_cost = if state.quantity.is_zero() {
            Decimal::ZERO
        } else {
            state.cost_basis / state.quantity
        };
        let unrealized = if state.quantity.is_zero() {
            Some(Decimal::ZERO)
        } else {
            quote(cx, &pair)
                .await?
                .map(|quote| (quote.last - average_cost) * state.quantity)
        };
        result.push(PairPnl {
            pair,
            quantity: state.quantity,
            average_cost: average_cost.round_dp(8),
            realized: state.realized.round_dp(2),
            unrealized: unrealized.map(|value| value.round_dp(2)),
        });
    }
    result.sort_by(|a, b| a.pair.cmp(&b.pair));
    Ok(result)
}

async fn valuation_pair(
    cx: &Cx,
    asset: &str,
    instruments: &[crate::features::market::Instrument],
) -> Result<Option<(String, Decimal)>> {
    if is_usd_like(asset) {
        return Ok(None);
    }

    for instrument in instruments {
        let base = normalize_asset(&instrument.base);
        let quote_asset = normalize_asset(&instrument.quote);
        if base == asset
            && is_usd_like(&quote_asset)
            && let Some(quote) = quote(cx, &instrument.pair).await?
        {
            return Ok(Some((instrument.pair.clone(), quote.last)));
        }
    }
    Ok(None)
}

fn is_usd_like(asset: &str) -> bool {
    matches!(asset, "USD" | "USDT" | "USDC" | "DAI")
}

/// Converts Kraken's legacy asset names (`XXBT`, `ZUSD`) to display names.
#[must_use]
pub fn normalize_asset(asset: &str) -> String {
    match asset {
        "XXBT" | "XBT" => "BTC".to_owned(),
        "XXDG" => "DOGE".to_owned(),
        other if other.len() == 4 && other.starts_with('X') => other[1..].to_owned(),
        other if other.len() == 4 && other.starts_with('Z') => other[1..].to_owned(),
        other => other.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_kraken_asset_names() {
        assert_eq!(normalize_asset("XXBT"), "BTC");
        assert_eq!(normalize_asset("XETH"), "ETH");
        assert_eq!(normalize_asset("ZUSD"), "USD");
        assert_eq!(normalize_asset("USDT"), "USDT");
        assert_eq!(normalize_asset("SOL"), "SOL");
    }
}
