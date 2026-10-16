//! X11 / C03 (v2): copy vào clipboard của Windows.
//! - File (video vừa xuất…): `CF_HDROP` — dán thẳng vào Explorer, Slack, Teams, Zalo như copy file.
//! - Ảnh PNG: định dạng "PNG" (trình duyệt, Office giữ nền trong suốt) + `CF_DIB` (mọi app khác)
//!   + `CF_HDROP` trỏ tới chính file ảnh.

use std::path::{Path, PathBuf};

#[cfg(windows)]
mod win {
    use std::time::Duration;
    use windows::Win32::{
        Foundation::{GlobalFree, HANDLE, HGLOBAL},
        System::{
            DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData},
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
            Ole::{CF_DIB, CF_HDROP},
        },
        UI::Shell::DROPFILES,
    };
    use windows::core::w;

    /// Mở clipboard; app khác (trình quản lý clipboard) có thể đang giữ → thử lại tới ~1 giây.
    pub struct Open;
    impl Open {
        pub fn new() -> Result<Self, String> {
            for _ in 0..20 {
                if unsafe { OpenClipboard(None) }.is_ok() {
                    unsafe { EmptyClipboard() }.map_err(|e| e.to_string())?;
                    return Ok(Open);
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err("busy".into())
        }
    }
    impl Drop for Open {
        fn drop(&mut self) {
            let _ = unsafe { CloseClipboard() };
        }
    }

    /// Đặt `bytes` cho định dạng `format`. Thành công thì hệ thống giữ vùng nhớ.
    pub fn put(format: u32, bytes: &[u8]) -> Result<(), String> {
        unsafe {
            let h: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).map_err(|e| e.to_string())?;
            let p = GlobalLock(h) as *mut u8;
            if p.is_null() {
                let _ = GlobalFree(Some(h));
                return Err("GlobalLock".into());
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
            let _ = GlobalUnlock(h);
            if let Err(e) = SetClipboardData(format, Some(HANDLE(h.0))) {
                let _ = GlobalFree(Some(h));
                return Err(e.to_string());
            }
        }
        Ok(())
    }

    /// `DROPFILES` + danh sách đường dẫn UTF-16, mỗi đường dẫn kết thúc bằng NUL, cả danh sách thêm một NUL.
    pub fn hdrop(paths: &[std::path::PathBuf]) -> Vec<u8> {
        use std::os::windows::ffi::OsStrExt;
        let header = DROPFILES { pFiles: std::mem::size_of::<DROPFILES>() as u32, fWide: true.into(), ..Default::default() };
        let mut out = unsafe {
            std::slice::from_raw_parts(&header as *const DROPFILES as *const u8, std::mem::size_of::<DROPFILES>()).to_vec()
        };
        for p in paths {
            for u in p.as_os_str().encode_wide().chain(std::iter::once(0)) {
                out.extend_from_slice(&u.to_le_bytes());
            }
        }
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    pub fn hdrop_format() -> u32 {
        CF_HDROP.0 as u32
    }
    pub fn dib_format() -> u32 {
        CF_DIB.0 as u32
    }
    pub fn png_format() -> u32 {
        unsafe { RegisterClipboardFormatW(w!("PNG")) }
    }
}

/// `BITMAPINFOHEADER` (40 byte) + điểm ảnh BGRA 32 bit, dòng dưới cùng trước (DIB chuẩn).
fn dib_from_rgba(img: &image::RgbaImage) -> Vec<u8> {
    let (w, h) = img.dimensions();
    let mut out = Vec::with_capacity(40 + (w * h * 4) as usize);
    for v in [40u32, w, h] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&1u16.to_le_bytes()); // planes
    out.extend_from_slice(&32u16.to_le_bytes()); // bit / điểm
    out.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    out.extend_from_slice(&(w * h * 4).to_le_bytes());
    out.extend_from_slice(&[0u8; 16]); // độ phân giải + bảng màu
    for y in (0..h).rev() {
        for x in 0..w {
            let [r, g, b, a] = img.get_pixel(x, y).0;
            out.extend_from_slice(&[b, g, r, a]);
        }
    }
    out
}

fn existing(path: &Path) -> Result<PathBuf, String> {
    let p = std::fs::canonicalize(path).map_err(|_| "notFound".to_string())?;
    // canonicalize trả `\\?\C:\…` — Explorer không nhận dạng này trong CF_HDROP.
    let s = p.to_string_lossy();
    Ok(PathBuf::from(s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()))
}

/// X11: copy file (video / ảnh / bất kỳ) như "Copy" trong Explorer.
#[tauri::command]
#[specta::specta]
pub fn clipboard_copy_file(path: PathBuf) -> Result<(), String> {
    let p = existing(&path)?;
    #[cfg(windows)]
    {
        let _open = win::Open::new()?;
        win::put(win::hdrop_format(), &win::hdrop(&[p]))
    }
    #[cfg(not(windows))]
    {
        let _ = p;
        Err("unsupported".into())
    }
}

/// X08 / C03: copy ảnh PNG — dán được như ảnh (PNG + DIB) hoặc như file.
#[tauri::command]
#[specta::specta]
pub fn clipboard_copy_image(path: PathBuf) -> Result<(), String> {
    let p = existing(&path)?;
    let bytes = std::fs::read(&p).map_err(|e| e.to_string())?;
    let img = image::load_from_memory(&bytes).map_err(|e| e.to_string())?.to_rgba8();
    #[cfg(windows)]
    {
        let _open = win::Open::new()?;
        win::put(win::png_format(), &bytes)?;
        win::put(win::dib_format(), &dib_from_rgba(&img))?;
        win::put(win::hdrop_format(), &win::hdrop(&[p]))
    }
    #[cfg(not(windows))]
    {
        let _ = (p, img);
        Err("unsupported".into())
    }
}
