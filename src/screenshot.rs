// --- Captura nativa WebView2, validación PNG, guardado y portapapeles ---

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
const MAX_DIB_DIMENSION: u32 = 16_384;
const MAX_DIB_BYTES: usize = 256 * 1024 * 1024;
const MAX_FILENAME_SEGMENT_CHARS: usize = 48;

#[derive(Debug, Clone)]
pub struct CapturedScreenshot {
    pub png_bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub domain: String,
}

// --- Utilidades de validación PNG y nombres de archivo ---

pub fn is_valid_png(bytes: &[u8]) -> bool {
    bytes.len() >= PNG_SIGNATURE.len() && bytes[..PNG_SIGNATURE.len()] == PNG_SIGNATURE
}

pub fn png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() >= 24 && is_valid_png(bytes) && &bytes[12..16] == b"IHDR" {
        let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        if w > 0 && h > 0 {
            return Some((w, h));
        }
    }
    let img = image::load_from_memory(bytes).ok()?;
    let w = img.width();
    let h = img.height();
    (w > 0 && h > 0).then_some((w, h))
}

pub fn sanitize_filename_segment(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(MAX_FILENAME_SEGMENT_CHARS));
    let mut prev_dash = false;
    for ch in raw.trim().chars() {
        let mapped = if ch.is_whitespace() {
            '-'
        } else if ch.is_control()
            || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
        {
            continue;
        } else {
            ch
        };
        if mapped == '-' {
            if prev_dash || out.is_empty() {
                continue;
            }
            prev_dash = true;
        } else {
            prev_dash = false;
        }
        out.push(mapped);
        if out.chars().count() >= MAX_FILENAME_SEGMENT_CHARS {
            break;
        }
    }
    let trimmed = out.trim_matches(|c| c == '-' || c == '.' || c == ' ');
    if trimmed.is_empty() {
        "page".to_string()
    } else {
        trimmed.to_string()
    }
}

fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year, m as u32, d as u32)
}

fn format_utc_timestamp(now: SystemTime) -> String {
    let secs = now
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let sod = secs % 86_400;
    let hour = sod / 3_600;
    let minute = (sod % 3_600) / 60;
    let second = sod % 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}")
}

pub fn suggested_png_filename(domain: &str) -> String {
    let stamp = format_utc_timestamp(SystemTime::now());
    let segment = sanitize_filename_segment(domain);
    format!("navito-{stamp}-{segment}.png")
}

pub fn default_screenshots_dir() -> PathBuf {
    if let Some(profile) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        let base = PathBuf::from(profile);
        let pictures = base.join("Pictures").join("NavIto");
        if pictures.parent().is_some_and(Path::exists) {
            return pictures;
        }
        let downloads = base.join("Downloads");
        if downloads.exists() {
            return downloads;
        }
    }
    std::env::temp_dir()
}

pub fn save_png_bytes(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if !is_valid_png(bytes) {
        return Err("Invalid PNG data".to_string());
    }
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|err| format!("Failed to create directory: {err}"))?;
    }
    std::fs::write(path, bytes).map_err(|err| format!("Failed to write PNG file: {err}"))
}

// --- Conversión PNG -> CF_DIB (BGRA bottom-up) ---

