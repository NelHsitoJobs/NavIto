// --- Instancia única y enlaces externos ---

use std::path::Path;

use tao::event_loop::EventLoopProxy;

use crate::ipc::AppEvent;

#[cfg(target_os = "windows")]
const PIPE_NAME: &str = r"\\.\pipe\navito_browser_ipc";
#[cfg(not(target_os = "windows"))]
const SOCKET_PATH: &str = "/tmp/navito_browser.sock";

const FOCUS_TOKEN: &str = "__NAVITO_FOCUS__";

pub enum SingleInstanceOutcome {
    Primary,
    Forwarded,
}

pub fn extract_launch_url_from_args() -> Option<String> {
    extract_launch_url(std::env::args().skip(1))
}

pub fn extract_launch_url<I, S>(args: I) -> Option<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    for raw in args {
        let trimmed = raw.as_ref().trim();
        if trimmed.is_empty() || trimmed.starts_with('-') {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("http://") || lower.starts_with("https://") {
            return Some(trimmed.to_string());
        }
        if lower.ends_with(".html") || lower.ends_with(".htm") {
            if lower.starts_with("file://") {
                return Some(trimmed.to_string());
            }
            let path = Path::new(trimmed);
            let abs = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
            let mut normalized = abs.to_string_lossy().replace('\\', "/");
            if let Some(stripped) = normalized.strip_prefix("//?/") {
                normalized = stripped.to_string();
            }
            return Some(format!("file:///{normalized}"));
        }
    }
    None
}

fn parse_incoming_message(raw: &str) -> Option<Option<String>> {
    let clean = raw.trim_matches(|c: char| c.is_control() || c.is_whitespace());
    if clean.is_empty() || clean == FOCUS_TOKEN {
        return Some(None);
    }
    Some(extract_launch_url([clean]).or_else(|| {
        let lower = clean.to_ascii_lowercase();
        if lower.starts_with("file://") {
            Some(clean.to_string())
        } else {
            None
        }
    }))
}

// --- Implementación Named Pipe en Windows ---

#[cfg(target_os = "windows")]
mod platform {
    use std::ffi::c_void;
    use std::ptr;

    use super::*;

    type Handle = *mut c_void;

    const INVALID_HANDLE_VALUE: Handle = (-1_isize) as Handle;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const OPEN_EXISTING: u32 = 3;
    const PIPE_ACCESS_INBOUND: u32 = 0x0000_0001;
    const PIPE_TYPE_BYTE: u32 = 0x0000_0000;
    const PIPE_READMODE_BYTE: u32 = 0x0000_0000;
    const PIPE_WAIT: u32 = 0x0000_0000;
    const PIPE_UNLIMITED_INSTANCES: u32 = 255;

    unsafe extern "system" {
        fn CreateNamedPipeW(
            lp_name: *const u16,
            dw_open_mode: u32,
            dw_pipe_mode: u32,
            n_max_instances: u32,
            n_out_buffer_size: u32,
            n_in_buffer_size: u32,
            n_default_timeout: u32,
            lp_security_attributes: *mut c_void,
        ) -> Handle;
        fn ConnectNamedPipe(h_named_pipe: Handle, lp_overlapped: *mut c_void) -> i32;
        fn DisconnectNamedPipe(h_named_pipe: Handle) -> i32;
        fn CreateFileW(
            lp_file_name: *const u16,
            dw_desired_access: u32,
            dw_share_mode: u32,
            lp_security_attributes: *mut c_void,
            dw_creation_disposition: u32,
            dw_flags_and_attributes: u32,
            h_template_file: Handle,
        ) -> Handle;
        fn WriteFile(
            h_file: Handle,
            lp_buffer: *const u8,
            n_number_of_bytes_to_write: u32,
            lp_number_of_bytes_written: *mut u32,
            lp_overlapped: *mut c_void,
        ) -> i32;
        fn ReadFile(
            h_file: Handle,
            lp_buffer: *mut u8,
            n_number_of_bytes_to_read: u32,
            lp_number_of_bytes_read: *mut u32,
            lp_overlapped: *mut c_void,
        ) -> i32;
        fn CloseHandle(h_object: Handle) -> i32;
    }

