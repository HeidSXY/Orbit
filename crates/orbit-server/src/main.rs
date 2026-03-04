use std::sync::Arc;

use clap::Parser;
use tracing::{error, info};
use tracing_subscriber::{fmt, EnvFilter};

mod api;
mod app;
mod embed;
mod poller;
mod state;
mod store;
mod ws;

/// Orbit — Remote control companion for Antigravity IDE
#[derive(Parser, Debug)]
#[command(
    name = "orbit",
    version,
    about = "🪐 Orbit — Antigravity remote control"
)]
pub struct Cli {
    /// Port for the Orbit web server
    #[arg(short, long, default_value = "9100")]
    port: u16,

    /// CDP host (usually localhost)
    #[arg(long, default_value = "127.0.0.1")]
    cdp_host: String,

    /// CDP remote debugging port
    #[arg(long, default_value = "9000")]
    cdp_port: u16,

    /// Don't auto-open browser
    #[arg(long)]
    no_open: bool,

    /// Enable the /api/eval endpoint for arbitrary JS execution
    #[arg(long)]
    unsafe_eval: bool,
}

#[tokio::main]
async fn main() {
    // Init logging
    fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_target(false)
        .compact()
        .init();

    let cli = Cli::parse();

    // Persistent auth token — stored in data/token
    let data_dir = std::env::current_dir()
        .inspect_err(|e| tracing::warn!("Cannot get current directory: {}", e))
        .unwrap_or_default()
        .join("data");
    let _ = std::fs::create_dir_all(&data_dir);
    let token_path = data_dir.join("token");
    let token = match std::fs::read_to_string(&token_path) {
        Ok(t) if t.trim().len() >= 16 => t.trim().to_string(),
        _ => {
            let t = generate_token();
            let _ = std::fs::write(&token_path, &t);
            t
        }
    };

    info!("🪐 Orbit v{}", env!("CARGO_PKG_VERSION"));
    info!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
    info!("📡 CDP target:  {}:{}", cli.cdp_host, cli.cdp_port);
    info!("🌐 Web UI:      http://localhost:{}", cli.port);
    info!("🔑 Auth token:  {}…", &token[..8]);
    if cli.unsafe_eval {
        info!("⚠️  Unsafe eval: ENABLED (--unsafe-eval)");
    }
    info!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");

    // Open SQLite store
    let db_path = std::env::current_dir()
        .inspect_err(|e| tracing::warn!("Cannot get current directory: {}", e))
        .unwrap_or_default()
        .join("data")
        .join("orbit.db");
    let store = match store::Store::open(&db_path) {
        Ok(s) => s,
        Err(e) => {
            error!("❌ Failed to open database: {}", e);
            std::process::exit(1);
        }
    };

    // Create shared application state
    let app_state = Arc::new(state::AppState::new(
        cli.cdp_host.clone(),
        cli.cdp_port,
        token.clone(),
        store,
        cli.unsafe_eval,
    ));

    // Spawn background poller (chat + state extraction)
    let _poller = poller::spawn_poller(app_state.clone());

    // Build Axum app
    let router = app::create_router(app_state.clone());

    // Start server
    let addr = format!("0.0.0.0:{}", cli.port);
    let listener = match tokio::net::TcpListener::bind(&addr).await {
        Ok(l) => l,
        Err(e) => {
            error!("❌ Failed to bind to {}: {}", addr, e);
            error!(
                "   Is port {} already in use? Try: orbit --port <other>",
                cli.port
            );
            std::process::exit(1);
        }
    };
    info!("🚀 Orbit is live at http://localhost:{}", cli.port);

    // Auto-open browser
    if !cli.no_open {
        let url = format!("http://localhost:{}?token={}", cli.port, token);
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            let _ = open::that(&url);
        });
    }

    if let Err(e) = axum::serve(listener, router).await {
        error!("❌ Server error: {}", e);
        std::process::exit(1);
    }
}

fn generate_token() -> String {
    use rand::Rng;
    let mut rng = rand::rng();
    let bytes: [u8; 16] = rng.random();
    hex::encode(bytes)
}
