# PLAN ACTIVO: v0.2.8 — Bloque 8A (Estabilidad Diaria, Fixes BSP/YouTube/Incógnito, F12/Zoom, GPU, Buscador e Integración PDF/Windows)

> **Estado:** Aprobado para ejecución (`@arquitecto` → `@rust-coder` → `@auditor-rust`).
> **Versión objetivo:** `0.2.8` (Bloque 8B: MCP + Ollama/LM Studio; Bloque 8C: Vertical Tabs + bump/release final).

## 1. Alcance y Exclusiones
- **Archivos a tocar:**
  - `src/adblock_engine.rs` (fix CSS cosmético y scriptlet de YouTube).
  - `src/tiling.rs` / módulo BSP + `src/browser.rs` (fix restauración de BSP Tiling al cerrar pestaña nueva; fix parpadeo Incógnito; DevTools `F12`/`Ctrl+Shift+I`; evento `add_ZoomFactorChanged`; flags GPU/privacidad WebView2 al arranque; `PointerLock`/`Fullscreen`; buscador omnibox/NTP y apertura por CLI). **No leer `src/browser.rs` completo; usar búsquedas puntuales.**
  - `src/storage.rs` (persistir `hardware_acceleration`, `webrtc_protection`, `search_engine`, `custom_search_url`, `startup_behavior`).
  - `src/security.rs` (validación de rango de zoom `0.25..=5.0`, `custom_search_url` y rutas/URLs recibidas por CLI).
  - `src/os_integration.rs` (nuevo módulo dedicado: registro en Windows `HKCU` para PDF/HTML/HTTP(S) + reenvío de instancia única vía Named Pipe).
  - `src/ipc.rs`, `src/main.rs`, `wix/main.wxs` (claves `HKCU` de `RegisteredApplications`, `Capabilities` y `OpenWithProgids`).
  - `assets/ui.html`, `assets/ui.css`, `assets/ui.js`, `assets/settings.html`, `assets/settings.css`, `assets/settings.js`, `assets/i18n.js`.
- **Prohibido tocar:** `src/mcp.rs` (Bloque 8B), Vertical Tabs (Bloque 8C), DWM/Backdrop Win32 (`apply_window_backdrop`, `WM_NCCALCSIZE`, `WM_STYLECHANGING`), `src/passwords.rs`, `src/importer.rs`, `src/google_sync.rs`, `src/auth.rs`, `src/downloads.rs`, `src/screenshot.rs` y `src/updater.rs`.
- **Regla estricta:** Prohibido `.unwrap()` o `.expect()` en código de producción.

## 2. Contratos Técnicos

### A. Fix de Restauración en BSP Tiling (`src/tiling.rs`, `src/browser.rs`)
1. Preservar el estado del árbol BSP (y sus hojas activas) cuando el usuario abre una pestaña nueva mientras tiene un mosaico activo (por ejemplo, 5 o 6 pestañas en tiling).
2. Al cerrar esa pestaña nueva:
   - Si pertenecía al árbol BSP: remover la hoja, colapsar el nodo padre y ejecutar `relayout` manteniendo todas las hojas restantes en modo BSP.
   - Si estaba fuera del árbol (vista individual/overflow) y existe un árbol BSP con 2 o más pestañas válidas: restaurar el modo BSP (salir de vista individual/monocle) y re-mostrar las 5–6 pestañas en sus rectángulos previos.

### B. Fix de Parpadeo en Modo Incógnito (`src/browser.rs`)
1. Inicializar `DefaultBackgroundColor` en pestañas `InPrivate` (y en backdrop `Solid`) con color oscuro opaco (`#0b0c0e`, alfa `255`) en vez de transparente.
2. Aplicar swap diferido (*paint-before-show*): crear la nueva pestaña incógnito oculta, esperar `DOMContentLoaded` / `NavigationCompleted` (con timeout de seguridad de `250 ms`) y solo entonces mostrarla y ocultar la anterior para que nunca se vea el escritorio detrás.

