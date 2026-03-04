use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::{broadcast, mpsc, oneshot, Mutex};
use tokio::task::JoinHandle;
use tokio_tungstenite::{connect_async, tungstenite::Message};
use tokio_util::sync::CancellationToken;
use tracing::{debug, error, info, warn};

use crate::error::OrbitError;
use crate::Result;

/// A CDP event received from the browser
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CdpEvent {
    pub method: String,
    pub params: Value,
}

/// A pending CDP request awaiting response
struct PendingRequest {
    sender: oneshot::Sender<std::result::Result<Value, String>>,
}

/// Core CDP connection — manages WebSocket communication with Antigravity
pub struct CdpConnection {
    request_id: AtomicU64,
    ws_url: String,
    cmd_tx: mpsc::Sender<String>,
    event_tx: broadcast::Sender<CdpEvent>,
    pending: Arc<Mutex<std::collections::HashMap<u64, PendingRequest>>>,
    /// Runtime execution context IDs — collected from Runtime.executionContextCreated events.
    /// These include webview iframe contexts where chat lives.
    runtime_contexts: Arc<Mutex<Vec<RuntimeContext>>>,
    cancel: CancellationToken,
    _writer_handle: JoinHandle<()>,
    _reader_handle: JoinHandle<()>,
}

/// A runtime execution context discovered via CDP events
#[derive(Debug, Clone)]
pub struct RuntimeContext {
    pub id: u64,
    pub origin: String,
    pub name: String,
}

impl Drop for CdpConnection {
    fn drop(&mut self) {
        self.cancel.cancel();
        self._writer_handle.abort();
        self._reader_handle.abort();
        debug!("CdpConnection dropped, tasks cancelled");
    }
}

