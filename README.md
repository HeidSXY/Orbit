<p align="center">
  <h1 align="center">🪐 Orbit</h1>
  <p align="center"><strong>Remote control companion for AI coding IDEs</strong></p>
  <p align="center">
    Monitor AI agent activity, review responses, and send commands — from your phone.
  </p>
</p>

<p align="center">
  <a href="#quick-start">Quick Start</a> •
  <a href="#architecture">Architecture</a> •
  <a href="#api-reference">API Reference</a> •
  <a href="#contributing">Contributing</a>
</p>

---

## What is Orbit?

Orbit is a lightweight bridge server that connects to AI coding IDEs (like [Antigravity](https://antigravity.dev)) via **Chrome DevTools Protocol (CDP)** and exposes a real-time mobile-friendly interface. It lets you:

- 📱 **Monitor AI agent status** — See when the AI is thinking, working, or needs your input
- 💬 **Read AI responses** — View formatted code, tool calls, and prose on your phone
- ⚡ **Take actions remotely** — Accept, reject, stop, or send messages without touching your laptop
- 📜 **Conversation history** — Persistent SQLite storage of all AI interactions

### Why?

When an AI coding agent is running a long task, you shouldn't have to sit at your desk watching it. Orbit lets you walk away and check progress from your phone — like a mission control dashboard for your AI pair programmer.

## Quick Start

### Prerequisites

- **Rust** 1.75+ (`curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh`)
- An AI coding IDE with CDP remote debugging enabled (port 9000)

### Build & Run

```bash
# Clone the repository
git clone https://github.com/AntiBridge/orbit.git
cd orbit

# Build
cargo build --release

# Run (will auto-open browser)
./target/release/orbit
```

### Connect

1. Start your AI IDE with remote debugging enabled:
   ```bash
   # Example: start with CDP on port 9000
   your-ide --remote-debugging-port=9000
   ```
2. Run Orbit — it will scan for IDE windows automatically
3. Open `http://localhost:9100` on your phone (same WiFi network)
4. Select the workspace window to connect

### CLI Options

```
🪐 Orbit — Antigravity remote control

Usage: orbit [OPTIONS]

Options:
  -p, --port <PORT>          Web server port [default: 9100]
      --cdp-host <HOST>      CDP host [default: 127.0.0.1]
      --cdp-port <PORT>      CDP remote debugging port [default: 9000]
      --no-open              Don't auto-open browser
  -h, --help                 Print help
  -V, --version              Print version
```

## Architecture

```
┌──────────────────────────────────────────────────────┐
│                    AI Coding IDE                      │
│              (Antigravity / VS Code / etc.)           │
│                                                      │
│  ┌─────────────┐  CDP WebSocket   ┌───────────────┐  │
│  │  Agent Chat  │◄────────────────│               │  │
│  │  Panel       │                 │               │  │
│  └─────────────┘                  │  Orbit Server │  │
│  ┌─────────────┐  JS Injection    │  (Rust/Axum)  │  │
│  │  Tool Calls  │◄────────────────│               │  │
│  │  Code Diffs  │                 │    :9100      │  │
│  └─────────────┘                  └───────┬───────┘  │
└──────────────────────────────────────────┼──────────┘
                                           │
                              HTTP REST + WebSocket
                                           │
                    ┌──────────────────────┼──────────────┐
                    │                      │              │
               ┌────▼────┐          ┌─────▼─────┐  ┌─────▼─────┐
               │ 📱 Phone │          │ 💻 Browser │  │ 🤖 Script │
               │ (PWA)   │          │   Client  │  │  (curl)   │
               └─────────┘          └───────────┘  └───────────┘
```

### Project Structure

```
orbit/
├── crates/
│   ├── orbit-core/          # CDP engine + DOM extraction logic
│   │   └── src/
│   │       ├── cdp/         # WebSocket CDP client, target discovery
│   │       └── engine/      # State detection, chat extraction, actions
│   └── orbit-server/        # HTTP/WebSocket server (Axum)
│       └── src/
│           ├── api/         # REST endpoints (connect, chat, actions)
│           ├── store.rs     # SQLite persistence layer
│           ├── poller.rs    # Background state polling loop
│           └── ws.rs        # WebSocket client hub
├── client/                  # Embedded web frontend (PWA)
│   ├── index.html
│   ├── css/                 # Design tokens + component styles
│   └── js/                  # Single-page app logic
└── Cargo.toml               # Workspace configuration
```

### Tech Stack

| Layer | Technology |
|-------|-----------|
| Backend | Rust, Tokio, Axum |
| CDP Client | tokio-tungstenite |
| Database | SQLite (rusqlite, WAL mode) |
| Frontend | Vanilla HTML/CSS/JS, PWA |
| Auth | Bearer token (auto-generated) |

## API Reference

All API endpoints require authentication via `Authorization: Bearer <token>` header or `?token=<token>` query parameter.

### Connection

| Method | Endpoint | Description |
|--------|----------|-------------|
| `GET` | `/api/health` | Health check (no auth required) |
| `GET` | `/api/windows` | List detected IDE windows |
| `POST` | `/api/connect` | Connect to a window (`{"target_id": "..."}`) |
| `POST` | `/api/disconnect` | Disconnect from current window |
| `GET` | `/api/state` | Get connection state |

### Chat & Content

| Method | Endpoint | Description |
|--------|----------|-------------|
| `GET` | `/api/chat` | Get latest AI response (HTML + text) |
| `POST` | `/api/chat` | Send a message (`{"text": "..."}`) |
| `GET` | `/api/status` | Get agent phase (idle/working/needs_action) |
| `GET` | `/api/artifact?title=...` | Read an artifact file by title |

### Actions

| Method | Endpoint | Description |
|--------|----------|-------------|
| `POST` | `/api/accept` | Accept current AI suggestion |
| `POST` | `/api/reject` | Reject current AI suggestion |
| `POST` | `/api/stop` | Stop AI generation |

### WebSocket

Connect to `ws://localhost:9100/ws?token=<token>` to receive real-time events:

```json
{"type": "state_update", "data": {"phase": "working", "model": "Claude 4", "status_text": "AI is working..."}}
{"type": "completed_response", "data": {"html": "...", "text_preview": "...", "source": "notify"}}
{"type": "connection", "data": {"status": "connected", "project": "my-project"}}
{"type": "history", "data": {"turns": [...], "session_id": "abc123"}}
```

## How It Works

Orbit uses the **Chrome DevTools Protocol** to observe and interact with AI coding IDEs:

1. **Target Discovery** — Scans CDP endpoint for IDE workbench pages
2. **State Detection** — Injects minimal JS to detect Stop/Accept buttons → determines agent phase
3. **Content Extraction** — Extracts AI responses from the DOM, converting tool calls into structured cards
4. **Real-time Push** — Broadcasts state changes and content updates via WebSocket to all connected clients
5. **Persistence** — Stores conversation turns in SQLite for history replay

The extraction engine has two modes:
- **Notify path** — High-quality extraction from `.notify-user-container` elements (idle phase)
- **Tailwind fallback** — Structured extraction from Tailwind CSS-based DOM (working phase, live updates)

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for development setup and guidelines.

## License

[MIT](LICENSE) © Orbit Contributors