### C. Fix de Adblock en YouTube (`src/adblock_engine.rs`)
1. **CSS cosmético:** Eliminar `.ytp-ad-module` de los selectores con `display: none !important;` para no ocultar el botón Skip Ad. Mantener solo selectores externos/banners (`#player-ads`, `ytd-companion-slot-renderer`, `ytd-action-companion-ad-renderer`, `ytd-ad-slot-renderer`, `ytd-in-feed-ad-layout-renderer`, `ytd-promoted-sparkles-web-renderer`, `ytd-engagement-panel-section-list-renderer[target-id="engagement-panel-ads"]`, `.ytp-ad-overlay-container`, `.ytp-ad-image-overlay`).
2. **Bloqueo en milisegundo 0:** Helper `pruneAds(obj)` (`adPlacements`, `playerAds`, `adSlots`, `adBreakHeartbeatParams`) + `Object.defineProperty(window, 'ytInitialPlayerResponse', ...)` + wrapper ligero de `JSON.parse` + wrapper de `window.fetch` para `/youtubei/v1/player` y `/youtubei/v1/next`, bajo el guard `if (window !== window.top || !location.hostname.endsWith('youtube.com')) return;`.
3. **Fallback seguro en `.ad-showing`:** Guardar `muted`, silenciar `<video>`, acelerar a `playbackRate = 16`, saltar a `duration - 0.1` (si `Number.isFinite(v.duration) && v.duration > 0`) y pulsar `.ytp-skip-ad-button, .ytp-ad-skip-button-modern, .ytp-ad-skip-button`. Al salir de `.ad-showing`, restaurar `playbackRate = 1` y el `muted` original.

### D. DevTools (`F12`) e Indicador Visual de Zoom (`src/browser.rs`, `src/ipc.rs`, `src/security.rs`, `assets/ui.*`)
1. Habilitar DevTools en WebViews de contenido (`with_devtools(true)` / `SetAreDevToolsEnabled(true)`). Conectar `F12` y `Ctrl+Shift+I` para abrir/alternar DevTools en el panel BSP enfocado. NO habilitar DevTools en el WebView del chrome/UI principal en builds release.
2. Escuchar `add_ZoomFactorChanged` en `ICoreWebView2Controller`, enviar el porcentaje redondeado (`(zoom * 100.0).round() as u32`) a `ui.js`, mostrar un pill/toast minimalista dark/monochrome con el `%` y botón `Reset` (`100%`) validado en `src/security.rs` (`0.25..=5.0`). Desvanecer el toast tras ~1.8 s y dejar un indicador discreto en la barra de direcciones mientras el zoom sea distinto de `100%`.

### E. Aceleración por Hardware, Privacidad de Red y Compatibilidad (`src/storage.rs`, `src/browser.rs`, `assets/settings.*`)
1. **Persistencia:** `hardware_acceleration: bool` (default `true`) y `webrtc_protection: bool` (default `false`).
2. **Flags WebView2 al arranque (función pura):**
   - Base fija de privacidad/red: `--disable-features=MediaRouter` (sin escaneo de casting en LAN) y desactivación de precarga especulativa invasiva.
   - Si `hardware_acceleration == true`: `--enable-gpu-rasterization --enable-zero-copy --use-angle=d3d11`.
   - Si `hardware_acceleration == false`: `--disable-gpu --disable-gpu-compositing`.
   - Si `webrtc_protection == true`: `--force-webrtc-ip-handling-policy=disable_non_proxied_udp`.
3. Verificar que WebView2 permita `PointerLock` y `ContainsFullScreenElementChanged`.
4. En **Settings**, añadir toggles limpios de **Hardware Acceleration** (en Rendimiento/General, con aviso *"Requires restart to apply"*) y **WebRTC IP Protection** (en Privacidad, con aviso de reinicio).

### F. Menú Navegación/Buscador y Registro Windows PDF/Enlaces (`src/os_integration.rs`, `src/storage.rs`, `src/main.rs`, `wix/main.wxs`)
1. **Buscador y navegación:**
   - Persistir `search_engine` (`google`, `duckduckgo`, `brave`, `startpage`, `qwant`, `bing`, `ecosia`, `custom`; default `google`), `custom_search_url` (validado en `security.rs`: solo `https://` y debe contener `%s`) y `startup_behavior` (`new_tab` | `restore_session`).
   - Función pura `build_search_url(query, engine, custom_url)` con URL-encoding seguro usada en omnibox y Nueva Pestaña.
   - Sección **Settings → Navegación / Browsing** con selector de buscador, campo custom condicional, comportamiento al inicio y botón **"Set as Default Browser / PDF Viewer"** (registra en `HKCU` y abre `ms-settings:defaultapps?registeredAppUser=NavIto`).
