// --- Gestor nativo de descargas ---

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::ipc::{DownloadId, DownloadInfo, DownloadStatus};
use crate::storage::Storage;

pub struct DownloadManager {
    items: HashMap<DownloadId, DownloadInfo>,
    next_id: DownloadId,
}

impl Default for DownloadManager {
    fn default() -> Self {
        Self::new()
    }
}

impl DownloadManager {
    // --- Ciclo de vida de descargas ---

    pub fn new() -> Self {
        Self {
            items: HashMap::new(),
            next_id: 1,
        }
    }

    pub fn load_from_storage(&mut self, storage: &Storage) {
        let Ok(rows) = storage.list_downloads(500) else {
            return;
        };
        let mut max_id = 0_u64;
        for mut item in rows {
            if item.id > max_id {
                max_id = item.id;
            }
            if item.status == DownloadStatus::InProgress {
                item.status = DownloadStatus::Failed;
            }
            if item.total_bytes.is_none()
                && item.status == DownloadStatus::Completed
                && let Ok(meta) = fs::metadata(&item.path)
            {
                let len = meta.len();
                item.received_bytes = len;
                item.total_bytes = Some(len);
            }
            self.items.insert(item.id, item);
        }
        self.next_id = max_id.saturating_add(1).max(1);
    }

    pub fn next_sequence_start(&self) -> DownloadId {
        self.next_id
    }

    #[cfg(test)]
    pub fn allocate_id(&mut self) -> DownloadId {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn register_started(&mut self, id: DownloadId, url: String, path: String) -> DownloadInfo {
        let name = Path::new(&path)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "download".to_string());
        let started_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let info = DownloadInfo {
            id,
            name,
            path,
            url,
            status: DownloadStatus::InProgress,
            received_bytes: 0,
            total_bytes: None,
            started_at,
        };
        if id >= self.next_id {
            self.next_id = id.saturating_add(1);
        }
        self.items.insert(id, info.clone());
        info
    }

    pub fn update_progress(
        &mut self,
        id: DownloadId,
        received_bytes: u64,
        total_bytes: Option<u64>,
    ) -> Option<DownloadInfo> {
        let item = self.items.get_mut(&id)?;
        if item.status != DownloadStatus::InProgress {
            return None;
        }
        item.received_bytes = received_bytes;
        if let Some(total) = total_bytes.filter(|v| *v > 0) {
            item.total_bytes = Some(total);
        }
        Some(item.clone())
    }

    pub fn mark_completed(
        &mut self,
        id: DownloadId,
        path: Option<String>,
        success: bool,
    ) -> Option<DownloadInfo> {
        let item = self.items.get_mut(&id)?;
        if let Some(final_path) = path {
            if let Some(name) = Path::new(&final_path).file_name() {
                item.name = name.to_string_lossy().to_string();
            }
            item.path = final_path;
        }
        if success && let Ok(meta) = fs::metadata(&item.path) {
            let len = meta.len();
            item.received_bytes = len;
            item.total_bytes = Some(len);
        }
        item.status = if success {
            DownloadStatus::Completed
        } else {
            DownloadStatus::Failed
        };
        Some(item.clone())
    }

    pub fn get(&self, id: DownloadId) -> Option<&DownloadInfo> {
        self.items.get(&id)
    }

    pub fn all_sorted(&self) -> Vec<DownloadInfo> {
        let mut list: Vec<DownloadInfo> = self.items.values().cloned().collect();
        list.sort_by(|a, b| {
            b.started_at
                .cmp(&a.started_at)
                .then_with(|| b.id.cmp(&a.id))
        });
        list
    }

    pub fn clear_all(&mut self, storage: &Storage) {
        self.items
            .retain(|_, item| item.status == DownloadStatus::InProgress);
        let _ = storage.clear_downloads();
        for item in self.items.values() {
            let _ = storage.upsert_download(item);
        }
    }

    // --- Acciones nativas del SO ---

    pub fn open_downloads_folder(&self, custom_file_manager: Option<&str>) -> Result<(), String> {
        let dir = user_downloads_dir();
        #[cfg(target_os = "windows")]
        {
            if let Some(arke_path) = resolve_arke_executable(custom_file_manager)
                && Command::new(arke_path).arg(&dir).spawn().is_ok()
            {
                return Ok(());
            }
            Command::new("explorer.exe")
                .arg(&dir)
                .spawn()
                .map(|_| ())
                .map_err(|err| err.to_string())
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = custom_file_manager;
            Command::new("xdg-open")
                .arg(&dir)
                .spawn()
                .map(|_| ())
                .map_err(|err| err.to_string())
        }
    }

    pub fn open_file(&self, id: DownloadId) -> Result<(), String> {
        let item = self
            .items
            .get(&id)
            .ok_or_else(|| "Download not found".to_string())?;
        open_with_os(&item.path)
    }

