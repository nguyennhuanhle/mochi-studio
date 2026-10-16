//! Tạo / hủy cửa sổ phụ (khung chọn vùng, thanh điều khiển, đếm ngược, lớp vẽ, chụp ảnh…) tuần tự.
//!
//! tauri-runtime-wry 2.8 giữ khóa `context_store` suốt lúc tạo một webview, trong khi vẫn bơm thông điệp
//! Windows để chờ WebView2 khởi tạo. Nếu đúng lúc đó một cửa sổ khác bị hủy, `Drop` của webview bị hủy xin
//! lại đúng khóa ấy trên cùng luồng chính → luồng chính tự khóa mình và app treo hẳn (lỗi thật của 0.3.0:
//! mở lại khung chọn vùng = hủy khung cũ rồi tạo khung mới ngay, trong một lệnh đồng bộ). Vì vậy:
//! - mọi tạo / hủy cửa sổ phụ đi qua một khóa chung, và chỉ từ code async — không bao giờ từ lệnh Tauri
//!   đồng bộ (lệnh đồng bộ chạy trên luồng chính, nơi việc tạo cửa sổ diễn ra);
//! - hủy xong chờ tới khi cửa sổ biến mất hẳn rồi mới nhả khóa.

use std::time::Duration;
use tauri::{AppHandle, Manager};
use tokio::sync::{Mutex, MutexGuard};

static OPS: Mutex<()> = Mutex::const_new(());

/// Giữ trong suốt một lần tạo cửa sổ (hoặc một chuỗi hủy + tạo).
pub async fn lock() -> MutexGuard<'static, ()> {
    OPS.lock().await
}

/// Hủy cửa sổ `label` (nếu có) và chờ nó biến mất hẳn. Gọi khi đang giữ [`lock`].
pub async fn destroy_locked(app: &AppHandle, label: &str) {
    let Some(w) = app.get_webview_window(label) else { return };
    w.hide().ok();
    w.destroy().ok();
    for _ in 0..150 {
        if app.get_webview_window(label).is_none() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tracing::warn!("cửa sổ {label} chưa biến mất sau 3 s");
}

/// Hủy cửa sổ `label` (nếu có), chờ nó biến mất hẳn.
pub async fn destroy(app: &AppHandle, label: &str) {
    let _g = lock().await;
    destroy_locked(app, label).await;
}