2. **Registro en Windows (`HKCU`, sin UAC) + MSI (`wix/main.wxs`):**
   - ProgIDs `NavItoHTML` y `NavItoPDF`, `HKCU\Software\Clients\StartMenuInternet\NavIto\Capabilities` (`http`, `https`, `.pdf`, `.html`, `.htm`, `.svg`, `.webp`), `HKCU\Software\RegisteredApplications` y `HKCU\Software\Classes\.pdf\OpenWithProgids`.
   - Replicar claves `HKCU` en `wix/main.wxs` para instalación y desinstalación limpia.
3. **Apertura por CLI e Instancia Única:**
   - Función pura `parse_launch_target(arg)` que acepte `http://`/`https://` o archivos locales existentes `.pdf`, `.html`, `.htm`, `.svg`, `.webp` convertidos a `file:///...` con encoding seguro, rechazando ejecutables u otros esquemas.
   - Reenvío de instancia única vía Named Pipe local por usuario (`\\.\pipe\navito-single-instance`) para abrir PDFs/enlaces en una nueva pestaña de la instancia activa y traer la ventana al frente.

### G. Fix de foco tras Alt+Tab para atajos globales (`Ctrl+T`, `Ctrl+W`, `Ctrl+L`, `F12`) en `src/browser.rs` (usa búsquedas puntuales para `Focused`, `KeyboardInput`, `AcceleratorKeyPressed`, `focus`; NO leas `src/browser.rs` completo ni toques `apply_window_backdrop`, `WM_NCCALCSIZE` ni `WM_STYLECHANGING`):

1. Handoff automático de foco al reactivar la ventana:
   - En `WindowEvent::Focused(true)` (ignorando si la ventana está minimizada), transfiere el foco programáticamente al WebView2 correspondiente:
     - Si el omnibox, Settings o un modal de la UI estaba activo, enfoca el WebView de UI.
     - En caso contrario, enfoca el WebView2 de contenido del panel BSP actualmente activo (`MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)` / `focus()`).
2. Fallback de atajos en el `HWND` principal:
   - Asegúrate de que `Ctrl+T`, `Ctrl+W`, `Ctrl+L`, `Ctrl+Shift+T` y `F12` también disparen sus acciones desde `WindowEvent::KeyboardInput` cuando el foco esté en la ventana host (evitando doble ejecución si el evento ya fue procesado por WebView2).
3. Validación:
   - Prohibido `.unwrap()` o `.expect()` en producción.
   - Ejecuta `cargo check --all-targets`, `cargo clippy --all-targets` y `cargo test` exigiendo 0 errores y 0 warnings.

### H. Implementa el manejo completo de HTML5 Fullscreen (`ContainsFullScreenElementChanged`) y paso de foco para reproductores web (Netflix, YouTube, Twitch) en `src/browser.rs` (usa búsquedas puntuales para `ContainsFullScreenElementChanged`, `set_fullscreen`, `AcceleratorKeyPressed` y layout/bounds; NO leas `src/browser.rs` completo ni toques `apply_window_backdrop`, `WM_NCCALCSIZE` ni `WM_STYLECHANGING`):

1. Suscripción a `ContainsFullScreenElementChanged` en cada WebView2 de contenido:
   - Al entrar en fullscreen (`contains_full_screen == true`):
     - Guarda el estado previo de la ventana (si estaba maximizada, geometría normal y estado BSP activo).
     - Oculta el WebView de la UI/chrome y los demás paneles BSP.
     - Cambia la ventana principal a `Fullscreen::Borderless(None)` y ajusta los bounds del WebView activo al 100% del área cliente (`0, 0, width, height`).
     - Asegura el foco de teclado en ese WebView activo (`MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)`).
   - Al salir de fullscreen (`contains_full_screen == false`, al pulsar `F` de nuevo o `Esc`):
     - Restaura `set_fullscreen(None)` y el estado previo de la ventana.
     - Vuelve a mostrar el WebView de la UI/chrome y ejecuta el `relayout` para restaurar las pestañas/paneles BSP exactamente como estaban.

