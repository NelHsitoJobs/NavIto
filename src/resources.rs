// --- Monitor de recursos Win32 sobre Job Objects ---

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use crate::ipc::ProcessMetric;

pub const INITIAL_PID_CAPACITY: usize = 64;
pub const MAX_PID_CAPACITY: usize = 4096;

#[derive(Debug, Clone)]
pub struct CpuSample {
    pub total_time_100ns: u64,
    pub sampled_at: Instant,
}

#[derive(Debug, Clone, Default)]
pub struct ResourceSnapshot {
    pub processes: Vec<ProcessMetric>,
    pub total_ram_mb: f64,
    pub process_count: usize,
}

pub struct ResourceMonitor {
    prev_samples: HashMap<u32, CpuSample>,
    num_cpus: f64,
}

impl Default for ResourceMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl ResourceMonitor {
    pub fn new() -> Self {
        let num_cpus = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1)
            .max(1) as f64;
        Self {
            prev_samples: HashMap::new(),
            num_cpus,
        }
    }

    pub fn collect_snapshot(&mut self, job_handle: Option<isize>) -> ResourceSnapshot {
        let self_pid = std::process::id();
        let pids = match job_handle {
            Some(handle) if is_valid_handle(handle) => match query_job_process_ids(handle) {
                Ok(list) if !list.is_empty() => list,
                Ok(_) => vec![self_pid],
                Err(err) => {
                    eprintln!("[NavIto] QueryInformationJobObject failed: {err}");
                    vec![self_pid]
                }
            },
            _ => vec![self_pid],
        };

        let mut unique_pids = Vec::with_capacity(pids.len());
        let mut active_set = HashSet::with_capacity(pids.len());
        for pid in pids {
            if pid != 0 && active_set.insert(pid) {
                unique_pids.push(pid);
            }
        }
        if active_set.insert(self_pid) {
            unique_pids.push(self_pid);
        }

        prune_cpu_samples(&mut self.prev_samples, &active_set);

        let now = Instant::now();
        let mut metrics = Vec::with_capacity(unique_pids.len());
        for pid in unique_pids {
            if let Some(metric) =
                sample_process(pid, self_pid, now, self.num_cpus, &mut self.prev_samples)
            {
                metrics.push(metric);
            }
        }

        sort_process_metrics(&mut metrics);
        let total_ram_mb = round_one_decimal(metrics.iter().map(|m| m.ram_mb).sum());
        let process_count = metrics.len();

        ResourceSnapshot {
            processes: metrics,
            total_ram_mb,
            process_count,
        }
    }

    pub fn terminate_process_in_job(
        &mut self,
        job_handle: Option<isize>,
        pid: u32,
    ) -> Result<(), String> {
        let self_pid = std::process::id();
        let handle = job_handle
            .filter(|&h| is_valid_handle(h))
            .ok_or_else(|| "Job Object is unavailable".to_string())?;
        let job_pids = query_job_process_ids(handle)?;
        validate_terminate_target(pid, self_pid, &job_pids)?;
        terminate_verified_pid(pid)?;
        self.prev_samples.remove(&pid);
        Ok(())
    }
}

// --- Funciones puras de clasificación, formato y seguridad ---

pub fn is_valid_handle(raw: isize) -> bool {
    raw != 0 && raw != -1
}

pub fn round_one_decimal(value: f64) -> f64 {
    if !value.is_finite() {
        return 0.0;
    }
    (value * 10.0).round() / 10.0
}

pub fn format_ram_mb(bytes: usize) -> f64 {
    round_one_decimal(bytes as f64 / (1024.0 * 1024.0))
}

