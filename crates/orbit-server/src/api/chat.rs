use std::sync::Arc;

use axum::{extract::State, http::StatusCode, Json};
use serde::Deserialize;
use tracing::{error, info};

use orbit_core::engine;

use crate::state::AppState;

/// GET /api/chat — Get current chat snapshot
pub async fn get_chat(
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let conn = state.cdp_connection.read().await;
    let cdp = conn.as_ref().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;

    match engine::chat::extract_chat(cdp).await {
        Ok(snapshot) => Ok(Json(serde_json::json!({
            "ok": true,
            "turns": snapshot.turns,
            "total": snapshot.turns.len(),
        }))),
        Err(e) => {
            error!("Chat extraction failed: {}", e);
            Ok(Json(serde_json::json!({
                "ok": false,
                "error": e.to_string(),
                "turns": [],
                "total": 0,
            })))
        }
    }
}

/// GET /api/debug/chat — Detailed diagnostic of frame scanning
pub async fn debug_chat(
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let conn = state.cdp_connection.read().await;
    let cdp = conn.as_ref().ok_or_else(|| {
        info!("🔍 Debug: No CDP connection");
        StatusCode::SERVICE_UNAVAILABLE
    })?;

    // 1. Get runtime contexts (from Runtime.executionContextCreated events)
    let runtime_ctxs = cdp.get_runtime_context_ids().await;
    info!("🔍 Debug: {} runtime contexts", runtime_ctxs.len());

    let test_js = r#"
        (function() {
            const cascade = document.getElementById('cascade');
            const nc = document.querySelectorAll('.notify-user-container').length;
            const ta = document.querySelectorAll('textarea').length;
            const ce = document.querySelectorAll('[contenteditable="true"]').length;
            const chat = document.querySelector('[class*="chat"]');
            const chatScroll = document.querySelector('.jetski-scrollable-element');
            const body = document.body ? document.body.innerText.substring(0, 300) : 'NO BODY';
            const allIds = Array.from(document.querySelectorAll('[id]')).slice(0, 20).map(el => el.id);
            return JSON.stringify({
                has_cascade: !!cascade,
                cascade_children: cascade ? cascade.children.length : 0,
                notify_containers: nc,
                textareas: ta,
                contenteditables: ce,
                has_chat_class: !!chat,
                chat_class_name: chat ? chat.className.substring(0, 100) : null,
                has_jetski_scroll: !!chatScroll,
                body_preview: body,
                sample_ids: allIds,
            });
        })()
    "#;

    let mut ctx_results = Vec::new();
    for ctx in &runtime_ctxs {
        let mut result = serde_json::json!({
            "context_id": ctx.id,
            "origin": &ctx.origin,
            "name": &ctx.name,
        });

        match cdp.evaluate_in_context(ctx.id, test_js).await {
            Ok(val) => {
                let parsed: serde_json::Value = val
                    .as_str()
                    .and_then(|s| serde_json::from_str(s).ok())
                    .unwrap_or(serde_json::json!({"raw": val.to_string()}));
                result["dom_info"] = parsed;
                info!("🔍 Ctx {} ({}): {}", ctx.id, &ctx.origin[..ctx.origin.len().min(30)], val);
            }
            Err(e) => {
                result["error"] = serde_json::json!(e.to_string());
                info!("🔍 Ctx {} error: {}", ctx.id, e);
            }
        }
        ctx_results.push(result);
    }

    // 2. Also try the main extract
    let extract_result = match engine::chat::extract_chat(cdp).await {
        Ok(snap) => serde_json::json!({
            "ok": true, "total": snap.turns.len(),
            "preview": snap.turns.first().map(|t| t.text_preview.clone()),
        }),
        Err(e) => serde_json::json!({"ok": false, "error": e.to_string()}),
    };

    Ok(Json(serde_json::json!({
        "total_runtime_contexts": runtime_ctxs.len(),
        "runtime_contexts": ctx_results,
        "extract_result": extract_result,
    })))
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
            info!("✉️ Message sent: {}...", &req.text[..req.text.len().min(40)]);
            Ok(Json(serde_json::json!({ "ok": true })))
        }
        Err(e) => {
            error!("Send message failed: {}", e);
            Ok(Json(serde_json::json!({ "ok": false, "error": e.to_string() })))
        }
    }
}
