//! Background polling task — periodically extracts chat and state from Antigravity
//! and broadcasts snapshots to WebSocket clients.
//!
//! Simple strategy: compare snapshot hash, send full snapshot when changed.
//! No diff, no history accumulation. Frontend clears and re-renders.

use std::sync::Arc;
use std::time::Duration;

use tracing::{debug, info};

use orbit_core::engine::{chat, state};

use crate::state::AppState;

/// Start the background polling loop.
pub fn spawn_poller(state: Arc<AppState>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        info!("🔄 Background poller started");

        let mut last_chat_hash: u64 = 0;
        let mut last_state: Option<state::AntigravityState> = None;
        let mut poll_interval = Duration::from_millis(1500);
        let mut last_client_count: u64 = 0;

        loop {
            tokio::time::sleep(poll_interval).await;

            // Check if we have a CDP connection
            let conn = state.cdp_connection.read().await;
            let cdp = match conn.as_ref() {
                Some(cdp) if cdp.is_connected() => cdp,
                _ => {
                    poll_interval = Duration::from_secs(3);
                    continue;
                }
            };

            // No clients = no need to poll
            let current_clients = state.ws_clients.client_count().await;
            if current_clients == 0 {
                poll_interval = Duration::from_secs(3);
                last_client_count = 0;
                continue;
            }

            let new_client_joined = current_clients > last_client_count;
            last_client_count = current_clients;

            // ── Chat extraction ──
            match chat::extract_chat(cdp).await {
                Ok(snapshot) => {
                    let has_streaming = snapshot.turns.iter().any(|t| t.streaming);

                    // Send full snapshot if:
                    // 1. Content changed (hash differs)
                    // 2. New client joined (needs current state)
                    let hash_changed = snapshot.content_hash != last_chat_hash;
                    let should_send = (hash_changed || new_client_joined) && !snapshot.turns.is_empty();

                    if should_send {
                        if new_client_joined {
                            info!("📨 New client → sending snapshot ({} turns)", snapshot.turns.len());
                        } else {
                            debug!("📨 Chat changed → sending snapshot ({} turns)", snapshot.turns.len());
                        }

                        state.ws_clients.broadcast(
                            "chat_snapshot",
                            serde_json::json!({
                                "turns": snapshot.turns,
                            }),
                        );

                        last_chat_hash = snapshot.content_hash;
                    }

                    // Adjust polling rate
                    poll_interval = if has_streaming {
                        Duration::from_millis(800)
                    } else {
                        Duration::from_millis(1500)
                    };
                }
                Err(e) => {
                    debug!("Chat extraction error: {}", e);
                    poll_interval = Duration::from_secs(2);
                }
            }

            // ── State extraction (every 3rd cycle) ──
            static STATE_COUNTER: std::sync::atomic::AtomicU32 =
                std::sync::atomic::AtomicU32::new(0);
            let count = STATE_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);

            if count % 3 == 0 {
                match state::extract_state(cdp).await {
                    Ok(new_state) => {
                        let changed = last_state
                            .as_ref()
                            .map(|old| old != &new_state)
                            .unwrap_or(true);

                        if changed {
                            state.ws_clients.broadcast(
                                "state_update",
                                serde_json::json!({
                                    "model": new_state.model,
                                    "mode": new_state.mode,
                                    "status": new_state.status,
                                    "streaming": new_state.streaming,
                                    "pending_actions": new_state.pending_actions,
                                }),
                            );
                            last_state = Some(new_state);
                        }
                    }
                    Err(e) => {
                        debug!("State extraction error: {}", e);
                    }
                }
            }
        }
    })
}
