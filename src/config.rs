//! Runtime configuration, read once from the environment at startup.

use std::env;

use rust_decimal::Decimal;
use topcoat::Result;

/// Everything the application reads from the environment.
#[derive(Debug, Clone)]
pub struct Config {
    /// Whether order entry is allowed at all.
    pub trading_enabled: bool,
    /// Kraken pairs this application may trade, using Kraken alt names.
    pub allowed_pairs: Vec<String>,
    /// The largest order the application will send.
    pub max_order_notional_usd: Decimal,
    /// The largest number of open orders the application will keep.
    pub max_open_orders: usize,
    /// Whether both Kraken credentials are present.
    pub has_kraken_keys: bool,
}

impl Config {
    /// Reads configuration from the process environment.
    pub fn from_env() -> Result<Self> {
        let mut allowed_pairs: Vec<String> = env::var("ALLOWED_PAIRS")
            .unwrap_or_else(|_| "XBTUSD,ETHUSD,SOLUSD".to_owned())
            .split(',')
            .map(|pair| pair.trim().to_uppercase())
            .filter(|pair| !pair.is_empty())
            .collect();
        allowed_pairs.sort();
        allowed_pairs.dedup();

        let max_order_notional_usd = env::var("MAX_ORDER_NOTIONAL_USD")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or_else(|| Decimal::new(25, 0));

        let max_open_orders = env::var("MAX_OPEN_ORDERS")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(5);

        let trading_enabled = env::var("KRAKEN_TRADING_ENABLED")
            .map(|value| matches!(value.as_str(), "1" | "true" | "yes"))
            .unwrap_or(false);

        let has_kraken_keys = env::var("KRAKEN_API_KEY")
            .map(|value| !value.trim().is_empty())
            .unwrap_or(false)
            && env::var("KRAKEN_API_SECRET")
                .map(|value| !value.trim().is_empty())
                .unwrap_or(false);

        Ok(Self {
            trading_enabled,
            allowed_pairs,
            max_order_notional_usd,
            max_open_orders,
            has_kraken_keys,
        })
    }

    /// Returns whether `pair` is on the trading allowlist.
    #[must_use]
    pub fn pair_allowed(&self, pair: &str) -> bool {
        self.allowed_pairs.iter().any(|allowed| allowed == pair)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> Config {
        Config {
            trading_enabled: false,
            allowed_pairs: vec!["XBTUSD".to_owned()],
            max_order_notional_usd: Decimal::new(25, 0),
            max_open_orders: 1,
            has_kraken_keys: false,
        }
    }

    #[test]
    fn checks_pair_allowlist() {
        let config = config();
        assert!(config.pair_allowed("XBTUSD"));
        assert!(!config.pair_allowed("ETHUSD"));
    }
}