2. Teclas del reproductor sin interferencias:
   - Verifica que `AcceleratorKeyPressed` y cualquier script inyectado en contenido NO intercepten ni llamen `preventDefault()` sobre teclas sin modificador (`F`, `M`, `Space`, `ArrowLeft`, `ArrowRight`, `Escape`) cuando el foco está en el WebView de contenido.
   - Si el usuario pulsa `Escape` en fullscreen y la web no consume el evento, asegurar salida limpia de fullscreen.

3. Validación:
   - Prohibido `.unwrap()` o `.expect()` en producción.
   - Ejecutar `cargo check --all-targets`, `cargo clippy --all-targets` y `cargo test` exigiendo 0 errores y 0 warnings.


## 3. Tareas Atómicas
- [x] **T1. Fix BSP Tiling + Fix YouTube Adblock (`src/tiling.rs`, `src/adblock_engine.rs`):** Restauración de mosaico al cerrar pestaña nueva + fix YouTube (sin `.ytp-ad-module`, `pruneAds`, `ytInitialPlayerResponse`, `JSON.parse`, fallback `.ad-showing`) con tests unitarios.
- [x] **T2. Persistencia, Seguridad y Funciones Puras (`src/storage.rs`, `src/security.rs`):** Campos de GPU/WebRTC/buscador, validadores de zoom/custom URL/CLI target y funciones puras `build_webview2_args` y `build_search_url` con tests unitarios.
- [x] **T3. Runtime WebView2 (`src/browser.rs`, `src/ipc.rs`):** Fix parpadeo Incógnito, `F12`/`Ctrl+Shift+I`, `add_ZoomFactorChanged`, flags GPU/MediaRouter/WebRTC al arranque, `PointerLock`/`Fullscreen` y omnibox con motor configurado.
- [x] **T4. Integración Windows e Instancia Única (`src/os_integration.rs`, `src/main.rs`, `src/browser.rs`, `wix/main.wxs`):** Registro `HKCU` para PDF/HTML/HTTP(S), Named Pipe single-instance, apertura CLI y claves en WiX.
- [x] **T5. UI en Navegador y Settings (`assets/ui.*`, `assets/settings.*`, `assets/i18n.js`):** Toast/indicador de zoom con Reset, sección **Settings → Navegación/Buscador**, toggles de Aceleración por Hardware y WebRTC, y traducciones EN/ES.
- [x] **T6. Auditoría (`@auditor-rust`):** Validar `cargo check --all-targets`, `cargo clippy --all-targets` y `cargo test` con **0 errores y 0 warnings**.

## 4. Criterios de Aceptación
- **Automáticos:** `cargo check --all-targets`, `cargo clippy --all-targets` y `cargo test` en verde (**0 errores, 0 warnings**), incluyendo tests unitarios de BSP Tiling (6 pestañas en tiling → abrir nueva → cerrar nueva → vuelven las 6 en BSP), YouTube Adblock, `build_webview2_args`, `build_search_url`, rango de zoom y `parse_launch_target`.
- **Manuales (Windows):**
  1. Abrir 6 pestañas en BSP Tiling, abrir una pestaña nueva y cerrarla: el navegador regresa inmediatamente a las 6 pestañas en modo BSP (sin quedarse en pantalla completa).
  2. Abrir nueva pestaña en Modo Incógnito: transición limpia en oscuro sin que se vea el escritorio detrás.
  3. YouTube arranca sin pre-roll ni botón *Skip* oculto; `F12` abre DevTools y `Ctrl + Scroll` muestra el porcentaje de zoom con `Reset`.
  4. Cambiar buscador en Settings funciona en omnibox y Nueva Pestaña; clic derecho en un `.pdf` → **Abrir con → NavIto** lo abre en el visor nativo (en nueva pestaña si NavIto ya estaba abierto).