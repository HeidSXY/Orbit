use std::sync::Arc;

use axum::{
    extract::{ws::WebSocket, State, WebSocketUpgrade, Query},
    response::IntoResponse,
};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;

use crate::state::AppState;

#[derive(Deserialize)]
pub struct WsQuery {
    pub token: Option<String>,
}

pub async fn ws_handler(
    ws: WebSocketUpgrade,
    Query(query): Query<WsQuery>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    // Auth check
    if let Some(token) = &query.token {
        if token != &state.auth_token {
            return axum::http::StatusCode::UNAUTHORIZED.into_response();
        }
    } else {
        return axum::http::StatusCode::UNAUTHORIZED.into_response();
    }

    ws.on_upgrade(move |socket| handle_socket(socket, state))
        .into_response()
}

async fn handle_socket(socket: WebSocket, state: Arc<AppState>) {
    let (mut sender, mut receiver) = socket.split();
    let client_id = state.ws_clients.add_client().await;
    let mut event_rx = state.ws_clients.subscribe();

    // Send turn history for current session
    {
        let mut history_sent = false;
        let session_id = state.current_session_id.read().await.clone();
        if let Some(ref sid) = session_id {
            match state.store.get_turns(sid) {
                Ok(turns) if !turns.is_empty() => {
                    let turn_data: Vec<serde_json::Value> = turns
                        .iter()
                        .map(|t| {
                            serde_json::json!({
                                "id": t.id,
                                "html": t.ai_html,
                                "text_preview": t.ai_text,
                                "source": t.source,
                                "created_at": t.created_at,
                            })
                        })
                        .collect();
                    let msg = serde_json::json!({
                        "type": "history",
                        "data": { "turns": turn_data, "session_id": sid },
                    });
                    let _ = sender
                        .send(axum::extract::ws::Message::Text(msg.to_string().into()))
                        .await;
                    tracing::info!("📜 Sent {} history turns to new client", turns.len());
                    history_sent = true;
                }
                _ => {}
            }
        }

        // Only send last_response if no history was sent (avoid duplicates)
        if !history_sent {
            let last = state.last_response.read().await;
            if let Some(ref payload) = *last {
                let msg = serde_json::json!({
                    "type": "completed_response",
                    "data": payload,
                });
                let _ = sender
                    .send(axum::extract::ws::Message::Text(msg.to_string().into()))
                    .await;
            }
        }
    }

    // Forward broadcast events to this client
    let mut send_task = tokio::spawn(async move {
        while let Ok(msg) = event_rx.recv().await {
            if sender
                .send(axum::extract::ws::Message::Text(msg.into()))
                .await
                .is_err()
            {
                break;
            }
        }
    });

    // Receive messages from client (for future use)
    let mut recv_task = tokio::spawn(async move {
        while let Some(Ok(msg)) = receiver.next().await {
            match msg {
                axum::extract::ws::Message::Text(text) => {
                    tracing::debug!("WS client #{}: {}", client_id, text);
                    // Future: handle client commands
                }
                axum::extract::ws::Message::Close(_) => break,
                _ => {}
            }
        }
    });

    // S2 fix: wait for either task, then abort the other
    tokio::select! {
        _ = &mut send_task => { recv_task.abort(); },
        _ = &mut recv_task => { send_task.abort(); },
    }

    state.ws_clients.remove_client(client_id).await;
}
