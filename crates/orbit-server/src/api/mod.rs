pub mod connect;

use std::sync::Arc;

use axum::Router;

use crate::state::AppState;

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/health", axum::routing::get(health))
        .route("/windows", axum::routing::get(connect::list_windows))
        .route("/connect", axum::routing::post(connect::connect_to_window))
        .route("/disconnect", axum::routing::post(connect::disconnect))
        .route("/state", axum::routing::get(connect::get_state))
}

async fn health() -> axum::Json<serde_json::Value> {
    axum::Json(serde_json::json!({
        "status": "ok",
        "name": "orbit",
        "version": env!("CARGO_PKG_VERSION"),
    }))
}
