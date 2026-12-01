# trading-bot

A live Kraken spot trading dashboard built with [Topcoat](https://github.com/tokio-rs/topcoat), Toasty, and SQLite.

It provides a watchlist with live Kraken quotes, live order entry with local guardrails, order history and cancellation, balances, and average-cost PnL.

> **This application places real orders with real money and has no login.** Anyone who can reach the port can trade. Read [Safety](#safety) before enabling trading.

## Features

- Kraken Spot REST integration through `kraken-async-rs` (rate-limited, HMAC-signed).
- Watchlist of Kraken pairs with bid, ask, last price, and 24-hour change.
- Limit and market orders, with dry-run validation through Kraken's `validate=true`.
- Local order mirror with reconciliation against Kraken open and closed orders.
- Balances valued in USD, plus average-cost realized and unrealized PnL.
- Append-only audit log for every order action.
- Server-side guardrails: allowlist, notional cap, open-order cap, pair precision, Kraken minimums, and a kill switch.

## Quick start

```sh
cargo install topcoat-cli   # once
cp .env.example .env        # then fill in the values
cargo run -- toasty migration apply
topcoat dev
```

Open <http://127.0.0.1:3000>.

`topcoat dev` rebuilds, bundles assets, and reloads. If you run `cargo run` directly, run `topcoat asset bundle` first so the stylesheet and runtime assets exist.

## Configuration

All configuration comes from the environment or `.env`. Never commit `.env`.

| Variable | Default | Purpose |
| --- | --- | --- |
| `KRAKEN_API_KEY` | — | Kraken Spot API public key. |
| `KRAKEN_API_SECRET` | — | Kraken Spot API private key. |
| `KRAKEN_VERIFICATION_TIER` | `intermediate` | Kraken rate-limit tier: `intermediate` or `pro`. |
| `KRAKEN_TRADING_ENABLED` | `0` | `1` allows orders. `0` is read-only. |
| `ALLOWED_PAIRS` | `XBTUSD,ETHUSD,SOLUSD` | Comma-separated Kraken alt names allowed for orders. |
| `MAX_ORDER_NOTIONAL_USD` | `25` | Largest order notional, in quote currency. |
| `MAX_OPEN_ORDERS` | `5` | Largest number of open or pending local orders. |

## Kraken API keys

Create a key at <https://www.kraken.com/u/security/api> with only the permissions this app needs:

- **Query Funds** — balances
- **Query Open Orders & Trades** — open orders and trade history
- **Query Closed Orders & Trades** — order reconciliation
- **Create & Modify Orders** — placing orders
- **Cancel/Close Orders** — cancelling orders

Do **not** enable **Withdraw Funds**. Use IP allowlisting, and consider separate read-only and trading keys.

## Safety

> **There is no authentication.** Every page, the quotes API, and every order endpoint are open to anyone who can reach the server. Bind to `127.0.0.1`, use a firewall, or put an authenticating reverse proxy in front of the app before exposing it outside your machine.

The remaining guardrails are:

- `KRAKEN_TRADING_ENABLED=0` keeps the app read-only until explicitly enabled.
- Every order is revalidated on the server against the local allowlist, notional cap, open-order cap, Kraken precision, order minimum, and cost minimum.
- The **Validate only** button sends `validate=true` to Kraken and places nothing.
- Every placement, cancellation, validation, and rejection is written to `audit_logs`.
- Cross-origin state-changing requests are rejected by Topcoat's default `OriginPolicy`.

Limitations to know about:

- No authentication or two-factor authentication. Add network-level protection or restore a login before exposing the app.
- SQLite and in-memory quote caching assume a single application instance.
- PnL uses the most recent 50 Kraken trades, not the full history.
- Quotes poll every five seconds while the dashboard is open; there is no WebSocket feed yet.

## Project structure

| Path | Contents |
| --- | --- |
| `src/app.rs` | Router, dashboard, and root layout. |
| `src/app/orders.rs` | Order form, order history, cancel, and sync. |
| `src/app/portfolio.rs` | Balances and PnL pages. |
| `src/config.rs` | Environment configuration. |
| `src/features/kraken.rs` | Typed Kraken REST wrapper. |
| `src/features/market.rs` | Instruments, watchlist, and quote cache. |
| `src/features/orders.rs` | Validation, order placement, cancellation, reconciliation, and audit. |
| `src/features/portfolio.rs` | Balances and average-cost PnL. |
| `src/state.rs` | Shared application state. |
| `toasty/` | Database migrations. Commit them with your code. |

## Checks

```sh
cargo fmt --check
topcoat fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

The tests cover decimal precision, Kraken client-order-id limits, asset-name normalization, pair allowlisting, and quote percentage changes. They do not place live orders.

## Learn more

- [Topcoat guides](https://github.com/tokio-rs/topcoat/tree/main#learn-topcoat)
- [Kraken Spot REST API](https://docs.kraken.com/exchange/guides/rest/authentication)
- [kraken-async-rs](https://docs.rs/kraken-async-rs)
