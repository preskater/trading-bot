//! Sign out and invalidate the stored session.

use topcoat::{
    Result,
    context::Cx,
    router::{
        error::{SeeOther, see_other},
        route,
    },
};

use crate::auth;

/// Ends the current session and returns to the login page.
#[route(POST)]
pub async fn logout(cx: &Cx) -> Result<SeeOther> {
    auth::end_session(cx).await?;
    Ok(see_other("/login"))
}
