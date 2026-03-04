# Contributing to Orbit

Thank you for your interest in contributing to Orbit! This guide will help you get started.

## Development Setup

### Prerequisites

- **Rust** 1.75+ — Install via [rustup](https://rustup.rs/)
- **An AI coding IDE** with CDP remote debugging enabled on port 9000

### Build from Source

```bash
git clone https://github.com/AntiBridge/orbit.git
cd orbit
cargo build
```

### Run in Development

```bash
# Start with debug logging
RUST_LOG=debug cargo run -- --no-open

# Or with a custom CDP port
cargo run -- --cdp-port 9222
```

### Run Tests

```bash
cargo test --workspace
```

### Check Code Quality

```bash
# Formatting
cargo fmt --all

# Lints
cargo clippy --workspace -- -D warnings
```

## Project Structure

- `crates/orbit-core/` — CDP engine, DOM extraction, action dispatch
- `crates/orbit-server/` — Axum HTTP/WebSocket server, SQLite store, background poller
- `client/` — Embedded web frontend (vanilla HTML/CSS/JS)

## Commit Convention

We use [Conventional Commits](https://www.conventionalcommits.org/):

```
feat: add screenshot endpoint
fix: prevent duplicate content cards
docs: update API reference
chore: bump dependencies
```

## Pull Request Process

1. Fork the repository
2. Create a feature branch (`git checkout -b feat/my-feature`)
3. Make your changes with tests where applicable
4. Ensure `cargo fmt`, `cargo clippy`, and `cargo test` pass
5. Submit a PR with a clear description of the change

## Reporting Issues

Please use the GitHub issue templates:
- **Bug Report** — For unexpected behavior or crashes
- **Feature Request** — For new functionality ideas

## Code Style

- Follow standard `rustfmt` formatting
- Use `tracing` for logging (not `println!`)
- Prefer `thiserror` for error types
- Keep public API surfaces documented with `///` doc comments

## License

By contributing, you agree that your contributions will be licensed under the [MIT License](LICENSE).
