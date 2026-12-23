<div align="center">
  <img src="assets/icon.png" alt="NavIto Logo" width="84" />
  <h1>NavIto Browser</h1>
  <p><strong>A lightweight, privacy-focused desktop web browser built with Rust, WebView2/WebKit, and Win32 native integration.</strong></p>

  <p>
    <a href="README.es.md">🇪🇸 Leer en Español</a> •
    <a href="#key-features">Features</a> •
    <a href="#technical-challenges-solved">Engineering Highlights</a> •
    <a href="#building-from-source">Build</a>
  </p>

  <p>
    <img src="https://img.shields.io/badge/Status-Alpha%20%28v0.1.5%29-yellow" alt="Status: Alpha" />
    <img src="https://img.shields.io/badge/Rust-2024%20Edition-orange?logo=rust" alt="Rust" />
    <img src="https://img.shields.io/badge/Platform-Windows%2011%20%7C%20Linux-blue" alt="Platform" />
    <img src="https://img.shields.io/badge/License-MIT-green" alt="License" />
  </p>
</div>

---

<!-- Reemplaza esta línea con un GIF o captura real de NavIto (ej: assets/demo.gif) -->
<!-- ![NavIto Demo](assets/demo.gif) -->

## Overview

**NavIto** is a custom desktop browser engineered in **Rust** (`tao` + `wry`) with a zero-framework vanilla HTML/CSS/JS chrome UI. It combines native OS performance, transparent frameless aesthetics, Hyprland-inspired BSP tab tiling, and a hardened security layer designed for everyday browsing and self-hosted local networks.

## Project Status

> **Early Alpha (`v0.1.5`) — Active Development & Testing**
>
> NavIto is an early-stage, experimental browser currently under active testing. Core features compile and pass automated unit tests, and primary development/testing takes place on **Windows 11**. Some workflows—such as edge cases in multi-monitor tiling, hardware acceleration, extension/CRX loading, and **Linux (WebKitGTK)** support—have not been exhaustively tested yet. Expect rough edges and breaking changes as development continues.

## Key Features

- **Hyprland-Style BSP Tiling & Chrome Tab Docking:** Drag tabs onto viewport edges to split panes dynamically with configurable gaps, or drag them outside the window to detach and re-dock across multiple monitors.
- **Hardened Security & Privacy:**
  - **Origin-Isolated IPC:** Privileged commands (password vault, downloads, settings, security exceptions) are strictly restricted to internal `app://` origins; external web pages are silently blocked from invoking them.
  - **Anti-Local Network Scan (Anti-Ping):** Blocks public websites from probing `localhost` or private LAN ranges (`127.0.0.0/8`, `10.0.0.0/8`, `192.168.0.0/16`, etc.).
  - **HTTPS-Only & Controlled Exceptions:** Automatically upgrades external `http://` traffic and intercepts self-signed TLS certificates with an explicit warning page (`app://unsafe-warning`) supporting session-only or SQLite-persisted trust for self-hosted servers.
  - **WebRTC IP Leak Protection & Built-in Adblock:** Powered by `adblock-rust` with cosmetic filtering, phishing/malware lists, and WebRTC public-interface enforcement.
- **Zero-AI Privacy + Optional Local MCP Server:**
  - **Zero built-in AI or telemetry:** Passes Chromium/WebView2 hardening flags (`OptimizationHints`, `OptimizationGuideModelDownloading`, `--disable-background-networking`, `--no-pings`) with no embedded AI SDKs.
  - **Optional local MCP (`127.0.0.1:47891`):** Off by default. Connects your own external AI agents (Claude Desktop, Cursor, LM Studio) over JSON-RPC 2.0 with Bearer token auth, `Origin`/`Sec-Fetch-Site` CSRF blocking, read-only default mode (`navito_click`/`navito_type` gated), and a top-bar kill switch.
- **Chrome-Style Integrated Auto-Updater:**
  - Automatic background checks via **GitHub Releases**.
  - Silent download with **SHA-256 cryptographic verification** (`SHA256SUMS.txt`) before applying any binary.
  - Seamless **in-place updates** without uninstalling, preserving your profile, passwords, and bookmarks in `~/.navito/`.
  - Built-in notification banner with top-bar quick pill and manual controls in `app://settings`.
- **Encrypted Password Vault:** Local credential storage encrypted with **AES-GCM** and OS-native secret management (`keyring`).
- **Native Desktop Integration:**
  - Single-instance enforcement via Windows Named Pipes / Unix sockets.
  - Frameless translucent UI with DWM integration (`PerMonitorV2` DPI awareness).
  - Direct integration with external file managers (e.g., **Arke**) for the download manager.
  - Session persistence, bookmarks, per-domain zoom, tab hibernation, and resource monitor backed by **SQLite** (`rusqlite`).

## Tech Stack

| Layer | Technologies |
| :--- | :--- |
| **Core & Windowing** | Rust (2024 Edition), `tao`, `wry`, Win32 API (`windows`, `webview2-com`) |
| **UI Layer** | Vanilla HTML5, CSS3, JavaScript served via custom `app://` protocol |
| **Storage & Security** | SQLite (`rusqlite`), `aes-gcm`, `keyring`, `adblock-rust` |
| **Packaging** | `winresource`, `cargo-packager` (NSIS / WiX / DEB / AppImage) |

## Technical Challenges Solved

1. **Multi-Monitor Geometry & DWM Composition on Windows 11:** Resolved cross-monitor hit-testing drift and opaque gray DWM fallback artifacts by embedding a `PerMonitorV2` manifest, bypassing `wry::set_bounds` in favor of direct `ICoreWebView2Controller::SetBounds` with `COREWEBVIEW2_BOUNDS_MODE_USE_RAW_PIXELS`, and clearing alpha explicitly in `WM_ERASEBKGND`.
2. **Native Window Drag & Re-Docking:** Overcame Windows' modal `WM_ENTERSIZEMOVE` loop blocking JS `pointerup` events by subclassing each `HWND` (`SetWindowSubclass`) to intercept `WM_EXITSIZEMOVE` and compute physical cursor hit-testing across open windows.
3. **IPC Privilege Separation:** Designed a strict origin-verification boundary in Rust so untrusted web content cannot trigger privileged host operations even if a page attempts to call `window.ipc.postMessage`.

## Building from Source

### Prerequisites
- [Rust](https://www.rust-lang.org/tools/install) `1.92+`
- **Windows:** Microsoft Edge WebView2 Runtime (pre-installed on Windows 11)
- **Linux:** WebKitGTK (`libwebkit2gtk-4.1-dev`, `libgtk-3-dev`)

### Run & Build
```bash
# Clone the repository
git clone https://github.com/NelHsitoJobs/NavIto.git
cd NavIto

# Run in release mode (recommended)
cargo run --release

# Run unit tests
cargo test
```

## External AI Agents (Optional Local MCP)

Enable the local MCP server in **Settings → Security**, copy the generated JSON snippet (includes your Bearer token), and paste it into your MCP client:

```json
{
  "mcpServers": {
    "navito": {
      "command": "navito",
      "args": ["--mcp"],
      "env": {
        "NAVITO_MCP_ENDPOINT": "http://127.0.0.1:47891/mcp",
        "NAVITO_MCP_TOKEN": "<generated-in-settings>"
      }
    }
  }
}
```

## License

This project is licensed under the [MIT License](LICENSE).
