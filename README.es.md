<div align="center">
  <img src="assets/icon.png" alt="Logo de NavIto" width="84" />
  <h1>NavIto Browser</h1>
  <p><strong>Navegador de escritorio ligero y enfocado en la privacidad, construido con Rust, WebView2/WebKit e integración nativa Win32.</strong></p>

  <p>
    <a href="README.md">🇺🇸 Read in English</a> •
    <a href="#características-principales">Características</a> •
    <a href="#retos-técnicos-resueltos">Retos Técnicos</a> •
    <a href="#compilación-desde-el-código-fuente">Compilación</a>
  </p>

  <p>
    <img src="https://img.shields.io/badge/Estado-Alfa%20%28v0.2.7%29-yellow" alt="Estado: Alfa" />
    <img src="https://img.shields.io/badge/Rust-2024%20Edition-orange?logo=rust" alt="Rust" />
    <img src="https://img.shields.io/badge/Plataforma-Windows%2011%20%7C%20Linux-blue" alt="Plataforma" />
    <img src="https://img.shields.io/badge/Licencia-MIT-green" alt="Licencia" />
  </p>
</div>

---

<!-- Reemplaza esta línea con un GIF o captura real de NavIto (ej: assets/demo.gif) -->
<!-- ![Demo de NavIto](assets/demo.gif) -->

## Descripción

**NavIto** es un navegador web de escritorio desarrollado en **Rust** (`tao` + `wry`) con una interfaz propia en HTML/CSS/JS vanilla sin frameworks pesados. Combina rendimiento nativo, diseño sin bordes con transparencias, mosaico dinámico de pestañas estilo Hyprland (BSP) y una capa de seguridad endurecida para navegación diaria y servidores locales autohospedados.

## Estado del Proyecto

> **Alfa Temprana (`v0.2.7`) — En Desarrollo y Pruebas Activas**
>
> NavIto es un navegador experimental en etapa temprana que todavía se encuentra en fase de pruebas. Las funciones principales compilan y pasan las pruebas unitarias automatizadas, con pruebas principales realizadas en **Windows 11**. Varios flujos —como casos borde del mosaico multimonitor, aceleración por hardware, carga de extensiones `.crx` y el soporte en **Linux (WebKitGTK)**— aún no han sido probados de forma exhaustiva. Es esperable encontrar fallos menores o cambios importantes mientras continúa el desarrollo.

## Características Principales

- **Mosaico BSP estilo Hyprland y Re-acoplamiento fluido:** Arrastra pestañas hacia los bordes del área web para dividir la vista con *gaps* configurables, o sácalas de la ventana para desacoplarlas y volver a acoplarlas entre monitores.
- **Seguridad y Privacidad:**
  - **Aislamiento de IPC por origen:** Los comandos privilegiados (contraseñas, descargas, ajustes y excepciones) solo se aceptan desde orígenes internos `app://`; cualquier web externa que intente invocarlos es descartada en Rust.
  - **Protección Anti-Ping (escaneo de red local):** Bloquea peticiones desde sitios públicos hacia `localhost` o rangos LAN privados (`127.0.0.0/8`, `192.168.0.0/16`, `10.0.0.0/8`).
  - **Modo HTTPS-Only y Certificados Propios:** Actualiza conexiones `http://` automáticamente y detiene certificados autofirmados con una pantalla de permiso explícito (`app://unsafe-warning`) que permite confiar temporalmente o guardar el servidor en SQLite.
  - **Bloqueador nivel Brave (3 capas) y anti-fuga WebRTC:** Motor `adblock-rust` con respuestas `$redirect` neutras (`200 OK` para scripts/XHR/imágenes/CSS evitando roturas o muros anti-adblock), modos **Estándar** y **Agresivo**, filtrado cosmético (`navito-adblock-cosmetic`), scriptlet anti-adblock/YouTube, lista blanca por dominio con contador real por pestaña, caché en disco con auto-actualización en segundo plano cada 7 días y botón manual en **Ajustes → Seguridad**. Excluye siempre `localhost`/`127.0.0.1`, URLs internas `app://` y streaming DRM.
  - **Visual Scriptlets por Sitio (`Alt+S`):** Popover **Control del sitio** (atajo global `Alt+S`) con toggle rápido de **Escudo Adblock en este sitio**, contador de bloqueos, presets de 1 clic (*Ocultar Shorts de YouTube*, *Forzar modo oscuro*, *Modo limpio / enfoque*) y bloque de **CSS personalizado** saneado (máx. 16 KB) aplicado en vivo sin recargar la página.
- **Privacidad Zero-AI + Servidor MCP Local Opcional:**
  - **Cero IA integrada ni telemetría:** Añade flags de endurecimiento en Chromium/WebView2 (`OptimizationHints`, `OptimizationGuideModelDownloading`, `--disable-background-networking`, `--no-pings`) sin SDKs de IA embebidos.
  - **MCP local opcional (`127.0.0.1:47891`):** Desactivado por defecto. Permite conectar tus propios agentes externos (Claude Desktop, Cursor, LM Studio) vía JSON-RPC 2.0 con token Bearer, bloqueo CSRF (`Origin`/`Sec-Fetch-Site`), modo solo lectura por defecto (`navito_click`/`navito_type` bloqueados) y botón de apagado rápido (*Kill Switch*) en la barra superior.