    pub fn show_in_folder(
        &self,
        id: DownloadId,
        custom_file_manager: Option<&str>,
    ) -> Result<(), String> {
        let item = self
            .items
            .get(&id)
            .ok_or_else(|| "Download not found".to_string())?;
        reveal_in_os(&item.path, custom_file_manager)
    }

    pub fn completed_file_path(&self, id: DownloadId) -> Result<PathBuf, String> {
        let item = self
            .items
            .get(&id)
            .ok_or_else(|| "Download not found".to_string())?;
        if item.status != DownloadStatus::Completed {
            return Err("Download is not completed".to_string());
        }
        let raw = item.path.trim();
        if raw.is_empty() {
            return Err("Download path is empty".to_string());
        }
        let normalized = normalize_drag_path(raw);
        let path = PathBuf::from(&normalized);
        if !path.is_absolute() {
            return Err("Download path must be absolute".to_string());
        }
        if !path.is_file() {
            return Err("Downloaded file does not exist on disk".to_string());
        }
        Ok(path)
    }
}

// --- Serialización CF_HDROP y drag-and-drop nativo ---

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DropFiles {
    pub p_files: u32,
    pub pt_x: i32,
    pub pt_y: i32,
    pub f_nc: i32,
    pub f_wide: i32,
}

fn normalize_drag_path(raw: &str) -> String {
    let slashes = raw.replace('/', "\\");
    if let Some(unc) = slashes.strip_prefix("\\\\?\\UNC\\") {
        format!("\\\\{unc}")
    } else if let Some(stripped) = slashes.strip_prefix("\\\\?\\") {
        stripped.to_string()
    } else {
        slashes
    }
}

