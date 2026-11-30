pub mod login;
pub mod logout;
pub mod orders;
pub mod portfolio;

use std::{collections::HashMap, sync::Arc};

use topcoat::{
    Result,
    asset::{AssetBundle, RouterBuilderAssetExt, asset},
    context::Cx,
    cookie::CookieLayer,
    font::{Font, fontsource::fontsource_font},
    icon::{icon, iconify::iconify_icon},
    router::{
        Body, Next, RouterBuilder, RouterBuilderDiscoverExt, Slot,
        content::{Form, Json},
        error::{SeeOther, see_other},
        href, layer, layout, module_router, page,
        response::{IntoResponse, Response},
        route,
    },
    runtime::RuntimeLayer,
    session::SessionLifetime,
    tailwind,
    view::{View, attributes, view},
};

use crate::{
    auth,
    components::{
        button::{ButtonSize, ButtonVariant, button, button_variants},
        card::{card, card_content, card_description, card_header, card_title},
    },
    features::{
        market::{self, Instrument, Quote},
        portfolio as portfolio_feature,
    },
    state::{AppState, state},
};

/// The Geist font family, loaded from Fontsource.
const GEIST: Font = fontsource_font!(GEIST, weight: [400, 700], style: Normal);

/// Builds the application's router.
pub fn router(state: Arc<AppState>) -> RouterBuilder {
    let lifetime = state.config.session_lifetime;

    // The pages and layouts of this module and its submodules, with paths derived
    // from the module tree.
    module_router!()
        // The runtime's procedures and shards, which have no place in the module tree.
        .discover()
        .assets(AssetBundle::load().unwrap())
        .with(SessionLifetime(lifetime))
        .with(state)
        // Read cookies before the login layer runs, then let the browser runtime
        // rerun pages. Register it after other layers.
        .layer(CookieLayer::new())
        .layer(RuntimeLayer::new())
}

/// Redirects unauthenticated requests to the login page.
#[layer]
async fn require_login(cx: &Cx, body: Body, next: Next<'_>) -> Result<Response> {
    let path = topcoat::router::request::uri(cx).path();
    if path == "/login" || path == "/health" {
        return next.run(cx, body).await;
    }

    if !auth::is_authenticated(cx).await? {
        return see_other(href!(login::page).resolve(cx)).into_response(cx);
    }

    next.run(cx, body).await
}

/// The application shell: document, navigation, and the page slot.
#[layout]
async fn root(cx: &Cx, slot: Slot<'_>) -> Result<impl View> {
    let authenticated = auth::is_authenticated(cx).await?;

    Ok(view! {
        <!DOCTYPE html>
        <html lang="en">
            <head>
                <meta charset="utf-8">
                <meta name="viewport" content="width=device-width, initial-scale=1">
                <title>"trading-bot"</title>
                <link rel="stylesheet" href=(tailwind::stylesheet!())>
                topcoat::font::link(font: GEIST)
                topcoat::runtime::script()
                topcoat::dev::script()
            </head>
            <body class="min-h-screen bg-background text-foreground">
                if authenticated {
                    <header class="border-b border-border">
                        <nav
                            class="mx-auto flex max-w-5xl items-center gap-6 px-4 py-4"
                        >
                            <a
                                href=(href!(home))
                                class="text-sm font-semibold tracking-tight"
                            >
                                icon(
                                    data: iconify_icon!("lucide:line-chart"),
                                    attrs: attributes! { class="inline-block" }
                                )
                                " trading-bot"
                            </a>
                            <a
                                href=(href!(home))
                                class="text-sm text-muted-foreground hover:text-foreground"
                            >
                                "Dashboard"
                            </a>
                            <a
                                href=(href!(orders::page))
                                class="text-sm text-muted-foreground hover:text-foreground"
                            >
                                "Orders"
                            </a>
                            <a
                                href=(href!(portfolio::page))
                                class="text-sm text-muted-foreground hover:text-foreground"
                            >
                                "Portfolio"
                            </a>
                            <form method="post" action="/logout" class="ml-auto">
                                button(
                                    variant: ButtonVariant::Ghost,
                                    size: ButtonSize::Sm,
                                    attrs: attributes! { type="submit" },
                                    "Sign out"
                                )
                            </form>
                        </nav>
                    </header>
                }
                (slot)
            </body>
        </html>
    })
}

