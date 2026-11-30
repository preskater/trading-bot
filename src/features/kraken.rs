//! A thin, typed wrapper around the Kraken Spot REST client.
//!
//! Every call clones the underlying rate-limited client. Kraken's client
//! shares its rate-limit state across clones, so this keeps one shared budget
//! while avoiding a long-lived mutable borrow across await points.

use std::{collections::HashMap, sync::Arc};

use kraken_async_rs::{
    clients::{
        core_kraken_client::CoreKrakenClient, kraken_client::KrakenClient,
        rate_limited_kraken_client::RateLimitedKrakenClient,
    },
    crypto::nonce_provider::{IncreasingNonceProvider, NonceProvider},
    request_types::{
        AddOrderRequest, CancelOrderRequest, ClosedOrdersRequest, IntOrString, OpenOrdersRequest,
        StringCSV, TickerRequest, TradableAssetPairsRequest, TradesHistoryRequest,
    },
    response_types::{
        AccountBalances, AddOrder, ClosedOrders, OpenOrders, Order, RestTickerInfo,
        TradableAssetPair, TradesHistory, VerificationTier,
    },
    secrets::secrets_provider::{EnvSecretsProvider, SecretsProvider},
};
use tokio::sync::Mutex;
use topcoat::{Error, Result};

use crate::config::Config;

type Provider = Box<Arc<Mutex<dyn SecretsProvider>>>;

/// A cloneable handle to Kraken's Spot REST API.
#[derive(Clone)]
pub struct KrakenApi {
    client: RateLimitedKrakenClient<CoreKrakenClient>,
    has_credentials: bool,
}

impl std::fmt::Debug for KrakenApi {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("KrakenApi")
            .field("has_credentials", &self.has_credentials)
            .finish()
    }
}

impl KrakenApi {
    /// Builds the REST client. Public calls work without credentials; private
    /// calls fail with an authentication error until both environment
    /// variables are set.
    #[must_use]
    pub fn new(config: &Config) -> Self {
        let secrets: Provider = Box::new(Arc::new(Mutex::new(EnvSecretsProvider::new(
            "KRAKEN_API_KEY",
            "KRAKEN_API_SECRET",
        ))));
        let nonce: Box<Arc<Mutex<dyn NonceProvider>>> =
            Box::new(Arc::new(Mutex::new(IncreasingNonceProvider::new())));
        let verification = std::env::var("KRAKEN_VERIFICATION_TIER")
            .map(|value| value.to_lowercase())
            .ok()
            .filter(|value| value == "pro")
            .map(|_| VerificationTier::Pro)
            .unwrap_or(VerificationTier::Intermediate);

        Self {
            client: RateLimitedKrakenClient::new_with_verification_tier(
                secrets,
                nonce,
                verification,
            ),
            has_credentials: config.has_kraken_keys,
        }
    }

    /// Returns whether API credentials are configured.
    #[must_use]
    pub fn has_credentials(&self) -> bool {
        self.has_credentials
    }

    /// Fetches every tradable asset pair.
    pub async fn asset_pairs(&self) -> Result<HashMap<String, TradableAssetPair>> {
        let mut client = self.client.clone();
        let request = TradableAssetPairsRequest {
            pair: None,
            info: None,
            country_code: None,
        };
        let response = client
            .get_tradable_asset_pairs(&request)
            .await
            .map_err(kraken_error)?;
        into_result(response.result, response.error)
    }

    /// Fetches ticker information for the requested pairs. The result is keyed
    /// by Kraken's internal pair name.
    pub async fn tickers(&self, pairs: &[String]) -> Result<HashMap<String, RestTickerInfo>> {
        let mut client = self.client.clone();
        let request = TickerRequest {
            pair: Some(StringCSV::new(pairs.to_vec())),
        };
        let response = client
            .get_ticker_information(&request)
            .await
            .map_err(kraken_error)?;
        into_result(response.result, response.error)
    }

    /// Returns the account balances.
    pub async fn balances(&self) -> Result<AccountBalances> {
        self.require_credentials()?;
        let mut client = self.client.clone();
        let response = client.get_account_balance().await.map_err(kraken_error)?;
        into_result(response.result, response.error)
    }

