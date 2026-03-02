//! Chat extraction — v3 stable: multi-context + smart fallback.
//!
//! 1. Search all runtime contexts for .notify-user-container (AntiBridge pattern)
//! 2. If found → use its outerHTML directly (best quality)
//! 3. If not found → fall back to Tailwind container, intelligently parse:
//!    - Filter out user messages, "Good"/"Bad" feedback
//!    - Collapse "Thought for Xs" into a small badge
//!    - Extract the actual AI response

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tracing::{debug, info};

use crate::cdp::CdpConnection;
use crate::Result;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompletedResponse {
    pub html: String,
    pub text_preview: String,
    pub text_length: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatStatus {
    pub has_completed: bool,
    pub latest_response: Option<CompletedResponse>,
    pub notify_count: usize,
}

/// JS: try .notify-user-container first, then Tailwind container with smart parsing
const EXTRACT_JS: &str = r#"
(function() {
    // ═══ PRIMARY: .notify-user-container ═══
    var containers = document.querySelectorAll('.notify-user-container');
    if (containers.length > 0) {
        var last = containers[containers.length - 1];
        var text = (last.innerText || '').trim();
        return JSON.stringify({
            has_completed: true,
            source: 'notify',
            notify_count: containers.length,
            html: last.outerHTML,
            text_preview: text.substring(0, 500),
            text_length: text.length,
        });
    }

    // ═══ FALLBACK: Tailwind container ═══
    var allDivs = document.querySelectorAll('div');
    var container = null;
    for (var i = 0; i < allDivs.length; i++) {
        var cls = (allDivs[i].className || '').toString();
        if (cls.indexOf('relative') >= 0 && cls.indexOf('flex-col') >= 0 &&
            cls.indexOf('gap-y-3') >= 0 && cls.indexOf('px-4') >= 0) {
            if ((allDivs[i].innerText || '').length > 5) {
                container = allDivs[i];
                break;
            }
        }
    }

    if (!container) {
        return JSON.stringify({ has_completed: false, notify_count: 0 });
    }

    // Walk children and extract AI response parts only
    var children = container.children;
    var responseHtml = '';
    var responseText = '';
    var turnCount = 0;

    for (var ci = 0; ci < children.length; ci++) {
        var child = children[ci];
        var text = (child.innerText || '').trim();
        if (text.length < 2) continue;

        // Skip CSS garbage
        if (/^\s*\/\*/.test(text) || /^\s*@media/.test(text)) continue;
        if (text.indexOf('--color-') >= 0 && text.indexOf('{') >= 0) continue;

        // Skip feedback buttons
        if (/^(Good|Bad|👍|👎)\s*$/i.test(text)) continue;
        if (text === 'Good\nBad' || text === 'Good Bad') continue;

        turnCount++;

        // Parse child content:
        // Check for "Thought for Xs" pattern → extract response after it
        var thinkMatch = text.match(/^(Thought for[^\n]*)\n+([\s\S]*)/);
        if (thinkMatch) {
            var thinkLabel = thinkMatch[1];
            var bodyText = thinkMatch[2].trim();

            // Remove trailing "Good" / "Bad" buttons text
            bodyText = bodyText.replace(/\n\s*(Good|Bad)\s*$/gm, '').trim();
            bodyText = bodyText.replace(/\s+(Good|Bad)\s*$/gm, '').trim();

            if (bodyText.length > 0) {
                // Build HTML: thinking badge + response body
                var bodyHtml = child.innerHTML || '';
                // Try to get HTML after the thinking text
                responseHtml += '<details class="thinking"><summary>' +
                    thinkLabel.replace(/</g, '&lt;') + '</summary></details>';
                responseHtml += '<div class="ai-body">' + bodyHtml + '</div>';
                responseText += bodyText;
            }
            continue;
        }

        // If no thinking pattern, take as-is
        var html = child.innerHTML || '';
        responseHtml += '<div class="ai-body">' + html + '</div>';
        responseText += text + '\n';
    }

    // Clean up response text
    responseText = responseText.replace(/\n\s*(Good|Bad)\s*$/gm, '').trim();

    if (responseText.length < 2) {
        return JSON.stringify({ has_completed: false, notify_count: 0 });
    }

    return JSON.stringify({
        has_completed: true,
        source: 'tailwind',
        notify_count: turnCount,
        html: responseHtml,
        text_preview: responseText.substring(0, 500),
        text_length: responseText.length,
    });
})()
"#;

#[derive(Deserialize)]
struct RawResult {
    has_completed: bool,
    notify_count: usize,
    source: Option<String>,
    html: Option<String>,
    text_preview: Option<String>,
    text_length: Option<usize>,
}

fn parse_result(val: &serde_json::Value) -> Option<RawResult> {
    val.as_str().and_then(|s| serde_json::from_str(s).ok())
}

/// Extract the latest completed AI response from Antigravity.
/// Searches ALL runtime contexts for .notify-user-container, then falls back.
pub async fn extract_latest(cdp: &Arc<CdpConnection>) -> Result<ChatStatus> {
    let contexts = cdp.get_runtime_context_ids().await;

    // Try each runtime context — one might be the extension webview
    for ctx in &contexts {
        if let Ok(result) = cdp.evaluate_in_context(ctx.id, EXTRACT_JS).await {
            if let Some(raw) = parse_result(&result) {
                if raw.has_completed && raw.source.as_deref() == Some("notify") {
                    // Found .notify-user-container — best quality!
                    let preview: String = raw.text_preview.as_deref()
                        .unwrap_or("").chars().take(60).collect();
                    info!("📋 [ctx={}, NOTIFY] {} items, preview: {}",
                        ctx.id, raw.notify_count, preview);
                    return Ok(build_status(raw));
                }
            }
        }
    }

    // Also check default context for .notify-user-container
    if let Ok(result) = cdp.evaluate(EXTRACT_JS).await {
        if let Some(raw) = parse_result(&result) {
            if raw.has_completed {
                let source = raw.source.as_deref().unwrap_or("?");
                let preview: String = raw.text_preview.as_deref()
                    .unwrap_or("").chars().take(60).collect();
                info!("📋 [default, {}] {} items, preview: {}",
                    source, raw.notify_count, preview);
                return Ok(build_status(raw));
            }
        }
    }

    // Try fallback from any context
    for ctx in &contexts {
        if let Ok(result) = cdp.evaluate_in_context(ctx.id, EXTRACT_JS).await {
            if let Some(raw) = parse_result(&result) {
                if raw.has_completed {
                    let preview: String = raw.text_preview.as_deref()
                        .unwrap_or("").chars().take(60).collect();
                    debug!("📋 [ctx={}, fallback] {} items, preview: {}",
                        ctx.id, raw.notify_count, preview);
                    return Ok(build_status(raw));
                }
            }
        }
    }

    debug!("📋 No chat content found across {} contexts", contexts.len());
    Ok(ChatStatus {
        has_completed: false,
        latest_response: None,
        notify_count: 0,
    })
}

fn build_status(raw: RawResult) -> ChatStatus {
    ChatStatus {
        has_completed: true,
        latest_response: Some(CompletedResponse {
            html: raw.html.unwrap_or_default(),
            text_preview: raw.text_preview.unwrap_or_default(),
            text_length: raw.text_length.unwrap_or(0),
        }),
        notify_count: raw.notify_count,
    }
}
