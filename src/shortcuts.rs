// --- Atajos globales y hook nativo de aceleradores ---

use serde::{Deserialize, Serialize};
use tao::event_loop::EventLoopProxy;
use tao::window::WindowId;
use wry::WebView;

use crate::ipc::AppEvent;

pub const SHORTCUTS_JS: &str = r#"
(() => {
  if (window.__navitoShortcutsHooked) return;
  window.__navitoShortcutsHooked = true;
  window.addEventListener("keydown", (e) => {
    const mod = e.ctrlKey || e.metaKey;
    const key = e.key;
    const lower = key.toLowerCase();
    const post = (payload) => {
      e.preventDefault();
      e.stopPropagation();
      if (window.ipc && window.ipc.postMessage) {
        window.ipc.postMessage(JSON.stringify(payload));
      }
    };
    if (key === "Escape" && e.shiftKey) {
      post({ type: "OpenResourceMonitor" });
      return;
    }
    if (key === "F5") {
      if (mod || e.shiftKey) {
        post({ type: "HardReload" });
      } else {
        post({ type: "Reload" });
      }
      return;
    }
    if (key === "F12") {
      post({ type: "ToggleDevTools" });
      return;
    }
    if (e.altKey && !e.ctrlKey && !e.shiftKey && !e.metaKey && lower === "n") {
      post({ type: "Shortcut", action: "toggle_sticky_notes" });
      return;
    }
    if (e.altKey && !e.ctrlKey && !e.shiftKey && !e.metaKey && lower === "s") {
      post({ type: "Shortcut", action: "toggle_site_control" });
      return;
    }
    if (e.altKey && !e.ctrlKey && !e.shiftKey && !e.metaKey && lower === "a") {
      post({ type: "Shortcut", action: "toggle_mcp_panel" });
      return;
    }
    if (e.altKey && !e.ctrlKey && !e.shiftKey && !e.metaKey && lower === "i") {
      post({ type: "Shortcut", action: "toggle_local_ai" });
      return;
    }
    if (!mod) return;
    if (e.altKey && key === "ArrowLeft") {
      post({ type: "Back" });
    } else if (e.altKey && key === "ArrowRight") {
      post({ type: "Forward" });
    } else if (e.shiftKey && lower === "n") {
      post({ type: "NewIncognitoWindow" });
    } else if (e.shiftKey && lower === "i") {
      post({ type: "ToggleDevTools" });
    } else if (e.shiftKey && lower === "p") {
      post({ type: "ToggleAlwaysOnTop" });
    } else if (e.shiftKey && lower === "b") {
      post({ type: "ToggleBookmarksBar" });
    } else if (e.shiftKey && lower === "c") {
      post({ type: "CopyCleanUrl" });
    } else if (e.shiftKey && lower === "s") {
      post({ type: "CaptureScreenshot" });
    } else if (e.shiftKey && lower === "t") {
      post({ type: "ReopenClosedTab" });
    } else if (lower === "t") {
      post({ type: "NewTab" });
    } else if (lower === "w") {
      post({ type: "Shortcut", action: "close_active_tab" });
    } else if (key === "Tab") {
      post({ type: "Shortcut", action: e.shiftKey ? "prev_tab" : "next_tab" });
    } else if (lower === "l") {
      post({ type: "Shortcut", action: "focus_omnibox" });
    } else if (lower === "r") {
      post({ type: "Reload" });
    } else if (lower === "f") {
      post({ type: "Shortcut", action: "open_find" });
    } else if (lower === "k") {
      post({ type: "Shortcut", action: "open_command_palette" });
    } else if (key >= "1" && key <= "9") {
      post({ type: "Shortcut", action: "switch_tab_index", index: Number(key) - 1 });
    } else if (key === "+" || key === "=") {
      post({ type: "SetZoom", delta: 0.1 });
    } else if (key === "-" || key === "_") {
      post({ type: "SetZoom", delta: -0.1 });
    } else if (key === "0") {
      post({ type: "ResetZoom" });
    }
  }, { capture: true });
})();
"#;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShortcutAction {
    NewTab,
    CloseActiveTab,
    ReopenClosedTab,
    NextTab,
    PrevTab,
    SwitchTabIndex(usize),
    FocusOmnibox,
    Reload,
    HardReload,
    StopLoading,
    OpenFind,
    OpenCommandPalette,
    Back,
    Forward,
    ZoomIn,
    ZoomOut,
    ResetZoom,
    ExitFullscreen,
    NewIncognitoWindow,
    ToggleDevTools,
    ToggleAlwaysOnTop,
    ToggleBookmarksBar,
    OpenResourceMonitor,
    CopyCleanUrl,
    CaptureScreenshot,
    ToggleStickyNotes,
    ToggleSiteControl,
    ToggleMcpPanel,
    ToggleLocalAi,
}

