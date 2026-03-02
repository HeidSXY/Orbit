//! Background poller — Plan B: state-driven, grab content only when done.
//!
//! Strategy:
//! 1. Poll agent state every 1.5s (idle/working/needs_action)
//! 2. When state transitions to idle (meaning AI just finished), grab the latest response
//! 3. Broadcast state changes and completed responses to WebSocket clients

use std::sync::Arc;
use std::time::Duration;

use tracing::{debug, info};

use orbit_core::engine::{chat, state};
use orbit_core::engine::state::AgentPhase;

use crate::state::AppState;

/// Start the background polling loop.
pub fn spawn_poller(state: Arc<AppState>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        info!("🔄 Poller started (Plan B: state-driven)");

        let mut last_phase = AgentPhase::Idle;
        let mut last_notify_count: usize = 0;

        loop {
            tokio::time::sleep(Duration::from_millis(1500)).await;

            // Need CDP connection
            let conn = state.cdp_connection.read().await;
            let cdp = match conn.as_ref() {
                Some(cdp) if cdp.is_connected() => cdp,
                _ => continue,
            };

            // Need at least one client
            if state.ws_clients.client_count().await == 0 {
                continue;
            }

            // ── Extract state ──
            let agent_state = match state::extract_state(cdp).await {
                Ok(s) => s,
                Err(e) => {
                    debug!("State error: {}", e);
                    continue;
                }
            };

            let phase_changed = agent_state.phase != last_phase;

            // Always broadcast state changes
            if phase_changed {
                info!(
                    "🔄 Phase: {:?} → {:?}",
                    last_phase, agent_state.phase
                );
                state.ws_clients.broadcast(
                    "state_update",
                    serde_json::json!({
                        "phase": agent_state.phase,
                        "model": agent_state.model,
                        "status_text": agent_state.status_text,
                    }),
                );
            }

            // ── Grab content when AI finishes (working/needs_action → idle) ──
            // OR when a new notify container appears
            let should_grab = match (last_phase, agent_state.phase) {
                (AgentPhase::Working, AgentPhase::Idle) => true,
                (AgentPhase::NeedsAction, AgentPhase::Idle) => true,
                _ => false,
            };

            // Also check for new notify containers even without phase change
            let chat_status = match chat::extract_latest(cdp).await {
                Ok(s) => s,
                Err(e) => {
                    debug!("Chat error: {}", e);
                    last_phase = agent_state.phase;
                    continue;
                }
            };

            let new_content = chat_status.notify_count > last_notify_count;

            if should_grab || new_content {
                if let Some(ref response) = chat_status.latest_response {
                    info!(
                        "📨 Sending completed response ({} chars, {} containers)",
                        response.text_length, chat_status.notify_count
                    );
                    state.ws_clients.broadcast(
                        "completed_response",
                        serde_json::json!({
                            "html": response.html,
                            "text_preview": response.text_preview,
                            "text_length": response.text_length,
                            "notify_count": chat_status.notify_count,
                        }),
                    );
                }
                last_notify_count = chat_status.notify_count;
            }

            last_phase = agent_state.phase;
        }
    })
}
