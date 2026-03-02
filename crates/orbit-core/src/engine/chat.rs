//! Chat extraction — v4: multi-context + smart fallback + source field.
//!
//! 1. Search all runtime contexts for .notify-user-container (AntiBridge pattern)
//! 2. If found → use its outerHTML directly (best quality)
//! 3. If not found → fall back to Tailwind container, intelligently parse:
//!    - Filter out user messages, "Good"/"Bad" feedback, CSS garbage
//!    - Strip "Thought for Xs" into a collapsed badge
//!    - Extract clean AI response body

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
    /// "notify" or "tailwind"
    pub source: String,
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
        // Clean: remove SVGs, buttons (Good/Bad)
        var clone = last.cloneNode(true);
        clone.querySelectorAll('svg').forEach(function(s) { s.remove(); });
        clone.querySelectorAll('button').forEach(function(b) { b.remove(); });
        var text = (clone.innerText || '').trim();
        return JSON.stringify({
            has_completed: true,
            source: 'notify',
            notify_count: containers.length,
            html: clone.innerHTML,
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

    // Walk children: find LAST substantial response (skip empty, CSS, user msg)
    var children = container.children;
    var responseParts = [];
    var responseText = '';

    for (var ci = 0; ci < children.length; ci++) {
        var child = children[ci];
        var text = (child.innerText || '').trim();
        if (text.length < 3) continue;

        // Skip CSS garbage
        if (/^\s*\/\*/.test(text) || /^\s*@media/.test(text)) continue;
        if (text.indexOf('--color-') >= 0 && text.indexOf('{') >= 0) continue;

        // Skip pure feedback
        if (/^(Good|Bad|👍|👎)\s*$/i.test(text)) continue;
        if (text === 'Good\nBad' || text === 'Good Bad') continue;

        // Clone and clean child
        var clone = child.cloneNode(true);
        clone.querySelectorAll('svg').forEach(function(s) { s.remove(); });
        clone.querySelectorAll('button').forEach(function(b) { b.remove(); });

        var cleanText = (clone.innerText || '').trim();
        // Remove trailing Good/Bad from text
        cleanText = cleanText.replace(/\n\s*(Good|Bad)\s*$/gm, '').trim();
        cleanText = cleanText.replace(/\s+(Good|Bad)\s*$/gm, '').trim();

        if (cleanText.length < 3) continue;

        // Check for "Thought for Xs" thinking pattern
        var thinkMatch = cleanText.match(/^(Thought for \d+\s*s)\s*\n*([\s\S]*)/);
        if (thinkMatch) {
            var label = thinkMatch[1];
            var body = thinkMatch[2].trim();
            if (body.length > 0) {
                // Just emit the body without thought text
                responseParts.push('<details class="thinking"><summary>💭 ' +
                    label + '</summary></details>');
                // Wrap body in simple paragraphs (no raw child.innerHTML to avoid duplication)
                var paras = body.split(/\n\n+/);
                for (var pi = 0; pi < paras.length; pi++) {
                    var p = paras[pi].trim();
                    if (p.length > 0) {
                        responseParts.push('<p>' + p.replace(/</g, '&lt;').replace(/>/g, '&gt;')
                            .replace(/\n/g, '<br>') + '</p>');
                    }
                }
                responseText += body;
            }
            continue;
        }

        // Regular content — use cleaned HTML
        responseParts.push(clone.innerHTML);
        responseText += cleanText + '\n';
    }

    responseText = responseText.trim();
    if (responseText.length < 3) {
        return JSON.stringify({ has_completed: false, notify_count: 0 });
    }

    return JSON.stringify({
        has_completed: true,
        source: 'tailwind',
        notify_count: responseParts.length,
        html: responseParts.join(''),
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

    // Try each runtime context — one might have .notify-user-container
    for ctx in &contexts {
        if let Ok(result) = cdp.evaluate_in_context(ctx.id, EXTRACT_JS).await {
            if let Some(raw) = parse_result(&result) {
                if raw.has_completed && raw.source.as_deref() == Some("notify") {
                    let preview: String = raw.text_preview.as_deref()
                        .unwrap_or("").chars().take(60).collect();
                    info!("📋 [ctx={}, NOTIFY] {} items, preview: {}",
                        ctx.id, raw.notify_count, preview);
                    return Ok(build_status(raw));
                }
            }
        }
    }

    // Check default context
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
            source: raw.source.unwrap_or_else(|| "unknown".to_string()),
        }),
        notify_count: raw.notify_count,
    }
}
