use std::sync::Arc;

use orbit_core::cdp::CdpConnection;
use tokio::sync::RwLock;

use crate::store::Store;

/// Shared application state
pub struct AppState {
    pub cdp_host: String,
    pub cdp_port: u16,
    pub auth_token: String,
    pub eval_enabled: bool,
    pub cdp_connection: RwLock<Option<Arc<CdpConnection>>>,
    pub connected_target_id: RwLock<Option<String>>,
    pub ws_clients: ws_hub::WsHub,
    pub last_response: RwLock<Option<serde_json::Value>>,
    pub store: Store,
    pub current_session_id: RwLock<Option<String>>,
}

impl AppState {
    pub fn new(
        cdp_host: String,
        cdp_port: u16,
        auth_token: String,
        store: Store,
        eval_enabled: bool,
    ) -> Self {
        Self {
            cdp_host,
            cdp_port,
            auth_token,
            eval_enabled,
            cdp_connection: RwLock::new(None),
            connected_target_id: RwLock::new(None),
            ws_clients: ws_hub::WsHub::new(),
            last_response: RwLock::new(None),
            store,
            current_session_id: RwLock::new(None),
        }
    }

    pub async fn is_cdp_connected(&self) -> bool {
        let conn = self.cdp_connection.read().await;
        conn.as_ref().is_some_and(|c| c.is_connected())
    }
}

/// WebSocket client hub for broadcasting events to connected clients
pub mod ws_hub {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Arc;

    use serde_json::Value;
    use tokio::sync::{broadcast, RwLock};

    static CLIENT_ID: AtomicU64 = AtomicU64::new(1);

    pub struct WsHub {
        tx: broadcast::Sender<String>,
        client_count: Arc<RwLock<u64>>,
    }

    impl WsHub {
        pub fn new() -> Self {
            let (tx, _) = broadcast::channel(256);
            Self {
                tx,
                client_count: Arc::new(RwLock::new(0)),
            }
        }

        pub fn subscribe(&self) -> broadcast::Receiver<String> {
            self.tx.subscribe()
        }

        /// Broadcast a JSON event to all connected WebSocket clients
        pub fn broadcast(&self, event_type: &str, data: Value) {
            let msg = serde_json::json!({
                "type": event_type,
                "data": data,
            });
            let _ = self.tx.send(msg.to_string());
        }

        pub async fn add_client(&self) -> u64 {
            let id = CLIENT_ID.fetch_add(1, Ordering::SeqCst);
            let mut count = self.client_count.write().await;
            *count += 1;
            tracing::info!("📱 Client #{} connected ({} total)", id, *count);
            id
        }

        pub async fn remove_client(&self, id: u64) {
            let mut count = self.client_count.write().await;
            *count = count.saturating_sub(1);
            tracing::info!("📱 Client #{} disconnected ({} total)", id, *count);
        }

        pub async fn client_count(&self) -> u64 {
            *self.client_count.read().await
        }
    }
}
