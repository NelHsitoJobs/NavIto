// --- OS identity verification (Windows Hello + CredUI) and RAM vault unlock state ---

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tao::event_loop::EventLoopProxy;

use crate::ipc::AppEvent;

pub const VAULT_UNLOCK_TTL: Duration = Duration::from_secs(60);

static AUTH_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsAuthOutcome {
    Verified,
    Cancelled,
    #[cfg_attr(target_os = "windows", allow(dead_code))]
    Unavailable,
    Failed,
}

#[derive(Debug, Clone)]
pub struct VaultAuthState {
    unlocked_until: Option<Instant>,
    ttl: Duration,
}

impl Default for VaultAuthState {
    fn default() -> Self {
        Self::new(VAULT_UNLOCK_TTL)
    }
}

impl VaultAuthState {
    pub fn new(ttl: Duration) -> Self {
        Self {
            unlocked_until: None,
            ttl,
        }
    }

    pub fn is_unlocked_at(&self, now: Instant) -> bool {
        self.unlocked_until.is_some_and(|until| now < until)
    }

    pub fn is_unlocked(&self) -> bool {
        self.is_unlocked_at(Instant::now())
    }

    pub fn mark_unlocked_at(&mut self, now: Instant) {
        self.unlocked_until = Some(now + self.ttl);
    }

    pub fn mark_unlocked(&mut self) {
        self.mark_unlocked_at(Instant::now());
    }

    pub fn lock_now(&mut self) {
        self.unlocked_until = None;
    }

    pub fn remaining_secs_at(&self, now: Instant) -> u64 {
        match self.unlocked_until {
            Some(until) if now < until => {
                let remaining = until.saturating_duration_since(now);
                remaining.as_secs() + u64::from(remaining.subsec_nanos() > 0)
            }
            _ => 0,
        }
    }

    pub fn remaining_secs(&self) -> u64 {
        self.remaining_secs_at(Instant::now())
    }

    pub fn requires_verification(&self, require_os_auth: bool, now: Instant) -> bool {
        require_os_auth && !self.is_unlocked_at(now)
    }
}

struct InFlightGuard;

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        AUTH_IN_FLIGHT.store(false, Ordering::Release);
    }
}

// --- Non-blocking verification dispatcher ---

pub fn request_os_verification(
    hwnd: isize,
    message: String,
    request_id: u64,
    proxy: EventLoopProxy<AppEvent>,
) -> bool {
    if AUTH_IN_FLIGHT.swap(true, Ordering::AcqRel) {
        return false;
    }
    let spawned = std::thread::Builder::new()
        .name("navito-os-auth".to_string())
        .spawn(move || {
            let _guard = InFlightGuard;
            let outcome = verify_os_identity(hwnd, &message);
            let _ = proxy.send_event(AppEvent::OsAuthResult {
                request_id,
                outcome,
            });
        });
    if spawned.is_err() {
        AUTH_IN_FLIGHT.store(false, Ordering::Release);
        return false;
    }
    true
}

#[cfg(target_os = "windows")]
fn verify_os_identity(hwnd: isize, message: &str) -> OsAuthOutcome {
    let _winrt = RoInitGuard::init();
    match try_windows_hello(hwnd, message) {
        HelloAttempt::Outcome(outcome) => outcome,
        HelloAttempt::FallbackToCredUi => prompt_windows_credentials(hwnd, message),
    }
}

#[cfg(not(target_os = "windows"))]
fn verify_os_identity(_hwnd: isize, _message: &str) -> OsAuthOutcome {
    OsAuthOutcome::Unavailable
}

#[cfg(target_os = "windows")]
enum HelloAttempt {
    Outcome(OsAuthOutcome),
    FallbackToCredUi,
}

#[cfg(target_os = "windows")]
struct RoInitGuard {
    initialized: bool,
}

#[cfg(target_os = "windows")]
impl RoInitGuard {
    fn init() -> Self {
        use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
        let hr = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        Self {
            initialized: hr.is_ok(),
        }
    }
}

