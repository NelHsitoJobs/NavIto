// --- Integración Windows HKCU (sin UAC) y pipe de instancia única ---

#[cfg(target_os = "windows")]
use std::ffi::c_void;
#[cfg(target_os = "windows")]
use std::ptr;

#[cfg(target_os = "windows")]
pub const SINGLE_INSTANCE_PIPE: &str = r"\\.\pipe\navito-single-instance";

#[cfg(target_os = "windows")]
fn to_wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(target_os = "windows")]
mod registry {
    use super::*;

    type HKey = isize;
    const HKEY_CURRENT_USER: HKey = -2147483647_i32 as isize;
    const KEY_WRITE: u32 = 0x20006;
    const REG_SZ: u32 = 1;
    const REG_NONE: u32 = 0;

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegCreateKeyExW(
            h_key: HKey,
            lp_sub_key: *const u16,
            reserved: u32,
            lp_class: *const u16,
            dw_options: u32,
            sam_desired: u32,
            lp_security_attributes: *const c_void,
            phk_result: *mut HKey,
            lpdw_disposition: *mut u32,
        ) -> i32;
        fn RegSetValueExW(
            h_key: HKey,
            lp_value_name: *const u16,
            reserved: u32,
            dw_type: u32,
            lp_data: *const u8,
            cb_data: u32,
        ) -> i32;
        fn RegCloseKey(h_key: HKey) -> i32;
    }

    pub fn set_hkcu_string(subkey: &str, name: Option<&str>, value: &str) -> Result<(), String> {
        let subkey_w = to_wide(subkey);
        let mut handle: HKey = 0;
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                subkey_w.as_ptr(),
                0,
                ptr::null(),
                0,
                KEY_WRITE,
                ptr::null(),
                &mut handle,
                ptr::null_mut(),
            )
        };
        if status != 0 || handle == 0 {
            return Err(format!(
                "RegCreateKeyExW failed for HKCU\\{subkey} (code={status})"
            ));
        }

        let name_w = name.map(to_wide);
        let name_ptr = name_w.as_ref().map_or(ptr::null(), |v| v.as_ptr());
        let data_w = to_wide(value);
        let byte_len = data_w.len().saturating_mul(2);
        let cb_data = u32::try_from(byte_len)
            .map_err(|_| format!("Registry value too large for HKCU\\{subkey}"))?;

        let set_status = unsafe {
            RegSetValueExW(
                handle,
                name_ptr,
                0,
                REG_SZ,
                data_w.as_ptr().cast::<u8>(),
                cb_data,
            )
        };
        let _ = unsafe { RegCloseKey(handle) };
        if set_status != 0 {
            return Err(format!(
                "RegSetValueExW failed for HKCU\\{subkey} (code={set_status})"
            ));
        }
        Ok(())
    }

    pub fn set_hkcu_none(subkey: &str, name: &str) -> Result<(), String> {
        let subkey_w = to_wide(subkey);
        let mut handle: HKey = 0;
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                subkey_w.as_ptr(),
                0,
                ptr::null(),
                0,
                KEY_WRITE,
                ptr::null(),
                &mut handle,
                ptr::null_mut(),
            )
        };
        if status != 0 || handle == 0 {
            return Err(format!(
                "RegCreateKeyExW failed for HKCU\\{subkey} (code={status})"
            ));
        }

        let name_w = to_wide(name);
        let set_status =
            unsafe { RegSetValueExW(handle, name_w.as_ptr(), 0, REG_NONE, ptr::null(), 0) };
        let _ = unsafe { RegCloseKey(handle) };
        if set_status != 0 {
            return Err(format!(
                "RegSetValueExW failed for HKCU\\{subkey}\\{name} (code={set_status})"
            ));
        }
        Ok(())
    }
}

