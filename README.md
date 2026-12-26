<div align="center">

# NavIto Browser

**A lightweight, privacy-focused desktop web browser engineered in Rust, WebView2, and Win32.**  
Combining low memory overhead, Hyprland-inspired BSP tiling, and a tactile *Dark Frosted* interface.

[![Latest Release](https://img.shields.io/github/v/release/NelHsitoJobs/NavIto?style=flat-square&color=e11d48)](https://github.com/NelHsitoJobs/NavIto/releases/latest)
[![Built with Rust](https://img.shields.io/badge/Rust-1.80+-orange?style=flat-square&logo=rust)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/Platform-Windows%2011%20x64-0078D4?style=flat-square&logo=windows)](https://github.com/NelHsitoJobs/NavIto/releases)
[![Engine](https://img.shields.io/badge/Engine-WebView2%20Evergreen-4f46e5?style=flat-square)](#architecture)
[![Support on Ko-fi](https://img.shields.io/badge/Ko--fi-Support%20Me-FF5E5B?style=flat-square&logo=ko-fi&logoColor=white)](https://ko-fi.com/nelhsito)





<br />

<img src="docs/media/tiling_hero.png" alt="NavIto Browser BSP Tiling Workspace" width="92%" />

</div>

---

## Live Demo (v0.2.3)

https://github.com/user-attachments/assets/8564cc55-ba59-4eec-a609-d47adbc1e826

---

## Key Features

### Visual System ("Dark Frosted Tactile")
- **Unified Design Tokens (`tokens.css`):** Consistent specular `1px` glass borders, dynamic `--accent` focus rings, tactile toggles, and instant switching between **Frosted Glass** (Windows DWM Acrylic) and **Solid Dark** modes.
- **Equal-Width Tabs & Clean Chrome:** Symmetrical tab distribution (`flex: 1 1 0`) with clean ellipsis truncation and minimal floating popovers for **Downloads** and **Adblock Shield**.
- **Live Internationalization (i18n):** English-first UI with instant live switching between **English** and **Español** across chrome, popovers, and internal pages without restarting.

### Hyprland-Inspired BSP Tiling
- **Zero-Overhead Split Panes:** Divide tabs horizontally or vertically with automatic same-axis ratio rebalancing (`1/N`).
- **Direct Micro-Header Gestures (`24px`):** Drag any tiled pane by its micro-header to **untile** back to the tab bar, **swap** with another pane, **re-split** on edges, or **detach** into an independent floating window.
- **Active Focus Sync:** Active panes highlight with a `1.5px` accent glow and sync seamlessly with the global Omnibox.

### Memory & Process Optimization
- **Single Shared `WebContext`:** All tabs, detached windows, and internal views share one WebView2 profile (`~/.navito/webview2_profile`).
- **Lazy & Suspended Tabs:** Background tabs defer WebView instantiation until focused; hidden non-tiled tabs leverage native `ICoreWebView2_3::TrySuspend` on Windows.
- **Win32 Job Object Management:** Clean process-tree lifecycle (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`) ensuring zero orphaned background processes on exit.
- **Atomic Auto-Updater:** Fetches GitHub Releases, verifies `SHA256SUMS.txt`, and performs safe in-place binary replacement with diagnostic logging.

---

## Roadmap

### `v0.2.x` — Daily Browsing, Performance & Power-User Core
- [x] **v0.2.1** — *Dark Frosted Tactile* redesign, DWM Acrylic backdrop, equal-width tabs, BSP rebalancing, and live EN/ES i18n.
- [ ] **v0.2.2** — Daily browsing & OAuth: per-domain Adblock whitelist & YouTube player resilience, SPA URL sync (`SourceChanged`), focus recovery, native WebView2 favicons (`ICoreWebView2_15`), clean tab titles, OAuth pop-out windows preserving `window.opener`, and clean URL copy (`Ctrl + Shift + C` tracking stripper).
- [ ] **v0.2.3** — Win32 & system performance: *Pure Transparent* mode (Wallpaper Engine `WorkerW`) separated from *Frosted Acrylic*, internal Task Manager (`Shift + Esc`) via Job Objects, 1-click *Gaming/Eco Mode*, and smart tab auto-hibernation (`MemoryUsageTargetLevel::Low` + `TrySuspend`).
- [ ] **v0.2.4** — Migration & chrome polish: Chrome/Edge importers (Windows DPAPI-encrypted `.csv` passwords & `.html` bookmarks), vertical main menu, dedicated Extensions & **Reader Mode** toolbar buttons, native drag-and-drop from Downloads (`CF_HDROP`), and compact top-left floating permission/notification cards.
- [x] **v0.2.5** — Power-user & tiling workflow: Command Palette (`Ctrl + K`), *Peek / Glance* (`Shift + Click` floating link preview), built-in screenshot tool (`Ctrl + Shift + S`), and 1-click BSP Workspace Snapshots.
- [x] **v0.2.6** — Local profile & Google Drive sync (optional `option_env!` build-time OAuth + collapsible custom credentials), Windows Hello vault verification, direct CSV password import in **Settings → Passwords**, and per-user MSI installer (`%LOCALAPPDATA%\NavIto`, zero UAC).
- [x] **v0.2.7** — Portability, vault editing, auto-sync, local site control & Brave-style Adblock (Blocks 7A + 7B + 7C): Windows Hello-gated RFC 4180 CSV password export, in-place encrypted credential editing & vault cleanup (invalid/duplicates), Netscape `bookmarks.html` import/export (10 MB limit, `http/https` only), silent debounced Google Drive auto-sync, private local full-text history search (**SQLite FTS5** `history_content_fts` with safe snippets & sensitive URL exclusions), per-domain **Sticky Notes** scratchpad (`Alt+N` + auto-save), per-site **Visual Scriptlets** (*Hide YouTube Shorts*, *Force Dark Mode*, *Clean / Focus Mode*, sanitized Custom CSS applied live), **3-layer `adblock-rust` Shield** (neutral `200 OK` `$redirect` responses for scripts/XHR/images, **Standard** vs **Aggressive** blocking modes, cosmetic `<style id="navito-adblock-cosmetic">` + YouTube anti-adblock scriptlet, per-domain whitelist, 7-day background list auto-refresh with manual update button in **Settings → Security**), and quick **Site Control** shortcut (`Alt+S`).
- [ ] **v0.2.8** — Selective local MCP per-pane privacy toggles, vertical tabs polish, and workspace ergonomics.
- [ ] **v0.2.9** — Stabilization & performance tuning ahead of `v0.3.0`.

### `v0.3.0` — Modular Bento Dashboard
- [ ] **v0.3.0** — *Minimal* vs *Bento Dashboard* toggle in `app://newtab`, customizable CSS Grid widgets (privacy-first RSS reader, SQLite tasks/notes, live Job Object metrics), iOS-style notification stack, and floating workspace dock linked to BSP Snapshots.

## Interface Gallery

| New Tab & Quick Access | Live Theme & Layout Settings |
| :---: | :---: |
| <img src="docs/media/newtab.png" alt="NavIto New Tab" width="100%" /> | <img src="docs/media/settings.png" alt="NavIto Settings" width="100%" /> |

---

## Installation

### Prebuilt Binary (Windows x64)
1. Download `navito-windows-x64.zip` from the [**Latest Release**](https://github.com/NelHsitoJobs/NavIto/releases/latest).
2. Extract `navito.exe` anywhere and run it (requires Microsoft Edge WebView2 Evergreen Runtime, preinstalled on Windows 11).
3. Future updates are handled automatically inside `app://settings`.

### Build from Source
Requires **Rust (stable)** and the **MSVC Build Tools** on Windows:

```powershell
git clone https://github.com/NelHsitoJobs/NavIto.git
cd NavIto
cargo run --release
