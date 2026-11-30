# trading-bot

A live Kraken spot trading dashboard built with [Topcoat](https://github.com/tokio-rs/topcoat), Toasty, and SQLite.

It provides a single-user password gate, a watchlist with live Kraken quotes, live order entry with local guardrails, order history and cancellation, balances, and average-cost PnL.

> **This application can place real orders with real money.** Read [Safety](#safety) before enabling trading.

## Features

- Password login with database-backed Topcoat sessions and login throttling.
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
| `APP_PASSWORD_HASH` | — | Argon2id PHC hash of the login password. Preferred. |
| `APP_PASSWORD` | — | Development fallback; hashed at startup. Use a hash in production. |
| `APP_PASSWORD` minimum | 8 chars | Shorter values are rejected at startup. |
| `SESSION_LIFETIME_DAYS` | `7` | Login lifetime. |
| `ALLOWED_PAIRS` | `XBTUSD,ETHUSD,SOLUSD` | Comma-separated Kraken alt names allowed for orders. |
| `MAX_ORDER_NOTIONAL_USD` | `25` | Largest order notional, in quote currency. |
| `MAX_OPEN_ORDERS` | `5` | Largest number of open or pending local orders. |

Generate a password hash with the app itself:

```sh
cargo run -q -- hash-password
# prints APP_PASSWORD_HASH=$argon2id$...
```

## Kraken API keys

Create a key at <https://www.kraken.com/u/security/api> with only the permissions this app needs:

- **Query Funds** — balances
- **Query Open Orders & Trades** — open orders and trade history
- **Query Closed Orders & Trades** — order reconciliation
- **Create & Modify Orders** — placing orders
- **Cancel/Close Orders** — cancelling orders

Do **not** enable **Withdraw Funds**. Use IP allowlisting, and consider separate read-only and trading keys.

## Safety

The defaults are deliberately conservative:

- `KRAKEN_TRADING_ENABLED=0` keeps the app read-only until explicitly enabled.
- The password gate is required before any page or order endpoint runs.
- Every order is revalidated on the server against the local allowlist, notional cap, open-order cap, Kraken precision, order minimum, and cost minimum.
- The **Validate only** button sends `validate=true` to Kraken and places nothing.
- Every placement, cancellation, validation, and rejection is written to `audit_logs`.
- Cross-origin state-changing requests are rejected by Topcoat's default `OriginPolicy`.

Limitations to know about:

- Single password, no two-factor authentication. Add TOTP before trading meaningful capital.
- Serve over HTTPS. The session cookie is `Secure`, so plain HTTP only works on localhost.
- SQLite and in-memory quote caching assume a single application instance.
- PnL uses the most recent 50 Kraken trades, not the full history.
- Quotes poll every five seconds while the dashboard is open; there is no WebSocket feed yet.

## Project structure

| Path | Contents |
| --- | --- |
| `src/app.rs` | Router, login layer, dashboard, and root layout. |
| `src/app/login.rs` | Password login and logout. |
| `src/app/orders.rs` | Order form, order history, cancel, and sync. |
| `src/app/portfolio.rs` | Balances and PnL pages. |
| `src/auth.rs` | Session records, auth guards, and login throttling. |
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

The tests cover password verification inputs, login throttling, decimal precision, Kraken client-order-id limits, asset-name normalization, and quote percentage changes. They do not place live orders.

## Learn more

- [Topcoat guides](https://github.com/tokio-rs/topcoat/tree/main#learn-topcoat)
- [Kraken Spot REST API](https://docs.kraken.com/exchange/guides/rest/authentication)
- [kraken-async-rs](https://docs.rs/kraken-async-rs)
