//! Chat extraction — Plan B: minimal approach.
//!
//! Finds the chat container via Tailwind classes (proven in v8), then extracts
//! the last AI response child. Does NOT depend on .notify-user-container class
//! (may have been removed in Antigravity updates).

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tracing::{debug, info};

use crate::cdp::CdpConnection;
use crate::Result;

/// A completed AI response extracted from Antigravity
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompletedResponse {
    /// Raw HTML
    pub html: String,
    /// Plain text preview (first 500 chars)
    pub text_preview: String,
    /// Total text length
    pub text_length: usize,
}

/// Result of checking Antigravity's current chat state
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatStatus {
    /// Are there any completed responses visible?
    pub has_completed: bool,
    /// The latest completed response (if any)
    pub latest_response: Option<CompletedResponse>,
    /// Number of content children found
    pub notify_count: usize,
}

// Strategy:
// 1. Find chat container via Tailwind classes (relative flex-col gap-y-3 px-4)
// 2. Walk children — last child with substantial text is the latest response
// 3. Prefer .notify-user-container if it exists, else take innerText/outerHTML of last child
const EXTRACT_LATEST_JS: &str = r#"
(function() {
    // ── Step 1: Find the chat container ──
    var container = null;
    var allDivs = document.querySelectorAll('div');
    for (var i = 0; i < allDivs.length; i++) {
        var cls = (allDivs[i].className || '').toString();
        if (cls.indexOf('relative') >= 0 &&
            cls.indexOf('flex-col') >= 0 &&
            cls.indexOf('gap-y-3') >= 0 &&
            cls.indexOf('px-4') >= 0) {
            if ((allDivs[i].innerText || '').length > 5) {
                container = allDivs[i];
                break;
            }
        }
    }

    if (!container) {
        return JSON.stringify({ has_completed: false, notify_count: 0, debug: 'no_container' });
    }

    // ── Step 2: Walk children, find content ──
    var children = container.children;
    var contentChildren = [];

    for (var ci = 0; ci < children.length; ci++) {
        var child = children[ci];
        var text = (child.innerText || '').trim();
        if (text.length < 3) continue;

        // Skip garbage (CSS, styles)
        if (/^\s*\/\*/.test(text) || /^\s*@media/.test(text)) continue;
        if (text.indexOf('--color-') >= 0 && text.indexOf('{') >= 0) continue;

        contentChildren.push({
            index: ci,
            el: child,
            text: text,
            hasNotify: !!child.querySelector('.notify-user-container'),
        });
    }

    if (contentChildren.length === 0) {
        return JSON.stringify({
            has_completed: false,
            notify_count: 0,
            debug: 'container_empty',
            total_children: children.length
        });
    }

    // ── Step 3: Extract the last content child as the latest response ──
    var last = contentChildren[contentChildren.length - 1];

    // Prefer .notify-user-container if available
    var notifyEl = last.el.querySelector('.notify-user-container');
    var html, text;
    if (notifyEl) {
        html = notifyEl.outerHTML;
        text = (notifyEl.innerText || '').trim();
    } else {
        // Fall back to the entire child element
        html = last.el.outerHTML;
        text = last.text;
    }

    return JSON.stringify({
        has_completed: true,
        notify_count: contentChildren.length,
        html: html,
        text_preview: text.substring(0, 500),
        text_length: text.length,
    });
})()
"#;

#[derive(Deserialize)]
struct RawResult {
    has_completed: bool,
    notify_count: usize,
    html: Option<String>,
    text_preview: Option<String>,
    text_length: Option<usize>,
    debug: Option<String>,
}

/// Extract the latest completed AI response from Antigravity.
/// Uses default execution context (proven in v8).
pub async fn extract_latest(cdp: &Arc<CdpConnection>) -> Result<ChatStatus> {
    let result = cdp.evaluate(EXTRACT_LATEST_JS).await?;
    let json_str = result.as_str().unwrap_or("{}");

    let raw: RawResult = serde_json::from_str(json_str).unwrap_or(RawResult {
        has_completed: false,
        notify_count: 0,
        html: None,
        text_preview: None,
        text_length: None,
        debug: Some("parse_error".to_string()),
    });

    if let Some(ref dbg) = raw.debug {
        debug!("📋 Chat debug: {}", dbg);
    }

    let latest_response = if raw.has_completed {
        let preview: String = raw.text_preview.as_deref().unwrap_or("").chars().take(80).collect();
        info!(
            "📋 Found {} content children, preview: {}...",
            raw.notify_count, preview
        );
        Some(CompletedResponse {
            html: raw.html.unwrap_or_default(),
            text_preview: raw.text_preview.unwrap_or_default(),
            text_length: raw.text_length.unwrap_or(0),
        })
    } else {
        None
    };

    Ok(ChatStatus {
        has_completed: raw.has_completed,
        latest_response,
        notify_count: raw.notify_count,
    })
}
