//! Order entry, order history, cancellation, and Kraken reconciliation.

use rust_decimal::Decimal;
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
        button::{ButtonSize, ButtonVariant, button},
        card::{card, card_content, card_description, card_header, card_title},
    },
    features::{
        market::{self, display_decimal},
        orders::{self, OrderForm},
    },
    state::state,
};

/// The orders page.
#[page]
pub async fn page(cx: &Cx) -> Result<impl View> {
    auth::require_page_auth(cx).await?;
    market::ensure_market_data(cx).await?;

    let pairs = orders::tradable(cx).await?;
    let orders = orders::list(cx).await?;
    let state = state(cx);
    let ok = request::uri(cx)
        .query()
        .is_some_and(|query| query.contains("ok=1"));
    let validated = request::uri(cx)
        .query()
        .is_some_and(|query| query.contains("ok=validated"));

    Ok(view! {
        <main class="mx-auto max-w-5xl px-4 py-10">
            <div class="flex flex-wrap items-end justify-between gap-3">
                <div>
                    <h1 class="text-2xl font-semibold tracking-tight">"Orders"</h1>
                    <p class="text-sm text-muted-foreground">
                        "Live spot orders on Kraken. Limits are enforced before anything is sent."
                    </p>
                </div>
                <form method="post" action="/orders/sync">
                    button(
                        variant: ButtonVariant::Outline,
                        size: ButtonSize::Sm,
                        attrs: attributes! { type="submit" },
                        "Sync with Kraken"
                    )
                </form>
            </div>

            if !state.config.trading_enabled {
                <div
                    class="mt-4 rounded-lg border border-amber-300 bg-amber-50 px-4 py-3 text-sm text-amber-900"
                >
                    "Read-only mode. New orders are refused until "
                    <code>"KRAKEN_TRADING_ENABLED=1"</code>
                    " is set."
                </div>
            }
            if ok {
                <div
                    class="mt-4 rounded-lg border border-emerald-300 bg-emerald-50 px-4 py-3 text-sm text-emerald-900"
                >
                    "Order submitted."
                </div>
            }
            if validated {
                <div
                    class="mt-4 rounded-lg border border-emerald-300 bg-emerald-50 px-4 py-3 text-sm text-emerald-900"
                >
                    "Kraken accepted the order parameters in validation mode. Nothing was placed."
                </div>
            }

            card(
                attrs: attributes! { class="mt-6" },
                card_header(
                    card_title("Place an order")
                    card_description(
                        "Maximum notional: "
                        (display_decimal(state.config.max_order_notional_usd))
                        " USD. Allowed pairs: "
                        (state.config.allowed_pairs.join(", "))
                    )
                )
                card_content(
                    <form
                        method="post"
                        action="/orders/place"
                        class="grid gap-4 sm:grid-cols-2"
                    >
                        <label class="flex flex-col gap-1 text-sm">
                            <span class="text-muted-foreground">"Pair"</span>
                            <select
                                name="pair"
                                class="h-9 rounded-lg border border-border bg-background px-3"
                            >
                                for instrument in pairs {
                                    let pair = instrument.pair.clone();
                                    <option value=(pair.clone())>
                                        (pair)
                                        " — "
                                        (instrument.ws_name)
                                    </option>
                                }
                            </select>
                        </label>
                        <label class="flex flex-col gap-1 text-sm">
                            <span class="text-muted-foreground">"Side"</span>
                            <select
                                name="side"
                                class="h-9 rounded-lg border border-border bg-background px-3"
                            >
                                <option value="buy">"Buy"</option>
                                <option value="sell">"Sell"</option>
                            </select>
                        </label>
                        <label class="flex flex-col gap-1 text-sm">
                            <span class="text-muted-foreground">"Type"</span>
                            <select
                                name="order_type"
                                class="h-9 rounded-lg border border-border bg-background px-3"
                            >
                                <option value="limit">"Limit"</option>
                                <option value="market">"Market"</option>
                            </select>
                        </label>
                        <label class="flex flex-col gap-1 text-sm">
                            <span class="text-muted-foreground">
                                "Volume (base asset)"
                            </span>
                            <input
                                name="volume"
                                inputmode="decimal"
                                required=""
                                class="h-9 rounded-lg border border-border bg-background px-3"
                            >
                        </label>
                        <label class="flex flex-col gap-1 text-sm">
                            <span class="text-muted-foreground">
                                "Limit price (quote asset)"
                            </span>
                            <input
                                name="price"
                                inputmode="decimal"
                                class="h-9 rounded-lg border border-border bg-background px-3"
                            >
                            <span class="text-xs text-muted-foreground">
                                "Leave empty for market orders."
                            </span>
                        </label>
                        <div class="flex flex-wrap items-end gap-2">
                            button(attrs: attributes! { type="submit" }, "Place order")
                            button(
                                variant: ButtonVariant::Outline,
                                attrs: attributes! { type="submit" formaction="/orders/validate" },
                                "Validate only"
                            )
                        </div>
                    </form>
                )
            )

            card(
                attrs: attributes! { class="mt-6" },
                card_header(
                    card_title("Order history")
                    card_description("Local mirror of orders sent by this application.")
                )
                card_content(
                    if orders.is_empty() {
                        <p class="text-sm text-muted-foreground">"No orders yet."</p>
                    } else {
                        <div class="overflow-x-auto">
                            <table class="w-full text-sm">
                                <thead class="text-left text-muted-foreground">
                                    <tr>
                                        <th class="py-2 pr-4 font-medium">"Created"</th>
                                        <th class="py-2 pr-4 font-medium">"Pair"</th>
                                        <th class="py-2 pr-4 font-medium">"Side"</th>
                                        <th class="py-2 pr-4 font-medium">"Type"</th>
                                        <th class="py-2 pr-4 text-right font-medium">"Price"</th>
                                        <th class="py-2 pr-4 text-right font-medium">"Volume"</th>
                                        <th class="py-2 pr-4 text-right font-medium">"Filled"</th>
                                        <th class="py-2 pr-4 font-medium">"Status"</th>
                                        <th class="py-2 text-right font-medium"></th>
                                    </tr>
                                </thead>
                                <tbody>
                                    for order in orders {
                                        <tr class="border-t border-border align-top">
                                            <td class="py-2 pr-4 text-muted-foreground">
                                                (order.created_at)
                                            </td>
                                            <td class="py-2 pr-4 font-medium">(order.pair)</td>
                                            <td class="py-2 pr-4">(order.side)</td>
                                            <td class="py-2 pr-4">(order.order_type)</td>
                                            <td class="py-2 pr-4 text-right tabular-nums">
                                                if let Some(price) = &order.price {
                                                    (fmt_decimal(price))
                                                } else {
                                                    <span class="text-muted-foreground">"market"</span>
                                                }
                                            </td>
                                            <td class="py-2 pr-4 text-right tabular-nums">
                                                (fmt_decimal(&order.volume))
                                            </td>
                                            <td class="py-2 pr-4 text-right tabular-nums">
                                                (fmt_decimal(&order.filled))
                                            </td>
                                            <td class="py-2 pr-4">
                                                <span class=(status_class(&order.status))>
                                                    (&order.status)
                                                </span>
                                                if let Some(note) = &order.note {
                                                    <p class="mt-1 max-w-xs text-xs text-red-600">(note)</p>
                                                }
                                            </td>
                                            <td class="py-2 text-right">
                                                if order.status.as_str() == "open"
                                                    || order.status.as_str() == "pending" {
                                                    <form method="post" action="/orders/cancel">
                                                        <input
                                                            type="hidden"
                                                            name="client_order_id"
                                                            value=(order.client_order_id)
                                                        >
                                                        button(
                                                            variant: ButtonVariant::Ghost,
                                                            size: ButtonSize::Sm,
                                                            attrs: attributes! { type="submit" },
                                                            "Cancel"
                                                        )
                                                    </form>
                                                } else {
                                                    <span class="text-xs text-muted-foreground">
                                                        (order.tx_id.as_deref().unwrap_or("—"))
                                                    </span>
                                                }
                                            </td>
                                        </tr>
                                    }
                                </tbody>
                            </table>
                        </div>
                    }
                )
            )
        </main>
    })
}

