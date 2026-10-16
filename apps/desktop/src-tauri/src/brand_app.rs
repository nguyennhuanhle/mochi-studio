//! E21 (v2): thương hiệu cho video — logo / watermark, nhạc nền (thư viện CC0 đi kèm hoặc file của
//! người dùng, lặp cho vừa video). Intro / outro và nền gradient động đi qua các op timeline thường.

use crate::editor_app::EditorAppState;
use mochi_editor::{EditorError, ProjectView};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

/// Một bản nhạc trong thư viện đi kèm (`resources/music/music.json`, tạo bởi `scripts/make_music.py`).
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MusicTrack {
    pub id: String,
    pub name_vi: String,
    pub name_en: String,
    pub seconds: f64,
    pub license: String,
    /// Đường dẫn tuyệt đối tới file (điền lúc đọc danh mục).
    #[serde(default)]
    pub path: PathBuf,
}

#[derive(Deserialize)]
struct Catalog {
    tracks: Vec<CatalogTrack>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CatalogTrack {
    id: String,
    file: String,
    name_vi: String,
    name_en: String,
    seconds: f64,
    license: String,
}

fn music_dir(app: &AppHandle) -> Option<PathBuf> {
    let installed = app.path().resource_dir().ok().map(|d| d.join("music")).filter(|d| d.join("music.json").is_file());
    // Bản dev chạy từ mã nguồn: đọc thẳng thư mục resources của crate.
    installed.or_else(|| {
        let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources").join("music");
        (cfg!(debug_assertions) && dev.join("music.json").is_file()).then_some(dev)
    })
}

/// Thư viện nhạc nền đi kèm (rỗng nếu thiếu file — UI vẫn cho chọn file riêng).
#[tauri::command]
#[specta::specta]
pub fn music_library(app: AppHandle) -> Vec<MusicTrack> {
    let Some(dir) = music_dir(&app) else { return vec![] };
    let Ok(text) = std::fs::read_to_string(dir.join("music.json")) else { return vec![] };
    let Ok(cat) = serde_json::from_str::<Catalog>(&text) else { return vec![] };
    cat.tracks
        .into_iter()
        .filter(|t| t.license == "CC0-1.0" && !t.file.contains(['/', '\\']))
        .map(|t| MusicTrack { path: dir.join(&t.file), id: t.id, name_vi: t.name_vi, name_en: t.name_en, seconds: t.seconds, license: t.license })
        .filter(|t| t.path.is_file())
        .collect()
}

/// Chọn một file ảnh (logo) hoặc tiếng (nhạc của người dùng). None = hủy.
#[tauri::command]
#[specta::specta]
pub async fn pick_brand_file(app: AppHandle, audio: bool) -> Option<PathBuf> {
    if let Some(p) = mochi_project::test_env("MOCHI_TEST_DIALOG_PICK") {
        return Some(PathBuf::from(p));
    }
    let (name, exts): (&str, &[&str]) = if audio { ("Audio", mochi_project::media::AUDIO_EXT) } else { ("Image", mochi_project::media::IMAGE_EXT) };
    app.dialog().file().add_filter(name, exts).blocking_pick_file().and_then(|f| f.into_path().ok())
}

/// Thêm nhạc nền vào project đang mở (track tiếng mới, ducking, lặp cho vừa video). Một bước hoàn tác.
#[tauri::command]
#[specta::specta]
pub fn editor_add_music(state: State<'_, EditorAppState>, path: PathBuf, track_name: String) -> Result<ProjectView, EditorError> {
    let name: String = track_name.chars().take(60).collect();
    let v = state.with(|s| s.add_music(&path, if name.trim().is_empty() { "Music" } else { name.trim() }))?;
    state.sync_player();
    Ok(v)
}

/// Đặt logo (watermark) từ file ảnh cho project đang mở. Một bước hoàn tác.
#[tauri::command]
#[specta::specta]
pub fn editor_set_logo(state: State<'_, EditorAppState>, path: PathBuf) -> Result<ProjectView, EditorError> {
    let v = state.with(|s| s.set_logo(&path))?;
    state.sync_player();
    Ok(v)
}