#[cfg(test)]
pub fn resolve_shortcut(ctrl_or_cmd: bool, key: &str) -> Option<ShortcutAction> {
    if key.eq_ignore_ascii_case("Escape") {
        return Some(ShortcutAction::ExitFullscreen);
    }
    if !ctrl_or_cmd {
        return None;
    }
    match key {
        "t" | "T" => Some(ShortcutAction::NewTab),
        "w" | "W" => Some(ShortcutAction::CloseActiveTab),
        "l" | "L" => Some(ShortcutAction::FocusOmnibox),
        "r" | "R" => Some(ShortcutAction::Reload),
        "f" | "F" => Some(ShortcutAction::OpenFind),
        "k" | "K" => Some(ShortcutAction::OpenCommandPalette),
        "+" | "=" => Some(ShortcutAction::ZoomIn),
        "-" | "_" => Some(ShortcutAction::ZoomOut),
        "0" => Some(ShortcutAction::ResetZoom),
        _ => None,
    }
}

pub fn clamp_zoom_factor(factor: f64) -> f64 {
    if !factor.is_finite() {
        return 1.0;
    }
    factor.clamp(0.25, 5.0)
}

// --- Mapeo nativo de teclas virtuales Win32 ---

pub fn map_win32_accelerator(
    vk: u32,
    ctrl: bool,
    shift: bool,
    alt: bool,
) -> Option<ShortcutAction> {
    if vk == 0x74 {
        return Some(if ctrl || shift {
            ShortcutAction::HardReload
        } else {
            ShortcutAction::Reload
        });
    }
    if vk == 0x7B {
        return Some(ShortcutAction::ToggleDevTools);
    }
    if vk == 0x1B && shift {
        return Some(ShortcutAction::OpenResourceMonitor);
    }
    if alt && !ctrl && !shift && vk == 0x4E {
        return Some(ShortcutAction::ToggleStickyNotes);
    }
    if alt && !ctrl && !shift && vk == 0x53 {
        return Some(ShortcutAction::ToggleSiteControl);
    }
    if alt && !ctrl && !shift && vk == 0x41 {
        return Some(ShortcutAction::ToggleMcpPanel);
    }
    if alt && !ctrl && !shift && vk == 0x49 {
        return Some(ShortcutAction::ToggleLocalAi);
    }
    if !ctrl {
        return None;
    }
    if alt {
        return match vk {
            0x25 => Some(ShortcutAction::Back),
            0x27 => Some(ShortcutAction::Forward),
            _ => None,
        };
    }
    match vk {
        0x4E if shift => Some(ShortcutAction::NewIncognitoWindow),
        0x49 if shift => Some(ShortcutAction::ToggleDevTools),
        0x50 if shift => Some(ShortcutAction::ToggleAlwaysOnTop),
        0x42 if shift => Some(ShortcutAction::ToggleBookmarksBar),
        0x43 if shift => Some(ShortcutAction::CopyCleanUrl),
        0x53 if shift => Some(ShortcutAction::CaptureScreenshot),
        0x54 if shift => Some(ShortcutAction::ReopenClosedTab),
        0x54 => Some(ShortcutAction::NewTab),
        0x57 => Some(ShortcutAction::CloseActiveTab),
        0x09 if shift => Some(ShortcutAction::PrevTab),
        0x09 => Some(ShortcutAction::NextTab),
        0x4C => Some(ShortcutAction::FocusOmnibox),
        0x52 => Some(ShortcutAction::Reload),
        0x46 => Some(ShortcutAction::OpenFind),
        0x4B => Some(ShortcutAction::OpenCommandPalette),
        0x31..=0x39 => Some(ShortcutAction::SwitchTabIndex((vk - 0x31) as usize)),
        0xBB | 0x6B => Some(ShortcutAction::ZoomIn),
        0xBD | 0x6D => Some(ShortcutAction::ZoomOut),
        0x30 | 0x60 => Some(ShortcutAction::ResetZoom),
        _ => None,
    }
}

