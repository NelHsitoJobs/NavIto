// --- Clasificación y geometría de popups OAuth ---

use tao::event_loop::EventLoopProxy;
use wry::{NewWindowFeatures, NewWindowResponse};

use crate::adblock_engine;
use crate::ipc::AppEvent;

pub const MIN_POPUP_WIDTH: i32 = 420;
pub const MIN_POPUP_HEIGHT: i32 = 520;
pub const DEFAULT_POPUP_WIDTH: i32 = 520;
pub const DEFAULT_POPUP_HEIGHT: i32 = 680;
const MAX_POPUP_DIMENSION: i32 = 4096;
const MAX_POPUP_TITLE_CHARS: usize = 80;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewWindowKind {
    Popup,
    Tab,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PopupBounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Debug, Clone)]
pub struct PopupWindow {
    pub hwnd: isize,
    pub parent_hwnd: isize,
    pub url: String,
    pub title: String,
}

impl PopupWindow {
    pub fn new(hwnd: isize, parent_hwnd: isize, url: String, title: String) -> Self {
        Self {
            hwnd,
            parent_hwnd,
            url,
            title,
        }
    }

    pub fn update(&mut self, url: Option<String>, title: Option<String>) {
        if let Some(new_url) = url {
            self.url = new_url;
        }
        if let Some(new_title) = title {
            self.title = new_title;
        }
    }
}

pub fn classify_new_window(
    has_size: bool,
    has_position: bool,
    should_display_toolbar: Option<bool>,
    should_display_menu_bar: Option<bool>,
) -> NewWindowKind {
    if has_size
        || has_position
        || should_display_toolbar == Some(false)
        || should_display_menu_bar == Some(false)
    {
        NewWindowKind::Popup
    } else {
        NewWindowKind::Tab
    }
}

fn clamp_dimension(value: Option<f64>, min: i32, fallback: i32) -> i32 {
    match value {
        Some(v) if v.is_finite() && v > 0.0 => {
            v.round().clamp(min as f64, MAX_POPUP_DIMENSION as f64) as i32
        }
        _ => fallback,
    }
}

pub fn compute_popup_bounds(
    requested_size: Option<(f64, f64)>,
    requested_pos: Option<(f64, f64)>,
    parent_rect: (i32, i32, i32, i32),
) -> PopupBounds {
    let (req_w, req_h) = match requested_size {
        Some((w, h)) => (Some(w), Some(h)),
        None => (None, None),
    };
    let width = clamp_dimension(req_w, MIN_POPUP_WIDTH, DEFAULT_POPUP_WIDTH);
    let height = clamp_dimension(req_h, MIN_POPUP_HEIGHT, DEFAULT_POPUP_HEIGHT);

    let (left, top, right, bottom) = parent_rect;
    let parent_w = right.saturating_sub(left);
    let parent_h = bottom.saturating_sub(top);

    let (x, y) = match requested_pos {
        Some((px, py)) if px.is_finite() && py.is_finite() => {
            (px.round() as i32, py.round() as i32)
        }
        _ => {
            let centered_x = if parent_w > 0 {
                left.saturating_add((parent_w - width) / 2)
            } else {
                left
            };
            let centered_y = if parent_h > 0 {
                top.saturating_add((parent_h - height) / 2)
            } else {
                top
            };
            (centered_x, centered_y)
        }
    };

    PopupBounds {
        x,
        y,
        width,
        height,
    }
}

pub fn format_popup_title(doc_title: &str, url: &str) -> String {
    let trimmed_url = url.trim();
    let lower_url = trimmed_url.to_ascii_lowercase();
    let domain = if lower_url.starts_with("http://") || lower_url.starts_with("https://") {
        adblock_engine::extract_domain(trimmed_url)
    } else {
        String::new()
    };

    let clean_title: String = doc_title
        .trim()
        .chars()
        .take(MAX_POPUP_TITLE_CHARS)
        .collect();

    if domain.is_empty() && clean_title.is_empty() {
        "NavIto".to_string()
    } else if domain.is_empty() {
        format!("{clean_title} — NavIto")
    } else if clean_title.is_empty() {
        format!("{domain} — NavIto")
    } else if clean_title.to_ascii_lowercase().contains(&domain) {
        format!("{clean_title} — NavIto")
    } else {
        format!("{clean_title} · {domain} — NavIto")
    }
}

// --- Ventana Win32 nativa y controlador WebView2 ---

