//! Single-user password authentication backed by Topcoat sessions.

use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use topcoat::{Result, context::Cx, router::error::RouterErrorExt, session};

use crate::db::db;

/// A stored login session. Only the token hash is kept, never the raw token.
#[derive(Debug, Clone, toasty::Model)]
pub struct SessionRecord {
    /// The SHA-256 hash of the session token, used as the lookup key.
    #[key]
    pub token_hash: Vec<u8>,

    /// Unix timestamp after which the session is invalid.
    pub expires_at: i64,
}

/// Returns the current login session, if the request carries a valid one.
pub async fn current(cx: &Cx) -> Result<Option<SessionRecord>> {
    let Some(hash) = session::token_hash(cx).await? else {
        return Ok(None);
    };

    let mut db = db(cx);
    let found = SessionRecord::filter_by_token_hash(hash.to_vec())
        .first()
        .exec(&mut db)
        .await
        .map_err(crate::db::error)?;

    Ok(found.filter(|record| record.expires_at > now()))
}

/// Returns whether the request carries a valid login session.
pub async fn is_authenticated(cx: &Cx) -> Result<bool> {
    Ok(current(cx).await?.is_some())
}

/// Rejects the request with `401 Unauthorized` unless it is authenticated.
pub async fn require_auth(cx: &Cx) -> Result<()> {
    current(cx).await?.ok_or_unauthorized()?;
    Ok(())
}

/// Redirects unauthenticated page requests to the login page.
pub async fn require_page_auth(cx: &Cx) -> Result<()> {
    current(cx)
        .await?
        .ok_or_redirect(topcoat::router::href!(crate::app::login::page).resolve(cx))?;
    Ok(())
}

/// Starts a new session after a successful password check.
pub async fn start_session(cx: &Cx) -> Result<()> {
    // This is a single-user app; a new login revokes every earlier session.
    SessionRecord::all()
        .delete()
        .exec(&mut db(cx))
        .await
        .map_err(crate::db::error)?;

    let new_session = session::start(cx).await?;
    let expires_at = unix_secs(new_session.expires_at);
    toasty::create!(SessionRecord {
        token_hash: new_session.token_hash.to_vec(),
        expires_at,
    })
    .exec(&mut db(cx))
    .await?;
    Ok(())
}

/// Ends the current session and deletes its record.
pub async fn end_session(cx: &Cx) -> Result<()> {
    let Some(hash) = session::stop(cx).await? else {
        return Ok(());
    };
    let mut db = db(cx);
    SessionRecord::filter_by_token_hash(hash.to_vec())
        .delete()
        .exec(&mut db)
        .await
        .map_err(crate::db::error)?;
    Ok(())
}

fn now() -> i64 {
    unix_secs(SystemTime::now())
}

fn unix_secs(time: SystemTime) -> i64 {
    time.duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

/// Login throttling: at most five failures per key in ten minutes.
static LOGIN_ATTEMPTS: OnceLock<Mutex<HashMap<String, Vec<Instant>>>> = OnceLock::new();

const MAX_FAILURES: usize = 5;
const FAILURE_WINDOW: Duration = Duration::from_secs(10 * 60);

/// Returns whether a login attempt for `key` is currently allowed.
pub fn login_allowed(key: &str) -> bool {
    let attempts = LOGIN_ATTEMPTS.get_or_init(Default::default);
    let mut attempts = attempts.lock().unwrap();
    let recent = attempts.entry(key.to_owned()).or_default();
    recent.retain(|at| at.elapsed() < FAILURE_WINDOW);
    recent.len() < MAX_FAILURES
}

/// Records a failed login attempt for `key`.
pub fn record_login_failure(key: &str) {
    let attempts = LOGIN_ATTEMPTS.get_or_init(Default::default);
    let mut attempts = attempts.lock().unwrap();
    attempts
        .entry(key.to_owned())
        .or_default()
        .push(Instant::now());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn throttles_repeated_failures() {
        let key = "test-key";
        for _ in 0..MAX_FAILURES {
            assert!(login_allowed(key));
            record_login_failure(key);
        }
        assert!(!login_allowed(key));
    }
}
