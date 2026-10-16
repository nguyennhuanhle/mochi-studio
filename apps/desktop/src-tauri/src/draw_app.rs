//! R12 (v2): vẽ lên màn hình lúc quay. Lớp vẽ là cửa sổ trong suốt phủ màn hình chứa vùng quay, không
//! lọt vào bản quay; bình thường cho chuột xuyên qua, bật bút (phím tắt / nút ✏ trên thanh điều khiển)
//! thì nhận chuột để vẽ. Mỗi nét vẽ xong được ghi thành dữ liệu riêng của bản quay (như con trỏ).

use crate::recorder_app::RecorderAppState;
use mochi_recorder::{RecorderError, RecorderState, draw::StrokeInput};
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, State, WebviewUrl, WebviewWindowBuilder};
use tauri_specta::Event;

pub const DRAW_OVERLAY: &str = "draw-overlay";

/// Bật / tắt bút trên lớp vẽ.
#[derive(Debug, Clone, serde::Serialize, specta::Type, tauri_specta::Event)]
pub struct DrawToggle;

/// Lớp vẽ đã có → `Some(false)`; vừa tạo (bật sẵn bút) → `Some(true)`; không tạo được → `None`.
async fn ensure_overlay(app: &AppHandle) -> Option<bool> {
    let _g = crate::win_ops::lock().await;
    if app.get_webview_window(DRAW_OVERLAY).is_some() {
        return Some(false);
    }
    let target = app.state::<RecorderAppState>().active_target.lock().unwrap().clone()?;
    let d = mochi_recorder::draw::display_for(&target)?;
    let w = WebviewWindowBuilder::new(app, DRAW_OVERLAY, WebviewUrl::App("index.html".into()))
        // `on=1`: trang lớp vẽ bật bút ngay khi tải xong (tín hiệu DrawToggle gửi lúc này sẽ lỡ vì trang chưa nghe).
        .initialization_script("if (!location.hash || location.hash === '#/') location.hash = '#/draw?on=1';")
        .title("Mochi Studio")
        .transparent(true)
        .decorations(false)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .focused(false)
        .visible(false)
        .build()
        .ok()?;
    crate::capture_exclude::exclude(&w);
    w.set_position(PhysicalPosition::new(d.physical_x as i32, d.physical_y as i32)).ok();
    w.set_size(PhysicalSize::new(d.physical_width as u32, d.physical_height as u32)).ok();
    w.set_ignore_cursor_events(true).ok();
    crate::capture_exclude::show(&w);
    Some(true)
}

/// Phím tắt / nút ✏: chỉ khi đang ghi hình và máy loại được cửa sổ khỏi bản quay.
pub async fn toggle(app: &AppHandle) {
    if !crate::capture_exclude::supported() {
        return;
    }
    if app.state::<RecorderAppState>().service.state().await != RecorderState::Recording {
        return;
    }
    if ensure_overlay(app).await == Some(false) {
        DrawToggle.emit(app).ok();
    }
}

/// Dừng / hủy quay → bỏ lớp vẽ.
pub async fn close(app: &AppHandle) {
    crate::win_ops::destroy(app, DRAW_OVERLAY).await;
}

#[tauri::command]
#[specta::specta]
pub async fn draw_toggle(app: AppHandle) {
    toggle(&app).await;
}

/// Lớp vẽ chuyển chế độ: vẽ (nhận chuột) hoặc xuyên chuột.
#[tauri::command]
#[specta::specta]
pub fn draw_set_interactive(app: AppHandle, on: bool) {
    if let Some(w) = app.get_webview_window(DRAW_OVERLAY) {
        w.set_ignore_cursor_events(!on).ok();
        if on {
            w.set_focus().ok();
        }
    }
}

#[tauri::command]
#[specta::specta]
pub async fn draw_stroke(state: State<'_, RecorderAppState>, stroke: StrokeInput) -> Result<(), RecorderError> {
    state.service.add_stroke(stroke).await
}

#[tauri::command]
#[specta::specta]
pub async fn draw_clear(state: State<'_, RecorderAppState>) -> Result<(), RecorderError> {
    state.service.clear_strokes().await
}