/// The dashboard: portfolio value, watchlist quotes, and watchlist management.
#[page]
async fn home(cx: &Cx) -> Result<impl View> {
    auth::require_page_auth(cx).await?;
    market::ensure_market_data(cx).await?;

    let watchlist = market::watchlist(cx).await?;
    let pairs: Vec<String> = watchlist.iter().map(|entry| entry.pair.clone()).collect();
    let quotes = market::quotes(cx, &pairs).await.unwrap_or_default();
    let by_pair: HashMap<&str, &Quote> = quotes
        .iter()
        .map(|quote| (quote.pair.as_str(), quote))
        .collect();

    let rows: Vec<(Instrument, Option<Quote>)> = watchlist
        .into_iter()
        .map(|instrument| {
            let quote = by_pair
                .get(instrument.pair.as_str())
                .map(|quote| (*quote).clone());
            (instrument, quote)
        })
        .collect();

    let all_instruments = market::instruments(cx).await?;
    let state = state(cx);
    let portfolio = if state.kraken.has_credentials() {
        portfolio_feature::balances(cx).await.ok()
    } else {
        None
    };

    Ok(view! {
        <main class="mx-auto max-w-5xl px-4 py-10">
            if !state.config.trading_enabled {
                <div
                    class="mb-6 rounded-lg border border-amber-300 bg-amber-50 px-4 py-3 text-sm text-amber-900"
                >
                    "Read-only mode. Set "
                    <code>"KRAKEN_TRADING_ENABLED=1"</code>
                    " to place live orders."
                </div>
            }

            <div class="grid gap-4 sm:grid-cols-2">
                card(
                    card_header(
                        card_title("Account value")
                        card_description("Balances valued at the latest quote.")
                    )
                    card_content(
                        if let Some(portfolio) = portfolio {
                            <p class="text-3xl font-semibold tabular-nums">
                                "$"
                                (market::display_decimal(portfolio.total_usd))
                                <span
                                    class="ml-1 text-sm font-normal text-muted-foreground"
                                >
                                    "USD"
                                </span>
                            </p>
                        } else {
                            <p class="text-sm text-muted-foreground">
                                "Add Kraken credentials to see balances."
                            </p>
                        }
                    )
                )
                card(
                    card_header(
                        card_title("Order entry")
                        card_description(
                            "Live Kraken spot orders, guarded by local limits."
                        )
                    )
                    card_content(
                        <a
                            class=(button_variants(
                                ButtonVariant::Primary,
                                ButtonSize::Md,
                            ))
                            href=(href!(orders::page))
                        >
                            "Open orders"
                        </a>
                    )
                )
            </div>

            card(
                attrs: attributes! { class="mt-6" },
                card_header(
                    card_title("Watchlist")
                    card_description("Quotes refresh every few seconds.")
                )
                card_content(
                    if rows.is_empty() {
                        <p class="text-sm text-muted-foreground">
                            "Nothing on the watchlist."
                        </p>
                    } else {
                        <div class="overflow-x-auto">
                            <table class="w-full text-sm">
                                <thead class="text-left text-muted-foreground">
                                    <tr>
                                        <th class="py-2 pr-4 font-medium">"Pair"</th>
                                        <th class="py-2 pr-4 text-right font-medium">"Bid"</th>
                                        <th class="py-2 pr-4 text-right font-medium">"Ask"</th>
                                        <th class="py-2 pr-4 text-right font-medium">"Last"</th>
                                        <th class="py-2 pr-4 text-right font-medium">"24h"</th>
                                        <th class="py-2 text-right font-medium"></th>
                                    </tr>
                                </thead>
                                <tbody>
                                    for (instrument, quote) in rows {
                                        let pair = instrument.pair.clone();
                                        <tr
                                            class="border-t border-border"
                                            data-pair=(pair.clone())
                                        >
                                            <td class="py-2 pr-4">
                                                <span class="font-medium">(&pair)</span>
                                                <span class="ml-2 text-muted-foreground">
                                                    (instrument.ws_name)
                                                </span>
                                            </td>
                                            if let Some(quote) = quote {
                                                <td
                                                    class="py-2 pr-4 text-right tabular-nums"
                                                    data-field="bid"
                                                >
                                                    (market::display_decimal(quote.bid))
                                                </td>
                                                <td
                                                    class="py-2 pr-4 text-right tabular-nums"
                                                    data-field="ask"
                                                >
                                                    (market::display_decimal(quote.ask))
                                                </td>
                                                <td
                                                    class="py-2 pr-4 text-right tabular-nums"
                                                    data-field="last"
                                                >
                                                    (market::display_decimal(quote.last))
                                                </td>
                                                <td
                                                    class="py-2 pr-4 text-right tabular-nums"
                                                    data-field="change"
                                                >
                                                    if let Some(change) = quote.change_percent() {
                                                        if change >= rust_decimal::Decimal::ZERO {
                                                            <span class="text-emerald-600">
                                                                "+"
                                                                (market::display_decimal(change.round_dp(2)))
                                                                "%"
                                                            </span>
                                                        } else {
                                                            <span class="text-red-600">
                                                                (market::display_decimal(change.round_dp(2)))
                                                                "%"
                                                            </span>
                                                        }
                                                    }
                                                </td>
                                            } else {
                                                <td
                                                    class="py-2 pr-4 text-right text-muted-foreground"
                                                    colspan="4"
                                                >
                                                    "No quote"
                                                </td>
                                            }
                                            <td class="py-2 text-right">
                                                <form method="post" action="/watchlist/remove">
                                                    <input type="hidden" name="pair" value=(pair.clone())>
                                                    button(
                                                        variant: ButtonVariant::Ghost,
                                                        size: ButtonSize::Sm,
                                                        attrs: attributes! { type="submit" },
                                                        "Remove"
                                                    )
                                                </form>
                                            </td>
                                        </tr>
                                    }
                                </tbody>
                            </table>
                        </div>
                    }
                )
            )

            card(
                attrs: attributes! { class="mt-6" },
                card_header(
                    card_title("Add a pair")
                    card_description(
                        "All Kraken spot pairs are available; orders are limited to the allowlist."
                    )
                )
                card_content(
                    <form
                        method="post"
                        action="/watchlist/add"
                        class="flex flex-wrap items-end gap-3"
                    >
                        <label class="flex flex-col gap-1 text-sm">
                            <span class="text-muted-foreground">"Pair"</span>
                            <select
                                name="pair"
                                class="h-9 rounded-lg border border-border bg-background px-3"
                            >
                                for instrument in all_instruments {
                                    let pair = instrument.pair.clone();
                                    <option value=(pair.clone())>
                                        (pair)
                                        " — "
                                        (instrument.ws_name)
                                    </option>
                                }
                            </select>
                        </label>
                        button(attrs: attributes! { type="submit" }, "Add")
                    </form>
                )
            )
            <script type="module" src=(asset!("./app/quotes.js"))></script>
        </main>
    })
}