    /// Returns all open orders.
    pub async fn open_orders(&self) -> Result<OpenOrders> {
        self.require_credentials()?;
        let mut client = self.client.clone();
        let request = OpenOrdersRequest {
            trades: Some(true),
            userref: None,
            client_order_id: None,
        };
        let response = client
            .get_open_orders(&request)
            .await
            .map_err(kraken_error)?;
        into_result(response.result, response.error)
    }

    /// Returns closed orders, newest first.
    pub async fn closed_orders(&self, offset: Option<i64>) -> Result<ClosedOrders> {
        self.require_credentials()?;
        let mut client = self.client.clone();
        let request = ClosedOrdersRequest {
            trades: Some(true),
            userref: None,
            start: None,
            end: None,
            offset,
            close_time: None,
            client_order_id: None,
            consolidate_taker: Some(true),
            without_count: None,
        };
        let response = client
            .get_closed_orders(&request)
            .await
            .map_err(kraken_error)?;
        into_result(response.result, response.error)
    }

    /// Returns the account's trade history.
    pub async fn trades(&self, offset: Option<i64>) -> Result<TradesHistory> {
        self.require_credentials()?;
        let mut client = self.client.clone();
        let request = TradesHistoryRequest {
            trade_type: None,
            trades: Some(false),
            start: None,
            end: None,
            offset,
            consolidate_taker: Some(true),
            ledgers: None,
        };
        let response = client
            .get_trades_history(&request)
            .await
            .map_err(kraken_error)?;
        into_result(response.result, response.error)
    }

    /// Places a spot order.
    pub async fn add_order(&self, request: AddOrderRequest) -> Result<AddOrder> {
        self.require_credentials()?;
        let mut client = self.client.clone();
        let response = client.add_order(&request).await.map_err(kraken_error)?;
        let order = into_result(response.result, response.error)?;
        if let Some(error) = order.error.clone() {
            return Err(Error::msg(error));
        }
        Ok(order)
    }

    /// Cancels an order by Kraken transaction id.
    pub async fn cancel_order(&self, tx_id: &str) -> Result<()> {
        self.require_credentials()?;
        let mut client = self.client.clone();
        let request = CancelOrderRequest {
            tx_id: IntOrString::String(tx_id.to_owned()),
            client_order_id: None,
        };
        let response = client.cancel_order(&request).await.map_err(kraken_error)?;
        let result = into_result(response.result, response.error)?;
        if result.count > 0 {
            return Ok(());
        }
        Err(Error::msg("Kraken did not cancel the order"))
    }

    /// Looks up an open order by user reference, returning its Kraken id.
    pub async fn open_order(&self, user_ref: i64) -> Result<Option<(String, Order)>> {
        self.require_credentials()?;
        let mut client = self.client.clone();
        let request = OpenOrdersRequest {
            trades: Some(true),
            userref: Some(user_ref),
            client_order_id: None,
        };
        let response = client
            .get_open_orders(&request)
            .await
            .map_err(kraken_error)?;
        let orders = into_result(response.result, response.error)?;
        Ok(orders.open.into_iter().next())
    }

    /// Returns the current server time, useful as a startup connectivity check.
    pub async fn server_time(&self) -> Result<i64> {
        let mut client = self.client.clone();
        let response = client.get_server_time().await.map_err(kraken_error)?;
        let time = into_result(response.result, response.error)?;
        Ok(time.unix_time)
    }

    fn require_credentials(&self) -> Result<()> {
        if self.has_credentials {
            Ok(())
        } else {
            Err(Error::msg(
                "Kraken API credentials are missing; set KRAKEN_API_KEY and KRAKEN_API_SECRET",
            ))
        }
    }
}

fn kraken_error(error: impl std::fmt::Display) -> Error {
    Error::msg(format!("Kraken request failed: {error}"))
}

fn into_result<T>(result: Option<T>, errors: Vec<String>) -> Result<T> {
    if !errors.is_empty() {
        return Err(Error::msg(errors.join("; ")));
    }
    result.ok_or_else(|| Error::msg("Kraken returned no result"))
}
