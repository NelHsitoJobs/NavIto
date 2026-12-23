// --- Gestión de permisos de micrófono, cámara y notificaciones ---

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use tao::event_loop::EventLoopProxy;
use wry::WebView;

use crate::ipc::{AppEvent, PermissionDecision, PermissionKind};
use crate::storage::Storage;

// --- Caché y estado de permisos ---

#[derive(Clone)]
pub struct PermissionCache {
    entries: Arc<RwLock<HashMap<(String, String), PermissionDecision>>>,
}

impl PermissionCache {
    pub fn from_storage(storage: &Storage) -> Self {
        let loaded = storage.load_all_permissions().unwrap_or_default();
        Self {
            entries: Arc::new(RwLock::new(loaded)),
        }
    }

    pub fn lookup(&self, origin: &str, kind: PermissionKind) -> Option<PermissionDecision> {
        let key = (normalize_origin(origin), permission_key(kind).to_string());
        self.entries
            .read()
            .ok()
            .and_then(|map| map.get(&key).copied())
    }

    pub fn store(&self, origin: &str, kind: PermissionKind, decision: PermissionDecision) {
        let key = (normalize_origin(origin), permission_key(kind).to_string());
        if let Ok(mut map) = self.entries.write() {
            map.insert(key, decision);
        }
    }
}

#[cfg(target_os = "windows")]
struct PendingWinPermission {
    origin: String,
    kind: PermissionKind,
    args: webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2PermissionRequestedEventArgs,
    deferral: webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Deferral,
}

pub struct PermissionManager {
    cache: PermissionCache,
    #[cfg(target_os = "windows")]
    pending: std::rc::Rc<std::cell::RefCell<HashMap<u64, PendingWinPermission>>>,
    next_id: std::rc::Rc<std::cell::Cell<u64>>,
}

impl PermissionManager {
    pub fn new(storage: &Storage) -> Self {
        Self {
            cache: PermissionCache::from_storage(storage),
            #[cfg(target_os = "windows")]
            pending: std::rc::Rc::new(std::cell::RefCell::new(HashMap::new())),
            next_id: std::rc::Rc::new(std::cell::Cell::new(1)),
        }
    }

    #[cfg(target_os = "windows")]
    pub fn attach_handler(&self, webview: &WebView, proxy: EventLoopProxy<AppEvent>) {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            COREWEBVIEW2_PERMISSION_KIND, COREWEBVIEW2_PERMISSION_KIND_CAMERA,
            COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ, COREWEBVIEW2_PERMISSION_KIND_MICROPHONE,
            COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS, COREWEBVIEW2_PERMISSION_STATE_ALLOW,
            COREWEBVIEW2_PERMISSION_STATE_DENY,
        };
        use webview2_com::{PermissionRequestedEventHandler, take_pwstr};
        use windows_core::PWSTR;
        use wry::WebViewExtWindows;

        let core_webview = webview.webview();
        let cache = self.cache.clone();
        let pending = std::rc::Rc::clone(&self.pending);
        let next_id = std::rc::Rc::clone(&self.next_id);

        unsafe {
            let handler = PermissionRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else {
                    return Ok(());
                };

                let mut raw_kind = COREWEBVIEW2_PERMISSION_KIND::default();
                if args.PermissionKind(&mut raw_kind).is_err() {
                    return Ok(());
                }

                let kind = match raw_kind {
                    COREWEBVIEW2_PERMISSION_KIND_MICROPHONE => PermissionKind::Microphone,
                    COREWEBVIEW2_PERMISSION_KIND_CAMERA => PermissionKind::Camera,
                    COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS => PermissionKind::Notifications,
                    COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ => PermissionKind::ClipboardRead,
                    _ => return Ok(()),
                };

                let mut uri_ptr = PWSTR::null();
                if args.Uri(&mut uri_ptr).is_err() {
                    return Ok(());
                }
                let origin = normalize_origin(&take_pwstr(uri_ptr));

                if let Some(decision) = cache.lookup(&origin, kind) {
                    let state = match decision {
                        PermissionDecision::Allow => COREWEBVIEW2_PERMISSION_STATE_ALLOW,
                        PermissionDecision::Deny => COREWEBVIEW2_PERMISSION_STATE_DENY,
                    };
                    let _ = args.SetState(state);
                    return Ok(());
                }

                let Ok(deferral) = args.GetDeferral() else {
                    return Ok(());
                };

                let request_id = next_id.get();
                next_id.set(request_id + 1);
                pending.borrow_mut().insert(
                    request_id,
                    PendingWinPermission {
                        origin: origin.clone(),
                        kind,
                        args: args.clone(),
                        deferral,
                    },
                );

                let _ = proxy.send_event(AppEvent::PermissionRequested {
                    request_id,
                    origin,
                    kind,
                });
                Ok(())
            }));

            let mut token = 0_i64;
            let _ = core_webview.add_PermissionRequested(&handler, &mut token);
        }
    }

    #[cfg(not(target_os = "windows"))]
    pub fn attach_handler(&self, _webview: &WebView, _proxy: EventLoopProxy<AppEvent>) {
        let _ = (&self.cache, &self.next_id);
    }

    pub fn respond(&self, request_id: u64, allow: bool, remember: bool, storage: &Storage) {
        #[cfg(target_os = "windows")]
        {
            use webview2_com::Microsoft::Web::WebView2::Win32::{
                COREWEBVIEW2_PERMISSION_STATE_ALLOW, COREWEBVIEW2_PERMISSION_STATE_DENY,
            };

            let Some(pending) = self.pending.borrow_mut().remove(&request_id) else {
                return;
            };
            let decision = if allow {
                PermissionDecision::Allow
            } else {
                PermissionDecision::Deny
            };
            if remember {
                self.cache.store(&pending.origin, pending.kind, decision);
                let _ = storage.set_permission(&pending.origin, pending.kind, decision);
            }
            let state = if allow {
                COREWEBVIEW2_PERMISSION_STATE_ALLOW
            } else {
                COREWEBVIEW2_PERMISSION_STATE_DENY
            };
            unsafe {
                let _ = pending.args.SetState(state);
                let _ = pending.deferral.Complete();
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (request_id, allow, remember, storage);
        }
    }
}

// --- Utilidades de origen y clave ---

pub fn permission_key(kind: PermissionKind) -> &'static str {
    match kind {
        PermissionKind::Microphone => "microphone",
        PermissionKind::Camera => "camera",
        PermissionKind::Notifications => "notifications",
        PermissionKind::ClipboardRead => "clipboard_read",
    }
}

pub fn normalize_origin(url: &str) -> String {
    let trimmed = url.trim();
    if let Some((scheme, rest)) = trimmed.split_once("://") {
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        return format!(
            "{}://{}",
            scheme.to_ascii_lowercase(),
            authority.to_ascii_lowercase()
        );
    }
    trimmed.to_ascii_lowercase()
}