pub fn build_hdrop_bytes(paths: &[&Path]) -> Vec<u8> {
    let header_size = std::mem::size_of::<DropFiles>() as u32;
    let header = DropFiles {
        p_files: header_size,
        pt_x: 0,
        pt_y: 0,
        f_nc: 0,
        f_wide: 1,
    };

    let mut out = Vec::with_capacity(header_size as usize + 64 * paths.len() + 2);
    out.extend_from_slice(&header.p_files.to_le_bytes());
    out.extend_from_slice(&header.pt_x.to_le_bytes());
    out.extend_from_slice(&header.pt_y.to_le_bytes());
    out.extend_from_slice(&header.f_nc.to_le_bytes());
    out.extend_from_slice(&header.f_wide.to_le_bytes());

    for path in paths {
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::ffi::OsStrExt;
            for unit in path.as_os_str().encode_wide() {
                out.extend_from_slice(&unit.to_le_bytes());
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let text = path.to_string_lossy();
            for unit in text.encode_utf16() {
                out.extend_from_slice(&unit.to_le_bytes());
            }
        }
        out.extend_from_slice(&0u16.to_le_bytes());
    }
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

#[cfg(target_os = "windows")]
pub fn start_file_drag(path: &Path) -> Result<(), String> {
    win_dnd::start_file_drag(path)
}

#[cfg(not(target_os = "windows"))]
pub fn start_file_drag(_path: &Path) -> Result<(), String> {
    Ok(())
}

#[cfg(target_os = "windows")]
mod win_dnd {
    use std::ffi::c_void;
    use std::path::Path;
    use std::ptr;
    use std::sync::atomic::{AtomicU32, Ordering, fence};

    use super::build_hdrop_bytes;

    type HResult = i32;

    const S_OK: HResult = 0;
    const S_FALSE: HResult = 1;
    const E_NOTIMPL: HResult = 0x8000_4001_u32 as HResult;
    const E_NOINTERFACE: HResult = 0x8000_4002_u32 as HResult;
    const E_POINTER: HResult = 0x8000_4003_u32 as HResult;
    const E_INVALIDARG: HResult = 0x8007_0057_u32 as HResult;
    const E_OUTOFMEMORY: HResult = 0x8007_000E_u32 as HResult;
    const RPC_E_CHANGED_MODE: HResult = 0x8001_0106_u32 as HResult;
    const DV_E_FORMATETC: HResult = 0x8004_0064_u32 as HResult;
    const DATA_S_SAMEFORMATETC: HResult = 0x0004_0130;
    const OLE_E_ADVISENOTSUPPORTED: HResult = 0x8004_0003_u32 as HResult;
    const DRAGDROP_S_DROP: HResult = 0x0004_0100;
    const DRAGDROP_S_CANCEL: HResult = 0x0004_0101;
    const DRAGDROP_S_USEDEFAULTCURSORS: HResult = 0x0004_0102;

    const CF_HDROP: u16 = 15;
    const DVASPECT_CONTENT: u32 = 1;
    const TYMED_HGLOBAL: u32 = 1;
    const DATADIR_GET: u32 = 1;
    const MK_LBUTTON: u32 = 1;
    const DROPEFFECT_COPY: u32 = 1;
    const GMEM_MOVEABLE: u32 = 0x0002;

    #[repr(C)]
    #[derive(Clone, Copy, PartialEq, Eq)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    const IID_IUNKNOWN: Guid = Guid {
        data1: 0x0000_0000,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    const IID_IDATAOBJECT: Guid = Guid {
        data1: 0x0000_010E,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    const IID_IENUMFORMATETC: Guid = Guid {
        data1: 0x0000_0103,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    const IID_IDROPSOURCE: Guid = Guid {
        data1: 0x0000_0121,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct FormatEtc {
        cf_format: u16,
        ptd: *mut c_void,
        dw_aspect: u32,
        lindex: i32,
        tymed: u32,
    }

    #[repr(C)]
    struct StgMedium {
        tymed: u32,
        h_global: *mut c_void,
        p_unk_for_release: *mut c_void,
    }

    fn hdrop_format_etc() -> FormatEtc {
        FormatEtc {
            cf_format: CF_HDROP,
            ptd: ptr::null_mut(),
            dw_aspect: DVASPECT_CONTENT,
            lindex: -1,
            tymed: TYMED_HGLOBAL,
        }
    }

    fn is_hdrop_request(fmt: &FormatEtc) -> bool {
        fmt.cf_format == CF_HDROP
            && (fmt.tymed & TYMED_HGLOBAL) != 0
            && fmt.lindex == -1
            && (fmt.dw_aspect & DVASPECT_CONTENT) != 0
    }

    #[link(name = "ole32")]
    unsafe extern "system" {
        fn OleInitialize(pv_reserved: *mut c_void) -> HResult;
        fn OleUninitialize();
        fn DoDragDrop(
            p_data_obj: *mut c_void,
            p_drop_source: *mut c_void,
            dw_ok_effects: u32,
            pdw_effect: *mut u32,
        ) -> HResult;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalAlloc(u_flags: u32, dw_bytes: usize) -> isize;
        fn GlobalLock(h_mem: isize) -> *mut u8;
        fn GlobalUnlock(h_mem: isize) -> i32;
        fn GlobalFree(h_mem: isize) -> isize;
    }

    struct OleGuard {
        should_uninit: bool,
    }

    impl OleGuard {
        fn init() -> Result<Self, String> {
            let hr = unsafe { OleInitialize(ptr::null_mut()) };
            if hr == S_OK || hr == S_FALSE {
                Ok(Self {
                    should_uninit: true,
                })
            } else if hr == RPC_E_CHANGED_MODE {
                Err("OLE cannot initialize drag-and-drop: thread apartment mode mismatch".to_string())
            } else {
                Err(format!("OleInitialize failed with HRESULT 0x{:08x}", hr as u32))
            }
        }
    }

    impl Drop for OleGuard {
        fn drop(&mut self) {
            if self.should_uninit {
                unsafe {
                    OleUninitialize();
                }
            }
        }
    }

    struct ComReleaseGuard {
        ptr: *mut c_void,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
    }

    impl Drop for ComReleaseGuard {
        fn drop(&mut self) {
            if !self.ptr.is_null() {
                unsafe {
                    (self.release)(self.ptr);
                }
            }
        }
    }

    // --- IEnumFORMATETC ---

    #[repr(C)]
    struct EnumFormatEtcVtbl {
        query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> HResult,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        next: unsafe extern "system" fn(*mut c_void, u32, *mut FormatEtc, *mut u32) -> HResult,
        skip: unsafe extern "system" fn(*mut c_void, u32) -> HResult,
        reset: unsafe extern "system" fn(*mut c_void) -> HResult,
        clone: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HResult,
    }

    #[repr(C)]
    struct EnumFormatEtcObj {
        vtbl: *const EnumFormatEtcVtbl,
        ref_count: AtomicU32,
        index: AtomicU32,
    }

    static ENUM_FORMAT_ETC_VTBL: EnumFormatEtcVtbl = EnumFormatEtcVtbl {
        query_interface: enum_qi,
        add_ref: enum_add_ref,
        release: enum_release,
        next: enum_next,
        skip: enum_skip,
        reset: enum_reset,
        clone: enum_clone,
    };

    impl EnumFormatEtcObj {
        fn into_raw(initial_index: u32) -> *mut c_void {
            Box::into_raw(Box::new(Self {
                vtbl: &ENUM_FORMAT_ETC_VTBL,
                ref_count: AtomicU32::new(1),
                index: AtomicU32::new(initial_index),
            }))
            .cast::<c_void>()
        }
    }

    unsafe extern "system" fn enum_qi(
        this: *mut c_void,
        riid: *const Guid,
        ppv: *mut *mut c_void,
    ) -> HResult {
        if ppv.is_null() {
            return E_POINTER;
        }
        unsafe { *ppv = ptr::null_mut() };
        if riid.is_null() || this.is_null() {
            return E_INVALIDARG;
        }
        let iid = unsafe { *riid };
        if iid == IID_IUNKNOWN || iid == IID_IENUMFORMATETC {
            unsafe {
                enum_add_ref(this);
                *ppv = this;
            }
            S_OK
        } else {
            E_NOINTERFACE
        }
    }

    unsafe extern "system" fn enum_add_ref(this: *mut c_void) -> u32 {
        let obj = unsafe { &*this.cast::<EnumFormatEtcObj>() };
        obj.ref_count.fetch_add(1, Ordering::Relaxed) + 1
    }

    unsafe extern "system" fn enum_release(this: *mut c_void) -> u32 {
        let obj = unsafe { &*this.cast::<EnumFormatEtcObj>() };
        let prev = obj.ref_count.fetch_sub(1, Ordering::Release);
        if prev == 1 {
            fence(Ordering::Acquire);
            unsafe {
                drop(Box::from_raw(this.cast::<EnumFormatEtcObj>()));
            }
            0
        } else {
            prev - 1
        }
    }

    unsafe extern "system" fn enum_next(
        this: *mut c_void,
        celt: u32,
        rgelt: *mut FormatEtc,
        pcelt_fetched: *mut u32,
    ) -> HResult {
        if celt > 1 && pcelt_fetched.is_null() {
            return E_INVALIDARG;
        }
        if celt > 0 && rgelt.is_null() {
            return E_POINTER;
        }
        let obj = unsafe { &*this.cast::<EnumFormatEtcObj>() };
        let current = obj.index.load(Ordering::Acquire);
        if celt == 0 {
            if !pcelt_fetched.is_null() {
                unsafe { *pcelt_fetched = 0 };
            }
            return S_OK;
        }
        if current == 0 {
            obj.index.store(1, Ordering::Release);
            unsafe { *rgelt = hdrop_format_etc() };
            if !pcelt_fetched.is_null() {
                unsafe { *pcelt_fetched = 1 };
            }
            if celt == 1 { S_OK } else { S_FALSE }
        } else {
            if !pcelt_fetched.is_null() {
                unsafe { *pcelt_fetched = 0 };
            }
            S_FALSE
        }
    }

    unsafe extern "system" fn enum_skip(this: *mut c_void, celt: u32) -> HResult {
        let obj = unsafe { &*this.cast::<EnumFormatEtcObj>() };
        let current = obj.index.load(Ordering::Acquire);
        let next = current.saturating_add(celt);
        obj.index.store(next.min(1), Ordering::Release);
        if next <= 1 { S_OK } else { S_FALSE }
    }

    unsafe extern "system" fn enum_reset(this: *mut c_void) -> HResult {
        let obj = unsafe { &*this.cast::<EnumFormatEtcObj>() };
        obj.index.store(0, Ordering::Release);
        S_OK
    }

    unsafe extern "system" fn enum_clone(this: *mut c_void, pp_enum: *mut *mut c_void) -> HResult {
        if pp_enum.is_null() {
            return E_POINTER;
        }
        let obj = unsafe { &*this.cast::<EnumFormatEtcObj>() };
        let current = obj.index.load(Ordering::Acquire);
        unsafe { *pp_enum = EnumFormatEtcObj::into_raw(current) };
        S_OK
    }

    // --- IDataObject ---

    #[repr(C)]
    struct DataObjectVtbl {
        query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> HResult,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        get_data: unsafe extern "system" fn(*mut c_void, *const FormatEtc, *mut StgMedium) -> HResult,
        get_data_here: unsafe extern "system" fn(*mut c_void, *const FormatEtc, *mut StgMedium) -> HResult,
        query_get_data: unsafe extern "system" fn(*mut c_void, *const FormatEtc) -> HResult,
        get_canonical_format_etc: unsafe extern "system" fn(*mut c_void, *const FormatEtc, *mut FormatEtc) -> HResult,
        set_data: unsafe extern "system" fn(*mut c_void, *const FormatEtc, *const StgMedium, i32) -> HResult,
        enum_format_etc: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> HResult,
        d_advise: unsafe extern "system" fn(*mut c_void, *const FormatEtc, u32, *mut c_void, *mut u32) -> HResult,
        d_unadvise: unsafe extern "system" fn(*mut c_void, u32) -> HResult,
        enum_d_advise: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HResult,
    }

    #[repr(C)]
    struct DataObjectObj {
        vtbl: *const DataObjectVtbl,
        ref_count: AtomicU32,
        hdrop_bytes: Vec<u8>,
    }

    static DATA_OBJECT_VTBL: DataObjectVtbl = DataObjectVtbl {
        query_interface: data_qi,
        add_ref: data_add_ref,
        release: data_release,
        get_data: data_get_data,
        get_data_here: data_get_data_here,
        query_get_data: data_query_get_data,
        get_canonical_format_etc: data_get_canonical_format_etc,
        set_data: data_set_data,
        enum_format_etc: data_enum_format_etc,
        d_advise: data_d_advise,
        d_unadvise: data_d_unadvise,
        enum_d_advise: data_enum_d_advise,
    };

    impl DataObjectObj {
        fn into_raw(hdrop_bytes: Vec<u8>) -> *mut c_void {
            Box::into_raw(Box::new(Self {
                vtbl: &DATA_OBJECT_VTBL,
                ref_count: AtomicU32::new(1),
                hdrop_bytes,
            }))
            .cast::<c_void>()
        }
    }

    unsafe extern "system" fn data_qi(
        this: *mut c_void,
        riid: *const Guid,
        ppv: *mut *mut c_void,
    ) -> HResult {
        if ppv.is_null() {
            return E_POINTER;
        }
        unsafe { *ppv = ptr::null_mut() };
        if riid.is_null() || this.is_null() {
            return E_INVALIDARG;
        }
        let iid = unsafe { *riid };
        if iid == IID_IUNKNOWN || iid == IID_IDATAOBJECT {
            unsafe {
                data_add_ref(this);
                *ppv = this;
            }
            S_OK
        } else {
            E_NOINTERFACE
        }
    }

    unsafe extern "system" fn data_add_ref(this: *mut c_void) -> u32 {
        let obj = unsafe { &*this.cast::<DataObjectObj>() };
        obj.ref_count.fetch_add(1, Ordering::Relaxed) + 1
    }

    unsafe extern "system" fn data_release(this: *mut c_void) -> u32 {
        let obj = unsafe { &*this.cast::<DataObjectObj>() };
        let prev = obj.ref_count.fetch_sub(1, Ordering::Release);
        if prev == 1 {
            fence(Ordering::Acquire);
            unsafe {
                drop(Box::from_raw(this.cast::<DataObjectObj>()));
            }
            0
        } else {
            prev - 1
        }
    }

    unsafe extern "system" fn data_get_data(
        this: *mut c_void,
        p_formatetc_in: *const FormatEtc,
        p_medium: *mut StgMedium,
    ) -> HResult {
        if p_formatetc_in.is_null() || p_medium.is_null() {
            return E_INVALIDARG;
        }
        unsafe {
            *p_medium = StgMedium {
                tymed: 0,
                h_global: ptr::null_mut(),
                p_unk_for_release: ptr::null_mut(),
            };
        }
        let fmt = unsafe { &*p_formatetc_in };
        if !is_hdrop_request(fmt) {
            return DV_E_FORMATETC;
        }
        let obj = unsafe { &*this.cast::<DataObjectObj>() };
        let bytes = &obj.hdrop_bytes;
        let h_global = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) };
        if h_global == 0 {
            return E_OUTOFMEMORY;
        }
        let locked = unsafe { GlobalLock(h_global) };
        if locked.is_null() {
            unsafe {
                let _ = GlobalFree(h_global);
            }
            return E_OUTOFMEMORY;
        }
        unsafe {
            ptr::copy_nonoverlapping(bytes.as_ptr(), locked, bytes.len());
            let _ = GlobalUnlock(h_global);
            *p_medium = StgMedium {
                tymed: TYMED_HGLOBAL,
                h_global: h_global as *mut c_void,
                p_unk_for_release: ptr::null_mut(),
            };
        }
        S_OK
    }

    unsafe extern "system" fn data_get_data_here(
        _this: *mut c_void,
        _p_formatetc: *const FormatEtc,
        _p_medium: *mut StgMedium,
    ) -> HResult {
        E_NOTIMPL
    }

    unsafe extern "system" fn data_query_get_data(
        _this: *mut c_void,
        p_formatetc: *const FormatEtc,
    ) -> HResult {
        if p_formatetc.is_null() {
            return E_INVALIDARG;
        }
        if is_hdrop_request(unsafe { &*p_formatetc }) {
            S_OK
        } else {
            DV_E_FORMATETC
        }
    }

    unsafe extern "system" fn data_get_canonical_format_etc(
        _this: *mut c_void,
        _p_in: *const FormatEtc,
        p_out: *mut FormatEtc,
    ) -> HResult {
        if p_out.is_null() {
            return E_INVALIDARG;
        }
        unsafe { (*p_out).ptd = ptr::null_mut() };
        DATA_S_SAMEFORMATETC
    }

    unsafe extern "system" fn data_set_data(
        _this: *mut c_void,
        _p_formatetc: *const FormatEtc,
        _p_medium: *const StgMedium,
        _f_release: i32,
    ) -> HResult {
        E_NOTIMPL
    }

    unsafe extern "system" fn data_enum_format_etc(
        _this: *mut c_void,
        dw_direction: u32,
        pp_enum: *mut *mut c_void,
    ) -> HResult {
        if pp_enum.is_null() {
            return E_POINTER;
        }
        unsafe { *pp_enum = ptr::null_mut() };
        if dw_direction == DATADIR_GET {
            unsafe { *pp_enum = EnumFormatEtcObj::into_raw(0) };
            S_OK
        } else {
            E_NOTIMPL
        }
    }

    unsafe extern "system" fn data_d_advise(
        _this: *mut c_void,
        _p_formatetc: *const FormatEtc,
        _advf: u32,
        _p_adv_sink: *mut c_void,
        _pdw_connection: *mut u32,
    ) -> HResult {
        OLE_E_ADVISENOTSUPPORTED
    }

    unsafe extern "system" fn data_d_unadvise(_this: *mut c_void, _dw_connection: u32) -> HResult {
        OLE_E_ADVISENOTSUPPORTED
    }

    unsafe extern "system" fn data_enum_d_advise(
        _this: *mut c_void,
        _pp_enum: *mut *mut c_void,
    ) -> HResult {
        OLE_E_ADVISENOTSUPPORTED
    }

    // --- IDropSource ---

    #[repr(C)]
    struct DropSourceVtbl {
        query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> HResult,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        query_continue_drag: unsafe extern "system" fn(*mut c_void, i32, u32) -> HResult,
        give_feedback: unsafe extern "system" fn(*mut c_void, u32) -> HResult,
    }

    #[repr(C)]
    struct DropSourceObj {
        vtbl: *const DropSourceVtbl,
        ref_count: AtomicU32,
    }

    static DROP_SOURCE_VTBL: DropSourceVtbl = DropSourceVtbl {
        query_interface: src_qi,
        add_ref: src_add_ref,
        release: src_release,
        query_continue_drag: src_query_continue_drag,
        give_feedback: src_give_feedback,
    };

    impl DropSourceObj {
        fn into_raw() -> *mut c_void {
            Box::into_raw(Box::new(Self {
                vtbl: &DROP_SOURCE_VTBL,
                ref_count: AtomicU32::new(1),
            }))
            .cast::<c_void>()
        }
    }

    unsafe extern "system" fn src_qi(
        this: *mut c_void,
        riid: *const Guid,
        ppv: *mut *mut c_void,
    ) -> HResult {
        if ppv.is_null() {
            return E_POINTER;
        }
        unsafe { *ppv = ptr::null_mut() };
        if riid.is_null() || this.is_null() {
            return E_INVALIDARG;
        }
        let iid = unsafe { *riid };
        if iid == IID_IUNKNOWN || iid == IID_IDROPSOURCE {
            unsafe {
                src_add_ref(this);
                *ppv = this;
            }
            S_OK
        } else {
            E_NOINTERFACE
        }
    }

    unsafe extern "system" fn src_add_ref(this: *mut c_void) -> u32 {
        let obj = unsafe { &*this.cast::<DropSourceObj>() };
        obj.ref_count.fetch_add(1, Ordering::Relaxed) + 1
    }

    unsafe extern "system" fn src_release(this: *mut c_void) -> u32 {
        let obj = unsafe { &*this.cast::<DropSourceObj>() };
        let prev = obj.ref_count.fetch_sub(1, Ordering::Release);
        if prev == 1 {
            fence(Ordering::Acquire);
            unsafe {
                drop(Box::from_raw(this.cast::<DropSourceObj>()));
            }
            0
        } else {
            prev - 1
        }
    }

    unsafe extern "system" fn src_query_continue_drag(
        _this: *mut c_void,
        f_escape_pressed: i32,
        grf_key_state: u32,
    ) -> HResult {
        if f_escape_pressed != 0 {
            DRAGDROP_S_CANCEL
        } else if (grf_key_state & MK_LBUTTON) == 0 {
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }

    unsafe extern "system" fn src_give_feedback(_this: *mut c_void, _dw_effect: u32) -> HResult {
        DRAGDROP_S_USEDEFAULTCURSORS
    }

    pub fn start_file_drag(path: &Path) -> Result<(), String> {
        let _ole = OleGuard::init()?;
        let hdrop_bytes = build_hdrop_bytes(&[path]);
        let data_obj = DataObjectObj::into_raw(hdrop_bytes);
        let _data_guard = ComReleaseGuard {
            ptr: data_obj,
            release: data_release,
        };
        let drop_source = DropSourceObj::into_raw();
        let _source_guard = ComReleaseGuard {
            ptr: drop_source,
            release: src_release,
        };
        let mut effect = 0u32;
        let hr = unsafe { DoDragDrop(data_obj, drop_source, DROPEFFECT_COPY, &mut effect) };
        if hr == DRAGDROP_S_DROP || hr == DRAGDROP_S_CANCEL || hr == S_OK {
            Ok(())
        } else {
            Err(format!("DoDragDrop failed with HRESULT 0x{:08x}", hr as u32))
        }
    }
}

// --- Cálculo puro de progreso combinado ---

#[cfg_attr(not(test), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CombinedDownloadProgress {
    None,
    Indeterminate,
    Determinate {
        received_bytes: u64,
        total_bytes: u64,
        fraction: f64,
        percent: u8,
    },
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn compute_combined_progress(items: &[DownloadInfo]) -> CombinedDownloadProgress {
    let mut active_count = 0_usize;
    let mut has_indeterminate = false;
    let mut received_sum = 0_u64;
    let mut total_sum = 0_u64;

    for item in items {
        if item.status != DownloadStatus::InProgress {
            continue;
        }
        active_count += 1;
        match item.total_bytes {
            Some(total) if total > 0 => {
                received_sum = received_sum.saturating_add(item.received_bytes.min(total));
                total_sum = total_sum.saturating_add(total);
            }
            _ => {
                has_indeterminate = true;
            }
        }
    }

    if active_count == 0 {
        return CombinedDownloadProgress::None;
    }
    if has_indeterminate || total_sum == 0 {
        return CombinedDownloadProgress::Indeterminate;
    }
    let fraction = (received_sum as f64 / total_sum as f64).clamp(0.0, 1.0);
    let percent = (fraction * 100.0).round() as u8;
    CombinedDownloadProgress::Determinate {
        received_bytes: received_sum,
        total_bytes: total_sum,
        fraction,
        percent,
    }
}

// --- Resolución de rutas y sufijos sin sobrescritura ---

pub fn user_downloads_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Some(profile) = std::env::var_os("USERPROFILE") {
            let dir = PathBuf::from(profile).join("Downloads");
            let _ = fs::create_dir_all(&dir);
            return dir;
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Some(xdg) = std::env::var_os("XDG_DOWNLOAD_DIR") {
            let dir = PathBuf::from(xdg);
            let _ = fs::create_dir_all(&dir);
            return dir;
        }
        if let Some(home) = std::env::var_os("HOME") {
            let dir = PathBuf::from(home).join("Downloads");
            let _ = fs::create_dir_all(&dir);
            return dir;
        }
    }
    std::env::temp_dir()
}

pub fn resolve_download_destination(url: &str, suggested: &Path) -> PathBuf {
    let dir = user_downloads_dir();
    let raw_name = suggested
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| filename_from_url(url));
    unique_download_path(&dir, &raw_name)
}

pub fn unique_download_path(dir: &Path, filename: &str) -> PathBuf {
    let clean_name = sanitize_filename(filename);
    let candidate = dir.join(&clean_name);
    if !candidate.exists() {
        return candidate;
    }

    let path = Path::new(&clean_name);
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| clean_name.clone());
    let ext = path.extension().map(|e| e.to_string_lossy().to_string());

    for index in 1..1000 {
        let next_name = match &ext {
            Some(extension) if !extension.is_empty() => format!("{stem} ({index}).{extension}"),
            _ => format!("{stem} ({index})"),
        };
        let next_path = dir.join(next_name);
        if !next_path.exists() {
            return next_path;
        }
    }

    dir.join(clean_name)
}