#[cfg(target_os = "windows")]
mod win {
    use std::cell::{Cell, RefCell};
    use std::ffi::c_void;
    use std::ptr;
    use std::sync::{Arc, Mutex, Once, mpsc};
    use std::time::{Duration, Instant};

    use tao::event_loop::EventLoopProxy;
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC, ICoreWebView2, ICoreWebView2Controller,
        ICoreWebView2Environment,
    };
    use webview2_com::{
        CreateCoreWebView2ControllerCompletedHandler, DocumentTitleChangedEventHandler,
        SourceChangedEventHandler, WindowCloseRequestedEventHandler, take_pwstr,
    };
    use windows::Win32::Foundation::{E_POINTER, E_UNEXPECTED, HWND, RECT};
    use windows_core::{Error as WinError, PWSTR};
    use wry::{NewWindowFeatures, NewWindowResponse};

    use super::{PopupBounds, compute_popup_bounds, format_popup_title};
    use crate::ipc::AppEvent;
    use crate::security;

    const POPUP_CLASS_NAME: &str = "NavItoOAuthPopup";
    const CREATE_TIMEOUT: Duration = Duration::from_secs(10);

    const WS_OVERLAPPEDWINDOW: u32 = 0x00CF_0000;
    const WS_CLIPCHILDREN: u32 = 0x0200_0000;
    const WS_VISIBLE: u32 = 0x1000_0000;
    const POPUP_WINDOW_STYLE: u32 = WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN;

    const WM_SIZE: u32 = 0x0005;
    const WM_CLOSE: u32 = 0x0010;
    const WM_DESTROY: u32 = 0x0002;
    const WM_NCDESTROY: u32 = 0x0082;
    const WM_QUIT: u32 = 0x0012;
    const WM_GETICON: u32 = 0x007F;
    const WM_SETICON: u32 = 0x0080;
    const ICON_SMALL: usize = 0;
    const ICON_BIG: usize = 1;
    const GWLP_USERDATA: i32 = -21;
    const PM_REMOVE: u32 = 0x0001;
    const QS_ALLINPUT: u32 = 0x04FF;
    const WAIT_FAILED: u32 = 0xFFFF_FFFF;

    #[repr(C)]
    struct WndClassExW {
        cb_size: u32,
        style: u32,
        lpfn_wnd_proc: Option<unsafe extern "system" fn(isize, u32, usize, isize) -> isize>,
        cb_cls_extra: i32,
        cb_wnd_extra: i32,
        h_instance: isize,
        h_icon: isize,
        h_cursor: isize,
        hbr_background: isize,
        lpsz_menu_name: *const u16,
        lpsz_class_name: *const u16,
        h_icon_sm: isize,
    }

    #[repr(C)]
    #[derive(Default)]
    struct Msg {
        hwnd: isize,
        message: u32,
        wparam: usize,
        lparam: isize,
        time: u32,
        pt_x: i32,
        pt_y: i32,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn RegisterClassExW(lpwcx: *const WndClassExW) -> u16;
        fn CreateWindowExW(
            dw_ex_style: u32,
            lp_class_name: *const u16,
            lp_window_name: *const u16,
            dw_style: u32,
            x: i32,
            y: i32,
            n_width: i32,
            n_height: i32,
            h_wnd_parent: isize,
            h_menu: isize,
            h_instance: isize,
            lp_param: *const c_void,
        ) -> isize;
        fn DefWindowProcW(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> isize;
        fn DestroyWindow(hwnd: isize) -> i32;
        fn IsWindow(hwnd: isize) -> i32;
        fn GetClientRect(hwnd: isize, lp_rect: *mut RECT) -> i32;
        fn GetWindowRect(hwnd: isize, lp_rect: *mut RECT) -> i32;
        fn AdjustWindowRectEx(
            lp_rect: *mut RECT,
            dw_style: u32,
            b_menu: i32,
            dw_ex_style: u32,
        ) -> i32;
        fn GetDpiForWindow(hwnd: isize) -> u32;
        fn GetWindowLongPtrW(hwnd: isize, n_index: i32) -> isize;
        fn SetWindowLongPtrW(hwnd: isize, n_index: i32, dw_new_long: isize) -> isize;
        fn SetWindowTextW(hwnd: isize, lp_string: *const u16) -> i32;
        fn SetForegroundWindow(hwnd: isize) -> i32;
        fn SetFocus(hwnd: isize) -> isize;
        fn SendMessageW(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> isize;
        fn PeekMessageW(
            lp_msg: *mut Msg,
            hwnd: isize,
            w_msg_filter_min: u32,
            w_msg_filter_max: u32,
            w_remove_msg: u32,
        ) -> i32;
        fn TranslateMessage(lp_msg: *const Msg) -> i32;
        fn DispatchMessageW(lp_msg: *const Msg) -> isize;
        fn MsgWaitForMultipleObjects(
            n_count: u32,
            p_handles: *const isize,
            f_wait_all: i32,
            dw_milliseconds: u32,
            dw_wake_mask: u32,
        ) -> u32;
        fn PostQuitMessage(n_exit_code: i32);
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(lp_module_name: *const u16) -> isize;
        fn GetLastError() -> u32;
    }

    static REGISTER_POPUP_CLASS: Once = Once::new();

    struct PopupTitleState {
        url: String,
        title: String,
    }

    struct PopupWndState {
        hwnd: isize,
        parent_hwnd: isize,
        proxy: EventLoopProxy<AppEvent>,
        controller: RefCell<Option<ICoreWebView2Controller>>,
        webview: RefCell<Option<ICoreWebView2>>,
        close_token: Cell<i64>,
        source_token: Cell<i64>,
        title_token: Cell<i64>,
        notified_closed: Cell<bool>,
    }

    fn to_wide_null(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn ensure_popup_class_registered() {
        REGISTER_POPUP_CLASS.call_once(|| {
            let class_name = to_wide_null(POPUP_CLASS_NAME);
            let h_instance = unsafe { GetModuleHandleW(ptr::null()) };
            let wc = WndClassExW {
                cb_size: std::mem::size_of::<WndClassExW>() as u32,
                style: 0,
                lpfn_wnd_proc: Some(popup_wnd_proc),
                cb_cls_extra: 0,
                cb_wnd_extra: 0,
                h_instance,
                h_icon: 0,
                h_cursor: 0,
                hbr_background: 0,
                lpsz_menu_name: ptr::null(),
                lpsz_class_name: class_name.as_ptr(),
                h_icon_sm: 0,
            };
            let atom = unsafe { RegisterClassExW(&wc) };
            if atom == 0 {
                let err = unsafe { GetLastError() };
                eprintln!("[NavIto] RegisterClassExW for OAuth popup failed (error={err})");
            }
        });
    }

    fn update_native_title(hwnd: isize, title_state: &Arc<Mutex<PopupTitleState>>) {
        if hwnd == 0 || unsafe { IsWindow(hwnd) } == 0 {
            return;
        }
        let Ok(guard) = title_state.lock() else {
            return;
        };
        let formatted = format_popup_title(&guard.title, &guard.url);
        let wide = to_wide_null(&formatted);
        if unsafe { SetWindowTextW(hwnd, wide.as_ptr()) } == 0 {
            let err = unsafe { GetLastError() };
            eprintln!("[NavIto] SetWindowTextW failed for popup {hwnd} (error={err})");
        }
    }

    fn compute_physical_popup_bounds(
        features: &NewWindowFeatures,
        parent_hwnd: isize,
    ) -> PopupBounds {
        let dpi = if parent_hwnd != 0 && unsafe { IsWindow(parent_hwnd) } != 0 {
            let raw = unsafe { GetDpiForWindow(parent_hwnd) };
            if raw == 0 { 96 } else { raw }
        } else {
            96
        };
        let scale = (dpi as f64) / 96.0;

        let mut parent_rc = RECT::default();
        let parent_logical = if parent_hwnd != 0
            && unsafe { IsWindow(parent_hwnd) } != 0
            && unsafe { GetWindowRect(parent_hwnd, &mut parent_rc) } != 0
        {
            (
                (parent_rc.left as f64 / scale).round() as i32,
                (parent_rc.top as f64 / scale).round() as i32,
                (parent_rc.right as f64 / scale).round() as i32,
                (parent_rc.bottom as f64 / scale).round() as i32,
            )
        } else {
            (0, 0, 1280, 800)
        };

        let req_size = features.size.map(|s| (s.width, s.height));
        let req_pos = features.position.map(|p| (p.x, p.y));
        let logical = compute_popup_bounds(req_size, req_pos, parent_logical);

        PopupBounds {
            x: (logical.x as f64 * scale).round() as i32,
            y: (logical.y as f64 * scale).round() as i32,
            width: (logical.width as f64 * scale).round() as i32,
            height: (logical.height as f64 * scale).round() as i32,
        }
    }

    fn outer_rect_for_client(bounds: PopupBounds) -> PopupBounds {
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: bounds.width,
            bottom: bounds.height,
        };
        let ok = unsafe { AdjustWindowRectEx(&mut rc, POPUP_WINDOW_STYLE, 0, 0) };
        if ok == 0 {
            return bounds;
        }
        PopupBounds {
            x: bounds.x,
            y: bounds.y,
            width: rc.right.saturating_sub(rc.left).max(bounds.width),
            height: rc.bottom.saturating_sub(rc.top).max(bounds.height),
        }
    }

    fn pump_until_result<T>(rx: mpsc::Receiver<T>, timeout: Duration) -> Result<T, String> {
        let deadline = Instant::now() + timeout;
        let mut msg = Msg::default();

        loop {
            match rx.try_recv() {
                Ok(val) => return Ok(val),
                Err(mpsc::TryRecvError::Disconnected) => {
                    return Err("controller completion channel disconnected".to_string());
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }

            let mut pumped_any = false;
            while unsafe { PeekMessageW(&mut msg, 0, 0, 0, PM_REMOVE) } != 0 {
                pumped_any = true;
                if msg.message == WM_QUIT {
                    unsafe { PostQuitMessage(msg.wparam as i32) };
                    return Err("received WM_QUIT while creating popup controller".to_string());
                }
                unsafe {
                    let _ = TranslateMessage(&msg);
                    let _ = DispatchMessageW(&msg);
                }
                match rx.try_recv() {
                    Ok(val) => return Ok(val),
                    Err(mpsc::TryRecvError::Disconnected) => {
                        return Err("controller completion channel disconnected".to_string());
                    }
                    Err(mpsc::TryRecvError::Empty) => {}
                }
            }

            let now = Instant::now();
            if now >= deadline {
                return Err("timed out waiting for CreateCoreWebView2Controller".to_string());
            }

            if !pumped_any {
                let remaining_ms = deadline
                    .saturating_duration_since(now)
                    .as_millis()
                    .min(u32::MAX as u128 - 1) as u32;
                let wait_res = unsafe {
                    MsgWaitForMultipleObjects(0, ptr::null(), 0, remaining_ms.max(1), QS_ALLINPUT)
                };
                if wait_res == WAIT_FAILED {
                    let err = unsafe { GetLastError() };
                    return Err(format!("MsgWaitForMultipleObjects failed (error={err})"));
                }
            }
        }
    }

    fn create_controller_with_env(
        hwnd: isize,
        env: &ICoreWebView2Environment,
    ) -> Result<ICoreWebView2Controller, String> {
        let (tx, rx) = mpsc::channel::<Result<ICoreWebView2Controller, String>>();
        let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
            move |error_code, controller| {
                let result = (|| {
                    error_code.map_err(|e| format!("controller HRESULT error: {e}"))?;
                    controller.ok_or_else(|| {
                        format!("controller pointer missing: {}", WinError::from(E_POINTER))
                    })
                })();
                if let Err(err) = tx.send(result) {
                    if let Ok(ctrl) = err.0
                        && let Err(close_err) = unsafe { ctrl.Close() }
                    {
                        eprintln!(
                            "[NavIto] Failed to close late popup controller after channel drop: {close_err}"
                        );
                    }
                    eprintln!("[NavIto] Failed to deliver popup controller result");
                    return Err(WinError::from(E_UNEXPECTED));
                }
                Ok(())
            },
        ));

        unsafe {
            env.CreateCoreWebView2Controller(HWND(hwnd as _), &handler)
                .map_err(|e| format!("CreateCoreWebView2Controller call failed: {e}"))?;
        }

        pump_until_result(rx, CREATE_TIMEOUT)?
    }

    fn apply_controller_bounds(hwnd: isize, controller: &ICoreWebView2Controller) {
        let mut rect = RECT::default();
        if unsafe { GetClientRect(hwnd, &mut rect) } == 0 {
            let err = unsafe { GetLastError() };
            eprintln!("[NavIto] GetClientRect failed for popup {hwnd} (error={err})");
            return;
        }
        if let Err(err) = unsafe { controller.SetBounds(rect) } {
            eprintln!("[NavIto] popup controller.SetBounds failed: {err}");
        }
    }

    fn teardown_state(state: &PopupWndState) {
        let webview = state
            .webview
            .try_borrow_mut()
            .ok()
            .and_then(|mut g| g.take());
        let controller = state
            .controller
            .try_borrow_mut()
            .ok()
            .and_then(|mut g| g.take());

        if let Some(ref wv) = webview {
            let close_tok = state.close_token.replace(0);
            if close_tok != 0
                && let Err(err) = unsafe { wv.remove_WindowCloseRequested(close_tok) }
            {
                eprintln!("[NavIto] remove_WindowCloseRequested failed: {err}");
            }
            let src_tok = state.source_token.replace(0);
            if src_tok != 0
                && let Err(err) = unsafe { wv.remove_SourceChanged(src_tok) }
            {
                eprintln!("[NavIto] remove_SourceChanged failed: {err}");
            }
            let title_tok = state.title_token.replace(0);
            if title_tok != 0
                && let Err(err) = unsafe { wv.remove_DocumentTitleChanged(title_tok) }
            {
                eprintln!("[NavIto] remove_DocumentTitleChanged failed: {err}");
            }
        }

        if let Some(ref ctrl) = controller
            && let Err(err) = unsafe { ctrl.Close() }
        {
            eprintln!("[NavIto] popup controller.Close failed: {err}");
        }
        drop(webview);
        drop(controller);

        restore_parent_focus(state.parent_hwnd);

        if !state.notified_closed.replace(true)
            && let Err(err) = state
                .proxy
                .send_event(AppEvent::PopupClosed { hwnd: state.hwnd })
        {
            eprintln!("[NavIto] Failed to send PopupClosed event: {err}");
        }
    }

    unsafe extern "system" fn popup_wnd_proc(
        hwnd: isize,
        msg: u32,
        wparam: usize,
        lparam: isize,
    ) -> isize {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
            match msg {
                WM_SIZE => {
                    if ptr != 0 {
                        let state = unsafe { &*(ptr as *const PopupWndState) };
                        if let Ok(guard) = state.controller.try_borrow()
                            && let Some(ref controller) = *guard
                        {
                            apply_controller_bounds(hwnd, controller);
                        }
                    }
                    0
                }
                WM_CLOSE => {
                    if unsafe { DestroyWindow(hwnd) } == 0 {
                        let err = unsafe { GetLastError() };
                        eprintln!(
                            "[NavIto] DestroyWindow failed on WM_CLOSE for popup {hwnd} (error={err})"
                        );
                    }
                    0
                }
                WM_DESTROY => {
                    if ptr != 0 {
                        let state = unsafe { &*(ptr as *const PopupWndState) };
                        teardown_state(state);
                    }
                    0
                }
                WM_NCDESTROY => {
                    if ptr != 0 {
                        unsafe {
                            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                            drop(Box::from_raw(ptr as *mut PopupWndState));
                        }
                    }
                    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
                }
                _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
            }
        }));

        match outcome {
            Ok(result) => result,
            Err(_) => {
                eprintln!("[NavIto] Panic caught inside popup_wnd_proc (msg=0x{msg:x})");
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
    }

    pub fn close_popup_window(hwnd: isize) {
        if hwnd == 0 || unsafe { IsWindow(hwnd) } == 0 {
            return;
        }
        if unsafe { DestroyWindow(hwnd) } == 0 {
            let err = unsafe { GetLastError() };
            eprintln!("[NavIto] DestroyWindow failed for popup {hwnd} (error={err})");
        }
    }

    pub fn restore_parent_focus(parent_hwnd: isize) {
        if parent_hwnd == 0 || unsafe { IsWindow(parent_hwnd) } == 0 {
            return;
        }
        unsafe {
            let _ = SetForegroundWindow(parent_hwnd);
            let _ = SetFocus(parent_hwnd);
        }
    }

    pub fn create_oauth_popup_response(
        url: &str,
        features: &NewWindowFeatures,
        parent_hwnd: isize,
        proxy: EventLoopProxy<AppEvent>,
    ) -> NewWindowResponse {
        if !url.is_empty() && !security::is_allowed_navigation_scheme(url) {
            eprintln!("[NavIto] Blocked OAuth popup with disallowed scheme: {url}");
            return NewWindowResponse::Deny;
        }

        ensure_popup_class_registered();

        let owner_hwnd = if parent_hwnd != 0 && unsafe { IsWindow(parent_hwnd) } != 0 {
            parent_hwnd
        } else {
            0
        };
        let bounds = outer_rect_for_client(compute_physical_popup_bounds(features, owner_hwnd));
        let class_name = to_wide_null(POPUP_CLASS_NAME);
        let initial_title = format_popup_title("", url);
        let title_wide = to_wide_null(&initial_title);
        let h_instance = unsafe { GetModuleHandleW(ptr::null()) };

        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class_name.as_ptr(),
                title_wide.as_ptr(),
                POPUP_WINDOW_STYLE | WS_VISIBLE,
                bounds.x,
                bounds.y,
                bounds.width,
                bounds.height,
                owner_hwnd,
                0,
                h_instance,
                ptr::null(),
            )
        };
        if hwnd == 0 {
            let err = unsafe { GetLastError() };
            eprintln!("[NavIto] CreateWindowExW failed for OAuth popup (error={err})");
            return NewWindowResponse::Deny;
        }

        if owner_hwnd != 0 {
            unsafe {
                let big_icon = SendMessageW(owner_hwnd, WM_GETICON, ICON_BIG, 0);
                if big_icon != 0 {
                    let _ = SendMessageW(hwnd, WM_SETICON, ICON_BIG, big_icon);
                }
                let small_icon = SendMessageW(owner_hwnd, WM_GETICON, ICON_SMALL, 0);
                if small_icon != 0 {
                    let _ = SendMessageW(hwnd, WM_SETICON, ICON_SMALL, small_icon);
                }
            }
        }

        let state = Box::new(PopupWndState {
            hwnd,
            parent_hwnd: owner_hwnd,
            proxy: proxy.clone(),
            controller: RefCell::new(None),
            webview: RefCell::new(None),
            close_token: Cell::new(0),
            source_token: Cell::new(0),
            title_token: Cell::new(0),
            notified_closed: Cell::new(false),
        });
        let raw_state = Box::into_raw(state);
        unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw_state as isize) };

        let controller = match create_controller_with_env(hwnd, &features.opener.environment) {
            Ok(ctrl) => ctrl,
            Err(err) => {
                eprintln!("[NavIto] Failed to create OAuth popup WebView2 controller: {err}");
                close_popup_window(hwnd);
                return NewWindowResponse::Deny;
            }
        };

        if unsafe { IsWindow(hwnd) } == 0 || unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } == 0
        {
            eprintln!("[NavIto] Popup window closed while WebView2 controller was initializing");
            if let Err(err) = unsafe { controller.Close() } {
                eprintln!("[NavIto] Failed to close orphaned popup controller: {err}");
            }
            return NewWindowResponse::Deny;
        }

        let webview = match unsafe { controller.CoreWebView2() } {
            Ok(wv) => wv,
            Err(err) => {
                eprintln!("[NavIto] Failed to retrieve CoreWebView2 from popup controller: {err}");
                if let Err(close_err) = unsafe { controller.Close() } {
                    eprintln!(
                        "[NavIto] Failed to close popup controller after CoreWebView2 error: {close_err}"
                    );
                }
                close_popup_window(hwnd);
                return NewWindowResponse::Deny;
            }
        };

        apply_controller_bounds(hwnd, &controller);
        if let Err(err) = unsafe { controller.SetIsVisible(true) } {
            eprintln!("[NavIto] popup controller.SetIsVisible(true) failed: {err}");
        }
        if let Err(err) =
            unsafe { controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) }
        {
            eprintln!("[NavIto] popup controller.MoveFocus failed: {err}");
        }

        let title_state = Arc::new(Mutex::new(PopupTitleState {
            url: url.to_string(),
            title: String::new(),
        }));

        let close_proxy = proxy.clone();
        let close_handler = WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
            if let Err(err) = close_proxy.send_event(AppEvent::PopupCloseRequested { hwnd }) {
                eprintln!("[NavIto] Failed to send PopupCloseRequested: {err}");
            }
            Ok(())
        }));
        let mut close_token = 0_i64;
        if let Err(err) =
            unsafe { webview.add_WindowCloseRequested(&close_handler, &mut close_token) }
        {
            eprintln!("[NavIto] popup add_WindowCloseRequested failed: {err}");
            close_token = 0;
        }

        let src_proxy = proxy.clone();
        let src_title_state = Arc::clone(&title_state);
        let src_handler = SourceChangedEventHandler::create(Box::new(move |sender, _| {
            let Some(view) = sender else {
                return Ok(());
            };
            let mut uri_ptr = PWSTR::null();
            if unsafe { view.Source(&mut uri_ptr) }.is_err() {
                return Ok(());
            }
            let new_url = take_pwstr(uri_ptr);
            if let Ok(mut guard) = src_title_state.lock() {
                guard.url = new_url.clone();
            }
            update_native_title(hwnd, &src_title_state);
            if let Err(err) = src_proxy.send_event(AppEvent::PopupUpdated {
                hwnd,
                url: Some(new_url),
                title: None,
            }) {
                eprintln!("[NavIto] Failed to send PopupUpdated (url): {err}");
            }
            Ok(())
        }));
        let mut source_token = 0_i64;
        if let Err(err) = unsafe { webview.add_SourceChanged(&src_handler, &mut source_token) } {
            eprintln!("[NavIto] popup add_SourceChanged failed: {err}");
            source_token = 0;
        }

        let doc_proxy = proxy.clone();
        let doc_title_state = Arc::clone(&title_state);
        let doc_handler = DocumentTitleChangedEventHandler::create(Box::new(move |sender, _| {
            let Some(view) = sender else {
                return Ok(());
            };
            let mut title_ptr = PWSTR::null();
            if unsafe { view.DocumentTitle(&mut title_ptr) }.is_err() {
                return Ok(());
            }
            let new_title = take_pwstr(title_ptr);
            if let Ok(mut guard) = doc_title_state.lock() {
                guard.title = new_title.clone();
            }
            update_native_title(hwnd, &doc_title_state);
            if let Err(err) = doc_proxy.send_event(AppEvent::PopupUpdated {
                hwnd,
                url: None,
                title: Some(new_title),
            }) {
                eprintln!("[NavIto] Failed to send PopupUpdated (title): {err}");
            }
            Ok(())
        }));
        let mut title_token = 0_i64;
        if let Err(err) =
            unsafe { webview.add_DocumentTitleChanged(&doc_handler, &mut title_token) }
        {
            eprintln!("[NavIto] popup add_DocumentTitleChanged failed: {err}");
            title_token = 0;
        }

        let latest_ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
        if latest_ptr == 0 || unsafe { IsWindow(hwnd) } == 0 {
            eprintln!("[NavIto] Popup window destroyed before storing controller state");
            if let Err(err) = unsafe { controller.Close() } {
                eprintln!("[NavIto] Failed to close popup controller: {err}");
            }
            return NewWindowResponse::Deny;
        }
        let state_ref = unsafe { &*(latest_ptr as *const PopupWndState) };
        if let Ok(mut ctrl_slot) = state_ref.controller.try_borrow_mut() {
            *ctrl_slot = Some(controller);
        }
        if let Ok(mut wv_slot) = state_ref.webview.try_borrow_mut() {
            *wv_slot = Some(webview.clone());
        }
        state_ref.close_token.set(close_token);
        state_ref.source_token.set(source_token);
        state_ref.title_token.set(title_token);

        if let Err(err) = proxy.send_event(AppEvent::PopupCreated {
            hwnd,
            parent_hwnd: owner_hwnd,
            url: url.to_string(),
            title: String::new(),
        }) {
            eprintln!("[NavIto] Failed to send PopupCreated event: {err}");
        }

        NewWindowResponse::Create { webview }
    }
}

