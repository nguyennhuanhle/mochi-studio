//! R14 (v2): teleprompter — cửa sổ ghi chú nổi, tự cuộn, không lọt vào bản quay (Windows 10 2004+).
//! Ghi chú và tùy chọn được nhớ trong settings.

use crate::settings::SettingsState;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder};

pub const TELEPROMPTER: &str = "teleprompter";

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct TeleprompterSettings {
    pub text: String,
    /// Tốc độ cuộn, pixel / giây: 5–200.
    pub speed: f64,
    /// Cỡ chữ (px): 16–96.
    pub font_size: f64,
    /// Độ đục của nền: 0,3–1.
    pub opacity: f64,
    /// Lật gương (dùng với kính teleprompter).
    pub mirror: bool,
}

impl Default for TeleprompterSettings {
    fn default() -> Self {
        Self { text: String::new(), speed: 40.0, font_size: 34.0, opacity: 0.85, mirror: false }
    }
}

impl TeleprompterSettings {
    fn clamped(mut self) -> Self {
        let f = |v: f64, lo: f64, hi: f64, d: f64| if v.is_finite() { v.clamp(lo, hi) } else { d };
        let d = Self::default();
        self.speed = f(self.speed, 5.0, 200.0, d.speed);
        self.font_size = f(self.font_size, 16.0, 96.0, d.font_size);
        self.opacity = f(self.opacity, 0.3, 1.0, d.opacity);
        self.text = self.text.chars().take(200_000).collect();
        self
    }
}

/// Mở (hoặc đưa lên trước) cửa sổ teleprompter. Máy không loại được cửa sổ khỏi bản quay → lỗi
/// "unsupported" (UI đã khóa nút kèm lý do). Phải là lệnh async: lệnh đồng bộ tạo cửa sổ bị treo trên Windows.
#[tauri::command]
#[specta::specta]
pub async fn teleprompter_open(app: AppHandle) -> Result<(), String> {
    if !crate::capture_exclude::supported() {
        return Err("unsupported".into());
    }
    let _g = crate::win_ops::lock().await;
    if let Some(w) = app.get_webview_window(TELEPROMPTER) {
        crate::capture_exclude::show(&w);
        w.set_focus().ok();
        return Ok(());
    }
    let window = WebviewWindowBuilder::new(&app, TELEPROMPTER, WebviewUrl::App("index.html".into()))
        .initialization_script("if (!location.hash || location.hash === '#/') location.hash = '#/teleprompter';")
        .title("Mochi — Teleprompter")
        .inner_size(560.0, 360.0)
        .min_inner_size(320.0, 180.0)
        .always_on_top(true)
        .transparent(true)
        .visible(false)
        .build()
        .map_err(|e| e.to_string())?;
    crate::capture_exclude::exclude(&window);
    crate::capture_exclude::show(&window);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn teleprompter_get(settings: State<'_, SettingsState>) -> TeleprompterSettings {
    settings.get().teleprompter
}

/// Chỉ ghi phần teleprompter (không đè các thiết lập khác đang được sửa ở cửa sổ chính).
#[tauri::command]
#[specta::specta]
pub fn teleprompter_save(settings: State<'_, SettingsState>, value: TeleprompterSettings) -> Result<TeleprompterSettings, String> {
    let value = value.clamped();
    settings.update(|s| s.teleprompter = value.clone()).map_err(|e| e.to_string())?;
    Ok(value)
}
