//! State extraction — reads model name, mode, and agent status from Antigravity DOM

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tracing::debug;

use crate::cdp::CdpConnection;
use crate::Result;

/// Current Antigravity state extracted from DOM
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct AntigravityState {
    /// Current model name (e.g., "Gemini 3.1 Pro")
    pub model: String,
    /// Conversation mode (e.g., "Planning", "Fast")
    pub mode: String,
    /// Agent status (e.g., "Idle", "Thinking", "Coding")
    pub status: String,
    /// Whether the AI is currently streaming output
    pub streaming: bool,
    /// Number of pending accept/reject actions
    pub pending_actions: usize,
}

const EXTRACT_STATE_JS: &str = r#"
(function() {
    let model = '', mode = '', status = 'Idle', streaming = false, pendingActions = 0;

    // Model name: look in chat panel dropdowns or status elements
    const modelEls = document.querySelectorAll('[class*="chat"] [class*="model"], [class*="chat"] button');
    for (const el of modelEls) {
        const text = (el.textContent || '').trim();
        if (/^(Claude|Gemini|GPT|Llama|DeepSeek|Mistral)/i.test(text) && text.length < 80) {
            model = text;
            break;
        }
    }

    // Mode: Planning vs Fast
    const modeEls = document.querySelectorAll('[class*="chat"] button, [class*="mode"]');
    for (const el of modeEls) {
        const text = (el.textContent || '').trim();
        if (/^(Planning|Fast)$/i.test(text)) {
            mode = text;
            break;
        }
    }

    // Status: check for streaming/thinking indicators
    const stopBtn = document.querySelector('[data-tooltip-id*="cancel"], .bg-red-500, button[aria-label*="Stop" i]');
    if (stopBtn) {
        streaming = true;
        status = 'Thinking';
    }

    // Check for "Thinking for Xs" text
    const thinkingEl = document.querySelector('[class*="thinking"], [class*="Thinking"]');
    if (thinkingEl) {
        const text = thinkingEl.textContent || '';
        if (/thinking/i.test(text)) {
            status = text.trim();
            streaming = true;
        }
    }

    // Pending actions
    const acceptBtns = document.querySelectorAll('button');
    for (const btn of acceptBtns) {
        const text = (btn.textContent || '').toLowerCase();
        if (text.includes('accept')) pendingActions++;
    }

    return JSON.stringify({ model, mode, status, streaming, pending_actions: pendingActions });
})()
"#;

/// Extract current Antigravity state from DOM
pub async fn extract_state(cdp: &Arc<CdpConnection>) -> Result<AntigravityState> {
    let result = cdp.evaluate(EXTRACT_STATE_JS).await?;
    let json_str = result.as_str().unwrap_or("{}");
    let state: AntigravityState =
        serde_json::from_str(json_str).unwrap_or_default();

    debug!("📊 State: model={}, mode={}, status={}", state.model, state.mode, state.status);
    Ok(state)
}
