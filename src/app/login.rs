//! Password login for the single application user.

use topcoat::{
    Result,
    context::Cx,
    router::{
        content::Form,
        error::{SeeOther, see_other},
        page, request, route,
    },
    view::{View, attributes, view},
};

use crate::{
    auth,
    components::{
        button::button,
        card::{card, card_content, card_description, card_header, card_title},
    },
    state::state,
};

/// The signed-out page.
#[page]
pub async fn page(cx: &Cx) -> Result<impl View> {
    let failed = request::uri(cx)
        .query()
        .is_some_and(|query| query.contains("error=1"));
    let authenticated = auth::is_authenticated(cx).await?;

    Ok(view! {
        <main
            class="mx-auto flex min-h-screen max-w-md flex-col justify-center px-4 py-10"
        >
            <div class="mb-6">
                <h1 class="text-2xl font-semibold tracking-tight">"trading-bot"</h1>
                <p class="text-sm text-muted-foreground">
                    "Sign in to manage Kraken spot orders."
                </p>
            </div>

            card(
                card_header(
                    card_title("Sign in")
                    card_description("One password protects this deployment.")
                )
                card_content(
                    if authenticated {
                        <p class="text-sm text-muted-foreground">
                            "You are already signed in. "
                            <a class="underline" href="/">"Go to the dashboard"</a>
                        </p>
                    } else {
                        <form method="post" action="/login" class="flex flex-col gap-3">
                            if failed {
                                <p
                                    class="rounded-md bg-red-50 px-3 py-2 text-sm text-red-700"
                                >
                                    "Wrong password, or too many attempts. Try again later."
                                </p>
                            }
                            <label class="flex flex-col gap-1 text-sm">
                                <span class="text-muted-foreground">"Password"</span>
                                <input
                                    type="password"
                                    name="password"
                                    autocomplete="current-password"
                                    required=""
                                    class="h-9 rounded-lg border border-border bg-background px-3"
                                >
                            </label>
                            button(
                                attrs: attributes! { type="submit" class="mt-1" },
                                "Sign in"
                            )
                        </form>
                    }
                )
            )
        </main>
    })
}

/// Checks the submitted password and starts a session.
#[derive(serde::Deserialize)]
pub struct LoginForm {
    pub password: String,
}

#[route(POST)]
pub async fn submit(cx: &Cx, Form(form): Form<LoginForm>) -> Result<SeeOther> {
    let key = request::client_ip(cx)
        .map(|ip| ip.to_string())
        .unwrap_or_else(|| "local".to_owned());

    if !auth::login_allowed(&key) {
        return Ok(see_other("/login?error=1"));
    }

    if !state(cx).config.verify_password(&form.password) {
        auth::record_login_failure(&key);
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        return Ok(see_other("/login?error=1"));
    }

    auth::start_session(cx).await?;
    Ok(see_other("/"))
}
