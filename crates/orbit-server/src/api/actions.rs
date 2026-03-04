use std::sync::Arc;

use axum::{extract::State, http::StatusCode, Json};
use tracing::error;

use orbit_core::engine;

use crate::state::AppState;

/// POST /api/accept — Accept current action
pub async fn accept(
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let conn = state.cdp_connection.read().await;
    let cdp = conn.as_ref().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;

    match engine::actions::accept(cdp).await {
        Ok(()) => Ok(Json(serde_json::json!({ "ok": true }))),
        Err(e) => {
            error!("Accept failed: {}", e);
            Ok(Json(
                serde_json::json!({ "ok": false, "error": e.to_string() }),
            ))
        }
    }
}

/// POST /api/reject — Reject current action
pub async fn reject(
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let conn = state.cdp_connection.read().await;
    let cdp = conn.as_ref().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;

    match engine::actions::reject(cdp).await {
        Ok(()) => Ok(Json(serde_json::json!({ "ok": true }))),
        Err(e) => {
            error!("Reject failed: {}", e);
            Ok(Json(
                serde_json::json!({ "ok": false, "error": e.to_string() }),
            ))
        }
    }
}

/// POST /api/stop — Stop current AI generation
pub async fn stop(
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let conn = state.cdp_connection.read().await;
    let cdp = conn.as_ref().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;

    match engine::actions::stop_generation(cdp).await {
        Ok(()) => Ok(Json(serde_json::json!({ "ok": true }))),
        Err(e) => {
            error!("Stop failed: {}", e);
            Ok(Json(
                serde_json::json!({ "ok": false, "error": e.to_string() }),
            ))
        }
    }
}

/// GET /api/antigravity-state — Get Antigravity UI state (model/mode/status)
pub async fn get_antigravity_state(
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let conn = state.cdp_connection.read().await;
    let cdp = conn.as_ref().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;

    match engine::state::extract_state(cdp).await {
        Ok(ag_state) => Ok(Json(serde_json::json!({
            "ok": true,
            "state": ag_state,
        }))),
        Err(e) => {
            error!("State extraction failed: {}", e);
            Ok(Json(
                serde_json::json!({ "ok": false, "error": e.to_string() }),
            ))
        }
    }
}
