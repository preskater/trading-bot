//! Shared application state placed in the Topcoat router context.

use std::sync::Arc;

use topcoat::context::{Cx, context};

use crate::{
    config::Config,
    features::{kraken::KrakenApi, market::QuoteCache},
};

/// State shared across requests.
pub struct AppState {
    pub config: Config,
    pub kraken: KrakenApi,
    pub quotes: QuoteCache,
}

impl AppState {
    /// Builds state from configuration and credentials.
    #[must_use]
    pub fn new(config: Config) -> Arc<Self> {
        let kraken = KrakenApi::new(&config);
        Arc::new(Self {
            config,
            kraken,
            quotes: QuoteCache::default(),
        })
    }
}

/// Borrows the shared state from the request context.
#[must_use]
pub fn state(cx: &Cx) -> &Arc<AppState> {
    context::<Arc<AppState>>(cx)
}
