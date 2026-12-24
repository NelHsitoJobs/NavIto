\# NavIto Browser — Engineering \& Design Constitution (STRICT)



All AI agents and contributors MUST follow every rule in this file without exception. If a requested feature conflicts with these rules, prioritize stability, performance, and clarity—never take shortcuts.



\---



\## 1. Real Repository Map (Do Not Hallucinate Paths)

\- \*\*Core:\*\* Rust (`wry` / `tao`), Windows WebView2 (Evergreen), SQLite (`src/settings.rs`), GitHub Releases updater (`src/updater.rs`), IPC (`src/ipc.rs`), window/tab/tiling engine (`src/browser.rs`, `src/tabs.rs`).

\- \*\*Frontend (`assets/`):\*\*

&#x20; - `assets/tokens.css` — Single source of truth for all visual tokens.

&#x20; - `assets/i18n.js` — Single source of truth for all UI strings (`en` default, `es` secondary).

&#x20; - `assets/ui.html` / `ui.css` / `ui.js` — Top chrome bar, tabs, omnibox, tiling overlay/micro-headers.

&#x20; - `assets/addons\_panel.html` — Unified popover panel for Addons, Adblock Shield, and Downloads (DO NOT look for or create `assets/addons.html`).

&#x20; - `assets/newtab.html` — New Tab + 4-step Onboarding modal.

&#x20; - `assets/settings.html` — Settings \& About/Updater UI.

\- \*\*No bloat:\*\* Do NOT add new crates to `Cargo.toml` if existing dependencies or native Win32 APIs already solve the problem.



\---



\## 2. Code Hygiene \& Zero Silent Failures

\- \*\*Clean code only:\*\* NO inline comments explaining obvious logic. Use brief section headers only (`// --- Section ---`).

\- \*\*No silent error swallowing:\*\* NEVER discard critical errors with `let \_ = ...` or `.ok()` in startup, SQLite migrations, IPC, tab creation, or the auto-updater. Log diagnostics and surface actionable error states to the UI (`HostEvent::UpdateStatus`, etc.).

\- \*\*Replace, never patch over dead code:\*\* When refactoring CSS or JS, remove obsolete rules and unused handlers instead of stacking overrides.

\- \*\*No mock/sandbox leaks:\*\* Never leave temporary test files (`design\_reference.html`), mock data, or sandbox controls in production assets.



\---



\## 3. Startup Safety \& Zero-Freeze Mandate

\- \*\*Active tab on Frame 1:\*\* The initial active tab at startup MUST instantiate its WebView immediately and receive valid `set\_bounds`. NEVER defer (lazy) or suspend (`TrySuspend`) the active tab on launch.

\- \*\*Idempotent SQLite Migrations:\*\* Every schema change in `BrowserSettings` MUST use safe, idempotent `ALTER TABLE ... ADD COLUMN` migrations with valid defaults so older profiles (e.g., `v0.1.7`) upgrade cleanly without panicking or freezing.

\- \*\*Non-fatal Win32 Job Object:\*\* `SetCurrentProcessExplicitAppUserModelID("NelHsitoJobs.NavIto")` and `CreateJobObjectW` (`JOB\_OBJECT\_LIMIT\_KILL\_ON\_JOB\_CLOSE`) MUST handle nested-job errors gracefully without aborting startup.

\- \*\*Z-Order \& Clickability:\*\*

&#x20; - Every interactive button, pill, banner, and input in `chrome\_ui` MUST declare `-webkit-app-region: no-drag; pointer-events: auto;`.

&#x20; - Hidden modals (e.g., Onboarding when `onboarding\_completed == true`), popovers, and tiling overlays MUST have `display: none` or `pointer-events: none` so they can NEVER block user clicks.



\---



\## 4. Memory, WebView \& Process Optimization

\- \*\*Single `WebContext`:\*\* Every WebView (UI, tabs, detached windows, popovers) MUST share one `wry::WebContext` pointing to `\~/.navito/webview2\_profile`.

\- \*\*Zero Extra WebViews:\*\* Tiling micro-headers, focus borders, and Onboarding MUST render inside existing surfaces. Popovers (`addons\_panel.html`) load on-demand and reuse their host.

\- \*\*Lazy \& Suspended Tabs:\*\* Background tabs (`Ctrl+Click` / middle-click) and crash-restored inactive tabs defer WebView creation until focused. Hidden non-tiled tabs use `ICoreWebView2\_3::TrySuspend` on Windows and `Resume` on focus.

\- \*\*Evergreen WebView2 Integrity:\*\* Never bundle or rename `msedgewebview2.exe`; keep the signed Evergreen runtime intact (required for PlayReady DRM).



\---



\## 5. Visual System ("Dark Frosted Tactile") \& UX Rules

