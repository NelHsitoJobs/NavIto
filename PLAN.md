# PLAN ACTIVO: v0.2.9 — Bloque 9C (Notas .md Local-First + Fix Updater + Bump v0.2.9)

> **Estado:** Aprobado para ejecución (`@arquitecto` → `@rust-coder` → `@auditor-rust`).
> **Objetivo:** Evolucionar Sticky Notes (`Alt+N`) a archivos `.md` reales en una carpeta local configurable (compatible con Obsidian/VS Code), corregir el popover/UI de actualizaciones para evitar bloqueos al actualizar, y preparar el bump de versión a `0.2.9`.

## 1. Alcance y Exclusiones
- **Archivos a tocar:**
  - `src/notes_fs.rs` (nuevo módulo dedicado para gestión segura de archivos `.md`: listar, leer, guardar atómicamente, crear, renombrar, eliminar y migración inicial desde SQLite si hay notas previas).
  - `src/settings.rs` / `src/storage.rs` (persistir `notes_dir: Option<String>` con ruta por defecto segura bajo `Documents/NavIto Notes` o directorio de datos del usuario).
  - `src/ipc.rs` / `src/browser.rs` (comandos IPC de notas `.md` + selector nativo de carpeta + botón "Abrir carpeta" + verificación puntual del `floating_rect` del toast/popover de actualizaciones; NO leer `src/browser.rs` completo).
  - `assets/ui.html`, `assets/ui.js`, `assets/ui.css`, `assets/settings.html`, `assets/settings.js`, `assets/i18n.js` (panel `Alt+N` conectado a `.md`, configuración de carpeta en Settings, y fix del popover/sección de `Updates` en EN/ES).
  - `Cargo.toml` (y versión en WiX/metadatos si aplica) → `0.2.9`.
- **Prohibido tocar:** `src/adblock_engine.rs` (9A / YouTube), tabla y script de Element Zapper (9B), drag-and-drop BSP, layout de Sidebar / Top Bar / Compact Bar, `Ctrl+K`, `Alt+I`, fullscreen, `handle_window_focused`, `destroy_detached_window`, `BeginNativeDrag`, `reattach_window_tab*`, DWM/Backdrop, `src/local_ai.rs` y `src/mcp.rs`.
- **Regla estricta:** Prohibido `.unwrap()` o `.expect()` en código de producción.

## 2. Contratos Técnicos

### A. Notas Local-First en `.md` (`src/notes_fs.rs`, `Alt+N`)
- **Carpeta configurable:**
  - Por defecto crea/usa una carpeta dedicada (ej. `%USERPROFILE%\Documents\NavIto Notes` o fallback seguro en el directorio de datos de la app).
  - En `Settings` (y con acceso rápido desde el header del panel `Alt+N`), permitir **Elegir carpeta** (diálogo nativo de carpeta) y **Abrir en el Explorador**.
- **Operaciones seguras en disco:**
  - Sanitizar nombres de archivo (prohibir path traversal `..`, `/`, `\`, caracteres inválidos en Windows) y forzar extensión `.md`.
  - Escritura atómica (escribir a `.tmp` y renombrar) con debounce (~350ms) desde la UI para no saturar disco mientras se escribe.
  - Si el usuario ya tenía notas guardadas en SQLite de versiones anteriores y la carpeta está vacía, exportarlas una sola vez a archivos `.md` (migración no destructiva).
- **UI minimalista en `Alt+N`:**
  - Selector/lista compacta de archivos `.md` de la carpeta, botón `+ Nueva nota`, botón borrar con confirmación ligera, editor limpio con contador/indicador de guardado y enlace opcional a la URL de la pestaña actual (`+ Insert current URL`).
  - Mantener exactamente el anclaje y `floating_rect` actual de `Alt+N` para no romper la Sidebar.

### B. Updater Blindado (`assets/ui.*`, `assets/settings.*`, `src/browser.rs`)
- **Toast/Popover de actualización:**
  - Fijar header y footer (`flex-shrink: 0`) con botones **Restart & Update** y **Later / Dismiss** siempre visibles.
  - Envolver el cuerpo de release notes en un contenedor con `max-height: 180px; overflow-y: auto;` para que notas largas nunca empujen ni recorten los botones.
  - Confirmar que su `floating_rect` cubra únicamente el popover sin bloquear clics en el resto de la ventana ni desplazar la Sidebar.
- **Sección `Settings → Updates`:**
  - Cuando el estado sea `Ready to restart and update`, mostrar siempre un botón clickeable **Restart & Update** junto al texto de estado.
- **Renderizado limpio de Release Notes:**
  - Formatear de forma segura (con escape HTML previo contra XSS) negritas `**texto**`, código inline `` `texto` `` y viñetas `- ` para no mostrar asteriscos crudos.

### C. Bump de versión (`0.2.9`)
- Actualizar versión a `0.2.9` en `Cargo.toml` y verificar consistencia con `Cargo.lock` y la configuración de empaquetado `.msi` (WiX).

## 3. Tareas Atómicas
- [x] **T1. Motor de archivos `.md` (`src/notes_fs.rs`, `src/settings.rs`, `src/storage.rs`):** Implementar CRUD seguro de `.md`, sanitización de rutas, migración inicial desde SQLite y tests unitarios (crear, leer, sobrescribir, rechazar path traversal `../`).
- [x] **T2. Integración IPC y UI de `Alt+N` (`src/ipc.rs`, `src/browser.rs`, `assets/ui.*`, `assets/settings.*`, `assets/i18n.js`):** Conectar el panel `Alt+N` al disco local, añadir selector/apertura de carpeta en Settings y botón `+ URL actual`.
- [x] **T3. Fix del Updater + Bump `0.2.9` (`assets/ui.*`, `assets/settings.*`, `src/browser.rs`, `Cargo.toml`):** Scroll en popover, botones fijos, botón explícito en Settings, parseo seguro de Markdown en release notes y bump a `0.2.9`.
- [x] **T4. Auditoría (`@auditor-rust`):** Ejecutar `cargo check --all-targets`, `cargo clippy --all-targets` y `cargo test` con **0 errores y 0 warnings**, sin `.unwrap()` ni `.expect()` en producción.