pub fn build_dib_bytes(png_bytes: &[u8]) -> Result<(Vec<u8>, u32, u32), String> {
    if !is_valid_png(png_bytes) {
        return Err("Invalid PNG signature".to_string());
    }
    let img = image::load_from_memory(png_bytes)
        .map_err(|err| format!("Failed to decode PNG image: {err}"))?;
    let rgba = img.to_rgba8();
    let (width, height) = rgba.dimensions();
    if width == 0 || height == 0 {
        return Err("Screenshot image has zero dimensions".to_string());
    }
    if width > MAX_DIB_DIMENSION || height > MAX_DIB_DIMENSION {
        return Err("Screenshot dimensions exceed clipboard safety limit".to_string());
    }

    let pixel_count = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| "Screenshot pixel count overflow".to_string())?;
    let image_bytes = pixel_count
        .checked_mul(4)
        .ok_or_else(|| "Screenshot buffer size overflow".to_string())?;
    if image_bytes > MAX_DIB_BYTES {
        return Err("Screenshot buffer exceeds clipboard safety limit".to_string());
    }
    let bi_size_image = u32::try_from(image_bytes)
        .map_err(|_| "Screenshot image size exceeds DIB limit".to_string())?;
    let bi_width =
        i32::try_from(width).map_err(|_| "Screenshot width exceeds DIB limit".to_string())?;
    let bi_height =
        i32::try_from(height).map_err(|_| "Screenshot height exceeds DIB limit".to_string())?;

    let total_bytes = 40usize
        .checked_add(image_bytes)
        .ok_or_else(|| "DIB total size overflow".to_string())?;
    let mut dib = Vec::with_capacity(total_bytes);

    dib.extend_from_slice(&40u32.to_le_bytes());
    dib.extend_from_slice(&bi_width.to_le_bytes());
    dib.extend_from_slice(&bi_height.to_le_bytes());
    dib.extend_from_slice(&1u16.to_le_bytes());
    dib.extend_from_slice(&32u16.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    dib.extend_from_slice(&bi_size_image.to_le_bytes());
    dib.extend_from_slice(&0i32.to_le_bytes());
    dib.extend_from_slice(&0i32.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());

    let raw = rgba.as_raw();
    let row_bytes = (width as usize) * 4;
    for y in (0..height as usize).rev() {
        let row_start = y * row_bytes;
        let row = &raw[row_start..row_start + row_bytes];
        for px in row.as_chunks::<4>().0 {
            dib.push(px[2]);
            dib.push(px[1]);
            dib.push(px[0]);
            dib.push(px[3]);
        }
    }

    Ok((dib, width, height))
}

// --- Portapapeles nativo Windows (CF_DIB + PNG) ---

