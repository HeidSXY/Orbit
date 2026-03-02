//! Chat extraction — Plan B: minimal approach.
//!
//! Only grab `.notify-user-container` HTML when AI is done.
//! No streaming rendering, no HTML cleaning, no history.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tracing::debug;

use crate::cdp::CdpConnection;
use crate::Result;

/// A completed AI response extracted from Antigravity
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompletedResponse {
    /// Raw HTML from .notify-user-container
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
    /// Number of notify containers found
    pub notify_count: usize,
}

// Minimal JS: just find .notify-user-container elements, return outerHTML of the last one
const EXTRACT_LATEST_JS: &str = r#"
(function() {
    var containers = document.querySelectorAll('.notify-user-container');
    if (containers.length === 0) {
        return JSON.stringify({ has_completed: false, notify_count: 0 });
    }

    var last = containers[containers.length - 1];
    var text = (last.innerText || '').trim();

    return JSON.stringify({
        has_completed: true,
        notify_count: containers.length,
        html: last.outerHTML,
        text_preview: text.substring(0, 500),
        text_length: text.length,
    });
})()
"#;

/// Extract the latest completed AI response from Antigravity.
/// Returns None if no .notify-user-container is found.
pub async fn extract_latest(cdp: &Arc<CdpConnection>) -> Result<ChatStatus> {
    let result = cdp.evaluate(EXTRACT_LATEST_JS).await?;
    let json_str = result.as_str().unwrap_or("{}");

    #[derive(Deserialize)]
    struct RawResult {
        has_completed: bool,
        notify_count: usize,
        html: Option<String>,
        text_preview: Option<String>,
        text_length: Option<usize>,
    }

    let raw: RawResult = serde_json::from_str(json_str).unwrap_or(RawResult {
        has_completed: false,
        notify_count: 0,
        html: None,
        text_preview: None,
        text_length: None,
    });

    let latest_response = if raw.has_completed {
        Some(CompletedResponse {
            html: raw.html.unwrap_or_default(),
            text_preview: raw.text_preview.unwrap_or_default(),
            text_length: raw.text_length.unwrap_or(0),
        })
    } else {
        None
    };

    debug!(
        "📋 Chat: {} notify containers, has_completed={}",
        raw.notify_count, raw.has_completed
    );

    Ok(ChatStatus {
        has_completed: raw.has_completed,
        latest_response,
        notify_count: raw.notify_count,
    })
}
