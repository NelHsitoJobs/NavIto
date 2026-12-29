#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// --- Módulos del navegador ---

mod adblock_engine;
mod addons;
mod auth;
mod bookmarks;
mod browser;
mod display_audit;
mod downloads;
mod google_sync;
mod importer;
mod ipc;
mod local_ai;
mod mcp;
mod notes_fs;
mod os_integration;
mod passwords;
mod permissions;
mod popup;
mod resources;
mod screenshot;
mod scriptlets;
mod search;
mod security;
mod settings;
mod shortcuts;
mod single_instance;
mod storage;
mod tabs;
mod updater;

use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
#[cfg(target_os = "windows")]
use tao::platform::windows::WindowBuilderExtWindows;
use tao::window::WindowBuilder;

use crate::browser::{BrowserApp, FlowAction};
use crate::ipc::AppEvent;

// --- Integración de proceso Windows ---

fn startup_log_path() -> Option<std::path::PathBuf> {
    addons::navito_root().map(|root| root.join("startup.log"))
}

fn append_startup_log(message: &str) {
    use std::io::Write;

    eprintln!("[NavIto] {message}");
    let Some(path) = startup_log_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(meta) = std::fs::metadata(&path)
        && meta.len() > 128 * 1024
    {
        let _ = std::fs::remove_file(&path);
    }
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = writeln!(file, "[{ts}] {message}");
    }
}

#[cfg(target_os = "windows")]
pub struct ProcessJobGuard(isize);

#[cfg(target_os = "windows")]
impl ProcessJobGuard {
    pub fn raw_handle(&self) -> isize {
        self.0
    }
}

#[cfg(not(target_os = "windows"))]
pub struct ProcessJobGuard;

#[cfg(not(target_os = "windows"))]
impl ProcessJobGuard {
    pub fn raw_handle(&self) -> isize {
        0
    }
}