/// A quote row serialized for the dashboard's polling script.
#[derive(serde::Serialize)]
struct QuoteJson {
    pair: String,
    bid: String,
    ask: String,
    last: String,
    change: String,
}

/// Returns the watchlist quotes as JSON for in-page refresh.
#[route(GET "/api/quotes")]
async fn quotes_json(cx: &Cx) -> Result<Json<Vec<QuoteJson>>> {
    auth::require_auth(cx).await?;
    let watchlist = market::watchlist(cx).await?;
    let pairs: Vec<String> = watchlist.iter().map(|entry| entry.pair.clone()).collect();
    let quotes = market::quotes(cx, &pairs).await?;

    Ok(Json(
        quotes
            .into_iter()
            .map(|quote| {
                let change = quote
                    .change_percent()
                    .map(|change| {
                        if change >= rust_decimal::Decimal::ZERO {
                            format!("+{}%", market::display_decimal(change.round_dp(2)))
                        } else {
                            format!("{}%", market::display_decimal(change.round_dp(2)))
                        }
                    })
                    .unwrap_or_default();
                QuoteJson {
                    pair: quote.pair,
                    bid: market::display_decimal(quote.bid),
                    ask: market::display_decimal(quote.ask),
                    last: market::display_decimal(quote.last),
                    change,
                }
            })
            .collect(),
    ))
}

/// The pair submitted to the watchlist routes.
#[derive(serde::Deserialize)]
struct WatchForm {
    pair: String,
}

#[route(POST "/watchlist/add")]
async fn add_watch(cx: &Cx, Form(form): Form<WatchForm>) -> Result<SeeOther> {
    auth::require_auth(cx).await?;
    market::instrument(cx, &form.pair)
        .await?
        .ok_or_else(|| topcoat::router::error::bad_request("unknown pair"))?;
    market::add_to_watchlist(cx, &form.pair).await?;
    Ok(see_other("/"))
}

#[route(POST "/watchlist/remove")]
async fn remove_watch(cx: &Cx, Form(form): Form<WatchForm>) -> Result<SeeOther> {
    auth::require_auth(cx).await?;
    market::remove_from_watchlist(cx, &form.pair).await?;
    Ok(see_other("/"))
}
