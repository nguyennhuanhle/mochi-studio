//! S09 (v2): Cài đặt → Model AI — xem model đã tải (dung lượng, giấy phép) và xóa từng model.
//! Tải model vẫn đi qua từng tính năng (hỏi đồng ý kèm dung lượng ngay lúc cần).

use serde::Serialize;
use std::path::PathBuf;
use tauri::{AppHandle, Manager};

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ModelStatus {
    pub info: mochi_models::ModelInfo,
    #[specta(type = f64)]
    pub bytes: u64,
    pub installed: bool,
}

pub fn models_dir(app: &AppHandle) -> PathBuf {
    // Bài tự kiểm (bản dev): thư mục model riêng, không đụng dữ liệu thật của người dùng.
    if let Some(dir) = mochi_project::test_env("MOCHI_TEST_MODELS_DIR") {
        return PathBuf::from(dir);
    }
    app.path().app_data_dir().unwrap_or_else(|_| std::env::temp_dir()).join("models")
}

#[tauri::command]
#[specta::specta]
pub fn models_list(app: AppHandle) -> Vec<ModelStatus> {
    let dir = models_dir(&app);
    mochi_models::CATALOG
        .iter()
        .map(|m| ModelStatus { info: *m, bytes: m.bytes(), installed: mochi_models::is_installed(&dir, m) })
        .collect()
}

#[tauri::command]
#[specta::specta]
pub fn models_remove(app: AppHandle, id: String) -> Result<(), String> {
    let m = mochi_models::get(&id).ok_or("model không hợp lệ")?;
    mochi_models::remove(&models_dir(&app), m)
}
