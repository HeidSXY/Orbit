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
        let mut last_content_hash: u64 = 0;
        let mut last_target_id = String::new();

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

            // Reset counters when target changes (window switch)
            let current_target = cdp.ws_url().to_string();
            if current_target != last_target_id {
                info!("🔄 Target changed, resetting state");
                last_content_hash = 0;
                last_phase = AgentPhase::Idle;
                last_target_id = current_target;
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
            let just_finished = phase_changed
                && last_phase == AgentPhase::Working
                && agent_state.phase == AgentPhase::Idle;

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

                // Force content refresh on ANY phase change
                info!("🔄 Phase changed: resetting content hash for fresh push");
                last_content_hash = 0;
            }

            let is_working = agent_state.phase == AgentPhase::Working;
            let chat_status = match chat::extract_latest(cdp, is_working).await {
                Ok(s) => s,
                Err(e) => {
                    debug!("Chat error: {}", e);
                    last_phase = agent_state.phase;
                    continue;
                }
            };

            if let Some(ref response) = chat_status.latest_response {
                // Simple content hash for dedup
                let content_hash = {
                    use std::hash::{Hash, Hasher};
                    let mut hasher = std::collections::hash_map::DefaultHasher::new();
                    response.text_preview.hash(&mut hasher);
                    response.text_length.hash(&mut hasher);
                    hasher.finish()
                };

                if content_hash != last_content_hash {
                    let payload = serde_json::json!({
                        "html": response.html,
                        "text_preview": response.text_preview,
                        "text_length": response.text_length,
                        "notify_count": chat_status.notify_count,
                        "source": response.source,
                        "phase": format!("{:?}", agent_state.phase),
                    });
                    info!(
                        "📨 Sending completed response ({} chars, {} containers)",
                        response.text_length, chat_status.notify_count
                    );
                    state.ws_clients.broadcast("completed_response", payload.clone());

                    // Store for new WS clients
                    *state.last_response.write().await = Some(payload);

                    // Persist turn when AI just finished (Working→Idle) with real content
                    if just_finished && response.text_length > 0 {
                        let session_id = state.current_session_id.read().await.clone();
                        if let Some(ref sid) = session_id {
                            if let Err(e) = state.store.insert_turn(
                                sid,
                                &response.html,
                                &response.text_preview,
                                &response.source,
                            ) {
                                tracing::error!("Store error: {}", e);
                            } else {
                                info!("💾 Turn saved for session {}", sid);
                                // Clear last_response — history is now the source of truth
                                *state.last_response.write().await = None;
                            }
                        }
                    }

                    last_content_hash = content_hash;
                }
            }

            last_phase = agent_state.phase;
        }
    })
}

