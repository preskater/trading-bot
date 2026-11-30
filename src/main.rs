mod app;
mod auth;
mod components;
mod config;
mod db;
mod features;
mod state;

use std::sync::Arc;

#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok();

    let mut args = std::env::args().skip(1).peekable();
    if args.peek().is_some_and(|arg| arg == "hash-password") {
        hash_password();
        return;
    }

    let config = config::Config::from_env().unwrap();
    let db = db::connect().await.unwrap();

    // `cargo run -- toasty migration <command>` manages the database schema.
    if args.peek().is_some_and(|arg| arg == "toasty") {
        if let Err(error) = toasty_cli::ToastyCli::new(db).parse_from(args).await {
            eprintln!("{error:#}");
            std::process::exit(1);
        }
        return;
    }

    let state = state::AppState::new(config);
    preflight(&state).await;

    topcoat::start(app::router(state).with(db).build())
        .await
        .unwrap();
}

/// Checks Kraken connectivity and logs what the app can do before serving.
async fn preflight(state: &Arc<state::AppState>) {
    match state.kraken.server_time().await {
        Ok(time) => eprintln!("kraken: connected (server time {time})"),
        Err(error) => eprintln!("kraken: offline or unreachable: {error}"),
    }
    if state.kraken.has_credentials() {
        eprintln!("kraken: credentials configured");
    } else {
        eprintln!("kraken: no credentials; trading is unavailable");
    }
    if state.config.trading_enabled {
        eprintln!("trading: ENABLED");
    } else {
        eprintln!("trading: read-only (set KRAKEN_TRADING_ENABLED=1 to enable orders)");
    }
    eprintln!("trading: allowed pairs {:?}", state.config.allowed_pairs);
}

/// Prints an Argon2id hash for `APP_PASSWORD_HASH`.
fn hash_password() {
    use argon2::{Argon2, PasswordHasher};
    use std::io::{Write, stdin, stdout};

    print!("Password: ");
    stdout().flush().unwrap();
    let mut password = String::new();
    stdin().read_line(&mut password).unwrap();
    let password = password.trim_end_matches(['\r', '\n']);
    match Argon2::default().hash_password(password.as_bytes()) {
        Ok(hash) => println!("APP_PASSWORD_HASH={hash}"),
        Err(error) => {
            eprintln!("could not hash password: {error}");
            std::process::exit(1);
        }
    }
}
