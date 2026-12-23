# Contributing to NavIto

Thanks for your interest in contributing to **NavIto**. Please keep changes focused, lightweight, and aligned with the core design principles below.

## Architecture & Stack

- **Core:** Rust (2024 Edition, MSRV `1.92+`).
- **Windowing & WebView:** `tao` + `wry` (WebView2 on Windows, WebKitGTK on Linux).
- **Local Storage:** `rusqlite` with `bundled` SQLite and `FTS5`.
- **UI Layer (`assets/`):** Pure vanilla HTML5, CSS3, and JavaScript served from memory via the custom `app://` protocol. Avoid frontend frameworks or bundlers.
- **Privacy First:** No telemetry, tracking SDKs, or unnecessary background services.

## Window Transparency & Security Guidelines

- Keep the main window frameless (`with_decorations(false)`) with real transparency support (`with_transparent(true)`).
- Keep `app://newtab` transparent for live wallpapers while rendering external `http://`/`https://` pages with an opaque surface by default.
- Preserve origin-isolated IPC validation in `src/security.rs` so privileged commands are accepted only from internal `app://` origins.
- Gate any disk-writing diagnostic logs behind `#[cfg(debug_assertions)]` so release builds never leave debug files behind.

## Code Style & Verification

- Keep code modular and clean; use brief section headers (`// --- Section ---`) rather than noisy inline comments.
- Prior to opening a pull request, run:

```bash
cargo fmt --check
cargo clippy --all-targets
cargo test
```
