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

    match engine::chat::extract_latest(cdp, false).await {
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
            Ok(Json(
                serde_json::json!({ "ok": false, "error": e.to_string() }),
            ))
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
        Ok(Err(e)) => Ok(Json(
            serde_json::json!({ "ok": false, "error": e.to_string() }),
        )),
        Err(_) => Ok(Json(
            serde_json::json!({ "ok": false, "error": "timeout (5s)" }),
        )),
    }
}

/// GET /api/artifact?title=... — Read artifact file from brain dir or workspace
pub async fn get_artifact(
    axum::extract::State(state): axum::extract::State<std::sync::Arc<crate::state::AppState>>,
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Json<serde_json::Value> {
    let title = params.get("title").cloned().unwrap_or_default();
    if title.is_empty() {
        return Json(serde_json::json!({ "ok": false, "error": "missing title param" }));
    }

    // Try to extract conversation ID and workspace from CDP page URL
    let conversation_id = extract_conversation_id(&state).await;
    let workspace_path = extract_workspace_path(&state).await;

    match orbit_core::engine::artifact::find_artifact(
        &title,
        conversation_id.as_deref(),
        workspace_path.as_deref(),
    ) {
        Some(content) => {
            // Convert markdown to simple HTML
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

/// Extract conversation ID from the connected page URL.
/// Antigravity URLs contain a UUID-like conversation ID in their path.
async fn extract_conversation_id(state: &std::sync::Arc<crate::state::AppState>) -> Option<String> {
    let cdp = state.cdp_connection.read().await;
    let cdp = cdp.as_ref()?;

    // Get the page URL via CDP
    let url = cdp
        .evaluate("window.location.href")
        .await
        .ok()?
        .as_str()
        .map(|s| s.to_string())?;

    // Extract UUID-like conversation ID from URL
    // Pattern: anything/<uuid>/anything
    let uuid_re =
        regex_lite::Regex::new(r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}")
            .ok()?;

    if let Some(m) = uuid_re.find(&url) {
        let conv_id = m.as_str().to_string();
        tracing::info!("🔍 Extracted conversation ID from URL: {}", conv_id);
        return Some(conv_id);
    }

    None
}

/// Extract workspace path from the connected Antigravity page.
/// Tries multiple strategies:
/// 1. Page title often contains the directory name
/// 2. CDP Runtime.evaluate to get workspace info from the page
async fn extract_workspace_path(state: &std::sync::Arc<crate::state::AppState>) -> Option<String> {
    let cdp = state.cdp_connection.read().await;
    let cdp = cdp.as_ref()?;

    // Try to get workspace path from Antigravity's internal data
    // The page title / breadcrumbs usually show the workspace
    let contexts = cdp.get_runtime_context_ids().await;

    // Try each context to find workspace info
    let ws_js = r#"
    (function() {
        // Strategy 1: Look for workspace URI in page state
        // Antigravity stores workspace info in various places
        try {
            // Check meta tags
            var metas = document.querySelectorAll('meta[name*="workspace"], meta[name*="path"]');
            for (var m of metas) {
                var c = m.getAttribute('content');
                if (c && c.startsWith('/')) return c;
            }
        } catch(e) {}

        // Strategy 2: Extract from page title (format: "filename — ProjectName")
        try {
            var title = document.title || '';
            var parts = title.split(/\s[—–-]\s/);
            if (parts.length > 1) {
                return parts[parts.length - 1].trim();
            }
        } catch(e) {}

        return '';
    })()
    "#;

    // Try default context first
    if let Ok(result) = cdp.evaluate(ws_js).await {
        let path = result.as_str().unwrap_or("").trim().to_string();
        if !path.is_empty() && std::path::Path::new(&path).is_dir() {
            tracing::info!("🔍 Workspace path from default ctx: {}", path);
            return Some(path);
        }
    }

    // Try other contexts
    for ctx in &contexts {
        if let Ok(result) = cdp.evaluate_in_context(ctx.id, ws_js).await {
            let path = result.as_str().unwrap_or("").trim().to_string();
            if !path.is_empty() && std::path::Path::new(&path).is_dir() {
                tracing::info!("🔍 Workspace path from ctx={}: {}", ctx.id, path);
                return Some(path);
            }
        }
    }

    // Fallback: try well-known Antigravity workspace location
    // Antigravity typically opens from user's active workspace
    let home = std::env::var("HOME").ok()?;
    let cwd_candidates = [format!("{}/Documents", home)];

    for candidate in &cwd_candidates {
        if std::path::Path::new(candidate).is_dir() {
            tracing::info!("🔍 Workspace fallback: {}", candidate);
            return Some(candidate.clone());
        }
    }

    None
}

/// Markdown → HTML conversion with table, bold, code block support
fn markdown_to_html(md: &str) -> String {
    let mut html = String::new();
    let lines: Vec<&str> = md.lines().collect();
    let mut i = 0;
    let mut in_table = false;
    let mut in_code_block = false;

    while i < lines.len() {
        let trimmed = lines[i].trim();

        // Code blocks (```)
        if trimmed.starts_with("```") {
            if in_code_block {
                html.push_str("</code></pre>");
                in_code_block = false;
            } else {
                let lang = trimmed.trim_start_matches('`').trim();
                html.push_str(&format!(
                    "<pre><code class=\"lang-{}\">",
                    if lang.is_empty() { "text" } else { lang }
                ));
                in_code_block = true;
            }
            i += 1;
            continue;
        }

        if in_code_block {
            html.push_str(&html_escape(trimmed));
            html.push('\n');
            i += 1;
            continue;
        }

        // Close table if current line is not a table row
        if in_table && !trimmed.starts_with('|') {
            html.push_str("</tbody></table>");
            in_table = false;
        }

        // Table rows
        if trimmed.starts_with('|') && trimmed.ends_with('|') {
            // Check if this is a separator row (|---|---|)
            let is_separator = trimmed
                .chars()
                .all(|c| c == '|' || c == '-' || c == ':' || c == ' ');

            if is_separator {
                i += 1;
                continue;
            }

            let cells: Vec<&str> = trimmed
                .trim_matches('|')
                .split('|')
                .map(|s| s.trim())
                .collect();

            if !in_table {
                // First row = header
                html.push_str("<table><thead><tr>");
                for cell in &cells {
                    html.push_str(&format!("<th>{}</th>", inline_format(cell)));
                }
                html.push_str("</tr></thead><tbody>");
                in_table = true;
            } else {
                html.push_str("<tr>");
                for cell in &cells {
                    html.push_str(&format!("<td>{}</td>", inline_format(cell)));
                }
                html.push_str("</tr>");
            }
            i += 1;
            continue;
        }

        // Headings
        if let Some(rest) = trimmed.strip_prefix("#### ") {
            html.push_str(&format!("<h4>{}</h4>", inline_format(rest)));
        } else if let Some(rest) = trimmed.strip_prefix("### ") {
            html.push_str(&format!("<h3>{}</h3>", inline_format(rest)));
        } else if let Some(rest) = trimmed.strip_prefix("## ") {
            html.push_str(&format!("<h2>{}</h2>", inline_format(rest)));
        } else if let Some(rest) = trimmed.strip_prefix("# ") {
            html.push_str(&format!("<h1>{}</h1>", inline_format(rest)));
        }
        // Numbered list
        else if trimmed.len() > 2 && trimmed.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            if let Some(dot_pos) = trimmed.find(". ") {
                if dot_pos <= 3 {
                    html.push_str(&format!(
                        "<li>{}</li>",
                        inline_format(&trimmed[dot_pos + 2..])
                    ));
                    i += 1;
                    continue;
                }
            }
            html.push_str(&format!("<p>{}</p>", inline_format(trimmed)));
        }
        // Bullet list
        else if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            html.push_str(&format!("<li>{}</li>", inline_format(rest)));
        }
        // Blockquote
        else if let Some(rest) = trimmed.strip_prefix("> ") {
            html.push_str(&format!("<blockquote>{}</blockquote>", inline_format(rest)));
        }
        // Horizontal rule
        else if trimmed == "---" || trimmed == "***" || trimmed == "___" {
            html.push_str("<hr>");
        }
        // Empty line
        else if trimmed.is_empty() {
            html.push_str("<br>");
        }
        // Regular paragraph
        else {
            html.push_str(&format!("<p>{}</p>", inline_format(trimmed)));
        }

        i += 1;
    }

    // Close any open table
    if in_table {
        html.push_str("</tbody></table>");
    }
    if in_code_block {
        html.push_str("</code></pre>");
    }

    html
}

/// Format inline markdown: **bold**, *italic*, `code`, ~~strike~~
fn inline_format(text: &str) -> String {
    let mut result = html_escape(text);
    // Bold: **text**
    while let (Some(start), rest) = (result.find("**"), "") {
        let _ = rest;
        if let Some(end) = result[start + 2..].find("**") {
            let before = &result[..start];
            let inner = &result[start + 2..start + 2 + end];
            let after = &result[start + 2 + end + 2..];
            result = format!("{}<strong>{}</strong>{}", before, inner, after);
        } else {
            break;
        }
    }
    // Inline code: `text`
    while let Some(start) = result.find('`') {
        if let Some(end) = result[start + 1..].find('`') {
            let before = &result[..start];
            let inner = &result[start + 1..start + 1 + end];
            let after = &result[start + 1 + end + 1..];
            result = format!("{}<code>{}</code>{}", before, inner, after);
        } else {
            break;
        }
    }
    result
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_html_escape() {
        assert_eq!(html_escape("<script>"), "&lt;script&gt;");
        assert_eq!(html_escape("a & b"), "a &amp; b");
    }

    #[test]
    fn test_inline_format_bold() {
        assert_eq!(inline_format("**hello**"), "<strong>hello</strong>");
    }

    #[test]
    fn test_inline_format_code() {
        assert_eq!(inline_format("`foo`"), "<code>foo</code>");
    }

    #[test]
    fn test_inline_format_mixed() {
        let result = inline_format("use **bold** and `code` here");
        assert!(result.contains("<strong>bold</strong>"));
        assert!(result.contains("<code>code</code>"));
    }

    #[test]
    fn test_markdown_heading() {
        let html = markdown_to_html("# Hello");
        assert!(html.contains("<h1>Hello</h1>"));
    }

    #[test]
    fn test_markdown_h2_h3() {
        let md = "## Section\n### Sub";
        let html = markdown_to_html(md);
        assert!(html.contains("<h2>Section</h2>"));
        assert!(html.contains("<h3>Sub</h3>"));
    }

    #[test]
    fn test_markdown_code_block() {
        let md = "```rust\nfn main() {}\n```";
        let html = markdown_to_html(md);
        assert!(html.contains("<pre><code class=\"lang-rust\">"));
        assert!(html.contains("fn main() {}"));
        assert!(html.contains("</code></pre>"));
    }

    #[test]
    fn test_markdown_bullet_list() {
        let html = markdown_to_html("- item one\n- item two");
        assert_eq!(html.matches("<li>").count(), 2);
    }

    #[test]
    fn test_markdown_horizontal_rule() {
        assert!(markdown_to_html("---").contains("<hr>"));
    }

    #[test]
    fn test_markdown_table() {
        let md = "| A | B |\n|---|---|\n| 1 | 2 |";
        let html = markdown_to_html(md);
        assert!(html.contains("<table>"));
        assert!(html.contains("<th>A</th>"));
        assert!(html.contains("<td>1</td>"));
    }

    #[test]
    fn test_markdown_blockquote() {
        let html = markdown_to_html("> important note");
        assert!(html.contains("<blockquote>important note</blockquote>"));
    }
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

    Ok(Json(
        serde_json::json!({ "ok": false, "error": "button not found or click failed" }),
    ))
}
