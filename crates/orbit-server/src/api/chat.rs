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

/// POST /api/eval — Evaluate JS in the connected page
#[derive(Deserialize)]
pub struct EvalRequest {
    pub js: String,
    #[serde(default)]
    pub context_id: Option<u64>,
}

pub async fn eval_js(
    State(state): State<Arc<AppState>>,
    Json(req): Json<EvalRequest>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let conn = state.cdp_connection.read().await;
    let cdp = conn.as_ref().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;

    // 5s timeout to prevent hanging
    let eval_future = async {
        if let Some(ctx_id) = req.context_id {
            cdp.evaluate_in_context(ctx_id, &req.js).await
        } else {
            let contexts = cdp.get_runtime_context_ids().await;
            let mut best = cdp.evaluate(&req.js).await;
            for ctx in &contexts {
                if let Ok(r) = cdp.evaluate_in_context(ctx.id, &req.js).await {
                    let s = r.as_str().unwrap_or("");
                    if s.len() > 10 {
                        best = Ok(r);
                        break;
                    }
                }
            }
            best
        }
    };

    match tokio::time::timeout(std::time::Duration::from_secs(5), eval_future).await {
        Ok(Ok(value)) => Ok(Json(serde_json::json!({ "ok": true, "value": value }))),
        Ok(Err(e)) => Ok(Json(serde_json::json!({ "ok": false, "error": e.to_string() }))),
        Err(_) => Ok(Json(serde_json::json!({ "ok": false, "error": "timeout (5s)" }))),
    }
}

/// GET /api/artifact?title=... — Read artifact file from brain dir
pub async fn get_artifact(
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Json<serde_json::Value> {
    let title = params.get("title").cloned().unwrap_or_default();
    if title.is_empty() {
        return Json(serde_json::json!({ "ok": false, "error": "missing title param" }));
    }

    match orbit_core::engine::artifact::find_artifact(&title) {
        Some(content) => {
            // Convert markdown to simple HTML (basic)
            let html = markdown_to_html(&content);
            Json(serde_json::json!({
                "ok": true,
                "title": title,
                "content": content,
                "html": html,
                "length": content.len(),
            }))
        }
        None => Json(serde_json::json!({
            "ok": false,
            "error": format!("artifact '{}' not found", title),
        })),
    }
}

/// Very basic markdown → HTML conversion
fn markdown_to_html(md: &str) -> String {
    let mut html = String::new();
    for line in md.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("# ") {
            html.push_str(&format!("<h1>{}</h1>", &trimmed[2..]));
        } else if trimmed.starts_with("## ") {
            html.push_str(&format!("<h2>{}</h2>", &trimmed[3..]));
        } else if trimmed.starts_with("### ") {
            html.push_str(&format!("<h3>{}</h3>", &trimmed[4..]));
        } else if trimmed.starts_with("- ") || trimmed.starts_with("* ") {
            html.push_str(&format!("<li>{}</li>", &trimmed[2..]));
        } else if trimmed.starts_with("> ") {
            html.push_str(&format!("<blockquote>{}</blockquote>", &trimmed[2..]));
        } else if trimmed.is_empty() {
            html.push_str("<br>");
        } else {
            html.push_str(&format!("<p>{}</p>", trimmed));
        }
    }
    html
}

/// POST /api/click — Click a button in the connected page via CDP
#[derive(Deserialize)]
pub struct ClickRequest {
    pub button_text: String,
}

pub async fn click_button(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ClickRequest>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let conn = state.cdp_connection.read().await;
    let cdp = conn.as_ref().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;

    let js = format!(
        r#"(function(){{var c=document.querySelectorAll('.notify-user-container');if(!c.length)return'no_containers';var last=c[c.length-1];var btns=last.querySelectorAll('button');for(var i=0;i<btns.length;i++){{if((btns[i].innerText||'').trim()==='{}'){{btns[i].click();return'clicked'}}}}return'not_found'}})()"#,
        req.button_text.replace('"', "\\\"").replace('\'', "\\\'")
    );

    // Try context 2 first (where NOTIFY lives), then default
    let contexts = cdp.get_runtime_context_ids().await;
    for ctx in &contexts {
        let click_future = cdp.evaluate_in_context(ctx.id, &js);
        match tokio::time::timeout(std::time::Duration::from_secs(3), click_future).await {
            Ok(Ok(val)) => {
                let s = val.as_str().unwrap_or("");
                if s == "clicked" {
                    info!("🔘 Clicked '{}' in ctx={}", req.button_text, ctx.id);
                    return Ok(Json(serde_json::json!({ "ok": true, "result": "clicked" })));
                }
            }
            _ => continue,
        }
    }

    Ok(Json(serde_json::json!({ "ok": false, "error": "button not found or click failed" })))
}