- **Actualizaciones Integradas estilo Chrome (Auto-Updater):**
  - Comprobación automática en segundo plano mediante **GitHub Releases**.
  - Descarga silenciosa y **verificación criptográfica SHA-256** (`SHA256SUMS.txt`) antes de aplicar cualquier binario.
  - Actualización **in-place** sin desinstalar, conservando intactos el perfil, contraseñas y marcadores en `~/.navito/`.
  - Notificación integrada (banner y píldora discreta en la barra superior) y control manual desde `app://settings`.
- **Bóveda de Contraseñas Cifrada y Portabilidad CSV:** Almacenamiento local cifrado con **AES-256-GCM** apoyado en el llavero nativo del sistema operativo (`keyring`), verificación opcional con **Windows Hello**, importación y **exportación CSV RFC 4180** (Chrome, Edge o Firefox, hasta 10 MB), **edición inline cifrada** y **limpieza rápida** de entradas ilegibles o duplicadas desde **Ajustes → Contraseñas**.
- **Portabilidad de Marcadores HTML:** Importación y exportación estándar Netscape `bookmarks.html` (límite de 10 MB, solo `http://` y `https://` con escape HTML y deduplicación) desde **Ajustes → Perfil y Sync**.
- **Perfil Local y Auto-Sync Silencioso con Google Drive:** Perfil offline personalizable con cuentas de correo vinculadas y sincronización automática silenciosa con debounce (4 s al arrancar y 8 s tras cambios) en Google Drive `appDataFolder`, manteniendo las contraseñas 100% locales bajo DPAPI.
- **Conocimiento Local y Control por Sitio (Bloque 7B):**
  - **Historial Full-Text Privado (`SQLite FTS5`):** Indexación local opcional (hasta 16 KB de texto limpio por página en `history_content_fts`) con snippets resaltados en **Command Palette (`?`)** y **Ajustes → Historial**, omitiendo páginas internas, modo incógnito y URLs sensibles (`login`, `signin`, `auth`, `checkout`, `bank`, `oauth`, `password`, `token`).
  - **Sticky Notes por Dominio (`Alt+N`):** Scratchpad flotante con auto-guardado (debounce 600 ms), indicador de nota activa en la barra y botones para copiar/limpiar por dominio.
- **Instalador Per-User sin UAC:** El MSI se instala en `%LOCALAPPDATA%\NavIto` sin requerir elevación de administrador y el auto-updater evita `runas` cuando la carpeta de instalación es escribible por el usuario.
- **Integración Nativa con el Sistema:**
  - Instancia única mediante Named Pipes (Windows) / sockets Unix (Linux).
  - Soporte multimonitor con manifiesto `PerMonitorV2`.
  - Integración directa con exploradores de archivos externos como **Arke** para abrir descargas.
  - Persistencia de sesión, marcadores, zoom por dominio, hibernación de pestañas y monitor de recursos con **SQLite** (`rusqlite`).

## Stack Tecnológico

| Capa | Tecnologías |
| :--- | :--- |
| **Núcleo y Ventanas** | Rust (Edición 2024), `tao`, `wry`, Win32 API (`windows`, `webview2-com`) |
| **Interfaz (UI)** | HTML5, CSS3 y JavaScript vanilla servidos vía protocolo propio `app://` |
| **Almacenamiento y Seguridad** | SQLite (`rusqlite`), `aes-gcm`, `keyring`, `adblock-rust` |
| **Empaquetado** | `winresource`, `cargo-packager` (NSIS / WiX / DEB / AppImage) |

## Retos Técnicos Resueltos

1. **Estabilidad Multimonitor y Composición DWM en Windows 11:** Se eliminaron desfases de *hit-testing* y cuadros grises de respaldo de DWM al cruzar entre monitores horizontales y verticales mediante manifiesto `PerMonitorV2`, llamadas directas a `ICoreWebView2Controller::SetBounds` en píxeles físicos (`USE_RAW_PIXELS`) y limpieza explícita del canal alfa en `WM_ERASEBKGND`.
2. **Arrastre y Re-acoplamiento Nativo:** Se resolvió el bloqueo del bucle modal `WM_ENTERSIZEMOVE` de Windows mediante subclassing (`SetWindowSubclass`) para detectar `WM_EXITSIZEMOVE` y calcular colisiones físicas del cursor entre ventanas abiertas.
3. **Frontera de Seguridad IPC:** Validación estricta de origen en el backend Rust para impedir que código JavaScript externo acceda a comandos del sistema de archivos o credenciales.

## Compilación desde el Código Fuente

### Requisitos
- [Rust](https://www.rust-lang.org/tools/install) `1.92+`
- **Windows:** WebView2 Runtime (incluido en Windows 11)
- **Linux:** WebKitGTK (`libwebkit2gtk-4.1-dev`, `libgtk-3-dev`)

### Ejecución
```bash
git clone https://github.com/NelHsitoJobs/NavIto.git
cd NavIto

# Ejecutar optimizado
cargo run --release

# Ejecutar pruebas unitarias
cargo test
```

## Agentes IA Externos (MCP Local Opcional)

Activa el servidor MCP local en **Ajustes → Seguridad**, copia la configuración JSON generada (incluye tu token Bearer) y pégala en tu cliente MCP:

```json
{
  "mcpServers": {
    "navito": {
      "command": "navito",
      "args": ["--mcp"],
      "env": {
        "NAVITO_MCP_ENDPOINT": "http://127.0.0.1:47891/mcp",
        "NAVITO_MCP_TOKEN": "<generado-en-ajustes>"
      }
    }
  }
}
```

## Licencia

Este proyecto está bajo la [Licencia MIT](LICENSE).