// --- Hook nativo add_AcceleratorKeyPressed en WebView2 ---

#[cfg(target_os = "windows")]
unsafe extern "system" {
    fn GetKeyState(n_virt_key: i32) -> i16;
}

#[cfg(target_os = "windows")]
fn is_key_down(vk: i32) -> bool {
    unsafe { (GetKeyState(vk) as u16 & 0x8000) != 0 }
}

#[cfg(target_os = "windows")]
pub fn attach_accelerator_handler(
    webview: &WebView,
    window_id: WindowId,
    proxy: EventLoopProxy<AppEvent>,
) {
    use webview2_com::AcceleratorKeyPressedEventHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_KEY_EVENT_KIND, COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
        COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN,
    };
    use wry::WebViewExtWindows;

    let controller = webview.controller();
    unsafe {
        let handler = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else {
                return Ok(());
            };
            let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
            if args.KeyEventKind(&mut kind).is_err() {
                return Ok(());
            }
            if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
            {
                return Ok(());
            }

            let mut vk = 0_u32;
            if args.VirtualKey(&mut vk).is_err() {
                return Ok(());
            }

            let ctrl = is_key_down(0x11);
            let shift = is_key_down(0x10);
            let alt = is_key_down(0x12);

            if let Some(action) = map_win32_accelerator(vk, ctrl, shift, alt) {
                let _ = args.SetHandled(true);
                let _ = proxy.send_event(AppEvent::ShortcutTriggered { window_id, action });
            }

            Ok(())
        }));

        let mut token = 0_i64;
        let _ = controller.add_AcceleratorKeyPressed(&handler, &mut token);
    }
}

#[cfg(not(target_os = "windows"))]
pub fn attach_accelerator_handler(
    _webview: &WebView,
    _window_id: WindowId,
    _proxy: EventLoopProxy<AppEvent>,
) {
}