#[cfg(target_os = "windows")]
impl Drop for ProcessJobGuard {
    fn drop(&mut self) {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn CloseHandle(h_object: *mut std::ffi::c_void) -> i32;
        }
        if self.0 != 0 {
            unsafe {
                let _ = CloseHandle(self.0 as *mut std::ffi::c_void);
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn init_windows_process_grouping() -> Option<ProcessJobGuard> {
    use std::ffi::c_void;
    use std::ptr;

    #[repr(C)]
    #[derive(Default)]
    struct JobObjectBasicLimitInformation {
        per_process_user_time_limit: i64,
        per_job_user_time_limit: i64,
        limit_flags: u32,
        minimum_working_set_size: usize,
        maximum_working_set_size: usize,
        active_process_limit: u32,
        affinity: usize,
        priority_class: u32,
        scheduling_class: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct IoCounters {
        read_operation_count: u64,
        write_operation_count: u64,
        other_operation_count: u64,
        read_transfer_count: u64,
        write_transfer_count: u64,
        other_transfer_count: u64,
    }

    #[repr(C)]
    #[derive(Default)]
    struct JobObjectExtendedLimitInformation {
        basic_limit_information: JobObjectBasicLimitInformation,
        io_info: IoCounters,
        process_memory_limit: usize,
        job_memory_limit: usize,
        peak_process_memory_used: usize,
        peak_job_memory_used: usize,
    }

    const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS: u32 = 9;
    const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;
    const JOB_OBJECT_LIMIT_BREAKAWAY_OK: u32 = 0x0000_0800;

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SetCurrentProcessExplicitAppUserModelID(app_id: *const u16) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateJobObjectW(lp_job_attributes: *mut c_void, lp_name: *const u16) -> isize;
        fn SetInformationJobObject(
            h_job: isize,
            job_object_information_class: u32,
            lp_job_object_information: *const c_void,
            cb_job_object_information_length: u32,
        ) -> i32;
        fn AssignProcessToJobObject(h_job: isize, h_process: isize) -> i32;
        fn GetCurrentProcess() -> isize;
        fn GetLastError() -> u32;
        fn CloseHandle(h_object: *mut c_void) -> i32;
    }

    let app_id: Vec<u16> = "NelHsitoJobs.NavIto"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let aumid_hr = SetCurrentProcessExplicitAppUserModelID(app_id.as_ptr());
        if aumid_hr < 0 {
            append_startup_log(&format!(
                "SetCurrentProcessExplicitAppUserModelID aviso HRESULT=0x{:08x}",
                aumid_hr as u32
            ));
        }
        let job = CreateJobObjectW(ptr::null_mut(), ptr::null());
        if job == 0 {
            append_startup_log(&format!(
                "CreateJobObjectW failed (error={}); continuing without Job Object",
                GetLastError()
            ));
            return None;
        }
        let mut info = JobObjectExtendedLimitInformation::default();
        info.basic_limit_information.limit_flags =
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_BREAKAWAY_OK;
        let configured = SetInformationJobObject(
            job,
            JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS,
            (&info as *const JobObjectExtendedLimitInformation).cast::<c_void>(),
            std::mem::size_of::<JobObjectExtendedLimitInformation>() as u32,
        );
        if configured == 0 {
            append_startup_log(&format!(
                "SetInformationJobObject failed (error={}); continuing without Job Object",
                GetLastError()
            ));
            let _ = CloseHandle(job as *mut c_void);
            return None;
        }
        let assigned = AssignProcessToJobObject(job, GetCurrentProcess());
        if assigned == 0 {
            append_startup_log(&format!(
                "AssignProcessToJobObject rejected (error={}); continuing without Job Object",
                GetLastError()
            ));
            let _ = CloseHandle(job as *mut c_void);
            return None;
        }
        Some(ProcessJobGuard(job))
    }
}

// --- Punto de entrada ---

fn show_startup_error(message: &str) {
    let _ = rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("NavIto — Startup Error")
        .set_description(message)
        .set_buttons(rfd::MessageButtons::Ok)
        .show();
}

fn main() {
    #[cfg(target_os = "windows")]
    let job_guard = init_windows_process_grouping();
    #[cfg(not(target_os = "windows"))]
    let job_guard: Option<ProcessJobGuard> = None;

    if std::env::args().skip(1).any(|arg| arg == "--mcp") {
        mcp::run_stdio_bridge();
        return;
    }

    updater::init_log();
    updater::cleanup_old_binary();

    let post_update_wait = std::env::args()
        .skip(1)
        .any(|arg| arg == updater::POST_UPDATE_WAIT_ARG);
    if post_update_wait {
        single_instance::wait_for_previous_instance_exit(std::time::Duration::from_secs(5));
    }

    let launch_url = single_instance::extract_launch_url_from_args();
    if !post_update_wait
        && matches!(
            single_instance::check_or_forward(launch_url.as_deref()),
            single_instance::SingleInstanceOutcome::Forwarded
        )
    {
        return;
    }

    let event_loop = EventLoopBuilder::<AppEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    single_instance::start_listener(proxy.clone());

    #[allow(unused_mut)]
    let mut window_builder = WindowBuilder::new()
        .with_title("NavIto")
        .with_decorations(false)
        .with_transparent(true)
        .with_window_icon(browser::load_window_icon())
        .with_inner_size(LogicalSize::new(1280.0, 800.0))
        .with_min_inner_size(LogicalSize::new(640.0, 420.0));

    #[cfg(target_os = "windows")]
    {
        window_builder = window_builder.with_taskbar_icon(browser::load_window_icon());
    }

    let window = match window_builder.build(&event_loop) {
        Ok(window) => window,
        Err(err) => {
            show_startup_error(&format!("Could not create the main window:\n{err}"));
            return;
        }
    };

    let mut app = match BrowserApp::new(window, proxy, job_guard) {
        Ok(app) => app,
        Err(err) => {
            show_startup_error(&format!(
                "Could not initialize NavIto:\n{err}\n\nVerify that Microsoft Edge WebView2 Runtime is installed."
            ));
            return;
        }
    };
    if let Some(url) = launch_url {
        app.open_external_url(Some(url));
    }

    event_loop.run(move |event, target, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::WindowEvent {
                window_id,
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if app.handle_close_requested(window_id) {
                    app.save_session();
                    app.mark_clean_exit();
                    *control_flow = ControlFlow::Exit;
                }
            }
            Event::WindowEvent {
                window_id,
                event: WindowEvent::Resized(size),
                ..
            } => {
                app.handle_resize(window_id, size);
            }
            Event::WindowEvent {
                window_id,
                event: WindowEvent::ScaleFactorChanged { new_inner_size, .. },
                ..
            } => {
                app.handle_scale_factor_changed(window_id, *new_inner_size);
            }
            Event::WindowEvent {
                window_id,
                event: WindowEvent::Moved(_),
                ..
            } => {
                app.handle_moved(window_id);
            }
            Event::WindowEvent {
                window_id,
                event: WindowEvent::Focused(focused),
                ..
            } => {
                app.handle_window_focused(window_id, focused);
            }
            Event::WindowEvent {
                window_id,
                event: WindowEvent::KeyboardInput { event: key_ev, .. },
                ..
            } => {
                if key_ev.state == tao::event::ElementState::Pressed {
                    app.handle_host_key_pressed(window_id, key_ev.physical_key, target);
                }
            }
            Event::UserEvent(app_event) => {
                if matches!(app.handle_event(app_event, target), FlowAction::Exit) {
                    app.mark_clean_exit();
                    *control_flow = ControlFlow::Exit;
                }
            }
            _ => {}
        }
    });
}