fn filename_from_url(url: &str) -> String {
    url.split(['?', '#'])
        .next()
        .and_then(|base| base.rsplit('/').next())
        .filter(|seg| !seg.trim().is_empty())
        .unwrap_or("download")
        .to_string()
}

fn sanitize_filename(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            other => other,
        })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "download".to_string()
    } else {
        trimmed.to_string()
    }
}

fn open_with_os(path: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        Command::new("explorer.exe")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|err| err.to_string())
    }
    #[cfg(not(target_os = "windows"))]
    {
        Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|err| err.to_string())
    }
}

#[cfg(target_os = "windows")]
pub fn resolve_arke_executable(custom_path: Option<&str>) -> Option<PathBuf> {
    if let Some(raw) = custom_path {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            let custom = PathBuf::from(trimmed);
            if custom.is_file() {
                return Some(custom);
            }
        }
    }

    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join("arke.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
        let base = PathBuf::from(local_app_data);
        let candidates = [
            base.join("Programs").join("Arke").join("arke.exe"),
            base.join("Arke").join("arke.exe"),
        ];
        for candidate in candidates {
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    if let Some(program_files) = std::env::var_os("ProgramFiles") {
        let candidate = PathBuf::from(program_files).join("Arke").join("arke.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    None
}

fn reveal_in_os(path: &str, custom_file_manager: Option<&str>) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let file_path = Path::new(path);
        if let Some(arke_path) = resolve_arke_executable(custom_file_manager)
            && Command::new(arke_path).arg(file_path).spawn().is_ok()
        {
            return Ok(());
        }
        Command::new("explorer")
            .arg(format!("/select,{}", file_path.display()))
            .spawn()
            .map(|_| ())
            .map_err(|err| err.to_string())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = custom_file_manager;
        let parent = Path::new(path)
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| path.to_string());
        Command::new("xdg-open")
            .arg(parent)
            .spawn()
            .map(|_| ())
            .map_err(|err| err.to_string())
    }
}