// --- Pruebas unitarias de atajos y zoom ---

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_find_and_zoom_shortcuts() {
        assert_eq!(resolve_shortcut(true, "f"), Some(ShortcutAction::OpenFind));
        assert_eq!(resolve_shortcut(true, "t"), Some(ShortcutAction::NewTab));
        assert_eq!(
            resolve_shortcut(true, "w"),
            Some(ShortcutAction::CloseActiveTab)
        );
        assert_eq!(resolve_shortcut(true, "+"), Some(ShortcutAction::ZoomIn));
        assert_eq!(resolve_shortcut(true, "="), Some(ShortcutAction::ZoomIn));
        assert_eq!(resolve_shortcut(true, "-"), Some(ShortcutAction::ZoomOut));
        assert_eq!(resolve_shortcut(true, "0"), Some(ShortcutAction::ResetZoom));
        assert_eq!(
            resolve_shortcut(false, "Escape"),
            Some(ShortcutAction::ExitFullscreen)
        );
        assert_eq!(resolve_shortcut(false, "f"), None);
    }

    #[test]
    fn maps_win32_accelerators_correctly() {
        assert_eq!(
            map_win32_accelerator(0x54, true, false, false),
            Some(ShortcutAction::NewTab)
        );
        assert_eq!(
            map_win32_accelerator(0x54, true, true, false),
            Some(ShortcutAction::ReopenClosedTab)
        );
        assert_eq!(
            map_win32_accelerator(0x57, true, false, false),
            Some(ShortcutAction::CloseActiveTab)
        );
        assert_eq!(
            map_win32_accelerator(0x09, true, false, false),
            Some(ShortcutAction::NextTab)
        );
        assert_eq!(
            map_win32_accelerator(0x09, true, true, false),
            Some(ShortcutAction::PrevTab)
        );
        assert_eq!(
            map_win32_accelerator(0x31, true, false, false),
            Some(ShortcutAction::SwitchTabIndex(0))
        );
        assert_eq!(
            map_win32_accelerator(0x39, true, false, false),
            Some(ShortcutAction::SwitchTabIndex(8))
        );
        assert_eq!(
            map_win32_accelerator(0x74, false, false, false),
            Some(ShortcutAction::Reload)
        );
        assert_eq!(
            map_win32_accelerator(0x74, true, false, false),
            Some(ShortcutAction::HardReload)
        );
        assert_eq!(
            map_win32_accelerator(0x74, false, true, false),
            Some(ShortcutAction::HardReload)
        );
        assert_eq!(
            map_win32_accelerator(0x7B, false, false, false),
            Some(ShortcutAction::ToggleDevTools)
        );
        assert_eq!(
            map_win32_accelerator(0x49, true, true, false),
            Some(ShortcutAction::ToggleDevTools)
        );
        assert_eq!(
            map_win32_accelerator(0x4E, true, true, false),
            Some(ShortcutAction::NewIncognitoWindow)
        );
        assert_eq!(
            map_win32_accelerator(0x50, true, true, false),
            Some(ShortcutAction::ToggleAlwaysOnTop)
        );
        assert_eq!(
            map_win32_accelerator(0x42, true, true, false),
            Some(ShortcutAction::ToggleBookmarksBar)
        );
        assert_eq!(
            map_win32_accelerator(0x43, true, true, false),
            Some(ShortcutAction::CopyCleanUrl)
        );
        assert_eq!(map_win32_accelerator(0x43, true, false, false), None);
        assert_eq!(
            map_win32_accelerator(0x53, true, true, false),
            Some(ShortcutAction::CaptureScreenshot)
        );
        assert_eq!(map_win32_accelerator(0x53, true, false, false), None);
        assert_eq!(
            map_win32_accelerator(0x4E, false, false, true),
            Some(ShortcutAction::ToggleStickyNotes)
        );
        assert_eq!(map_win32_accelerator(0x4E, true, false, true), None);
        assert_eq!(map_win32_accelerator(0x4E, false, true, true), None);
        assert_eq!(map_win32_accelerator(0x4E, false, false, false), None);
        assert_eq!(
            map_win32_accelerator(0x53, false, false, true),
            Some(ShortcutAction::ToggleSiteControl)
        );
        assert_eq!(
            map_win32_accelerator(0x41, false, false, true),
            Some(ShortcutAction::ToggleMcpPanel)
        );
        assert_eq!(
            map_win32_accelerator(0x49, false, false, true),
            Some(ShortcutAction::ToggleLocalAi)
        );
        assert_eq!(map_win32_accelerator(0x53, true, false, true), None);
        assert_eq!(map_win32_accelerator(0x53, false, true, true), None);
        assert_eq!(
            map_win32_accelerator(0x53, true, true, false),
            Some(ShortcutAction::CaptureScreenshot)
        );
        assert_eq!(map_win32_accelerator(0x1B, false, false, false), None);
        assert_eq!(
            map_win32_accelerator(0x1B, false, true, false),
            Some(ShortcutAction::OpenResourceMonitor)
        );
        assert_eq!(
            map_win32_accelerator(0x25, true, false, true),
            Some(ShortcutAction::Back)
        );
        assert_eq!(
            map_win32_accelerator(0x27, true, false, true),
            Some(ShortcutAction::Forward)
        );
        assert_eq!(map_win32_accelerator(0x54, false, false, false), None);
    }

    #[test]
    fn clamps_zoom_factor_safely() {
        assert_eq!(clamp_zoom_factor(0.1), 0.25);
        assert_eq!(clamp_zoom_factor(9.0), 5.0);
        assert_eq!(clamp_zoom_factor(f64::NAN), 1.0);
        assert_eq!(clamp_zoom_factor(1.25), 1.25);
    }
}
