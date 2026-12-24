<div align="center">

# NavIto Browser

**A lightweight, privacy-focused desktop web browser engineered in Rust, WebView2, and Win32.**  
Combining low memory overhead, Hyprland-inspired BSP tiling, and a tactile *Dark Frosted* interface.

[![Latest Release](https://img.shields.io/github/v/release/NelHsitoJobs/NavIto?style=flat-square&color=e11d48)](https://github.com/NelHsitoJobs/NavIto/releases/latest)
[![Built with Rust](https://img.shields.io/badge/Rust-1.80+-orange?style=flat-square&logo=rust)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/Platform-Windows%2011%20x64-0078D4?style=flat-square&logo=windows)](https://github.com/NelHsitoJobs/NavIto/releases)
[![Engine](https://img.shields.io/badge/Engine-WebView2%20Evergreen-4f46e5?style=flat-square)](#architecture)

<br />

<img src="docs/media/tiling_hero.jpg" alt="NavIto Browser BSP Tiling Workspace" width="92%" />

</div>

---

## Live Demo (v0.2.1)

<!-- Reemplaza la línea de abajo con la URL https://github.com/user-attachments/assets/... que genera GitHub al arrastrar navito_v021_demo.mp4 -->
https://github.com/user-attachments/assets/PEGA-AQUI-TU-URL-DEL-MP4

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

## Interface Gallery

| New Tab & Quick Access | Live Theme & Layout Settings |
| :---: | :---: |
| <img src="docs/media/newtab.jpg" alt="NavIto New Tab" width="100%" /> | <img src="docs/media/settings.jpg" alt="NavIto Settings" width="100%" /> |

---

## Installation

### Prebuilt Binary (Windows x64)
1. Download `navito-windows-x64.zip` from the [**Latest Release**](https://github.com/NelHsitoJobs/NavIto/releases/latest).
2. Extract `navito.exe` anywhere and run it (requires Microsoft Edge WebView2 Evergreen Runtime, preinstalled on Windows 11).
3. Future updates are handled automatically inside `app://settings`.

### Build from Source
Requires **Rust (stable)** and the **MSVC Build Tools** on Windows:

```powershell
git clone [https://github.com/NelHsitoJobs/NavIto.git](https://github.com/NelHsitoJobs/NavIto.git)
cd NavIto
cargo run --release
