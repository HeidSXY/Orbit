use std::sync::Arc;

use axum::{extract::State, http::StatusCode, Json};
use serde::Deserialize;
use tracing::{error, info};

use orbit_core::cdp;

use crate::state::AppState;

/// GET /api/windows — List all Antigravity windows
pub async fn list_windows(
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    match cdp::discover_targets(&state.cdp_host, state.cdp_port).await {
        Ok(targets) => {
            let windows: Vec<serde_json::Value> = targets
                .iter()
                .filter(|t| t.is_antigravity_workbench())
                .map(|t| {
                    serde_json::json!({
                        "id": t.id,
                        "title": t.title,
                        "project": t.project_name(),
                        "url": t.url,
                    })
                })
                .collect();

            Ok(Json(serde_json::json!({
                "windows": windows,
                "total": windows.len(),
                "cdp_available": true,
            })))
        }
        Err(e) => {
            error!("Failed to discover targets: {}", e);
            Ok(Json(serde_json::json!({
                "windows": [],
                "total": 0,
                "cdp_available": false,
                "error": e.to_string(),
            })))
        }
    }
}

#[derive(Deserialize)]
pub struct ConnectRequest {
    pub target_id: String,
}

/// POST /api/connect — Connect to a specific Antigravity window
pub async fn connect_to_window(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ConnectRequest>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    info!("🔌 Connecting to target: {}", req.target_id);

    // Find the target's WebSocket URL
    let targets = cdp::discover_targets(&state.cdp_host, state.cdp_port)
        .await
        .map_err(|e| {
            error!("Discovery failed: {}", e);
            StatusCode::SERVICE_UNAVAILABLE
        })?;

    let target = targets.iter().find(|t| t.id == req.target_id).ok_or_else(|| {
        error!("Target {} not found", req.target_id);
        StatusCode::NOT_FOUND
    })?;

    let ws_url = target
        .web_socket_debugger_url
        .as_ref()
        .ok_or_else(|| {
            error!("No WebSocket URL for target {}", req.target_id);
            StatusCode::BAD_REQUEST
        })?;

    // Connect via CDP
    let connection = cdp::CdpConnection::connect(ws_url).await.map_err(|e| {
        error!("CDP connection failed: {}", e);
        StatusCode::SERVICE_UNAVAILABLE
    })?;

    // Store the connection
    {
        let mut conn = state.cdp_connection.write().await;
        *conn = Some(connection);
    }
    {
        let mut target_id = state.connected_target_id.write().await;
        *target_id = Some(req.target_id.clone());
    }

    // Persist session
    let session_id = {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        target.title.hash(&mut hasher);
        format!("{:016x}", hasher.finish())
    };
    let project = target.project_name().unwrap_or_default();
    if let Err(e) = state.store.ensure_session(
        &session_id,
        &project,
        &target.title,
        &target.url,
    ) {
        error!("Store error: {}", e);
    }
    {
        let mut sid = state.current_session_id.write().await;
        *sid = Some(session_id.clone());
    }

    // Broadcast connection event
    state.ws_clients.broadcast(
        "connection",
        serde_json::json!({
            "status": "connected",
            "target_id": req.target_id,
            "title": target.title,
            "project": project,
            "session_id": session_id,
        }),
    );

    info!("✅ Connected to: {}", target.title);

    Ok(Json(serde_json::json!({
        "ok": true,
        "target_id": req.target_id,
        "title": target.title,
        "project": project,
        "session_id": session_id,
    })))
}

/// POST /api/disconnect — Disconnect from current target
pub async fn disconnect(
    State(state): State<Arc<AppState>>,
) -> Json<serde_json::Value> {
    {
        let mut conn = state.cdp_connection.write().await;
        *conn = None;
    }
    {
        let mut target_id = state.connected_target_id.write().await;
        *target_id = None;
    }

    state.ws_clients.broadcast(
        "connection",
        serde_json::json!({ "status": "disconnected" }),
    );

    info!("🔌 Disconnected");
    Json(serde_json::json!({ "ok": true }))
}

/// GET /api/state — Get current connection state
pub async fn get_state(
    State(state): State<Arc<AppState>>,
) -> Json<serde_json::Value> {
    let connected = state.is_cdp_connected().await;
    let target_id = state.connected_target_id.read().await.clone();

    Json(serde_json::json!({
        "connected": connected,
        "target_id": target_id,
        "clients": state.ws_clients.client_count().await,
    }))
}
