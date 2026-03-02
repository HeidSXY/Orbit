use std::sync::Arc;

use axum::{extract::State, http::StatusCode, Json};
use serde::Deserialize;
use tracing::{error, info};

use orbit_core::engine;

use crate::state::AppState;

/// GET /api/chat — Get latest completed response
pub async fn get_chat(
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let conn = state.cdp_connection.read().await;
    let cdp = conn.as_ref().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;

    match engine::chat::extract_latest(cdp).await {
        Ok(status) => Ok(Json(serde_json::json!({
            "ok": true,
            "has_completed": status.has_completed,
            "notify_count": status.notify_count,
            "latest": status.latest_response,
        }))),
        Err(e) => {
            error!("Chat extraction failed: {}", e);
            Ok(Json(serde_json::json!({
                "ok": false,
                "error": e.to_string(),
            })))
        }
    }
}

/// GET /api/status — Get current agent state
pub async fn get_status(
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let conn = state.cdp_connection.read().await;
    let cdp = conn.as_ref().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;

    match engine::state::extract_state(cdp).await {
        Ok(agent_state) => Ok(Json(serde_json::json!({
            "ok": true,
            "phase": agent_state.phase,
            "model": agent_state.model,
            "status_text": agent_state.status_text,
        }))),
        Err(e) => {
            error!("State extraction failed: {}", e);
            Ok(Json(serde_json::json!({
                "ok": false,
                "error": e.to_string(),
            })))
        }
    }
}

#[derive(Deserialize)]
pub struct SendMessageRequest {
    pub text: String,
}

/// POST /api/chat — Send a message to Antigravity
pub async fn send_chat(
    State(state): State<Arc<AppState>>,
    Json(req): Json<SendMessageRequest>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let conn = state.cdp_connection.read().await;
    let cdp = conn.as_ref().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;

    match engine::actions::send_message(cdp, &req.text).await {
        Ok(()) => {
            let preview: String = req.text.chars().take(40).collect();
            info!("✉️ Message sent: {}...", preview);
            Ok(Json(serde_json::json!({ "ok": true })))
        }
        Err(e) => {
            error!("Send message failed: {}", e);
            Ok(Json(serde_json::json!({ "ok": false, "error": e.to_string() })))
        }
    }
}