#[cfg(target_os = "windows")]
impl Drop for RoInitGuard {
    fn drop(&mut self) {
        if self.initialized {
            use windows::Win32::System::WinRT::RoUninitialize;
            unsafe {
                RoUninitialize();
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn try_windows_hello(hwnd: isize, message: &str) -> HelloAttempt {
    use std::ffi::c_void;
    use windows::Security::Credentials::UI::{UserConsentVerificationResult, UserConsentVerifier};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::WinRT::IUserConsentVerifierInterop;
    use windows::core::{GUID, HRESULT, HSTRING, IInspectable_Vtbl, IUnknown, Interface, Result as WinResult, factory};

    const IID_IASYNC_INFO: GUID = GUID::from_u128(0x0000_0036_0000_0000_c000_0000_0000_0046);
    const ASYNC_STATUS_STARTED: i32 = 0;
    const ASYNC_STATUS_COMPLETED: i32 = 1;
    const ASYNC_STATUS_CANCELED: i32 = 2;
    const WINRT_AUTH_TIMEOUT: Duration = Duration::from_secs(120);

    #[repr(C)]
    struct AsyncInfoVtbl {
        base: IInspectable_Vtbl,
        id: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
        status: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
        error_code: unsafe extern "system" fn(*mut c_void, *mut i32) -> i32,
        cancel: unsafe extern "system" fn(*mut c_void) -> i32,
        close: unsafe extern "system" fn(*mut c_void) -> i32,
    }

    struct AsyncInfoCloseGuard {
        info: IUnknown,
    }

    impl Drop for AsyncInfoCloseGuard {
        fn drop(&mut self) {
            let vtbl = unsafe { *(self.info.as_raw() as *const *const AsyncInfoVtbl) };
            let _ = unsafe { ((*vtbl).close)(self.info.as_raw()) };
        }
    }

    #[repr(C)]
    struct AsyncOpVtbl {
        base: IInspectable_Vtbl,
        set_completed: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
        completed: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
        get_results: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT,
    }

    fn call_interop_with_hint<T: Interface>(
        interop: &IUserConsentVerifierInterop,
        hwnd: HWND,
        msg: &HSTRING,
        _hint: fn(&HSTRING) -> WinResult<T>,
    ) -> WinResult<T> {
        unsafe { interop.RequestVerificationForWindowAsync(hwnd, msg) }
    }

    let interop: WinResult<IUserConsentVerifierInterop> =
        factory::<UserConsentVerifier, IUserConsentVerifierInterop>();
    let Ok(interop) = interop else {
        return HelloAttempt::FallbackToCredUi;
    };

    let msg = HSTRING::from(message);
    let Ok(op) = call_interop_with_hint(
        &interop,
        HWND(hwnd as *mut c_void),
        &msg,
        UserConsentVerifier::RequestVerificationAsync,
    ) else {
        return HelloAttempt::FallbackToCredUi;
    };

    let op_raw = op.as_raw();
    if op_raw.is_null() {
        return HelloAttempt::FallbackToCredUi;
    }

    let mut info_raw: *mut c_void = std::ptr::null_mut();
    let qi_hr = unsafe { op.query(&IID_IASYNC_INFO, &mut info_raw) };
    if qi_hr.is_err() || info_raw.is_null() {
        return HelloAttempt::FallbackToCredUi;
    }
    let info_guard = AsyncInfoCloseGuard {
        info: unsafe { Interface::from_raw(info_raw) },
    };

    let started_at = Instant::now();
    let mut status = ASYNC_STATUS_STARTED;
    loop {
        let vtbl = unsafe { *(info_guard.info.as_raw() as *const *const AsyncInfoVtbl) };
        let hr = unsafe { ((*vtbl).status)(info_guard.info.as_raw(), &mut status) };
        if hr.is_err() {
            return HelloAttempt::FallbackToCredUi;
        }
        if status != ASYNC_STATUS_STARTED {
            break;
        }
        if started_at.elapsed() >= WINRT_AUTH_TIMEOUT {
            let _ = unsafe { ((*vtbl).cancel)(info_guard.info.as_raw()) };
            return HelloAttempt::Outcome(OsAuthOutcome::Cancelled);
        }
        std::thread::sleep(Duration::from_millis(25));
    }

    if status == ASYNC_STATUS_CANCELED {
        return HelloAttempt::Outcome(OsAuthOutcome::Cancelled);
    }
    if status != ASYNC_STATUS_COMPLETED {
        return HelloAttempt::FallbackToCredUi;
    }

    let mut raw_result: i32 = -1;
    let op_vtbl = unsafe { *(op_raw as *const *const AsyncOpVtbl) };
    let res_hr = unsafe { ((*op_vtbl).get_results)(op_raw, &mut raw_result) };
    if res_hr.is_err() {
        return HelloAttempt::FallbackToCredUi;
    }

    match UserConsentVerificationResult(raw_result) {
        UserConsentVerificationResult::Verified => HelloAttempt::Outcome(OsAuthOutcome::Verified),
        UserConsentVerificationResult::Canceled => HelloAttempt::Outcome(OsAuthOutcome::Cancelled),
        UserConsentVerificationResult::DeviceNotPresent
        | UserConsentVerificationResult::NotConfiguredForUser
        | UserConsentVerificationResult::DisabledByPolicy => HelloAttempt::FallbackToCredUi,
        UserConsentVerificationResult::DeviceBusy
        | UserConsentVerificationResult::RetriesExhausted => {
            HelloAttempt::Outcome(OsAuthOutcome::Failed)
        }
        _ => HelloAttempt::FallbackToCredUi,
    }
}

#[cfg(target_os = "windows")]
fn prompt_windows_credentials(hwnd: isize, message: &str) -> OsAuthOutcome {
    use std::ffi::c_void;
    use std::ptr;

    #[repr(C)]
    struct CredUiInfoW {
        cb_size: u32,
        hwnd_parent: isize,
        psz_message_text: *const u16,
        psz_caption_text: *const u16,
        hbm_banner: isize,
    }

    const CREDUIWIN_GENERIC: u32 = 0x0000_0001;
    const CREDUIWIN_ENUMERATE_CURRENT_USER: u32 = 0x0000_0200;
    const ERROR_SUCCESS: u32 = 0;
    const ERROR_CANCELLED: u32 = 1223;

    #[link(name = "credui")]
    unsafe extern "system" {
        fn CredUIPromptForWindowsCredentialsW(
            p_ui_info: *const CredUiInfoW,
            dw_auth_error: u32,
            pul_auth_package: *mut u32,
            pv_in_auth_buffer: *const c_void,
            ul_in_auth_buffer_size: u32,
            ppv_out_auth_buffer: *mut *mut c_void,
            pul_out_auth_buffer_size: *mut u32,
            pf_save: *mut i32,
            dw_flags: u32,
        ) -> u32;
    }

    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoTaskMemFree(pv: *mut c_void);
    }

    let msg_wide: Vec<u16> = message.encode_utf16().chain(std::iter::once(0)).collect();
    let cap_wide: Vec<u16> = "NavIto".encode_utf16().chain(std::iter::once(0)).collect();
    let info = CredUiInfoW {
        cb_size: std::mem::size_of::<CredUiInfoW>() as u32,
        hwnd_parent: hwnd,
        psz_message_text: msg_wide.as_ptr(),
        psz_caption_text: cap_wide.as_ptr(),
        hbm_banner: 0,
    };

    let mut auth_package: u32 = 0;
    let mut out_auth_buf: *mut c_void = ptr::null_mut();
    let mut out_auth_size: u32 = 0;
    let mut save: i32 = 0;

    let status = unsafe {
        CredUIPromptForWindowsCredentialsW(
            &info,
            0,
            &mut auth_package,
            ptr::null(),
            0,
            &mut out_auth_buf,
            &mut out_auth_size,
            &mut save,
            CREDUIWIN_GENERIC | CREDUIWIN_ENUMERATE_CURRENT_USER,
        )
    };

    if !out_auth_buf.is_null() {
        unsafe {
            let bytes = out_auth_buf.cast::<u8>();
            for i in 0..(out_auth_size as usize) {
                ptr::write_volatile(bytes.add(i), 0);
            }
            CoTaskMemFree(out_auth_buf);
        }
    }

    match status {
        ERROR_SUCCESS => OsAuthOutcome::Verified,
        ERROR_CANCELLED => OsAuthOutcome::Cancelled,
        _ => OsAuthOutcome::Failed,
    }
}

// --- Unit tests (pure logic, no OS prompt invoked) ---

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vault_unlock_expires_after_exact_ttl() {
        let mut state = VaultAuthState::default();
        let t0 = Instant::now();
        assert!(!state.is_unlocked_at(t0));
        assert_eq!(state.remaining_secs_at(t0), 0);

        state.mark_unlocked_at(t0);
        assert!(state.is_unlocked_at(t0));
        assert_eq!(state.remaining_secs_at(t0), 60);
        assert!(state.is_unlocked_at(t0 + Duration::from_secs(59)));
        assert_eq!(state.remaining_secs_at(t0 + Duration::from_secs(59)), 1);
        assert!(state.is_unlocked_at(t0 + Duration::from_millis(59_999)));
        assert_eq!(
            state.remaining_secs_at(t0 + Duration::from_millis(59_999)),
            1
        );

        assert!(!state.is_unlocked_at(t0 + Duration::from_secs(60)));
        assert_eq!(state.remaining_secs_at(t0 + Duration::from_secs(60)), 0);
        assert!(!state.is_unlocked_at(t0 + Duration::from_secs(90)));
        assert_eq!(state.remaining_secs_at(t0 + Duration::from_secs(90)), 0);
    }

    #[test]
    fn lock_now_revokes_unlock_immediately() {
        let mut state = VaultAuthState::default();
        let t0 = Instant::now();
        state.mark_unlocked_at(t0);
        assert!(state.is_unlocked_at(t0));

        state.lock_now();
        assert!(!state.is_unlocked_at(t0));
        assert_eq!(state.remaining_secs_at(t0), 0);

        state.lock_now();
        assert!(!state.is_unlocked_at(t0));
    }

    #[test]
    fn requires_verification_respects_preference_and_unlock_window() {
        let mut state = VaultAuthState::default();
        let t0 = Instant::now();

        assert!(!state.requires_verification(false, t0));
        assert!(state.requires_verification(true, t0));

        state.mark_unlocked_at(t0);
        assert!(!state.requires_verification(true, t0));
        assert!(!state.requires_verification(true, t0 + Duration::from_secs(30)));
        assert!(!state.requires_verification(false, t0 + Duration::from_secs(30)));

        assert!(state.requires_verification(true, t0 + Duration::from_secs(60)));
        assert!(!state.requires_verification(false, t0 + Duration::from_secs(60)));
    }
}