#[route(POST "./place")]
async fn place(cx: &Cx, Form(form): Form<OrderForm>) -> Result<SeeOther> {
    orders::place(cx, &form).await?;
    Ok(see_other("/orders?ok=1"))
}

#[route(POST "./validate")]
async fn validate(cx: &Cx, Form(form): Form<OrderForm>) -> Result<SeeOther> {
    orders::remote_validate(cx, &form).await?;
    Ok(see_other("/orders?ok=validated"))
}

/// The cancellation form.
#[derive(serde::Deserialize)]
struct CancelForm {
    client_order_id: String,
}

#[route(POST "./cancel")]
async fn cancel(cx: &Cx, Form(form): Form<CancelForm>) -> Result<SeeOther> {
    orders::cancel(cx, &form.client_order_id).await?;
    Ok(see_other("/orders"))
}

#[route(POST "./sync")]
async fn sync(cx: &Cx) -> Result<SeeOther> {
    auth::require_auth(cx).await?;
    orders::sync_open(cx).await?;
    Ok(see_other("/orders"))
}

fn fmt_decimal(value: &str) -> String {
    value
        .parse::<Decimal>()
        .map(display_decimal)
        .unwrap_or_else(|_| value.to_owned())
}

fn status_class(status: &str) -> &'static str {
    match status {
        "open" | "pending" => "rounded-full bg-blue-50 px-2 py-0.5 text-xs text-blue-700",
        "closed" => "rounded-full bg-emerald-50 px-2 py-0.5 text-xs text-emerald-700",
        "rejected" => "rounded-full bg-red-50 px-2 py-0.5 text-xs text-red-700",
        "canceled" | "expired" => "rounded-full bg-zinc-100 px-2 py-0.5 text-xs text-zinc-700",
        _ => "rounded-full bg-zinc-100 px-2 py-0.5 text-xs text-zinc-700",
    }
}