// --- Pruebas unitarias de descargas ---

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_path_appends_numeric_suffix() {
        let base = std::env::temp_dir().join(format!("navito_dl_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        let first = unique_download_path(&base, "reporte.pdf");
        assert_eq!(first.file_name().unwrap(), "reporte.pdf");
        fs::write(&first, b"a").unwrap();

        let second = unique_download_path(&base, "reporte.pdf");
        assert_eq!(second.file_name().unwrap(), "reporte (1).pdf");
        fs::write(&second, b"b").unwrap();

        let third = unique_download_path(&base, "reporte.pdf");
        assert_eq!(third.file_name().unwrap(), "reporte (2).pdf");

        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn resolves_custom_arke_path_first() {
        let base = std::env::temp_dir().join(format!("navito_arke_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        let fake_arke = base.join("arke.exe");
        fs::write(&fake_arke, b"").unwrap();

        let resolved = resolve_arke_executable(Some(fake_arke.to_string_lossy().as_ref()));
        assert_eq!(resolved, Some(fake_arke));

        let missing = base.join("no_existe.exe");
        let fallback = resolve_arke_executable(Some(missing.to_string_lossy().as_ref()));
        assert_ne!(fallback.as_ref(), Some(&missing));

        let _ = fs::remove_dir_all(&base);
    }

    fn make_dl(id: u64, status: DownloadStatus, received: u64, total: Option<u64>) -> DownloadInfo {
        DownloadInfo {
            id,
            name: format!("file_{id}.bin"),
            path: String::new(),
            url: format!("https://example.com/{id}"),
            status,
            received_bytes: received,
            total_bytes: total,
            started_at: 0,
        }
    }

    #[test]
    fn computes_combined_download_progress() {
        assert_eq!(
            compute_combined_progress(&[]),
            CombinedDownloadProgress::None
        );
        assert_eq!(
            compute_combined_progress(&[make_dl(1, DownloadStatus::Completed, 100, Some(100))]),
            CombinedDownloadProgress::None
        );
        assert_eq!(
            compute_combined_progress(&[make_dl(1, DownloadStatus::InProgress, 50, None)]),
            CombinedDownloadProgress::Indeterminate
        );
        assert_eq!(
            compute_combined_progress(&[
                make_dl(1, DownloadStatus::InProgress, 50, Some(100)),
                make_dl(2, DownloadStatus::InProgress, 10, Some(0)),
            ]),
            CombinedDownloadProgress::Indeterminate
        );
        assert_eq!(
            compute_combined_progress(&[
                make_dl(1, DownloadStatus::InProgress, 50, Some(100)),
                make_dl(2, DownloadStatus::InProgress, 50, Some(300)),
                make_dl(3, DownloadStatus::Completed, 999, Some(999)),
            ]),
            CombinedDownloadProgress::Determinate {
                received_bytes: 100,
                total_bytes: 400,
                fraction: 0.25,
                percent: 25,
            }
        );
        assert_eq!(
            compute_combined_progress(&[make_dl(1, DownloadStatus::InProgress, 250, Some(100))]),
            CombinedDownloadProgress::Determinate {
                received_bytes: 100,
                total_bytes: 100,
                fraction: 1.0,
                percent: 100,
            }
        );
    }

    #[test]
    fn builds_valid_cf_hdrop_header_and_utf16_double_null() {
        assert_eq!(std::mem::size_of::<DropFiles>(), 20);
        let p1 = Path::new("C:\\Users\\Test\\file.zip");
        let p2 = Path::new("D:\\a.txt");
        let bytes = build_hdrop_bytes(&[p1, p2]);

        let p_files = u32::from_le_bytes(bytes[0..4].try_into().unwrap());
        let pt_x = i32::from_le_bytes(bytes[4..8].try_into().unwrap());
        let pt_y = i32::from_le_bytes(bytes[8..12].try_into().unwrap());
        let f_nc = i32::from_le_bytes(bytes[12..16].try_into().unwrap());
        let f_wide = i32::from_le_bytes(bytes[16..20].try_into().unwrap());
        assert_eq!(p_files, 20);
        assert_eq!((pt_x, pt_y, f_nc, f_wide), (0, 0, 0, 1));

        let mut expected_payload = Vec::new();
        for s in ["C:\\Users\\Test\\file.zip", "D:\\a.txt"] {
            for unit in s.encode_utf16() {
                expected_payload.extend_from_slice(&unit.to_le_bytes());
            }
            expected_payload.extend_from_slice(&0u16.to_le_bytes());
        }
        expected_payload.extend_from_slice(&0u16.to_le_bytes());
        assert_eq!(&bytes[20..], expected_payload.as_slice());
        assert_eq!(&bytes[bytes.len() - 4..], &[0, 0, 0, 0]);
    }

    #[test]
    fn completed_file_path_validates_status_and_normalizes_prefix() {
        let base = std::env::temp_dir().join(format!("navito_drag_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let file = base.join("sample.txt");
        fs::write(&file, b"ok").unwrap();

        let mut mgr = DownloadManager::new();
        let id = mgr.allocate_id();
        let raw_with_prefix = format!(
            "\\\\?\\{}",
            file.to_string_lossy().replace('/', "\\")
        );
        mgr.register_started(id, "https://example.com/sample.txt".to_string(), raw_with_prefix);
        assert!(mgr.completed_file_path(id).is_err());

        mgr.mark_completed(id, None, true);
        let resolved = mgr.completed_file_path(id).unwrap();
        assert!(!resolved.to_string_lossy().starts_with("\\\\?\\"));
        assert!(resolved.is_file());
        assert!(mgr.completed_file_path(999).is_err());

        let _ = fs::remove_dir_all(&base);
    }
}