pub fn compute_cpu_pct(
    prev_total_100ns: u64,
    cur_total_100ns: u64,
    elapsed: Duration,
    num_cpus: f64,
) -> f64 {
    let elapsed_100ns = elapsed.as_nanos() as f64 / 100.0;
    if elapsed_100ns <= 0.0 || !num_cpus.is_finite() || num_cpus <= 0.0 {
        return 0.0;
    }
    let delta = cur_total_100ns.saturating_sub(prev_total_100ns) as f64;
    let pct = (delta / (elapsed_100ns * num_cpus)) * 100.0;
    round_one_decimal(pct.clamp(0.0, 100.0))
}

pub fn extract_image_basename(image_path: &str) -> &str {
    image_path
        .rsplit(['\\', '/'])
        .next()
        .map(str::trim)
        .unwrap_or("")
}

pub fn classify_process(pid: u32, self_pid: u32, image_path: &str) -> (String, String) {
    if pid == self_pid {
        return ("NavIto Core".to_string(), "core".to_string());
    }
    let base = extract_image_basename(image_path);
    let lower = base.to_ascii_lowercase();
    if lower == "msedgewebview2.exe" {
        return ("WebView2 Process".to_string(), "webview2".to_string());
    }
    if lower.contains("webview2") {
        if lower.contains("gpu") {
            return ("WebView2 GPU".to_string(), "webview2".to_string());
        }
        if lower.contains("render") {
            return ("WebView2 Renderer".to_string(), "webview2".to_string());
        }
        return ("WebView2 Runtime".to_string(), "webview2".to_string());
    }
    if lower == "navito.exe" {
        return ("NavIto Core".to_string(), "core".to_string());
    }
    if !base.is_empty() {
        return (base.to_string(), "other".to_string());
    }
    (format!("Process {pid}"), "other".to_string())
}

pub fn sort_process_metrics(metrics: &mut [ProcessMetric]) {
    metrics.sort_by(|a, b| {
        b.ram_mb
            .total_cmp(&a.ram_mb)
            .then_with(|| b.cpu_pct.total_cmp(&a.cpu_pct))
            .then_with(|| a.pid.cmp(&b.pid))
    });
}

pub fn validate_terminate_target(pid: u32, self_pid: u32, job_pids: &[u32]) -> Result<(), String> {
    if pid == 0 {
        return Err("Invalid process ID".to_string());
    }
    if pid == self_pid {
        return Err("Refusing to terminate NavIto main process".to_string());
    }
    if !job_pids.contains(&pid) {
        return Err("Process does not belong to NavIto Job Object".to_string());
    }
    Ok(())
}

pub fn prune_cpu_samples(samples: &mut HashMap<u32, CpuSample>, active_pids: &HashSet<u32>) {
    samples.retain(|pid, _| active_pids.contains(pid));
}

// --- Implementación Windows (Job Objects + PSAPI + Tool/Times) ---

#[cfg(target_os = "windows")]
mod platform {
    use std::collections::HashMap;
    use std::ffi::c_void;
    use std::mem::{align_of, size_of};
    use std::time::Instant;

    use super::{
        CpuSample, INITIAL_PID_CAPACITY, MAX_PID_CAPACITY, classify_process, compute_cpu_pct,
        format_ram_mb, is_valid_handle,
    };
    use crate::ipc::ProcessMetric;