#[cfg(target_os = "windows")]
pub fn create_oauth_popup_response(
    url: &str,
    features: &NewWindowFeatures,
    parent_hwnd: isize,
    proxy: EventLoopProxy<AppEvent>,
) -> NewWindowResponse {
    win::create_oauth_popup_response(url, features, parent_hwnd, proxy)
}

#[cfg(target_os = "windows")]
pub fn close_popup_window(hwnd: isize) {
    win::close_popup_window(hwnd);
}

#[cfg(target_os = "windows")]
pub fn restore_parent_focus(parent_hwnd: isize) {
    win::restore_parent_focus(parent_hwnd);
}

#[cfg(not(target_os = "windows"))]
pub fn create_oauth_popup_response(
    url: &str,
    _features: &NewWindowFeatures,
    _parent_hwnd: isize,
    _proxy: EventLoopProxy<AppEvent>,
) -> NewWindowResponse {
    eprintln!("[NavIto] Native OAuth popups are only implemented on Windows (url={url})");
    NewWindowResponse::Deny
}

#[cfg(not(target_os = "windows"))]
pub fn close_popup_window(_hwnd: isize) {}

#[cfg(not(target_os = "windows"))]
pub fn restore_parent_focus(_parent_hwnd: isize) {}

// --- Pruebas unitarias de popups ---

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_popup_variants() {
        assert_eq!(
            classify_new_window(true, false, None, None),
            NewWindowKind::Popup
        );
        assert_eq!(
            classify_new_window(false, true, None, None),
            NewWindowKind::Popup
        );
        assert_eq!(
            classify_new_window(false, false, Some(false), None),
            NewWindowKind::Popup
        );
        assert_eq!(
            classify_new_window(false, false, None, Some(false)),
            NewWindowKind::Popup
        );
    }

    #[test]
    fn classify_target_blank_as_tab() {
        assert_eq!(
            classify_new_window(false, false, None, None),
            NewWindowKind::Tab
        );
        assert_eq!(
            classify_new_window(false, false, Some(true), Some(true)),
            NewWindowKind::Tab
        );
    }

    #[test]
    fn compute_bounds_default_centered_on_parent() {
        let bounds = compute_popup_bounds(None, None, (100, 50, 1380, 850));
        assert_eq!(bounds.width, DEFAULT_POPUP_WIDTH);
        assert_eq!(bounds.height, DEFAULT_POPUP_HEIGHT);
        assert_eq!(bounds.x, 100 + (1280 - DEFAULT_POPUP_WIDTH) / 2);
        assert_eq!(bounds.y, 50 + (800 - DEFAULT_POPUP_HEIGHT) / 2);
    }

    #[test]
    fn compute_bounds_clamps_minimum_size() {
        let bounds =
            compute_popup_bounds(Some((200.0, 150.0)), Some((40.0, 60.0)), (0, 0, 1280, 800));
        assert_eq!(bounds.width, MIN_POPUP_WIDTH);
        assert_eq!(bounds.height, MIN_POPUP_HEIGHT);
        assert_eq!(bounds.x, 40);
        assert_eq!(bounds.y, 60);
    }

    #[test]
    fn compute_bounds_respects_valid_size_and_position() {
        let bounds = compute_popup_bounds(
            Some((600.0, 720.0)),
            Some((300.0, 120.0)),
            (0, 0, 1920, 1080),
        );
        assert_eq!(
            bounds,
            PopupBounds {
                x: 300,
                y: 120,
                width: 600,
                height: 720,
            }
        );
    }

    #[test]
    fn compute_bounds_handles_invalid_numbers() {
        let bounds = compute_popup_bounds(
            Some((f64::NAN, -50.0)),
            Some((f64::INFINITY, 10.0)),
            (0, 0, 1000, 900),
        );
        assert_eq!(bounds.width, DEFAULT_POPUP_WIDTH);
        assert_eq!(bounds.height, DEFAULT_POPUP_HEIGHT);
        assert_eq!(bounds.x, (1000 - DEFAULT_POPUP_WIDTH) / 2);
        assert_eq!(bounds.y, (900 - DEFAULT_POPUP_HEIGHT) / 2);

        let zero_bounds = compute_popup_bounds(Some((0.0, 700.0)), None, (0, 0, 1000, 900));
        assert_eq!(zero_bounds.width, DEFAULT_POPUP_WIDTH);
        assert_eq!(zero_bounds.height, 700);
    }

    #[test]
    fn format_title_always_exposes_domain() {
        assert_eq!(
            format_popup_title(
                "Sign in - Google Accounts",
                "https://accounts.google.com/o/oauth2/v2/auth"
            ),
            "Sign in - Google Accounts · accounts.google.com — NavIto"
        );
        assert_eq!(
            format_popup_title("Sign in", "https://www.github.com/login/oauth/authorize"),
            "Sign in · github.com — NavIto"
        );
        assert_eq!(
            format_popup_title("", "https://accounts.google.com/o/oauth2/v2/auth"),
            "accounts.google.com — NavIto"
        );
        assert_eq!(
            format_popup_title(
                "accounts.google.com",
                "https://accounts.google.com/o/oauth2/v2/auth"
            ),
            "accounts.google.com — NavIto"
        );
        assert_eq!(format_popup_title("", "about:blank"), "NavIto");
        assert_eq!(format_popup_title("", "not-a-valid-url"), "NavIto");
        assert_eq!(format_popup_title("Auth", ""), "Auth — NavIto");
    }

    #[test]
    fn format_title_truncates_long_title_keeping_domain() {
        let long_title = "A".repeat(140);
        let formatted = format_popup_title(&long_title, "https://accounts.google.com/signin");
        assert!(formatted.ends_with("· accounts.google.com — NavIto"));
        assert!(formatted.len() < 140);
    }
}
