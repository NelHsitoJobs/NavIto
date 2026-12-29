# PLAN ACTIVO: v0.2.8 — Bloque 8C (Vertical Tabs + Release v0.2.8)

> **Estado:** Aprobado para ejecución (`@arquitecto` → `@rust-coder` → `@auditor-rust`).
> **Versión objetivo:** `0.2.8` (cierre de versión y bump en `Cargo.toml`).
> **Diseño:** Minimalista, dark-mode, tipografía limpia estilo suizo y cero clutter visual.

## 1. Alcance y Exclusiones
- **Archivos a tocar:**
  - `src/settings.rs` / `src/storage.rs` (persistir `vertical_tabs: bool` [default `false`] y `vertical_tabs_collapsed: bool` [default `false`]).
  - `src/ipc.rs` / `src/shortcuts.rs` (comandos `ToggleVerticalTabs` / `ToggleVerticalTabsCollapsed` y atajo opcional `Alt+V` o botón directo en la barra superior).
  - `src/browser.rs` (búsquedas puntuales en `content_area_physical`, `reconcile_window_geometry`, `dock_hit_for_window` y `broadcast_settings`; NO leer `src/browser.rs` completo).
  - `assets/ui.html`, `assets/ui.css`, `assets/ui.js` (rail vertical izquierdo colapsable, pestañas fijadas compactas arriba, scroll vertical suave, drag-and-drop en eje Y cuando `vertical_tabs == true`).
  - `assets/settings.html`, `assets/settings.js`, `assets/i18n.js` (toggle **Vertical Tabs / Pestañas Verticales** en Settings → Appearance / Apariencia EN/ES).
  - `Cargo.toml` (bump de versión `0.2.7` → `0.2.8`).
- **Prohibido tocar:** `handle_window_focused`, `destroy_detached_window`, lógica de `BeginNativeDrag` / `reattach_window_tab*` (el fix de 8A), DWM/Backdrop Win32 (`apply_window_backdrop`, `WM_NCCALCSIZE`, `WM_STYLECHANGING`), `src/local_ai.rs`, `src/mcp.rs`, `src/passwords.rs`, `src/importer.rs`, `src/google_sync.rs`, `src/auth.rs`, `src/downloads.rs`, `src/screenshot.rs`, `src/adblock_engine.rs`, `src/os_integration.rs`, `src/updater.rs` y `wix/main.wxs`.
- **Regla estricta:** Prohibido `.unwrap()` o `.expect()` en código de producción.

## 2. Contratos Técnicos

### A. Geometría y Convivencia (`src/settings.rs`, `src/browser.rs`)
1. **Cálculo de `content_area`:**
   - Cuando `vertical_tabs == false`: comportamiento idéntico al actual (barra horizontal arriba).
   - Cuando `vertical_tabs == true`:
     - La barra superior se compacta a una sola fila (controles de navegación + omnibox + botones de ventana).
     - Se reserva un rail izquierdo de **`220px` lógicos** (expandido) o **`52px` lógicos** (colapsado), escalado por DPI.
     - `content_area.x` arranca en `sidebar_width_phys` y `content_area.width` resta `sidebar_width_phys` (y además sigue restando el ancho del drawer `Alt+I` si `ai_drawer_open == true`, garantizando un mínimo seguro de `320px` para el contenido).
   - `chrome_ui` cubre la ventana completa detrás de los WebViews de contenido para que tanto el rail izquierdo como el drawer derecho queden 100% visibles y clickeables.
2. **Ventanas desacopladas (`DetachedWindow`):**
   - Heredan el mismo `vertical_tabs` y recalibra su geometría al alternar el setting en caliente (`reconcile_window_geometry` en principal y detached).

### B. UI Minimalista y Drag-and-Drop Vertical (`assets/ui.*`)
1. **Estructura del rail izquierdo:**
   - Contenedor `#vertical-tab-rail` visible solo cuando `body.vertical-tabs` está activo.
   - Cabecera minimalista del rail con botón **Colapsar/Expandir** y botón **Nueva pestaña (`+`)**.
   - Lista vertical de pestañas con favicon, título truncado limpio, indicador de audio/mute y botón `×` al hacer hover. En modo colapsado (`52px`), muestra solo favicons centrados con tooltip nativo del título.
   - Pestañas `pinned` en fila compacta en la parte superior del rail.
2. **Reordenamiento y arrastre (`assets/ui.js`):**
   - En `computeDropTarget`: cuando `vertical_tabs == true`, calcular inserción `before`/`after` usando `clientY` (mitad superior/inferior de cada ítem) en lugar de `clientX`, y mostrar indicador horizontal sutil (`drop-before` / `drop-after`).
   - El *tear-off* a nueva ventana se dispara al arrastrar fuera del límite horizontal del rail hacia afuera de la ventana.

### C. Settings y Release (`assets/settings.*`, `assets/i18n.js`, `Cargo.toml`)
- Toggle **Vertical Tabs** y **Start collapsed** en Settings (EN/ES), con efecto inmediato sin reiniciar.
- Actualizar `version = "0.2.8"` en `Cargo.toml`.

## 3. Tareas Atómicas
- [x] **T1. Estado y Persistencia (`src/settings.rs`, `src/storage.rs`, `src/ipc.rs`):** Añadir `vertical_tabs` y `vertical_tabs_collapsed` con tests unitarios de cálculo de `content_area` (horizontal, vertical expandido, vertical colapsado y vertical + `ai_drawer_open`).
- [x] **T2. Geometría Runtime (`src/browser.rs`, `src/shortcuts.rs`):** Integrar offset izquierdo en `content_area` y `reconcile_window_geometry` (ventana principal + detached) y atajo/botón para colapsar el rail.
- [x] **T3. Rail Vertical y Drag Y (`assets/ui.html`, `assets/ui.css`, `assets/ui.js`):** Implementar layout `body.vertical-tabs`, modo colapsado `52px`, estilos dark/monochrome y `computeDropTarget` en eje Y.
- [x] **T4. Settings e i18n (`assets/settings.html`, `assets/settings.js`, `assets/i18n.js`):** Añadir controles en Settings con actualización en caliente y textos EN/ES.
- [x] **T5. Bump de versión y Auditoría (`Cargo.toml`, `@auditor-rust`):** Subir a `0.2.8` y validar `cargo check --all-targets`, `cargo clippy --all-targets` y `cargo test` con **0 errores y 0 warnings**.