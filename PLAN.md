# PLAN ACTIVO: v0.2.8 — Bloque 8B (Selective AI: MCP Fail-Closed + Agente Local Ollama / LM Studio)

> **Estado:** Aprobado para ejecución (`@arquitecto` → `@rust-coder` → `@auditor-rust`).
> **Versión objetivo:** `0.2.8` (Bloque 8C: Vertical Tabs + bump/release).
> **Filosofía:** 100% *opt-in*, local y *fail-closed*. Con IA Local y MCP desactivados (default), cero peticiones de red, cero puertos abiertos y cero impacto en RAM.

## 1. Alcance y Exclusiones
- **Archivos a tocar:**
  - `src/mcp.rs` (**existente**: auditar, completar y endurecer modelo *fail-closed* por panel BSP, token Bearer por sesión en `127.0.0.1` y revocación automática).
  - `src/local_ai.rs` (**nuevo**: cliente HTTP local para Ollama y LM Studio, detección de modelos y chat asíncrono sin bloquear el hilo UI).
  - `src/storage.rs` / `src/settings.rs` (persistir `ai_enabled`, `ai_provider`, `ai_endpoint`, `ai_model`, `mcp_enabled`, `mcp_port` — todos `false` por defecto).
  - `src/security.rs` (validación estricta de endpoints locales `127.0.0.1` / `localhost`, sanitización de contexto extraído y bloqueo absoluto en pestañas `InPrivate`).
  - `src/ipc.rs`, `src/main.rs`, `src/browser.rs` (búsquedas puntuales para atajos `Alt+A`, `Alt+I`, extracción controlada de texto/selección del panel activo y revocación MCP al cambiar de origen; NO leer `src/browser.rs` completo).
  - `assets/ui.html`, `assets/ui.css`, `assets/ui.js`, `assets/settings.html`, `assets/settings.css`, `assets/settings.js`, `assets/i18n.js` (conectar `btn-mcp-pill` existente, drawer/panel minimalista `Alt+I` dark/monochrome y sección **Settings → Local AI** EN/ES).
- **Prohibido tocar:** `handle_window_focused`, `detach_tab*`, `reattach_window_tab*`, `destroy_detached_window`, drag-and-drop entre ventanas, Vertical Tabs (Bloque 8C), DWM/Backdrop Win32 (`apply_window_backdrop`, `WM_NCCALCSIZE`, `WM_STYLECHANGING`), `src/passwords.rs`, `src/importer.rs`, `src/google_sync.rs`, `src/auth.rs`, `src/downloads.rs`, `src/screenshot.rs`, `src/adblock_engine.rs`, `src/os_integration.rs`, `src/updater.rs` y `wix/main.wxs`.
- **Regla estricta:** Prohibido `.unwrap()` o `.expect()` en código de producción.

## 2. Contratos Técnicos

### A. MCP Selectivo *Fail-Closed* por Panel BSP (`src/mcp.rs`, `Alt+A`)
1. **Seguridad y permisos:**
   - El servidor MCP solo arranca si `mcp_enabled == true` y escucha exclusivamente en `127.0.0.1:<mcp_port>` (default `3847`) con autenticación Bearer generada por sesión.
   - Ningún panel está autorizado por defecto. `Alt+A` (o clic en `btn-mcp-pill`) autoriza/revoca únicamente el panel BSP enfocado.
   - **Revocación automática obligatoria:** al cerrar la pestaña, al navegar a un origen/dominio distinto o si la ventana/pestaña es `InPrivate` (siempre bloqueada).
2. **Herramientas MCP (solo lectura de paneles autorizados):**
   - `list_authorized_panels`: ID, título y URL únicamente de paneles autorizados.
   - `get_panel_content`: texto visible limpio (con límite seguro de caracteres), excluyendo `input[type="password"]`, campos ocultos, cookies y `localStorage`.
   - `get_panel_selection`: texto seleccionado actualmente en el panel autorizado.

### B. Agente Local Ollama / LM Studio (`src/local_ai.rs`, `Alt+I`)
1. **Proveedores locales:**