\- \*\*Tokens First:\*\* All colors, opacities, radii, borders, and shadows MUST come from `assets/tokens.css`. Never hardcode random hex colors in component CSS.

\- \*\*WebView2 GPU Rule:\*\* Apply `backdrop-filter: var(--glass-blur)` ONLY to the outer container of a popover or modal—NEVER nest `backdrop-filter` on child rows, cards, or buttons.

\- \*\*Dual Mode Fidelity:\*\* Both `transparent\_mode: true` (Frosted Glass, minimum 76–82% surface opacity for legibility) and `transparent\_mode: false` (`body.solid-mode` opaque dark) must remain clean and high-contrast.

\- \*\*Equal-Width Tabs:\*\* Top bar tabs MUST share uniform width (`flex: 1 1 0; min-width: 72px; max-width: 240px;`) with ellipsis truncation.

\- \*\*Tiling BSP UX (`panes.len() > 1`):\*\*

&#x20; - Active pane gets a `1.5px` `--accent` border with subtle glow and syncs the global Omnibox.

&#x20; - Each tiled pane reserves `24px` at top for a micro-header with drag handle (drag up to tab bar = untile, drag onto pane center = swap, drag onto edge = re-split, drag outside window = detach) plus 1-click Untile/Detach/Close buttons.

&#x20; - Same-axis splits auto-rebalance ratios evenly (`1/N`).

\- \*\*Popovers (Downloads \& Adblock):\*\* Toggling one popover automatically closes any other open popover. All popovers close on outside click or `Escape`, and never throw JS errors on empty/null lists.



\---



\## 6. English-First Internationalization (i18n) Law

\- \*\*Default language is ALWAYS English (`en`).\*\* Spanish (`es`) is secondary.

\- \*\*Zero hardcoded Spanish:\*\* NO visible Spanish strings may exist anywhere in `src/` or `assets/` outside the `es` dictionary in `assets/i18n.js`.

\- \*\*Full coverage:\*\* Static text (`data-i18n`), dynamic JS elements (micro-headers, status messages, empty states), tooltips (`data-i18n-title`), `aria-label`, and `placeholder` MUST resolve through `assets/i18n.js`.

\- \*\*Live switching:\*\* Changing `language`, `theme\_accent`, or `transparent\_mode` MUST update `chrome\_ui`, popovers, and all open internal pages immediately without restarting.



\---



\## 7. Auto-Updater \& IPC Reliability

\- \*\*No lost startup events:\*\* Cache `last\_update\_status` in `BrowserApp` and re-emit whenever `chrome\_ui` or `app://settings` signals ready.

\- \*\*Robust GitHub Releases parsing:\*\* Query `https://api.github.com/repos/NelHsitoJobs/NavIto/releases/latest` with `User-Agent: NavIto-Updater`, allow nullable `body`, match `navito-windows-x64.zip` and `SHA256SUMS.txt` case-insensitively, and verify SHA-256 before staging.

\- \*\*Safe atomic swap:\*\* Extract the first `.exe` regardless of casing/subfolders, support UAC elevation (`ShellExecuteW` `"runas"`) on protected paths, launch with `--post-update-wait` to avoid Named Pipe (`\\\\.\\pipe\\navito\_browser\_ipc`) collisions, and log every step to `\~/.navito/updater.log`.



\---



\## 8. Mandatory Verification Gate (Definition of Done)

Before declaring ANY task complete, you MUST:

1\. Run `cargo fmt`, `cargo test`, and `cargo check --release` with \*\*0 errors\*\* and \*\*0 new warnings\*\*.

2\. Verify no hardcoded Spanish strings leaked outside `assets/i18n.js` (`es`).

3\. Confirm no regressions in: startup clickability, equal-width tabs, popover toggling (`addons\_panel.html`), live theme/language switching, and single `WebContext` usage.

4\. Report concisely what changed and which checks passed.


\---

## 9. Versioning & Release Discipline (SemVer — STRICT)
- **Strict SemVer (`MAJOR.MINOR.PATCH`):**
  - Increment `PATCH` (`0.2.0` -> `0.2.1` -> `0.2.2`) for bug fixes, UI/CSS polish, UX refinements, i18n fixes, and performance optimizations.
  - Increment `MINOR` (`0.2.x` -> `0.3.0`) only when introducing major new user-facing capabilities.
  - Never overwrite or reuse an already-published version number; every new build intended for release MUST increment `version` in `Cargo.toml`.
- **Single Version Source:** `Cargo.toml` (`[package].version`) is the source of truth and MUST match the GitHub Release tag (`vX.Y.Z`) and the About version shown in `app://settings`.
- **Clean Release Tree:** Before committing or tagging a release, remove all temporary reference/sandbox files (e.g., `design_reference.html`), ensure `git status` is clean, and regenerate both `navito-windows-x64.zip` and `SHA256SUMS.txt` from the newly bumped `--release` build.
