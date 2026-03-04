# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/), and this project adheres to [Semantic Versioning](https://semver.org/).

## [0.1.0] — 2026-03-04

### Added
- Core CDP engine with WebSocket connection management
- Target discovery and auto-detection of Antigravity workbench windows
- Agent state detection (idle / working / needs_action) via DOM inspection
- Chat extraction with dual-mode: Notify path (high-quality) and Tailwind fallback (live updates)
- Action dispatch: send messages, accept, reject, stop generation
- Background polling loop with content deduplication
- SQLite persistence for conversation sessions and turns
- Axum HTTP/WebSocket server with embedded frontend
- Token-based authentication (auto-generated, persistent)
- PWA web client with glassmorphism design
- Artifact viewer with markdown-to-HTML conversion
- Real-time WebSocket push for state updates and completed responses
- CORS restricted to localhost and local network origins
