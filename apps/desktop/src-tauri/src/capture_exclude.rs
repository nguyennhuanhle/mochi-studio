//! R07 / R12 / R14: cửa sổ của Mochi (thanh điều khiển, đếm ngược, teleprompter, lớp vẽ) không lọt vào
//! bản quay — `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)` (Windows 10 bản 2004 trở lên).
//!
//! Trước Windows 11 22H2, cờ này thỉnh thoảng không ăn nếu cửa sổ không phải "layered" (Electron gặp và vá
//! đúng cách này, commit 01faaa30) → thêm `WS_EX_LAYERED` trước khi đặt cờ.

use tauri::WebviewWindow;

/// Bản Windows có `WDA_EXCLUDEFROMCAPTURE` (10.0.19041+). Bản cũ hơn coi cờ đó như `WDA_MONITOR`: cửa sổ
/// hiện thành ô đen trong bản quay → tính năng cần loại cửa sổ (R12, R14) bị khóa.
pub const MIN_BUILD: u32 = 19041;
/// Từ Windows 11 22H2 không cần thêm `WS_EX_LAYERED`.
const LAYERED_FIX_BELOW: u32 = 22621;

pub fn supported() -> bool {
    mochi_recorder::app_audio::os_build() >= MIN_BUILD
}

pub fn exclude(window: &WebviewWindow) {
    #[cfg(windows)]
    if mochi_recorder::app_audio::os_build() < LAYERED_FIX_BELOW
        && let Ok(h) = window.hwnd()
    {
        use windows::Win32::{
            Foundation::HWND,
            UI::WindowsAndMessaging::{GWL_EXSTYLE, GetWindowLongPtrW, SetWindowLongPtrW, WS_EX_LAYERED},
        };
        let hwnd = HWND(h.0 as isize as *mut _);
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            if style & WS_EX_LAYERED.0 as isize == 0 {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style | WS_EX_LAYERED.0 as isize);
            }
        }
    }
    window.set_content_protected(true).ok();
}

/// Trả cửa sổ về như thường (cửa sổ chính sau khi quay xong): bỏ cờ loại khỏi bản quay và `WS_EX_LAYERED`
/// đã thêm.
pub fn release(window: &WebviewWindow) {
    window.set_content_protected(false).ok();
    #[cfg(windows)]
    if mochi_recorder::app_audio::os_build() < LAYERED_FIX_BELOW
        && let Ok(h) = window.hwnd()
    {
        use windows::Win32::{
            Foundation::HWND,
            UI::WindowsAndMessaging::{GWL_EXSTYLE, GetWindowLongPtrW, SetWindowLongPtrW, WS_EX_LAYERED},
        };
        let hwnd = HWND(h.0 as isize as *mut _);
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style & !(WS_EX_LAYERED.0 as isize));
        }
    }
}

/// Cửa sổ đã được loại khỏi bản quay ẩn rồi hiện lại có thể mất cờ (Electron 95f81f59) → đặt lại sau khi hiện.
pub fn show(window: &WebviewWindow) {
    window.show().ok();
    window.set_content_protected(true).ok();
}

/// R12 / R14 bị khóa trên máy này không — kèm build để UI giải thích.
#[tauri::command]
#[specta::specta]
pub fn capture_exclusion_supported() -> bool {
    supported()
}
