//! Runtime configuration, read once from the environment at startup.

use std::{env, time::Duration};

use argon2::{Argon2, PasswordHasher, PasswordVerifier, password_hash::phc::PasswordHash};
use rust_decimal::Decimal;
use topcoat::Result;

/// Everything the application reads from the environment.
#[derive(Debug, Clone)]
pub struct Config {
    /// The PHC string of the single user's password.
    pub password_hash: String,
    /// How long a login lasts.
    pub session_lifetime: Duration,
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
    ///
    /// `APP_PASSWORD_HASH` is preferred. `APP_PASSWORD` is accepted for
    /// development and hashed once at startup.
    pub fn from_env() -> Result<Self> {
        let password_hash = match env::var("APP_PASSWORD_HASH") {
            Ok(hash) if !hash.trim().is_empty() => hash,
            _ => {
                let password = env::var("APP_PASSWORD")
                    .map_err(|_| topcoat::Error::msg("set APP_PASSWORD_HASH or APP_PASSWORD"))?;
                if password.len() < 8 {
                    return Err(topcoat::Error::msg(
                        "APP_PASSWORD must be at least 8 characters",
                    ));
                }
                eprintln!(
                    "warning: APP_PASSWORD is set in plain text; use APP_PASSWORD_HASH in production"
                );
                Argon2::default()
                    .hash_password(password.as_bytes())
                    .map_err(|error| topcoat::Error::msg(error.to_string()))?
                    .to_string()
            }
        };

        let days = env::var("SESSION_LIFETIME_DAYS")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(7);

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
            password_hash,
            session_lifetime: Duration::from_secs(days * 24 * 60 * 60),
            trading_enabled,
            allowed_pairs,
            max_order_notional_usd,
            max_open_orders,
            has_kraken_keys,
        })
    }

    /// Returns whether `password` matches the configured password hash.
    #[must_use]
    pub fn verify_password(&self, password: &str) -> bool {
        let Ok(hash) = PasswordHash::new(&self.password_hash) else {
            return false;
        };
        Argon2::default()
            .verify_password(password.as_bytes(), &hash)
            .is_ok()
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

    fn config(password_hash: String) -> Config {
        Config {
            password_hash,
            session_lifetime: Duration::from_secs(60),
            trading_enabled: false,
            allowed_pairs: vec!["XBTUSD".to_owned()],
            max_order_notional_usd: Decimal::new(25, 0),
            max_open_orders: 1,
            has_kraken_keys: false,
        }
    }

    #[test]
    fn verifies_password_hash() {
        let hash = Argon2::default()
            .hash_password(b"correct horse battery staple")
            .unwrap()
            .to_string();
        let config = config(hash);
        assert!(config.verify_password("correct horse battery staple"));
        assert!(!config.verify_password("wrong"));
    }

    #[test]
    fn checks_pair_allowlist() {
        let config = config(String::new());
        assert!(config.pair_allowed("XBTUSD"));
        assert!(!config.pair_allowed("ETHUSD"));
    }
}