#[cfg(target_os = "windows")]
pub fn copy_png_to_clipboard(png_bytes: &[u8]) -> Result<(), String> {
    const CF_DIB: u32 = 8;
    const GMEM_MOVEABLE: u32 = 0x0002;

    unsafe extern "system" {
        fn OpenClipboard(hwnd_new_owner: isize) -> i32;
        fn EmptyClipboard() -> i32;
        fn SetClipboardData(u_format: u32, h_mem: isize) -> isize;
        fn CloseClipboard() -> i32;
        fn RegisterClipboardFormatW(lpsz_format: *const u16) -> u32;
        fn GlobalAlloc(u_flags: u32, dw_bytes: usize) -> isize;
        fn GlobalLock(h_mem: isize) -> *mut u8;
        fn GlobalUnlock(h_mem: isize) -> i32;
        fn GlobalFree(h_mem: isize) -> isize;
    }

    unsafe fn set_clipboard_bytes(format: u32, data: &[u8]) -> Result<(), String> {
        let hmem = unsafe { GlobalAlloc(GMEM_MOVEABLE, data.len()) };
        if hmem == 0 {
            return Err("GlobalAlloc failed".to_string());
        }
        let ptr = unsafe { GlobalLock(hmem) };
        if ptr.is_null() {
            let _ = unsafe { GlobalFree(hmem) };
            return Err("GlobalLock failed".to_string());
        }
        unsafe {
            std::ptr::copy_nonoverlapping(data.as_ptr(), ptr, data.len());
            let _ = GlobalUnlock(hmem);
            if SetClipboardData(format, hmem) == 0 {
                let _ = GlobalFree(hmem);
                return Err("SetClipboardData failed".to_string());
            }
        }
        Ok(())
    }

    let (dib_bytes, _w, _h) = build_dib_bytes(png_bytes)?;

    unsafe {
        if OpenClipboard(0) == 0 {
            return Err("OpenClipboard failed".to_string());
        }
        if EmptyClipboard() == 0 {
            let _ = CloseClipboard();
            return Err("EmptyClipboard failed".to_string());
        }
        if let Err(err) = set_clipboard_bytes(CF_DIB, &dib_bytes) {
            let _ = CloseClipboard();
            return Err(err);
        }
        let png_name: Vec<u16> = "PNG".encode_utf16().chain(std::iter::once(0)).collect();
        let png_format = RegisterClipboardFormatW(png_name.as_ptr());
        if png_format != 0 {
            let _ = set_clipboard_bytes(png_format, png_bytes);
        }
        let _ = CloseClipboard();
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
pub fn copy_png_to_clipboard(_png_bytes: &[u8]) -> Result<(), String> {
    Err("Clipboard image copy is only supported on Windows".to_string())
}

// --- Captura asíncrona WebView2 CapturePreview ---

#[cfg(target_os = "windows")]
pub fn capture_webview_png(
    webview: &wry::WebView,
    window_id: tao::window::WindowId,
    domain: String,
    proxy: tao::event_loop::EventLoopProxy<crate::ipc::AppEvent>,
) -> Result<(), String> {
    use std::ffi::c_void;
    use std::ptr;
    use webview2_com::CapturePreviewCompletedHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG;
    use windows::Win32::System::Com::{IStream, STATFLAG_NONAME, STATSTG};
    use windows_core::Interface;
    use wry::WebViewExtWindows;

    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CreateStreamOnHGlobal(
            hglobal: isize,
            f_delete_on_release: i32,
            ppstm: *mut *mut c_void,
        ) -> i32;
        fn GetHGlobalFromStream(pstm: *mut c_void, phglobal: *mut isize) -> i32;
    }

    unsafe extern "system" {
        fn GlobalSize(h_mem: isize) -> usize;
        fn GlobalLock(h_mem: isize) -> *mut u8;
        fn GlobalUnlock(h_mem: isize) -> i32;
    }

    let mut raw_stream: *mut c_void = ptr::null_mut();
    let hr = unsafe { CreateStreamOnHGlobal(0, 1, &mut raw_stream) };
    if hr < 0 || raw_stream.is_null() {
        return Err(format!(
            "CreateStreamOnHGlobal failed (HRESULT=0x{:08x})",
            hr as u32
        ));
    }
    let stream = unsafe { IStream::from_raw(raw_stream) };
    let core = unsafe {
        webview
            .controller()
            .CoreWebView2()
            .map_err(|err| format!("Failed to access CoreWebView2: {err}"))?
    };

    let stream_for_cb = stream.clone();
    let handler = CapturePreviewCompletedHandler::create(Box::new(move |result| {
        let capture_result = (|| -> Result<CapturedScreenshot, String> {
            result.map_err(|err| format!("CapturePreview failed: {err}"))?;
            let mut stat = STATSTG::default();
            unsafe { stream_for_cb.Stat(&mut stat, STATFLAG_NONAME) }
                .map_err(|err| format!("IStream::Stat failed: {err}"))?;
            let exact_size = usize::try_from(stat.cbSize)
                .map_err(|_| "Captured stream size overflow".to_string())?;
            if exact_size == 0 || exact_size > MAX_DIB_BYTES {
                return Err("Captured stream has invalid size".to_string());
            }
            let mut hglobal: isize = 0;
            let gh_hr = unsafe { GetHGlobalFromStream(stream_for_cb.as_raw(), &mut hglobal) };
            if gh_hr < 0 || hglobal == 0 {
                return Err(format!(
                    "GetHGlobalFromStream failed (HRESULT=0x{:08x})",
                    gh_hr as u32
                ));
            }
            let alloc_size = unsafe { GlobalSize(hglobal) };
            if alloc_size < exact_size {
                return Err("Captured stream allocation is smaller than reported size".to_string());
            }
            let ptr = unsafe { GlobalLock(hglobal) };
            if ptr.is_null() {
                return Err("GlobalLock failed while reading screenshot".to_string());
            }
            let bytes = unsafe { std::slice::from_raw_parts(ptr, exact_size).to_vec() };
            let _ = unsafe { GlobalUnlock(hglobal) };
            drop(stream_for_cb);

            if !is_valid_png(&bytes) {
                return Err("Captured preview is not a valid PNG".to_string());
            }
            let (width, height) = png_dimensions(&bytes)
                .ok_or_else(|| "Failed to read captured PNG dimensions".to_string())?;
            Ok(CapturedScreenshot {
                png_bytes: bytes,
                width,
                height,
                domain,
            })
        })();

        let _ = proxy.send_event(crate::ipc::AppEvent::ScreenshotCaptured {
            window_id,
            result: capture_result,
        });
        Ok(())
    }));

    unsafe {
        core.CapturePreview(
            COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
            &stream,
            &handler,
        )
        .map_err(|err| format!("CapturePreview call failed: {err}"))?;
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
pub fn capture_webview_png(
    _webview: &wry::WebView,
    _window_id: tao::window::WindowId,
    _domain: String,
    _proxy: tao::event_loop::EventLoopProxy<crate::ipc::AppEvent>,
) -> Result<(), String> {
    Err("Screenshot capture is only supported on Windows".to_string())
}

// --- Pruebas unitarias ---

#[cfg(test)]
mod tests {
    use super::*;

    fn make_test_png_2x2() -> Vec<u8> {
        let mut img = image::RgbaImage::new(2, 2);
        // Fila superior (y=0): rojo, verde
        img.put_pixel(0, 0, image::Rgba([255, 0, 0, 255]));
        img.put_pixel(1, 0, image::Rgba([0, 255, 0, 255]));
        // Fila inferior (y=1): azul, blanco semitransparente
        img.put_pixel(0, 1, image::Rgba([0, 0, 255, 255]));
        img.put_pixel(1, 1, image::Rgba([255, 255, 255, 128]));

        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn validates_png_signature() {
        let png = make_test_png_2x2();
        assert!(is_valid_png(&png));
        assert!(!is_valid_png(&[]));
        assert!(!is_valid_png(b"not a png file"));
        assert!(!is_valid_png(&PNG_SIGNATURE[..7]));
    }

    #[test]
    fn sanitizes_filename_segments() {
        assert_eq!(sanitize_filename_segment("example.com"), "example.com");
        assert_eq!(
            sanitize_filename_segment("  docs:foo/bar*baz?  "),
            "docsfoobarbaz"
        );
        assert_eq!(sanitize_filename_segment("my   cool\tpage"), "my-cool-page");
        assert_eq!(sanitize_filename_segment("<>:\"/\\|?*"), "page");
        assert_eq!(sanitize_filename_segment("   \n\r\t  "), "page");
        let long = "a".repeat(80);
        assert_eq!(
            sanitize_filename_segment(&long).chars().count(),
            MAX_FILENAME_SEGMENT_CHARS
        );
    }

    #[test]
    fn builds_suggested_png_filename_format() {
        let name = suggested_png_filename("sub.example.com");
        assert!(name.starts_with("navito-"));
        assert!(name.ends_with("-sub.example.com.png"));
        let stem = name.strip_prefix("navito-").unwrap();
        assert_eq!(stem.as_bytes()[8], b'-');
        assert_eq!(stem.as_bytes()[15], b'-');
        assert!(stem[..8].bytes().all(|b| b.is_ascii_digit()));
        assert!(stem[9..15].bytes().all(|b| b.is_ascii_digit()));
    }

    #[test]
    fn builds_bottom_up_bgra_dib_bytes() {
        let png = make_test_png_2x2();
        let (dib, w, h) = build_dib_bytes(&png).unwrap();
        assert_eq!((w, h), (2, 2));
        assert_eq!(dib.len(), 40 + 2 * 2 * 4);

        let bi_size = u32::from_le_bytes([dib[0], dib[1], dib[2], dib[3]]);
        let bi_width = i32::from_le_bytes([dib[4], dib[5], dib[6], dib[7]]);
        let bi_height = i32::from_le_bytes([dib[8], dib[9], dib[10], dib[11]]);
        let bi_planes = u16::from_le_bytes([dib[12], dib[13]]);
        let bi_bit_count = u16::from_le_bytes([dib[14], dib[15]]);
        let bi_compression = u32::from_le_bytes([dib[16], dib[17], dib[18], dib[19]]);
        let bi_size_image = u32::from_le_bytes([dib[20], dib[21], dib[22], dib[23]]);

        assert_eq!(bi_size, 40);
        assert_eq!(bi_width, 2);
        assert_eq!(bi_height, 2);
        assert_eq!(bi_planes, 1);
        assert_eq!(bi_bit_count, 32);
        assert_eq!(bi_compression, 0);
        assert_eq!(bi_size_image, 16);

        let pixels = &dib[40..];
        // Primera fila en DIB es la fila inferior (y=1) en orden BGRA
        assert_eq!(&pixels[0..4], &[255, 0, 0, 255]); // azul -> B=255,G=0,R=0,A=255
        assert_eq!(&pixels[4..8], &[255, 255, 255, 128]);
        // Segunda fila en DIB es la fila superior (y=0) en orden BGRA
        assert_eq!(&pixels[8..12], &[0, 0, 255, 255]); // rojo -> B=0,G=0,R=255,A=255
        assert_eq!(&pixels[12..16], &[0, 255, 0, 255]); // verde -> B=0,G=255,R=0,A=255
    }
}
