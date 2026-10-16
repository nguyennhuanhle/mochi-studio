//! C01 / C02 (v2): chụp ảnh màn hình — chụp nguyên một màn hình (để "đóng băng" khi chọn vùng), danh sách
//! cửa sổ theo thứ tự trên → dưới (vùng nhìn thấy thật, bỏ viền vô hình), và cuộn chuột cho chụp cuộn.
//! Nội dung có DRM: Windows trả về màu đen (luật cũ: không chụp DRM).

use crate::{RecorderError, targets::DisplayInfo};
use cap_recording::sources::screen_capture::ScreenCaptureTarget;
use serde::Serialize;

/// Chụp nguyên màn hình `display_id` (pixel vật lý, RGBA).
pub async fn capture_display(display_id: &str) -> Result<image::RgbaImage, RecorderError> {
    let target = crate::targets::resolve_target(&crate::CaptureTarget::Display { id: display_id.to_string() })?;
    let ScreenCaptureTarget::Display { .. } = &target else { return Err(RecorderError::TargetNotFound) };
    let image = cap_recording::screenshot::capture_screenshot(target).await.map_err(RecorderError::internal)?;
    Ok(image.to_rgba8())
}

/// Một cửa sổ để chọn khi chụp (tọa độ pixel vật lý, tính từ góc trên trái của màn hình đang chụp).
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SnipWindow {
    pub title: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Cửa sổ nhìn thấy được trên `display`, thứ tự trên cùng trước. Bỏ cửa sổ ẩn / thu nhỏ / bị che (cloaked)
/// / quá nhỏ / không tiêu đề, và các cửa sổ có tiêu đề trong `skip`.
#[cfg(windows)]
pub fn windows_on(display: &DisplayInfo, skip: &[&str]) -> Vec<SnipWindow> {
    use windows::{
        Win32::{
            Foundation::{HWND, LPARAM, RECT},
            Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
            UI::WindowsAndMessaging::{EnumWindows, GetWindowTextW, IsIconic, IsWindowVisible},
        },
        core::BOOL,
    };
    unsafe extern "system" fn collect(hwnd: HWND, lp: LPARAM) -> BOOL {
        let out = unsafe { &mut *(lp.0 as *mut Vec<HWND>) };
        out.push(hwnd);
        BOOL(1)
    }
    let mut all: Vec<HWND> = vec![];
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut all as *mut _ as isize));
    }
    let (dx, dy, dw, dh) = (display.physical_x, display.physical_y, display.physical_width, display.physical_height);
    let mut out = vec![];
    for hwnd in all {
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
                continue;
            }
            let mut cloaked = 0u32;
            if DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4).is_ok() && cloaked != 0 {
                continue;
            }
            let mut buf = [0u16; 256];
            let n = GetWindowTextW(hwnd, &mut buf);
            let title = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
            if title.trim().is_empty() || skip.iter().any(|s| title == *s) {
                continue;
            }
            let mut r = RECT::default();
            if DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, std::mem::size_of::<RECT>() as u32).is_err() {
                continue;
            }
            // Phần nằm trên màn hình này.
            let (x0, y0) = ((r.left as f64).max(dx), (r.top as f64).max(dy));
            let (x1, y1) = ((r.right as f64).min(dx + dw), (r.bottom as f64).min(dy + dh));
            if x1 - x0 < 40.0 || y1 - y0 < 40.0 {
                continue;
            }
            out.push(SnipWindow { title, x: x0 - dx, y: y0 - dy, w: x1 - x0, h: y1 - y0 });
        }
    }
    out
}

#[cfg(not(windows))]
pub fn windows_on(_display: &DisplayInfo, _skip: &[&str]) -> Vec<SnipWindow> {
    vec![]
}

/// Vị trí con trỏ (pixel vật lý trên desktop ảo).
#[cfg(windows)]
pub fn cursor_pos() -> Option<(i32, i32)> {
    use windows::Win32::{Foundation::POINT, UI::WindowsAndMessaging::GetCursorPos};
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p) }.ok()?;
    Some((p.x, p.y))
}

#[cfg(not(windows))]
pub fn cursor_pos() -> Option<(i32, i32)> {
    None
}

/// C02: đặt con trỏ tại (x, y) (desktop ảo) và cuộn xuống `notches` nấc. Windows chặn gửi thao tác vào cửa
/// sổ chạy quyền admin (UIPI) → cửa sổ đó không cuộn (app phát hiện vì khung không đổi).
#[cfg(windows)]
pub fn scroll_at(x: i32, y: i32, notches: i32) -> bool {
    use windows::Win32::UI::{
        Input::KeyboardAndMouse::{INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_WHEEL, MOUSEINPUT, SendInput},
        WindowsAndMessaging::SetCursorPos,
    };
    unsafe {
        if SetCursorPos(x, y).is_err() {
            return false;
        }
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: (-120 * notches) as u32, dwFlags: MOUSEEVENTF_WHEEL, time: 0, dwExtraInfo: 0 } },
        };
        SendInput(&[input], std::mem::size_of::<INPUT>() as i32) == 1
    }
}

#[cfg(not(windows))]
pub fn scroll_at(_x: i32, _y: i32, _notches: i32) -> bool {
    false
}

/// Màn hình chứa điểm (x, y) của desktop ảo (không có → màn hình đầu).
pub fn display_at(x: i32, y: i32) -> Option<DisplayInfo> {
    let displays = crate::targets::list_displays();
    displays
        .iter()
        .find(|d| (x as f64) >= d.physical_x && (x as f64) < d.physical_x + d.physical_width && (y as f64) >= d.physical_y && (y as f64) < d.physical_y + d.physical_height)
        .cloned()
        .or_else(|| displays.into_iter().next())
}
