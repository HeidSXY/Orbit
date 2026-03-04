pub mod actions;
pub mod chat;
pub mod connect;

use std::sync::Arc;

use axum::Router;

use crate::state::AppState;

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/health", axum::routing::get(health))
        // Connection management
        .route("/windows", axum::routing::get(connect::list_windows))
        .route("/connect", axum::routing::post(connect::connect_to_window))
        .route("/disconnect", axum::routing::post(connect::disconnect))
        .route("/state", axum::routing::get(connect::get_state))
        // Chat (Plan B: minimal)
        .route("/chat", axum::routing::get(chat::get_chat))
        .route("/chat", axum::routing::post(chat::send_chat))
        .route("/status", axum::routing::get(chat::get_status))
        // Actions
        .route("/accept", axum::routing::post(actions::accept))
        .route("/reject", axum::routing::post(actions::reject))
        .route("/stop", axum::routing::post(actions::stop))
        .route("/eval", axum::routing::post(chat::eval_js))
        .route("/artifact", axum::routing::get(chat::get_artifact))
        .route("/click", axum::routing::post(chat::click_button))
        .route(
            "/antigravity-state",
            axum::routing::get(actions::get_antigravity_state),
        )
}

async fn health() -> axum::Json<serde_json::Value> {
    axum::Json(serde_json::json!({
        "status": "ok",
        "name": "orbit",
        "version": env!("CARGO_PKG_VERSION"),
    }))
}
