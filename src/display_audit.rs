// --- Auditoría y diagnóstico multimonitor ---

#[cfg(debug_assertions)]
use std::fs::{self, OpenOptions};
#[cfg(debug_assertions)]
use std::io::Write;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tao::window::Window;
use wry::WebView;

use crate::addons::navito_root;
use crate::settings::PhysRect;

#[cfg(debug_assertions)]
const MAX_AUDIT_LOG_BYTES: u64 = 200 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RectSnapshot {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl From<PhysRect> for RectSnapshot {
    fn from(r: PhysRect) -> Self {
        Self {
            x: r.x,
            y: r.y,
            width: r.width,
            height: r.height,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MonitorSnapshot {
    pub handle: isize,
    pub rc_monitor: RectSnapshot,
    pub rc_work: RectSnapshot,
    pub dpi: u32,
    pub scale: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WebViewAuditEntry {
    pub role: String,
    pub url: String,
    pub hwnd: isize,
    pub parent_hwnd: isize,
    pub actual_rect: RectSnapshot,
    pub expected_rect: RectSnapshot,
    pub controller_bounds: RectSnapshot,
    pub visible: bool,
    pub expected_visible: bool,
    pub bg_color: (u8, u8, u8, u8),
    pub expected_transparent: bool,
    pub child_dpi: u32,
    pub z_index: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AuditIssue {
    pub severity: String,
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DisplayAuditReport {
    pub timestamp_ms: u64,
    pub reason: String,
    pub window_label: String,
    pub parent_hwnd: isize,
    pub parent_dpi: u32,
    pub parent_scale: f64,
    pub client_width: u32,
    pub client_height: u32,
    pub outer_rect: RectSnapshot,
    pub is_maximized: bool,
    pub ex_style: u32,
    pub monitor: Option<MonitorSnapshot>,
    pub expected_chrome: RectSnapshot,
    pub expected_content: RectSnapshot,
    pub entries: Vec<WebViewAuditEntry>,
    pub issues: Vec<AuditIssue>,
    pub passed: bool,
}

// --- Evaluación de invariantes ---

fn rect_close(a: &RectSnapshot, b: &RectSnapshot, tol: i32) -> bool {
    (a.x - b.x).abs() <= tol
        && (a.y - b.y).abs() <= tol
        && (a.width as i32 - b.width as i32).abs() <= tol
        && (a.height as i32 - b.height as i32).abs() <= tol
}

fn rects_overlap(a: &RectSnapshot, b: &RectSnapshot) -> bool {
    let ax2 = a.x + a.width as i32;
    let ay2 = a.y + a.height as i32;
    let bx2 = b.x + b.width as i32;
    let by2 = b.y + b.height as i32;
    a.x < bx2 && ax2 > b.x && a.y < by2 && ay2 > b.y
}

pub fn evaluate_invariants(report: &mut DisplayAuditReport) {
    let mut issues = Vec::new();

    if rects_overlap(&report.expected_chrome, &report.expected_content) {
        issues.push(AuditIssue {
            severity: "error".to_string(),
            code: "CHROME_CONTENT_OVERLAP".to_string(),
            message: format!(
                "chrome {:?} se solapa con content {:?}",
                report.expected_chrome, report.expected_content
            ),
        });
    }

    let covered_horizontal = report.expected_chrome.x == 0
        && report.expected_chrome.y == 0
        && report.expected_chrome.width == report.client_width
        && report.expected_content.width == report.client_width
        && report.expected_chrome.height + report.expected_content.height == report.client_height;
    let covered_sidebar = report.expected_chrome.x == 0
        && report.expected_chrome.y == 0
        && report.expected_chrome.height == report.client_height
        && report.expected_content.height == report.client_height
        && report.expected_chrome.width + report.expected_content.width == report.client_width;

    if !covered_horizontal && !covered_sidebar {
        issues.push(AuditIssue {
            severity: "error".to_string(),
            code: "CLIENT_AREA_GAP".to_string(),
            message: format!(
                "chrome {:?} + content {:?} no cubren cliente {}x{}",
                report.expected_chrome,
                report.expected_content,
                report.client_width,
                report.client_height
            ),
        });
    }

    let chrome_entry = report.entries.iter().find(|e| e.role == "chrome_ui");
    let min_visible_tab_z = report
        .entries
        .iter()
        .filter(|e| e.role.starts_with("tab:") && e.expected_visible && e.visible)
        .map(|e| e.z_index)
        .min();

    if let (Some(chrome), Some(tab_z)) = (chrome_entry, min_visible_tab_z)
        && chrome.z_index > tab_z
    {
        issues.push(AuditIssue {
            severity: "error".to_string(),
            code: "CHROME_Z_ORDER_BELOW_CONTENT".to_string(),
            message: format!(
                "chrome_ui z={} quedó debajo de pestaña visible z={}",
                chrome.z_index, tab_z
            ),
        });
    }

    for entry in &report.entries {
        if entry.expected_visible && !entry.visible {
            issues.push(AuditIssue {
                severity: "error".to_string(),
                code: "EXPECTED_VISIBLE_HIDDEN".to_string(),
                message: format!("{} debería ser visible pero está oculto", entry.role),
            });
        }
        if !entry.expected_visible && entry.visible {
            issues.push(AuditIssue {
                severity: "error".to_string(),
                code: "HIDDEN_TAB_VISIBLE".to_string(),
                message: format!("{} debería estar oculto pero sigue visible", entry.role),
            });
        }

        if entry.expected_visible {
            if !rect_close(&entry.actual_rect, &entry.expected_rect, 1) {
                let code = if entry.role == "chrome_ui" {
                    "CHROME_BOUNDS_DRIFT"
                } else {
                    "CONTENT_BOUNDS_DRIFT"
                };
                issues.push(AuditIssue {
                    severity: "error".to_string(),
                    code: code.to_string(),
                    message: format!(
                        "{} actual {:?} != esperado {:?}",
                        entry.role, entry.actual_rect, entry.expected_rect
                    ),
                });
            }

            if (entry.controller_bounds.width as i32 - entry.actual_rect.width as i32).abs() > 1
                || (entry.controller_bounds.height as i32 - entry.actual_rect.height as i32).abs()
                    > 1
            {
                issues.push(AuditIssue {
                    severity: "error".to_string(),
                    code: "CONTROLLER_HWND_MISMATCH".to_string(),
                    message: format!(
                        "{} controller {}x{} != hwnd {}x{}",
                        entry.role,
                        entry.controller_bounds.width,
                        entry.controller_bounds.height,
                        entry.actual_rect.width,
                        entry.actual_rect.height
                    ),
                });
            }

            if report.parent_dpi > 0 && entry.child_dpi > 0 && entry.child_dpi != report.parent_dpi
            {
                issues.push(AuditIssue {
                    severity: "error".to_string(),
                    code: "CHILD_DPI_MISMATCH".to_string(),
                    message: format!(
                        "{} dpi {} != padre dpi {}",
                        entry.role, entry.child_dpi, report.parent_dpi
                    ),
                });
            }

            let actual_alpha = entry.bg_color.3;
            if entry.expected_transparent && actual_alpha != 0 {
                issues.push(AuditIssue {
                    severity: "error".to_string(),
                    code: "SURFACE_ALPHA_MISMATCH".to_string(),
                    message: format!(
                        "{} ({}) requiere alpha 0 pero tiene {:?}",
                        entry.role, entry.url, entry.bg_color
                    ),
                });
            } else if !entry.expected_transparent && actual_alpha != 255 {
                issues.push(AuditIssue {
                    severity: "error".to_string(),
                    code: "SURFACE_ALPHA_MISMATCH".to_string(),
                    message: format!(
                        "{} ({}) requiere alpha 255 pero tiene {:?}",
                        entry.role, entry.url, entry.bg_color
                    ),
                });
            }
        }
    }

    report.passed = issues.iter().all(|i| i.severity != "error");
    report.issues = issues;
}

// --- Captura nativa en Windows ---

pub struct AuditTarget<'a> {
    pub role: String,
    pub url: String,
    pub webview: &'a WebView,
    pub expected_rect: PhysRect,
    pub expected_visible: bool,
    pub expected_transparent: bool,
}

#[cfg(target_os = "windows")]
pub fn capture_window_audit(
    window: &Window,
    window_label: &str,
    reason: &str,
    expected_chrome: PhysRect,
    expected_content: PhysRect,
    targets: &[AuditTarget<'_>],
) -> DisplayAuditReport {
    use tao::platform::windows::WindowExtWindows;
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_COLOR, ICoreWebView2Controller2,
    };
    use windows_core::{BOOL, Interface};
    use wry::WebViewExtWindows;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct WinRect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct WinPoint {
        x: i32,
        y: i32,
    }
    #[repr(C)]
    struct MonitorInfo {
        cb_size: u32,
        rc_monitor: WinRect,
        rc_work: WinRect,
        dw_flags: u32,
    }

    const MONITOR_DEFAULTTONEAREST: u32 = 2;
    const GWL_EXSTYLE: i32 = -20;
    const GW_HWNDPREV: u32 = 3;

    unsafe extern "system" {
        fn GetClientRect(hwnd: isize, lp_rect: *mut WinRect) -> i32;
        fn GetWindowRect(hwnd: isize, lp_rect: *mut WinRect) -> i32;
        fn ScreenToClient(hwnd: isize, lp_point: *mut WinPoint) -> i32;
        fn GetDpiForWindow(hwnd: isize) -> u32;
        fn GetWindowLongW(hwnd: isize, n_index: i32) -> i32;
        fn GetWindow(hwnd: isize, u_cmd: u32) -> isize;
        fn MonitorFromWindow(hwnd: isize, dw_flags: u32) -> isize;
        fn GetMonitorInfoW(hmonitor: isize, lpmi: *mut MonitorInfo) -> i32;
    }

    let parent_hwnd = window.hwnd();
    let mut client_rc = WinRect::default();
    let _ = unsafe { GetClientRect(parent_hwnd, &mut client_rc) };
    let client_width = (client_rc.right - client_rc.left).max(0) as u32;
    let client_height = (client_rc.bottom - client_rc.top).max(0) as u32;

    let mut outer_rc = WinRect::default();
    let _ = unsafe { GetWindowRect(parent_hwnd, &mut outer_rc) };
    let outer_rect = RectSnapshot {
        x: outer_rc.left,
        y: outer_rc.top,
        width: (outer_rc.right - outer_rc.left).max(0) as u32,
        height: (outer_rc.bottom - outer_rc.top).max(0) as u32,
    };

    let parent_dpi = unsafe { GetDpiForWindow(parent_hwnd) };
    let parent_scale = if parent_dpi > 0 {
        parent_dpi as f64 / 96.0
    } else {
        window.scale_factor()
    };
    let ex_style = unsafe { GetWindowLongW(parent_hwnd, GWL_EXSTYLE) } as u32;

    let hmon = unsafe { MonitorFromWindow(parent_hwnd, MONITOR_DEFAULTTONEAREST) };
    let monitor = if hmon != 0 {
        let mut mi = MonitorInfo {
            cb_size: std::mem::size_of::<MonitorInfo>() as u32,
            rc_monitor: WinRect::default(),
            rc_work: WinRect::default(),
            dw_flags: 0,
        };
        if unsafe { GetMonitorInfoW(hmon, &mut mi) } != 0 {
            Some(MonitorSnapshot {
                handle: hmon,
                rc_monitor: RectSnapshot {
                    x: mi.rc_monitor.left,
                    y: mi.rc_monitor.top,
                    width: (mi.rc_monitor.right - mi.rc_monitor.left).max(0) as u32,
                    height: (mi.rc_monitor.bottom - mi.rc_monitor.top).max(0) as u32,
                },
                rc_work: RectSnapshot {
                    x: mi.rc_work.left,
                    y: mi.rc_work.top,
                    width: (mi.rc_work.right - mi.rc_work.left).max(0) as u32,
                    height: (mi.rc_work.bottom - mi.rc_work.top).max(0) as u32,
                },
                dpi: parent_dpi,
                scale: parent_scale,
            })
        } else {
            None
        }
    } else {
        None
    };

    let mut entries = Vec::with_capacity(targets.len());
    for target in targets {
        let ctrl = target.webview.controller();
        let mut child_hwnd_raw = windows::Win32::Foundation::HWND::default();
        let _ = unsafe { ctrl.ParentWindow(&mut child_hwnd_raw) };
        let child_hwnd = child_hwnd_raw.0 as isize;

        let mut wr = WinRect::default();
        let _ = unsafe { GetWindowRect(child_hwnd, &mut wr) };
        let mut pt = WinPoint {
            x: wr.left,
            y: wr.top,
        };
        let _ = unsafe { ScreenToClient(parent_hwnd, &mut pt) };
        let actual_rect = RectSnapshot {
            x: pt.x,
            y: pt.y,
            width: (wr.right - wr.left).max(0) as u32,
            height: (wr.bottom - wr.top).max(0) as u32,
        };

        let mut cb = windows::Win32::Foundation::RECT::default();
        let _ = unsafe { ctrl.Bounds(&mut cb) };
        let controller_bounds = RectSnapshot {
            x: cb.left,
            y: cb.top,
            width: (cb.right - cb.left).max(0) as u32,
            height: (cb.bottom - cb.top).max(0) as u32,
        };

        let mut vis = BOOL::default();
        let _ = unsafe { ctrl.IsVisible(&mut vis) };

        let mut bg = COREWEBVIEW2_COLOR::default();
        if let Ok(ctrl2) = ctrl.cast::<ICoreWebView2Controller2>() {
            let _ = unsafe { ctrl2.DefaultBackgroundColor(&mut bg) };
        }

        let child_dpi = if child_hwnd != 0 {
            unsafe { GetDpiForWindow(child_hwnd) }
        } else {
            0
        };

        let mut z_index = 0usize;
        let mut cursor = unsafe { GetWindow(child_hwnd, GW_HWNDPREV) };
        while cursor != 0 && z_index < 128 {
            z_index += 1;
            cursor = unsafe { GetWindow(cursor, GW_HWNDPREV) };
        }

        entries.push(WebViewAuditEntry {
            role: target.role.clone(),
            url: target.url.clone(),
            hwnd: child_hwnd,
            parent_hwnd,
            actual_rect,
            expected_rect: target.expected_rect.into(),
            controller_bounds,
            visible: vis.as_bool(),
            expected_visible: target.expected_visible,
            bg_color: (bg.R, bg.G, bg.B, bg.A),
            expected_transparent: target.expected_transparent,
            child_dpi,
            z_index,
        });
    }

    let mut report = DisplayAuditReport {
        timestamp_ms: now_ms(),
        reason: reason.to_string(),
        window_label: window_label.to_string(),
        parent_hwnd,
        parent_dpi,
        parent_scale,
        client_width,
        client_height,
        outer_rect,
        is_maximized: window.is_maximized(),
        ex_style,
        monitor,
        expected_chrome: expected_chrome.into(),
        expected_content: expected_content.into(),
        entries,
        issues: Vec::new(),
        passed: true,
    };
    evaluate_invariants(&mut report);
    report
}

#[cfg(not(target_os = "windows"))]
pub fn capture_window_audit(
    window: &Window,
    window_label: &str,
    reason: &str,
    expected_chrome: PhysRect,
    expected_content: PhysRect,
    _targets: &[AuditTarget<'_>],
) -> DisplayAuditReport {
    let size = window.inner_size();
    let mut report = DisplayAuditReport {
        timestamp_ms: now_ms(),
        reason: reason.to_string(),
        window_label: window_label.to_string(),
        parent_hwnd: 0,
        parent_dpi: (window.scale_factor() * 96.0).round() as u32,
        parent_scale: window.scale_factor(),
        client_width: size.width,
        client_height: size.height,
        outer_rect: RectSnapshot {
            x: 0,
            y: 0,
            width: size.width,
            height: size.height,
        },
        is_maximized: window.is_maximized(),
        ex_style: 0,
        monitor: None,
        expected_chrome: expected_chrome.into(),
        expected_content: expected_content.into(),
        entries: Vec::new(),
        issues: Vec::new(),
        passed: true,
    };
    evaluate_invariants(&mut report);
    report
}

// --- Persistencia de log ---

pub fn audit_log_path() -> Option<PathBuf> {
    navito_root().map(|root| root.join("display_audit.log"))
}

#[cfg(debug_assertions)]
pub fn append_audit_log(report: &DisplayAuditReport) {
    let Some(path) = audit_log_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(meta) = fs::metadata(&path)
        && meta.len() > MAX_AUDIT_LOG_BYTES
    {
        let _ = fs::remove_file(&path);
    }
    let Ok(line) = serde_json::to_string(report) else {
        return;
    };
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "{line}");
    }
}

pub fn format_summary(report: &DisplayAuditReport) -> String {
    if report.passed {
        format!(
            "OK · {}x{} @ {}% (DPI {}) · {} WebViews verificados",
            report.client_width,
            report.client_height,
            (report.parent_scale * 100.0).round() as u32,
            report.parent_dpi,
            report.entries.len()
        )
    } else {
        format!(
            "{} problemas detectados · {}x{} @ {}% (DPI {})",
            report.issues.len(),
            report.client_width,
            report.client_height,
            (report.parent_scale * 100.0).round() as u32,
            report.parent_dpi
        )
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

// --- Pruebas unitarias de auditoría ---

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_report() -> DisplayAuditReport {
        DisplayAuditReport {
            timestamp_ms: 0,
            reason: "test".to_string(),
            window_label: "main".to_string(),
            parent_hwnd: 1,
            parent_dpi: 120,
            parent_scale: 1.25,
            client_width: 1080,
            client_height: 1920,
            outer_rect: RectSnapshot {
                x: 0,
                y: 0,
                width: 1080,
                height: 1920,
            },
            is_maximized: true,
            ex_style: 0,
            monitor: None,
            expected_chrome: RectSnapshot {
                x: 0,
                y: 0,
                width: 1080,
                height: 98,
            },
            expected_content: RectSnapshot {
                x: 0,
                y: 98,
                width: 1080,
                height: 1822,
            },
            entries: vec![
                WebViewAuditEntry {
                    role: "chrome_ui".to_string(),
                    url: "app://ui".to_string(),
                    hwnd: 10,
                    parent_hwnd: 1,
                    actual_rect: RectSnapshot {
                        x: 0,
                        y: 0,
                        width: 1080,
                        height: 98,
                    },
                    expected_rect: RectSnapshot {
                        x: 0,
                        y: 0,
                        width: 1080,
                        height: 98,
                    },
                    controller_bounds: RectSnapshot {
                        x: 0,
                        y: 0,
                        width: 1080,
                        height: 98,
                    },
                    visible: true,
                    expected_visible: true,
                    bg_color: (0, 0, 0, 0),
                    expected_transparent: true,
                    child_dpi: 120,
                    z_index: 0,
                },
                WebViewAuditEntry {
                    role: "tab:1".to_string(),
                    url: "app://newtab".to_string(),
                    hwnd: 11,
                    parent_hwnd: 1,
                    actual_rect: RectSnapshot {
                        x: 0,
                        y: 98,
                        width: 1080,
                        height: 1822,
                    },
                    expected_rect: RectSnapshot {
                        x: 0,
                        y: 98,
                        width: 1080,
                        height: 1822,
                    },
                    controller_bounds: RectSnapshot {
                        x: 0,
                        y: 98,
                        width: 1080,
                        height: 1822,
                    },
                    visible: true,
                    expected_visible: true,
                    bg_color: (0, 0, 0, 0),
                    expected_transparent: true,
                    child_dpi: 120,
                    z_index: 1,
                },
            ],
            issues: Vec::new(),
            passed: false,
        }
    }

    #[test]
    fn clean_vertical_monitor_layout_passes_audit() {
        let mut r = valid_report();
        evaluate_invariants(&mut r);
        assert!(r.passed);
        assert!(r.issues.is_empty());
    }

    #[test]
    fn detects_drift_dpi_alpha_and_z_order_bugs() {
        let mut r = valid_report();
        r.entries[0].z_index = 2;
        r.entries[1].actual_rect.width = 1040;
        r.entries[1].controller_bounds.width = 1080;
        r.entries[1].child_dpi = 96;
        r.entries[1].bg_color = (194, 195, 197, 255);
        evaluate_invariants(&mut r);

        let codes: Vec<&str> = r.issues.iter().map(|i| i.code.as_str()).collect();
        assert!(!r.passed);
        assert!(codes.contains(&"CHROME_Z_ORDER_BELOW_CONTENT"));
        assert!(codes.contains(&"CONTENT_BOUNDS_DRIFT"));
        assert!(codes.contains(&"CONTROLLER_HWND_MISMATCH"));
        assert!(codes.contains(&"CHILD_DPI_MISMATCH"));
        assert!(codes.contains(&"SURFACE_ALPHA_MISMATCH"));
    }

    #[test]
    fn detects_overlap_and_client_area_gap() {
        let mut r = valid_report();
        r.expected_content.y = 80;
        r.expected_content.height = 1800;
        evaluate_invariants(&mut r);

        let codes: Vec<&str> = r.issues.iter().map(|i| i.code.as_str()).collect();
        assert!(!r.passed);
        assert!(codes.contains(&"CHROME_CONTENT_OVERLAP"));
        assert!(codes.contains(&"CLIENT_AREA_GAP"));
    }
}