    fn to_wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn is_instance_running() -> bool {
        let pipe = to_wide(PIPE_NAME);
        let handle = unsafe {
            CreateFileW(
                pipe.as_ptr(),
                0,
                0,
                ptr::null_mut(),
                OPEN_EXISTING,
                0,
                ptr::null_mut(),
            )
        };
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            return false;
        }
        unsafe {
            let _ = CloseHandle(handle);
        }
        true
    }

    pub fn try_forward(url: Option<&str>) -> bool {
        let pipe = to_wide(PIPE_NAME);
        let handle = unsafe {
            CreateFileW(
                pipe.as_ptr(),
                GENERIC_WRITE,
                0,
                ptr::null_mut(),
                OPEN_EXISTING,
                0,
                ptr::null_mut(),
            )
        };
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            return false;
        }
        let payload = url.unwrap_or(FOCUS_TOKEN).as_bytes();
        let mut written = 0_u32;
        let ok = unsafe {
            WriteFile(
                handle,
                payload.as_ptr(),
                payload.len() as u32,
                &mut written,
                ptr::null_mut(),
            ) != 0
        };
        unsafe {
            let _ = CloseHandle(handle);
        }
        ok
    }

    pub fn spawn_server(proxy: EventLoopProxy<AppEvent>) {
        let pipe = to_wide(PIPE_NAME);
        std::thread::spawn(move || {
            loop {
                let handle = unsafe {
                    CreateNamedPipeW(
                        pipe.as_ptr(),
                        PIPE_ACCESS_INBOUND,
                        PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                        PIPE_UNLIMITED_INSTANCES,
                        4096,
                        4096,
                        0,
                        ptr::null_mut(),
                    )
                };
                if handle.is_null() || handle == INVALID_HANDLE_VALUE {
                    std::thread::sleep(std::time::Duration::from_millis(250));
                    continue;
                }
                let connected = unsafe { ConnectNamedPipe(handle, ptr::null_mut()) != 0 };
                if connected {
                    let mut buf = vec![0_u8; 4096];
                    let mut bytes_read = 0_u32;
                    let read_ok = unsafe {
                        ReadFile(
                            handle,
                            buf.as_mut_ptr(),
                            buf.len() as u32,
                            &mut bytes_read,
                            ptr::null_mut(),
                        ) != 0
                    };
                    if read_ok && bytes_read > 0 {
                        let raw = String::from_utf8_lossy(&buf[..bytes_read as usize]);
                        if let Some(url) = parse_incoming_message(&raw) {
                            let _ = proxy.send_event(AppEvent::ExternalOpen { url });
                        }
                    }
                    unsafe {
                        let _ = DisconnectNamedPipe(handle);
                    }
                }
                unsafe {
                    let _ = CloseHandle(handle);
                }
            }
        });
    }
}

// --- Implementación Unix Socket en Linux ---

#[cfg(not(target_os = "windows"))]
mod platform {
    use std::io::{Read, Write};
    use std::os::unix::net::{UnixListener, UnixStream};

    use super::*;

    pub fn is_instance_running() -> bool {
        UnixStream::connect(SOCKET_PATH).is_ok()
    }

    pub fn try_forward(url: Option<&str>) -> bool {
        let Ok(mut stream) = UnixStream::connect(SOCKET_PATH) else {
            return false;
        };
        let payload = url.unwrap_or(FOCUS_TOKEN).as_bytes();
        stream.write_all(payload).is_ok()
    }

    pub fn spawn_server(proxy: EventLoopProxy<AppEvent>) {
        let _ = std::fs::remove_file(SOCKET_PATH);
        let Ok(listener) = UnixListener::bind(SOCKET_PATH) else {
            return;
        };
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut reader = stream;
                let mut raw = String::new();
                if reader.read_to_string(&mut raw).is_ok() {
                    if let Some(url) = parse_incoming_message(&raw) {
                        let _ = proxy.send_event(AppEvent::ExternalOpen { url });
                    }
                }
            }
        });
    }
}

pub fn wait_for_previous_instance_exit(timeout: std::time::Duration) {
    let deadline = std::time::Instant::now() + timeout;
    while platform::is_instance_running() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(120));
    }
}

pub fn check_or_forward(url: Option<&str>) -> SingleInstanceOutcome {
    if platform::try_forward(url) {
        SingleInstanceOutcome::Forwarded
    } else {
        SingleInstanceOutcome::Primary
    }
}

pub fn start_listener(proxy: EventLoopProxy<AppEvent>) {
    platform::spawn_server(proxy);
}

// --- Pruebas unitarias de instancia única ---

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_http_and_html_urls() {
        assert_eq!(
            extract_launch_url(["--flag", "https://example.com/path"]),
            Some("https://example.com/path".to_string())
        );
        assert_eq!(
            extract_launch_url(["http://localhost:8080"]),
            Some("http://localhost:8080".to_string())
        );
        let html = extract_launch_url(["file:///C:/temp/index.html"]);
        assert_eq!(html, Some("file:///C:/temp/index.html".to_string()));
        assert_eq!(extract_launch_url(["--headless", "notes.txt"]), None);
    }

    #[test]
    fn parses_focus_and_url_messages() {
        assert_eq!(parse_incoming_message(FOCUS_TOKEN), Some(None));
        assert_eq!(
            parse_incoming_message("https://rust-lang.org\n"),
            Some(Some("https://rust-lang.org".to_string()))
        );
    }
}