impl CdpConnection {
    /// Connect to a CDP WebSocket endpoint
    pub async fn connect(ws_url: &str) -> Result<Arc<Self>> {
        info!("🔌 Connecting to CDP at {}", ws_url);

        let (ws_stream, _) = connect_async(ws_url)
            .await
            .map_err(|e| OrbitError::ConnectionFailed(e.to_string()))?;

        let (mut ws_write, mut ws_read) = ws_stream.split();

        let (cmd_tx, mut cmd_rx) = mpsc::channel::<String>(256);
        let (event_tx, _) = broadcast::channel::<CdpEvent>(512);
        let pending: Arc<Mutex<std::collections::HashMap<u64, PendingRequest>>> =
            Arc::new(Mutex::new(std::collections::HashMap::new()));

        let cancel = CancellationToken::new();

        // Writer task — sends commands to CDP
        let cancel_w = cancel.clone();
        let writer_handle = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = cancel_w.cancelled() => break,
                    msg = cmd_rx.recv() => {
                        match msg {
                            Some(msg) => {
                                if let Err(e) = ws_write.send(Message::Text(msg.into())).await {
                                    error!("❌ Failed to send CDP command: {}", e);
                                    break;
                                }
                            }
                            None => break,
                        }
                    }
                }
            }
            debug!("CDP writer task ended");
        });

        // Shared runtime contexts — collected from Runtime.executionContextCreated events
        let runtime_contexts: Arc<Mutex<Vec<RuntimeContext>>> = Arc::new(Mutex::new(Vec::new()));

        // Reader task — receives responses and events from CDP
        let pending_clone = pending.clone();
        let event_tx_clone = event_tx.clone();
        let contexts_clone = runtime_contexts.clone();
        let cancel_r = cancel.clone();
        let reader_handle = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = cancel_r.cancelled() => break,
                    msg = ws_read.next() => {
                        match msg {
                            Some(Ok(Message::Text(text))) => {
                                let text_str: &str = &text;
                                match serde_json::from_str::<Value>(text_str) {
                                    Ok(json) => {
                                        if let Some(id) = json.get("id").and_then(|v| v.as_u64()) {
                                            // Response to a command
                                            let mut pending = pending_clone.lock().await;
                                            if let Some(req) = pending.remove(&id) {
                                                if let Some(error) = json.get("error") {
                                                    let msg = error
                                                        .get("message")
                                                        .and_then(|m| m.as_str())
                                                        .unwrap_or("Unknown CDP error")
                                                        .to_string();
                                                    let _ = req.sender.send(Err(msg));
                                                } else {
                                                    let result = json
                                                        .get("result")
                                                        .cloned()
                                                        .unwrap_or(Value::Null);
                                                    let _ = req.sender.send(Ok(result));
                                                }
                                            }
                                        } else if let Some(method) =
                                            json.get("method").and_then(|m| m.as_str())
                                        {
                                            // Track runtime execution contexts
                                            if method == "Runtime.executionContextCreated" {
                                                if let Some(ctx) = json.get("params")
                                                    .and_then(|p| p.get("context"))
                                                {
                                                    let ctx_id = ctx.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
                                                    let origin = ctx.get("origin").and_then(|v| v.as_str()).unwrap_or("").to_string();
                                                    let name = ctx.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
                                                    if ctx_id > 0 {
                                                        let mut ctxs = contexts_clone.lock().await;
                                                        ctxs.push(RuntimeContext { id: ctx_id, origin, name });
                                                        debug!("📎 Context created: id={} (total: {})", ctx_id, ctxs.len());
                                                    }
                                                }
                                            } else if method == "Runtime.executionContextDestroyed" {
                                                if let Some(ctx_id) = json.get("params")
                                                    .and_then(|p| p.get("executionContextId"))
                                                    .and_then(|v| v.as_u64())
                                                {
                                                    let mut ctxs = contexts_clone.lock().await;
                                                    ctxs.retain(|c| c.id != ctx_id);
                                                    debug!("📎 Context destroyed: id={} (total: {})", ctx_id, ctxs.len());
                                                }
                                            } else if method == "Runtime.executionContextsCleared" {
                                                let mut ctxs = contexts_clone.lock().await;
                                                ctxs.clear();
                                                debug!("📎 All contexts cleared");
                                            }

                                            // CDP event broadcast
                                            let event = CdpEvent {
                                                method: method.to_string(),
                                                params: json
                                                    .get("params")
                                                    .cloned()
                                                    .unwrap_or(Value::Null),
                                            };
                                            let _ = event_tx_clone.send(event);
                                        }
                                    }
                                    Err(e) => {
                                        warn!("Failed to parse CDP message: {}", e);
                                    }
                                }
                            }
                            Some(Ok(Message::Close(_))) => {
                                info!("CDP WebSocket closed by remote");
                                break;
                            }
                            Some(Err(e)) => {
                                error!("CDP WebSocket error: {}", e);
                                break;
                            }
                            None => break,
                            _ => {}
                        }
                    }
                }
            }
            warn!("🔌 CDP connection lost");
        });

        let conn = Arc::new(Self {
            request_id: AtomicU64::new(1),
            ws_url: ws_url.to_string(),
            cmd_tx,
            event_tx,
            pending,
            runtime_contexts,
            cancel,
            _writer_handle: writer_handle,
            _reader_handle: reader_handle,
        });

        // Enable necessary CDP domains
        conn.send_command("Runtime.enable", Value::Null).await?;
        conn.send_command("Page.enable", Value::Null).await?;
        // Auto-attach to child targets (extension webviews, iframes) — this is how
        // Puppeteer discovers extension frames containing .notify-user-container
        let _ = conn
            .send_command(
                "Target.setAutoAttach",
                serde_json::json!({
                    "autoAttach": true,
                    "waitForDebuggerOnStart": false,
                    "flatten": true
                }),
            )
            .await;

        // Give time for Runtime.executionContextCreated events to arrive
        // (including from auto-attached child targets)
        tokio::time::sleep(Duration::from_millis(1500)).await;

        let ctx_count = conn.runtime_contexts.lock().await.len();
        info!(
            "✅ CDP connected successfully ({} runtime contexts)",
            ctx_count
        );
        Ok(conn)
    }

    /// Send a raw CDP command and wait for response
    pub async fn send_command(&self, method: &str, params: Value) -> Result<Value> {
        if self.cancel.is_cancelled() {
            return Err(OrbitError::NotConnected);
        }

        let id = self.request_id.fetch_add(1, Ordering::SeqCst);

        let msg = serde_json::json!({
            "id": id,
            "method": method,
            "params": if params.is_null() { Value::Object(serde_json::Map::new()) } else { params },
        });

        let (tx, rx) = oneshot::channel();
        {
            let mut pending = self.pending.lock().await;
            pending.insert(id, PendingRequest { sender: tx });
        }

        debug!("→ CDP #{}: {}", id, method);

        self.cmd_tx
            .send(msg.to_string())
            .await
            .map_err(|e| OrbitError::CommandFailed(e.to_string()))?;

        // Wait for response with timeout
        let result = tokio::time::timeout(Duration::from_secs(10), rx)
            .await
            .map_err(|_| OrbitError::CommandFailed(format!("Timeout waiting for {}", method)))?
            .map_err(|_| OrbitError::CommandFailed("Response channel closed".into()))?
            .map_err(OrbitError::CommandFailed)?;

        debug!("← CDP #{}: OK", id);
        Ok(result)
    }

    /// Evaluate JavaScript in the main page
    pub async fn evaluate(&self, expression: &str) -> Result<Value> {
        let result = self
            .send_command(
                "Runtime.evaluate",
                serde_json::json!({
                    "expression": expression,
                    "returnByValue": true,
                    "awaitPromise": true,
                }),
            )
            .await?;

        if let Some(exception) = result.get("exceptionDetails") {
            let msg = exception
                .get("text")
                .and_then(|t| t.as_str())
                .unwrap_or("JS evaluation error");
            return Err(OrbitError::CommandFailed(msg.to_string()));
        }

        Ok(result
            .get("result")
            .and_then(|r| r.get("value"))
            .cloned()
            .unwrap_or(Value::Null))
    }

    /// Evaluate JavaScript in a specific execution context (iframe)
    pub async fn evaluate_in_context(&self, context_id: u64, expression: &str) -> Result<Value> {
        let result = self
            .send_command(
                "Runtime.evaluate",
                serde_json::json!({
                    "expression": expression,
                    "contextId": context_id,
                    "returnByValue": true,
                    "awaitPromise": true,
                }),
            )
            .await?;

        if let Some(exception) = result.get("exceptionDetails") {
            let msg = exception
                .get("text")
                .and_then(|t| t.as_str())
                .unwrap_or("JS evaluation error");
            return Err(OrbitError::CommandFailed(msg.to_string()));
        }

        Ok(result
            .get("result")
            .and_then(|r| r.get("value"))
            .cloned()
            .unwrap_or(Value::Null))
    }

    /// Evaluate JavaScript inside a specific frame (iframe) by creating an isolated world.
    /// This bypasses cross-origin restrictions by executing directly in the frame's context.
    pub async fn evaluate_in_frame(&self, frame_id: &str, expression: &str) -> Result<Value> {
        // Create an isolated world in the target frame
        let world = self
            .send_command(
                "Page.createIsolatedWorld",
                serde_json::json!({
                    "frameId": frame_id,
                    "worldName": "orbit_extractor",
                    "grantUniveralAccess": true,
                }),
            )
            .await?;

        let context_id = world
            .get("executionContextId")
            .and_then(|v| v.as_u64())
            .ok_or_else(|| OrbitError::CommandFailed("No execution context returned".into()))?;

        self.evaluate_in_context(context_id, expression).await
    }

    /// Get all runtime execution context IDs (discovered via Runtime.executionContextCreated events)
    /// These include webview iframe contexts where chat content lives.
    pub async fn get_runtime_context_ids(&self) -> Vec<RuntimeContext> {
        self.runtime_contexts.lock().await.clone()
    }

    /// Get all execution contexts (frames/iframes)
    pub async fn get_execution_contexts(&self) -> Result<Vec<ExecutionContext>> {
        // M1 fix: Page.getFrameTree is a synchronous RPC, no need for Runtime toggle
        let frame_tree = self.send_command("Page.getFrameTree", Value::Null).await?;

        let mut contexts = Vec::new();
        Self::collect_frames(&frame_tree, &mut contexts);
        Ok(contexts)
    }

    fn collect_frames(tree: &Value, contexts: &mut Vec<ExecutionContext>) {
        if let Some(frame) = tree.get("frameTree").or(Some(tree)) {
            if let Some(f) = frame.get("frame") {
                let ctx = ExecutionContext {
                    frame_id: f
                        .get("id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    url: f
                        .get("url")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    name: f
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                };
                contexts.push(ctx);
            }
            if let Some(children) = frame.get("childFrames").and_then(|v| v.as_array()) {
                for child in children {
                    Self::collect_frames(child, contexts);
                }
            }
        }
    }

    /// Send keyboard input
    pub async fn type_text(&self, text: &str) -> Result<()> {
        self.send_command("Input.insertText", serde_json::json!({ "text": text }))
            .await?;
        Ok(())
    }

    /// Press a key (e.g., "Enter", "Tab", "Escape")
    pub async fn press_key(&self, key: &str) -> Result<()> {
        // M4 fix: correct key code mapping per Chrome CDP spec
        let (code, key_code) = match key {
            "Enter" => ("Enter", 13),
            "Tab" => ("Tab", 9),
            "Escape" => ("Escape", 27),
            "Backspace" => ("Backspace", 8),
            "Delete" => ("Delete", 46),
            "ArrowUp" => ("ArrowUp", 38),
            "ArrowDown" => ("ArrowDown", 40),
            "ArrowLeft" => ("ArrowLeft", 37),
            "ArrowRight" => ("ArrowRight", 39),
            _ => (key, 0),
        };

        self.send_command(
            "Input.dispatchKeyEvent",
            serde_json::json!({
                "type": "keyDown",
                "key": key,
                "code": code,
                "windowsVirtualKeyCode": key_code,
            }),
        )
        .await?;

        self.send_command(
            "Input.dispatchKeyEvent",
            serde_json::json!({
                "type": "keyUp",
                "key": key,
                "code": code,
            }),
        )
        .await?;

        Ok(())
    }

    /// Take a screenshot, returns base64-encoded PNG
    pub async fn screenshot(&self) -> Result<String> {
        let result = self
            .send_command(
                "Page.captureScreenshot",
                serde_json::json!({ "format": "png" }),
            )
            .await?;

        result
            .get("data")
            .and_then(|d| d.as_str())
            .map(|s| s.to_string())
            .ok_or_else(|| OrbitError::CommandFailed("No screenshot data".into()))
    }

    /// Subscribe to CDP events
    pub fn subscribe(&self) -> broadcast::Receiver<CdpEvent> {
        self.event_tx.subscribe()
    }

    /// Check if the connection is alive
    pub fn is_connected(&self) -> bool {
        !self.cancel.is_cancelled()
    }

    /// Get the WebSocket URL
    pub fn ws_url(&self) -> &str {
        &self.ws_url
    }

    /// Gracefully shutdown the connection
    pub fn shutdown(&self) {
        self.cancel.cancel();
    }
}

/// Represents an execution context (frame/iframe) within a page
#[derive(Debug, Clone, Serialize)]
pub struct ExecutionContext {
    pub frame_id: String,
    pub url: String,
    pub name: String,
}

impl ExecutionContext {
    /// Check if this frame might be the chat panel
    pub fn is_chat_frame(&self) -> bool {
        self.url.contains("chat")
            || self.url.contains("agent")
            || self.name.contains("chat")
            || self.name.contains("agent")
    }

    /// Check if this frame is a terminal
    pub fn is_terminal_frame(&self) -> bool {
        self.url.contains("terminal") || self.name.contains("terminal")
    }
}