pub fn register_current_user() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let exe_path = std::env::current_exe()
            .map_err(|err| format!("Could not resolve current executable path: {err}"))?;
        let exe_str = exe_path.to_string_lossy();
        let command = format!("\"{exe_str}\" \"%1\"");
        let icon = format!("\"{exe_str}\",0");

        registry::set_hkcu_string(r"Software\Classes\NavItoHTML", None, "NavIto HTML Document")?;
        registry::set_hkcu_string(r"Software\Classes\NavItoHTML\DefaultIcon", None, &icon)?;
        registry::set_hkcu_string(
            r"Software\Classes\NavItoHTML\shell\open\command",
            None,
            &command,
        )?;

        registry::set_hkcu_string(r"Software\Classes\NavItoPDF", None, "NavIto PDF Document")?;
        registry::set_hkcu_string(r"Software\Classes\NavItoPDF\DefaultIcon", None, &icon)?;
        registry::set_hkcu_string(
            r"Software\Classes\NavItoPDF\shell\open\command",
            None,
            &command,
        )?;

        let caps = r"Software\Clients\StartMenuInternet\NavIto\Capabilities";
        registry::set_hkcu_string(caps, Some("ApplicationName"), "NavIto")?;
        registry::set_hkcu_string(
            caps,
            Some("ApplicationDescription"),
            "Lightweight, privacy-focused desktop web browser.",
        )?;
        registry::set_hkcu_string(caps, Some("ApplicationIcon"), &icon)?;

        let url_assoc = format!(r"{caps}\URLAssociations");
        registry::set_hkcu_string(&url_assoc, Some("http"), "NavItoHTML")?;
        registry::set_hkcu_string(&url_assoc, Some("https"), "NavItoHTML")?;

        let file_assoc = format!(r"{caps}\FileAssociations");
        registry::set_hkcu_string(&file_assoc, Some(".pdf"), "NavItoPDF")?;
        for ext in [".html", ".htm", ".svg", ".webp"] {
            registry::set_hkcu_string(&file_assoc, Some(ext), "NavItoHTML")?;
        }

        registry::set_hkcu_string(
            r"Software\Clients\StartMenuInternet\NavIto\shell\open\command",
            None,
            &format!("\"{exe_str}\""),
        )?;
        registry::set_hkcu_string(
            r"Software\RegisteredApplications",
            Some("NavIto"),
            caps,
        )?;
        registry::set_hkcu_string(
            r"Software\Classes\Applications\navito.exe",
            Some("FriendlyAppName"),
            "NavIto",
        )?;
        registry::set_hkcu_none(r"Software\Classes\.pdf\OpenWithProgids", "NavItoPDF")?;
        for ext in [".html", ".htm", ".svg", ".webp"] {
            registry::set_hkcu_none(
                &format!(r"Software\Classes\{ext}\OpenWithProgids"),
                "NavItoHTML",
            )?;
        }
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(())
    }
}

pub fn open_default_apps_settings() {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;

        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if let Err(err) = std::process::Command::new("cmd")
            .raw_arg("/C start \"\" \"ms-settings:defaultapps?registeredAppUser=NavIto\"")
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
        {
            eprintln!("[NavIto] Failed to open Windows default apps settings: {err}");
        }
    }
}

#[cfg(target_os = "windows")]
#[allow(dead_code)]
pub fn try_forward_single_instance(target: Option<&str>) -> Result<bool, String> {
    type Handle = *mut c_void;
    const INVALID_HANDLE_VALUE: Handle = (-1_isize) as Handle;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const OPEN_EXISTING: u32 = 3;

    unsafe extern "system" {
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
        fn CloseHandle(h_object: Handle) -> i32;
    }

    let pipe_w = to_wide(SINGLE_INSTANCE_PIPE);
    let handle = unsafe {
        CreateFileW(
            pipe_w.as_ptr(),
            GENERIC_WRITE,
            0,
            ptr::null_mut(),
            OPEN_EXISTING,
            0,
            ptr::null_mut(),
        )
    };
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        return Ok(false);
    }

    let payload = target.unwrap_or("__NAVITO_FOCUS__").as_bytes();
    let payload_len =
        u32::try_from(payload.len()).map_err(|_| "Single-instance payload too large".to_string())?;
    let mut written = 0_u32;
    let ok = unsafe {
        WriteFile(
            handle,
            payload.as_ptr(),
            payload_len,
            &mut written,
            ptr::null_mut(),
        ) != 0
    };
    let _ = unsafe { CloseHandle(handle) };
    if ok {
        Ok(true)
    } else {
        Err("Failed to write to single-instance pipe".to_string())
    }
}
