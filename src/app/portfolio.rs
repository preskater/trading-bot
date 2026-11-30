//! Balances, holdings, and PnL.

use topcoat::{
    Result,
    context::Cx,
    router::page,
    view::{View, attributes, view},
};

use crate::{
    auth,
    components::card::{card, card_content, card_description, card_header, card_title},
    features::{
        market::{self, display_decimal},
        portfolio,
    },
    state::state,
};

/// The portfolio page.
#[page]
pub async fn page(cx: &Cx) -> Result<impl View> {
    auth::require_page_auth(cx).await?;
    market::ensure_market_data(cx).await?;

    let has_credentials = state(cx).kraken.has_credentials();
    let balances = if has_credentials {
        Some(portfolio::balances(cx).await?)
    } else {
        None
    };
    let pnl = if has_credentials {
        Some(portfolio::pnl(cx).await?)
    } else {
        None
    };

    Ok(view! {
        <main class="mx-auto max-w-5xl px-4 py-10">
            <h1 class="text-2xl font-semibold tracking-tight">"Portfolio"</h1>
            <p class="text-sm text-muted-foreground">
                "Balances from Kraken, valued at the latest quote. PnL uses the last 50 trades."
            </p>

            if !has_credentials {
                <div
                    class="mt-6 rounded-lg border border-border bg-muted px-4 py-3 text-sm"
                >
                    "Set "
                    <code>"KRAKEN_API_KEY"</code>
                    " and "
                    <code>"KRAKEN_API_SECRET"</code>
                    " to load balances and trade history."
                </div>
            }

            if let Some(balances) = balances {
                card(
                    attrs: attributes! { class="mt-6" },
                    card_header(
                        card_title("Balances")
                        card_description(
                            "Estimated value: $"
                            (display_decimal(balances.total_usd))
                            " USD"
                        )
                    )
                    card_content(
                        if balances.holdings.is_empty() {
                            <p class="text-sm text-muted-foreground">
                                "No non-zero balances."
                            </p>
                        } else {
                            <div class="overflow-x-auto">
                                <table class="w-full text-sm">
                                    <thead class="text-left text-muted-foreground">
                                        <tr>
                                            <th class="py-2 pr-4 font-medium">"Asset"</th>
                                            <th class="py-2 pr-4 text-right font-medium">"Amount"</th>
                                            <th class="py-2 pr-4 text-right font-medium">"Price"</th>
                                            <th class="py-2 pr-4 text-right font-medium">
                                                "Value (USD)"
                                            </th>
                                            <th class="py-2 font-medium">"Pair"</th>
                                        </tr>
                                    </thead>
                                    <tbody>
                                        for holding in balances.holdings {
                                            <tr class="border-t border-border">
                                                <td class="py-2 pr-4 font-medium">(holding.asset)</td>
                                                <td class="py-2 pr-4 text-right tabular-nums">
                                                    (display_decimal(holding.amount))
                                                </td>
                                                <td class="py-2 pr-4 text-right tabular-nums">
                                                    if let Some(price) = holding.last_price {
                                                        (display_decimal(price))
                                                    } else {
                                                        <span class="text-muted-foreground">"—"</span>
                                                    }
                                                </td>
                                                <td class="py-2 pr-4 text-right tabular-nums">
                                                    if let Some(value) = holding.value_usd {
                                                        (display_decimal(value))
                                                    } else {
                                                        <span class="text-muted-foreground">"unpriced"</span>
                                                    }
                                                </td>
                                                <td class="py-2 text-muted-foreground">
                                                    (holding.pair.as_deref().unwrap_or("—"))
                                                </td>
                                            </tr>
                                        }
                                    </tbody>
                                </table>
                            </div>
                        }
                    )
                )
            }

            if let Some(pnl) = pnl {
                card(
                    attrs: attributes! { class="mt-6" },
                    card_header(
                        card_title("Profit and loss")
                        card_description("Average-cost basis from recent fills.")
                    )
                    card_content(
                        if pnl.is_empty() {
                            <p class="text-sm text-muted-foreground">
                                "No recent trades."
                            </p>
                        } else {
                            <div class="overflow-x-auto">
                                <table class="w-full text-sm">
                                    <thead class="text-left text-muted-foreground">
                                        <tr>
                                            <th class="py-2 pr-4 font-medium">"Pair"</th>
                                            <th class="py-2 pr-4 text-right font-medium">
                                                "Quantity"
                                            </th>
                                            <th class="py-2 pr-4 text-right font-medium">
                                                "Average cost"
                                            </th>
                                            <th class="py-2 pr-4 text-right font-medium">
                                                "Realized"
                                            </th>
                                            <th class="py-2 text-right font-medium">"Unrealized"</th>
                                        </tr>
                                    </thead>
                                    <tbody>
                                        for row in pnl {
                                            <tr class="border-t border-border">
                                                <td class="py-2 pr-4 font-medium">(row.pair)</td>
                                                <td class="py-2 pr-4 text-right tabular-nums">
                                                    (display_decimal(row.quantity))
                                                </td>
                                                <td class="py-2 pr-4 text-right tabular-nums">
                                                    (display_decimal(row.average_cost))
                                                </td>
                                                <td class="py-2 pr-4 text-right tabular-nums">
                                                    (display_decimal(row.realized))
                                                </td>
                                                <td class="py-2 text-right tabular-nums">
                                                    if let Some(value) = row.unrealized {
                                                        (display_decimal(value))
                                                    } else {
                                                        <span class="text-muted-foreground">"—"</span>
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
            }
        </main>
    })
}
