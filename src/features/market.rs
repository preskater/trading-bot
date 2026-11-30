//! Instruments, watchlist, and cached Kraken quotes.

use std::{
    collections::{HashMap, HashSet},
    sync::RwLock,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use rust_decimal::Decimal;
use tokio::sync::Mutex;
use topcoat::{Error, Result, context::Cx};

use crate::{db::db, state::state};

/// A tradable Kraken spot pair.
#[derive(Debug, Clone, toasty::Model)]
pub struct Instrument {
    /// Kraken's short pair name, such as `XBTUSD`.
    #[key]
    pub pair: String,

    /// Kraken's internal pair key, used as the key of ticker responses.
    pub kraken_key: String,

    /// Kraken's display pair name, such as `XBT/USD`.
    pub ws_name: String,

    pub base: String,
    pub quote: String,
    pub pair_decimals: i64,
    pub lot_decimals: i64,
    pub order_min: String,
    pub cost_min: String,
    pub status: String,

    /// Unix seconds of the last metadata refresh.
    pub updated_at: i64,
}

/// A pair the user wants to see on the dashboard.
#[derive(Debug, Clone, toasty::Model)]
pub struct WatchlistEntry {
    #[key]
    pub pair: String,
    pub position: i64,
}

/// A point-in-time quote for a pair.
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct Quote {
    pub pair: String,
    pub bid: Decimal,
    pub ask: Decimal,
    pub last: Decimal,
    pub open: Decimal,
    pub high: Decimal,
    pub low: Decimal,
    pub volume: Decimal,
    /// Unix seconds when the quote was fetched.
    pub updated_at: i64,
}

impl Quote {
    /// Percent change from today's open, if the open price is non-zero.
    #[must_use]
    pub fn change_percent(&self) -> Option<Decimal> {
        if self.open.is_zero() {
            None
        } else {
            Some(((self.last - self.open) / self.open) * Decimal::ONE_HUNDRED)
        }
    }
}

/// An in-memory quote cache with a short freshness window.
#[derive(Default)]
pub struct QuoteCache {
    quotes: RwLock<HashMap<String, Quote>>,
    fetched_at: RwLock<Option<Instant>>,
    refresh: Mutex<()>,
}

impl QuoteCache {
    fn get(&self, pairs: &[String]) -> Option<Vec<Quote>> {
        let fetched_at = *self.fetched_at.read().unwrap();
        if fetched_at.is_none_or(|at| at.elapsed() > Duration::from_secs(4)) {
            return None;
        }
        let quotes = self.quotes.read().unwrap();
        pairs.iter().map(|pair| quotes.get(pair).cloned()).collect()
    }

    fn store(&self, quotes: Vec<Quote>) {
        let mut cache = self.quotes.write().unwrap();
        for quote in quotes {
            cache.insert(quote.pair.clone(), quote);
        }
        *self.fetched_at.write().unwrap() = Some(Instant::now());
    }
}

/// Fetches fresh metadata for every Kraken pair and upserts the instruments.
pub async fn sync_instruments(cx: &Cx) -> Result<usize> {
    let kraken = state(cx).kraken.clone();
    let pairs = kraken.asset_pairs().await?;
    let now = unix_now();
    let mut db = db(cx);
    let mut count = 0;

    for (kraken_key, pair) in pairs {
        let existing = Instrument::filter_by_pair(pair.alt_name.clone())
            .first()
            .exec(&mut db)
            .await
            .map_err(crate::db::error)?;

        match existing {
            Some(mut instrument) => {
                instrument
                    .update()
                    .kraken_key(kraken_key)
                    .ws_name(pair.ws_name)
                    .base(pair.base)
                    .quote(pair.quote)
                    .pair_decimals(pair.pair_decimals)
                    .lot_decimals(pair.lot_decimals)
                    .order_min(pair.order_min.to_string())
                    .cost_min(pair.cost_min.to_string())
                    .status(format!("{:?}", pair.status))
                    .updated_at(now)
                    .exec(&mut db)
                    .await
                    .map_err(crate::db::error)?;
            }
            None => {
                toasty::create!(Instrument {
                    pair: pair.alt_name,
                    kraken_key,
                    ws_name: pair.ws_name,
                    base: pair.base,
                    quote: pair.quote,
                    pair_decimals: pair.pair_decimals,
                    lot_decimals: pair.lot_decimals,
                    order_min: pair.order_min.to_string(),
                    cost_min: pair.cost_min.to_string(),
                    status: format!("{:?}", pair.status),
                    updated_at: now,
                })
                .exec(&mut db)
                .await
                .map_err(crate::db::error)?;
            }
        }
        count += 1;
    }

    Ok(count)
}

/// Returns every stored instrument, ordered by pair.
pub async fn instruments(cx: &Cx) -> Result<Vec<Instrument>> {
    let mut db = db(cx);
    Instrument::all()
        .order_by(Instrument::fields().pair().asc())
        .exec(&mut db)
        .await
        .map_err(crate::db::error)
}

/// Returns one instrument by its Kraken alt name.
pub async fn instrument(cx: &Cx, pair: &str) -> Result<Option<Instrument>> {
    let mut db = db(cx);
    Instrument::filter_by_pair(pair.to_owned())
        .first()
        .exec(&mut db)
        .await
        .map_err(crate::db::error)
}

/// Ensures metadata exists, seeding a default watchlist the first time the app runs.
pub async fn ensure_market_data(cx: &Cx) -> Result<()> {
    let mut db = db(cx);
    let newest = Instrument::all()
        .order_by(Instrument::fields().updated_at().desc())
        .first()
        .exec(&mut db)
        .await
        .map_err(crate::db::error)?;
    let stale = newest
        .as_ref()
        .is_none_or(|instrument| instrument.updated_at < unix_now() - 24 * 60 * 60);
    if stale {
        sync_instruments(cx).await?;
    }

    let watchlist = WatchlistEntry::all()
        .first()
        .exec(&mut db)
        .await
        .map_err(crate::db::error)?;
    if watchlist.is_none() {
        let defaults = ["XBTUSD", "ETHUSD", "SOLUSD"];
        for (position, pair) in defaults.iter().enumerate() {
            if Instrument::filter_by_pair((*pair).to_owned())
                .first()
                .exec(&mut db)
                .await
                .map_err(crate::db::error)?
                .is_some()
            {
                toasty::create!(WatchlistEntry {
                    pair: (*pair).to_owned(),
                    position: position as i64,
                })
                .exec(&mut db)
                .await
                .map_err(crate::db::error)?;
            }
        }
    }

    Ok(())
}

/// Returns the user's watchlist entries, ordered as stored.
pub async fn watchlist(cx: &Cx) -> Result<Vec<Instrument>> {
    let mut db = db(cx);
    let entries = WatchlistEntry::all()
        .order_by(WatchlistEntry::fields().position().asc())
        .exec(&mut db)
        .await
        .map_err(crate::db::error)?;
    let mut result = Vec::with_capacity(entries.len());
    for entry in entries {
        if let Some(instrument) = Instrument::filter_by_pair(entry.pair)
            .first()
            .exec(&mut db)
            .await
            .map_err(crate::db::error)?
        {
            result.push(instrument);
        }
    }
    Ok(result)
}

/// Adds a pair to the watchlist idempotently.
pub async fn add_to_watchlist(cx: &Cx, pair: &str) -> Result<()> {
    let mut db = db(cx);
    if WatchlistEntry::filter_by_pair(pair.to_owned())
        .first()
        .exec(&mut db)
        .await
        .map_err(crate::db::error)?
        .is_some()
    {
        return Ok(());
    }
    let position = WatchlistEntry::all()
        .exec(&mut db)
        .await
        .map_err(crate::db::error)?
        .len() as i64;
    toasty::create!(WatchlistEntry {
        pair: pair.to_owned(),
        position,
    })
    .exec(&mut db)
    .await
    .map_err(crate::db::error)?;
    Ok(())
}

/// Removes a pair from the watchlist.
pub async fn remove_from_watchlist(cx: &Cx, pair: &str) -> Result<()> {
    let mut db = db(cx);
    WatchlistEntry::filter_by_pair(pair.to_owned())
        .delete()
        .exec(&mut db)
        .await
        .map_err(crate::db::error)?;
    Ok(())
}

/// Returns fresh quotes for `pairs`, using the shared cache when possible.
pub async fn quotes(cx: &Cx, pairs: &[String]) -> Result<Vec<Quote>> {
    if pairs.is_empty() {
        return Ok(Vec::new());
    }
    let state = state(cx);
    if let Some(quotes) = state.quotes.get(pairs) {
        return Ok(quotes);
    }

    let _guard = state.quotes.refresh.lock().await;
    if let Some(quotes) = state.quotes.get(pairs) {
        return Ok(quotes);
    }

    let instruments = instruments(cx).await?;
    let by_pair: HashMap<&str, &Instrument> = instruments
        .iter()
        .map(|instrument| (instrument.pair.as_str(), instrument))
        .collect();

    let mut requested = Vec::new();
    let mut seen = HashSet::new();
    for pair in pairs {
        if seen.insert(pair.clone())
            && let Some(instrument) = by_pair.get(pair.as_str())
        {
            requested.push(instrument.pair.clone());
        }
    }
    if requested.is_empty() {
        return Ok(Vec::new());
    }

    let tickers = state.kraken.tickers(&requested).await?;
    let by_kraken_key: HashMap<&str, &Instrument> = instruments
        .iter()
        .map(|instrument| (instrument.kraken_key.as_str(), instrument))
        .collect();

    let mut quotes = Vec::new();
    for (key, ticker) in tickers {
        let Some(instrument) = by_kraken_key.get(key.as_str()) else {
            continue;
        };
        quotes.push(Quote {
            pair: instrument.pair.clone(),
            bid: ticker.bids.price,
            ask: ticker.asks.price,
            last: ticker.closed.price,
            open: ticker.open,
            high: ticker.high.last_24_h,
            low: ticker.low.last_24_h,
            volume: ticker.volume.last_24_h,
            updated_at: unix_now(),
        });
    }

    if quotes.is_empty() {
        return Err(Error::msg("Kraken returned no ticker data"));
    }

    state.quotes.store(quotes.clone());
    Ok(quotes)
}

/// Returns a quote for a single pair.
pub async fn quote(cx: &Cx, pair: &str) -> Result<Option<Quote>> {
    Ok(quotes(cx, &[pair.to_owned()]).await?.into_iter().next())
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

/// Formats a decimal as a short human-readable string.
#[must_use]
pub fn display_decimal(value: Decimal) -> String {
    let value = value.normalize();
    if value.scale() > 8 {
        value.round_dp(8).to_string()
    } else {
        value.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quote(open: Decimal, last: Decimal) -> Quote {
        Quote {
            pair: "XBTUSD".to_owned(),
            bid: last,
            ask: last,
            last,
            open,
            high: last,
            low: last,
            volume: Decimal::ONE,
            updated_at: 0,
        }
    }

    #[test]
    fn computes_percentage_change() {
        let change = quote(Decimal::new(10000, 2), Decimal::new(11000, 2))
            .change_percent()
            .unwrap();
        assert_eq!(change, Decimal::new(10, 0));
    }

    #[test]
    fn zero_open_has_no_change() {
        assert!(
            quote(Decimal::ZERO, Decimal::ONE)
                .change_percent()
                .is_none()
        );
    }
}