    const JOB_OBJECT_BASIC_PROCESS_ID_LIST_CLASS: u32 = 3;
    const ERROR_MORE_DATA: u32 = 234;
    const PROCESS_TERMINATE: u32 = 0x0001;
    const PROCESS_VM_READ: u32 = 0x0010;
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct JobObjectBasicProcessIdListHeader {
        number_of_assigned_processes: u32,
        number_of_process_ids_in_list: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct ProcessMemoryCountersEx {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
        private_usage: usize,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct FileTime {
        low_date_time: u32,
        high_date_time: u32,
    }

    impl FileTime {
        fn to_u64(self) -> u64 {
            (u64::from(self.high_date_time) << 32) | u64::from(self.low_date_time)
        }
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(desired_access: u32, inherit_handle: i32, process_id: u32) -> isize;
        fn CloseHandle(h_object: *mut c_void) -> i32;
        fn GetLastError() -> u32;
        fn TerminateProcess(h_process: isize, exit_code: u32) -> i32;
        fn QueryInformationJobObject(
            h_job: isize,
            job_object_information_class: u32,
            lp_job_object_information: *mut c_void,
            cb_job_object_information_length: u32,
            lp_return_length: *mut u32,
        ) -> i32;
        fn K32GetProcessMemoryInfo(
            h_process: isize,
            ppsmem_counters: *mut ProcessMemoryCountersEx,
            cb: u32,
        ) -> i32;
        fn GetProcessTimes(
            h_process: isize,
            lp_creation_time: *mut FileTime,
            lp_exit_time: *mut FileTime,
            lp_kernel_time: *mut FileTime,
            lp_user_time: *mut FileTime,
        ) -> i32;
        fn QueryFullProcessImageNameW(
            h_process: isize,
            dw_flags: u32,
            lp_exe_name: *mut u16,
            lpdw_size: *mut u32,
        ) -> i32;
    }

    pub struct ProcessHandleGuard(isize);

    impl ProcessHandleGuard {
        pub fn open(pid: u32, desired_access: u32) -> Option<Self> {
            let raw = unsafe { OpenProcess(desired_access, 0, pid) };
            if is_valid_handle(raw) {
                Some(Self(raw))
            } else {
                None
            }
        }

        pub fn raw(&self) -> isize {
            self.0
        }
    }

    impl Drop for ProcessHandleGuard {
        fn drop(&mut self) {
            if is_valid_handle(self.0) {
                unsafe {
                    let _ = CloseHandle(self.0 as *mut c_void);
                }
            }
        }
    }

    pub fn query_job_process_ids(job_handle: isize) -> Result<Vec<u32>, String> {
        if !is_valid_handle(job_handle) {
            return Err("Invalid Job Object handle".to_string());
        }
        debug_assert_eq!(size_of::<JobObjectBasicProcessIdListHeader>(), 8);
        debug_assert!(align_of::<usize>() >= align_of::<JobObjectBasicProcessIdListHeader>());

        let header_words =
            size_of::<JobObjectBasicProcessIdListHeader>().div_ceil(size_of::<usize>());
        let mut capacity = INITIAL_PID_CAPACITY;

        loop {
            let mut buffer = vec![0_usize; header_words + capacity];
            let byte_len = (buffer.len() * size_of::<usize>()) as u32;
            let mut returned_len = 0_u32;

            let ok = unsafe {
                QueryInformationJobObject(
                    job_handle,
                    JOB_OBJECT_BASIC_PROCESS_ID_LIST_CLASS,
                    buffer.as_mut_ptr().cast::<c_void>(),
                    byte_len,
                    &mut returned_len,
                )
            };

            let header = unsafe {
                std::ptr::read_unaligned(
                    buffer.as_ptr().cast::<JobObjectBasicProcessIdListHeader>(),
                )
            };

            if ok != 0 {
                let count = (header.number_of_process_ids_in_list as usize).min(capacity);
                let mut pids = Vec::with_capacity(count);
                for &raw_pid in &buffer[header_words..header_words + count] {
                    if let Ok(pid) = u32::try_from(raw_pid)
                        && pid != 0
                    {
                        pids.push(pid);
                    }
                }
                return Ok(pids);
            }

            let err = unsafe { GetLastError() };
            if err == ERROR_MORE_DATA && capacity < MAX_PID_CAPACITY {
                let hinted = header.number_of_assigned_processes as usize;
                let grown = hinted.max(capacity.saturating_mul(2)).max(capacity + 16);
                capacity = grown.min(MAX_PID_CAPACITY);
                continue;
            }

            if err == ERROR_MORE_DATA {
                let count = (header.number_of_process_ids_in_list as usize).min(capacity);
                let mut pids = Vec::with_capacity(count);
                for &raw_pid in &buffer[header_words..header_words + count] {
                    if let Ok(pid) = u32::try_from(raw_pid)
                        && pid != 0
                    {
                        pids.push(pid);
                    }
                }
                return Ok(pids);
            }

            return Err(format!("QueryInformationJobObject error {err}"));
        }
    }

    pub fn sample_process(
        pid: u32,
        self_pid: u32,
        now: Instant,
        num_cpus: f64,
        prev_samples: &mut HashMap<u32, CpuSample>,
    ) -> Option<ProcessMetric> {
        let guard =
            ProcessHandleGuard::open(pid, PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ)
                .or_else(|| ProcessHandleGuard::open(pid, PROCESS_QUERY_LIMITED_INFORMATION))?;

        let mut counters = ProcessMemoryCountersEx {
            cb: size_of::<ProcessMemoryCountersEx>() as u32,
            ..Default::default()
        };
        let mem_ok =
            unsafe { K32GetProcessMemoryInfo(guard.raw(), &mut counters, counters.cb) != 0 };
        if !mem_ok && pid != self_pid {
            return None;
        }
        let ram_bytes = if mem_ok { counters.working_set_size } else { 0 };
        let ram_mb = format_ram_mb(ram_bytes);

        let mut creation = FileTime::default();
        let mut exit = FileTime::default();
        let mut kernel = FileTime::default();
        let mut user = FileTime::default();
        let cpu_pct = if unsafe {
            GetProcessTimes(
                guard.raw(),
                &mut creation,
                &mut exit,
                &mut kernel,
                &mut user,
            ) != 0
        } {
            let total_100ns = kernel.to_u64().saturating_add(user.to_u64());
            let pct = prev_samples
                .get(&pid)
                .map(|prev| {
                    compute_cpu_pct(
                        prev.total_time_100ns,
                        total_100ns,
                        now.saturating_duration_since(prev.sampled_at),
                        num_cpus,
                    )
                })
                .unwrap_or(0.0);
            prev_samples.insert(
                pid,
                CpuSample {
                    total_time_100ns: total_100ns,
                    sampled_at: now,
                },
            );
            pct
        } else {
            0.0
        };

        let mut path_buf = [0_u16; 512];
        let mut path_len = path_buf.len() as u32;
        let image_path = if unsafe {
            QueryFullProcessImageNameW(guard.raw(), 0, path_buf.as_mut_ptr(), &mut path_len) != 0
        } {
            String::from_utf16_lossy(&path_buf[..path_len as usize])
        } else {
            String::new()
        };

        let (name, role) = classify_process(pid, self_pid, &image_path);

        Some(ProcessMetric {
            pid,
            name,
            role,
            ram_mb,
            cpu_pct,
            is_self: pid == self_pid,
        })
    }

    pub fn terminate_verified_pid(pid: u32) -> Result<(), String> {
        let guard = ProcessHandleGuard::open(pid, PROCESS_TERMINATE).ok_or_else(|| {
            let err = unsafe { GetLastError() };
            format!("OpenProcess failed for PID {pid} (error {err})")
        })?;
        let terminated = unsafe { TerminateProcess(guard.raw(), 1) };
        if terminated == 0 {
            let err = unsafe { GetLastError() };
            return Err(format!(
                "TerminateProcess failed for PID {pid} (error {err})"
            ));
        }
        Ok(())
    }
}

#[cfg(not(target_os = "windows"))]
mod platform {
    use std::collections::HashMap;
    use std::time::Instant;

    use super::{CpuSample, classify_process};
    use crate::ipc::ProcessMetric;

    pub fn query_job_process_ids(_job_handle: isize) -> Result<Vec<u32>, String> {
        Ok(vec![std::process::id()])
    }

    pub fn sample_process(
        pid: u32,
        self_pid: u32,
        _now: Instant,
        _num_cpus: f64,
        _prev_samples: &mut HashMap<u32, CpuSample>,
    ) -> Option<ProcessMetric> {
        if pid != self_pid {
            return None;
        }
        let (name, role) = classify_process(pid, self_pid, "");
        Some(ProcessMetric {
            pid,
            name,
            role,
            ram_mb: 0.0,
            cpu_pct: 0.0,
            is_self: true,
        })
    }

    pub fn terminate_verified_pid(_pid: u32) -> Result<(), String> {
        Err("Process termination is only supported on Windows".to_string())
    }
}

use platform::{query_job_process_ids, sample_process, terminate_verified_pid};

// --- Pruebas unitarias de métricas y seguridad ---

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_core_webview2_and_other_processes() {
        assert_eq!(
            classify_process(100, 100, r"C:\NavIto\navito.exe"),
            ("NavIto Core".to_string(), "core".to_string())
        );
        assert_eq!(
            classify_process(
                200,
                100,
                r"C:\Program Files (x86)\Microsoft\EdgeWebView\Application\msedgewebview2.exe"
            ),
            ("WebView2 Process".to_string(), "webview2".to_string())
        );
        assert_eq!(
            classify_process(300, 100, r"C:\Windows\System32\conhost.exe"),
            ("conhost.exe".to_string(), "other".to_string())
        );
        assert_eq!(
            classify_process(400, 100, ""),
            ("Process 400".to_string(), "other".to_string())
        );
    }

    #[test]
    fn sorts_metrics_by_ram_then_cpu_desc() {
        let mut items = vec![
            ProcessMetric {
                pid: 3,
                name: "C".to_string(),
                role: "webview2".to_string(),
                ram_mb: 120.5,
                cpu_pct: 2.0,
                is_self: false,
            },
            ProcessMetric {
                pid: 1,
                name: "A".to_string(),
                role: "core".to_string(),
                ram_mb: 250.0,
                cpu_pct: 1.0,
                is_self: true,
            },
            ProcessMetric {
                pid: 2,
                name: "B".to_string(),
                role: "webview2".to_string(),
                ram_mb: 120.5,
                cpu_pct: 9.5,
                is_self: false,
            },
        ];
        sort_process_metrics(&mut items);
        assert_eq!(
            items.iter().map(|m| m.pid).collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
    }

    #[test]
    fn formats_ram_and_cpu_safely() {
        assert_eq!(format_ram_mb(1024 * 1024 * 50), 50.0);
        assert_eq!(format_ram_mb(0), 0.0);
        assert_eq!(compute_cpu_pct(100, 100, Duration::ZERO, 4.0), 0.0);
        let pct = compute_cpu_pct(0, 10_000_000, Duration::from_secs(1), 4.0);
        assert_eq!(pct, 25.0);
        assert_eq!(compute_cpu_pct(100, 50, Duration::from_secs(1), 4.0), 0.0);
    }

    #[test]
    fn rejects_self_and_foreign_pids_on_terminate() {
        let job_pids = vec![100, 200, 300];
        assert!(validate_terminate_target(0, 100, &job_pids).is_err());
        assert!(validate_terminate_target(100, 100, &job_pids).is_err());
        assert!(validate_terminate_target(999, 100, &job_pids).is_err());
        assert!(validate_terminate_target(200, 100, &job_pids).is_ok());
    }

    #[test]
    fn prunes_stale_cpu_samples() {
        let now = Instant::now();
        let mut samples = HashMap::new();
        samples.insert(
            10,
            CpuSample {
                total_time_100ns: 100,
                sampled_at: now,
            },
        );
        samples.insert(
            20,
            CpuSample {
                total_time_100ns: 200,
                sampled_at: now,
            },
        );
        let active: HashSet<u32> = [20].into_iter().collect();
        prune_cpu_samples(&mut samples, &active);
        assert!(!samples.contains_key(&10));
        assert!(samples.contains_key(&20));
    }

    #[test]
    fn validates_windows_handles() {
        assert!(!is_valid_handle(0));
        assert!(!is_valid_handle(-1));
        assert!(is_valid_handle(42));
    }
}
