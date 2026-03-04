//! State extraction — Plan B: detect 3 states only.
//!
//! idle     = no Stop button, no Accept button
//! working  = Stop button visible
//! needs_action = Accept button visible
//!
//! Searches ALL runtime contexts (iframes) for buttons.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tracing::debug;

use crate::cdp::CdpConnection;
use crate::Result;

/// Simplified agent phase
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentPhase {
    Idle,
    Working,
    NeedsAction,
}

impl Default for AgentPhase {
    fn default() -> Self {
        Self::Idle
    }
}

/// Minimal Antigravity state
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentState {
    /// Current phase: idle / working / needs_action
    pub phase: AgentPhase,
    /// Model name if detectable
    pub model: String,
    /// Brief status text (e.g. "Thinking for 3s")
    pub status_text: String,
}

impl Default for AgentState {
    fn default() -> Self {
        Self {
            phase: AgentPhase::Idle,
            model: String::new(),
            status_text: String::new(),
        }
    }
}

const EXTRACT_STATE_JS: &str = r#"
(function() {
    var phase = 'idle';
    var model = '';
    var statusText = '';

    // 1. Check for Stop/Cancel button → working
    var stopSelectors = [
        '[aria-label*="Stop" i]',
        '[aria-label*="Cancel" i]',
        '[data-tooltip-id*="cancel"]'
    ];
    for (var si = 0; si < stopSelectors.length; si++) {
        try {
            var btn = document.querySelector(stopSelectors[si]);
            if (btn) {
                var r = btn.getBoundingClientRect();
                if (r.width > 0 && r.height > 0) {
                    phase = 'working';
                    statusText = 'AI is working...';
                    break;
                }
            }
        } catch(e) {}
    }

    // 2. Check for Accept buttons → needs_action (overrides working)
    var allBtns = document.querySelectorAll('button');
    for (var bi = 0; bi < allBtns.length; bi++) {
        var txt = (allBtns[bi].textContent || '').trim().toLowerCase();
        if (txt === 'accept' || txt === 'accept all' || txt.indexOf('accept') === 0) {
            var br = allBtns[bi].getBoundingClientRect();
            if (br.width > 0 && br.height > 0) {
                phase = 'needs_action';
                statusText = 'Action required';
                break;
            }
        }
    }

    // 3. Try to detect model name
    var modelBtns = document.querySelectorAll('button');
    for (var mi = 0; mi < modelBtns.length; mi++) {
        var mt = (modelBtns[mi].textContent || '').trim();
        if (/^(Claude|Gemini|GPT|Llama|DeepSeek)/i.test(mt) && mt.length < 60) {
            model = mt;
            break;
        }
    }

    return JSON.stringify({ phase: phase, model: model, status_text: statusText });
})()
"#;

#[derive(Deserialize)]
struct RawState {
    phase: String,
    model: String,
    status_text: String,
}

/// Extract the current agent state from Antigravity DOM.
/// Searches all runtime contexts (main + iframes).
pub async fn extract_state(cdp: &Arc<CdpConnection>) -> Result<AgentState> {
    let contexts = cdp.get_runtime_context_ids().await;
    let mut best = AgentState::default();

    // Search all contexts — pick the most "active" state found
    for ctx in &contexts {
        let result = match cdp.evaluate_in_context(ctx.id, EXTRACT_STATE_JS).await {
            Ok(v) => v,
            Err(_) => continue,
        };

        let json_str = match result.as_str() {
            Some(s) => s,
            None => continue,
        };

        let raw: RawState = match serde_json::from_str(json_str) {
            Ok(r) => r,
            Err(_) => continue,
        };

        let phase = match raw.phase.as_str() {
            "working" => AgentPhase::Working,
            "needs_action" => AgentPhase::NeedsAction,
            _ => AgentPhase::Idle,
        };

        // needs_action > working > idle (pick highest priority)
        let dominated = match (best.phase, phase) {
            (_, AgentPhase::NeedsAction) => true,
            (AgentPhase::NeedsAction, _) => false,
            (_, AgentPhase::Working) => true,
            _ => false,
        };

        if dominated {
            best.phase = phase;
            best.status_text = raw.status_text;
        }

        if !raw.model.is_empty() && best.model.is_empty() {
            best.model = raw.model;
        }
    }

    // Also try default context
    if let Ok(result) = cdp.evaluate(EXTRACT_STATE_JS).await {
        if let Some(json_str) = result.as_str() {
            if let Ok(raw) = serde_json::from_str::<RawState>(json_str) {
                let phase = match raw.phase.as_str() {
                    "working" => AgentPhase::Working,
                    "needs_action" => AgentPhase::NeedsAction,
                    _ => AgentPhase::Idle,
                };

                let dominated = match (best.phase, phase) {
                    (_, AgentPhase::NeedsAction) => true,
                    (AgentPhase::NeedsAction, _) => false,
                    (_, AgentPhase::Working) => true,
                    _ => false,
                };

                if dominated {
                    best.phase = phase;
                    best.status_text = raw.status_text;
                }

                if !raw.model.is_empty() && best.model.is_empty() {
                    best.model = raw.model;
                }
            }
        }
    }

    debug!("📊 State: phase={:?}, model={}", best.phase, best.model);
    Ok(best)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_agent_phase_default() {
        assert_eq!(AgentPhase::default(), AgentPhase::Idle);
    }

    #[test]
    fn test_agent_state_default() {
        let state = AgentState::default();
        assert_eq!(state.phase, AgentPhase::Idle);
        assert!(state.model.is_empty());
        assert!(state.status_text.is_empty());
    }

    #[test]
    fn test_agent_phase_serialization() {
        let phase = AgentPhase::NeedsAction;
        let json = serde_json::to_string(&phase).unwrap();
        assert_eq!(json, "\"needs_action\"");

        let parsed: AgentPhase = serde_json::from_str("\"working\"").unwrap();
        assert_eq!(parsed, AgentPhase::Working);
    }

    #[test]
    fn test_agent_phase_equality() {
        assert_ne!(AgentPhase::Idle, AgentPhase::Working);
        assert_eq!(AgentPhase::NeedsAction, AgentPhase::NeedsAction);
    }
}
