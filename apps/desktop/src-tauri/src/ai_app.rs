//! E25 / E26 (v2): AI trên transcript, chạy hoàn toàn trên máy, model tải khi người dùng đồng ý (S09).
//! - E25 tách người nói: embedding giọng (CAM++) cho từng dòng phụ đề → gom cụm → Người 1 / Người 2…
//! - E26 gợi ý tiêu đề / chương / tóm tắt: mô hình ngôn ngữ (GGUF) ở tiến trình riêng `mochi-llm.exe`.
//! Tiến độ qua `AnalysisProgress` ("download" / "speakers" / "llm"); hủy bằng `analysis_cancel`.

use crate::{analysis_app::AnalysisProgress, editor_app::EditorAppState};
use mochi_project::{Caption, Ticks};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

static CANCEL: std::sync::LazyLock<Arc<AtomicBool>> = std::sync::LazyLock::new(|| Arc::new(AtomicBool::new(false)));

pub const SPEAKERS_MODEL: &str = "speakers-campplus";
pub const LLM_MODEL: &str = "llm-qwen3.5-2b";

#[tauri::command]
#[specta::specta]
pub fn ai_cancel() {
    CANCEL.store(true, Ordering::Relaxed);
}

/// Model đã có chưa + dung lượng (để hỏi tải).
#[tauri::command]
#[specta::specta]
pub fn ai_model(app: AppHandle, id: String) -> Result<(bool, f64), String> {
    let m = mochi_models::get(&id).ok_or("model không hợp lệ")?;
    Ok((mochi_models::is_installed(&crate::models_app::models_dir(&app), m), m.bytes() as f64))
}

/// Tải model (người dùng đã đồng ý, biết trước dung lượng).
#[tauri::command]
#[specta::specta]
pub async fn ai_download(app: AppHandle, id: String) -> Result<(), String> {
    let m = mochi_models::get(&id).ok_or("model không hợp lệ")?;
    let dir = crate::models_app::models_dir(&app);
    CANCEL.store(false, Ordering::Relaxed);
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        mochi_models::download(&dir, m, CANCEL.clone(), |done, total| {
            let _ = AnalysisProgress { stage: "download".into(), pct: done as f32 / total.max(1) as f32 * 100.0 }.emit(&handle);
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// RAM của máy (GB) — E26 báo trước là sẽ chậm khi dưới 8 GB.
#[tauri::command]
#[specta::specta]
pub fn system_ram_gb() -> f64 {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        if GlobalMemoryStatusEx(&mut m).is_ok() {
            return m.ullTotalPhys as f64 / 1_073_741_824.0;
        }
    }
    0.0
}

/// Tiếng của cả timeline (đúng bộ trộn của preview / xuất) → 16 kHz một kênh.
fn timeline_16k(project: mochi_project::Project, paths: std::collections::HashMap<String, PathBuf>, hold: &AtomicBool, emit: &dyn Fn(f32)) -> Result<Vec<f32>, String> {
    let end = project.clips.iter().map(|c| c.end()).max().unwrap_or(Ticks::ZERO);
    let mixer = mochi_preview::OfflineMixer::new(Arc::new(project), &paths);
    let total = (end.0 / mochi_preview::OfflineMixer::TICKS_PER_SAMPLE).max(0) as usize;
    let mut pcm48 = vec![0f32; total * 2];
    let chunk = mochi_preview::OfflineMixer::RATE as usize * 10;
    let mut at = 0usize;
    while at < total {
        if CANCEL.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }
        if hold.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(200));
            continue;
        }
        let n = chunk.min(total - at);
        mixer.fill(Ticks(at as i64 * mochi_preview::OfflineMixer::TICKS_PER_SAMPLE), &mut pcm48[at * 2..(at + n) * 2]);
        at += n;
        emit(at as f32 / total.max(1) as f32 * 50.0);
    }
    Ok(mochi_captions::to_16k_mono(&pcm48))
}

fn session_snapshot(app: &AppHandle) -> Result<(mochi_project::Project, std::collections::HashMap<String, PathBuf>), String> {
    app.state::<EditorAppState>()
        .with_session(|s| {
            let p = s.project().clone();
            let paths = p.media.iter().filter_map(|x| s.media_path(&x.id).map(|path| (x.id.clone(), path))).collect();
            (p, paths)
        })
        .ok_or_else(|| "chưa mở project".to_string())
}

/// E25: gắn người nói cho từng dòng phụ đề. Trả về phụ đề đã gắn nhãn (UI áp dụng bằng op, một bước hoàn
/// tác). Chỉ một người nói → mọi dòng không nhãn.
#[tauri::command]
#[specta::specta]
pub async fn captions_speakers(app: AppHandle) -> Result<Vec<Caption>, String> {
    let m = mochi_models::get(SPEAKERS_MODEL).ok_or("thiếu model")?;
    let dir = crate::models_app::models_dir(&app);
    if !mochi_models::is_installed(&dir, m) {
        return Err("modelMissing".into());
    }
    let (project, paths) = session_snapshot(&app)?;
    anyhow_none(project.captions.is_empty(), "noCaptions")?;
    CANCEL.store(false, Ordering::Relaxed);
    let hold = crate::captions_app::recording_flag();
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        mochi_models::verify(&dir, m)?;
        let emit = |pct: f32| {
            let _ = AnalysisProgress { stage: "speakers".into(), pct }.emit(&handle);
        };
        let mut caps = project.captions.clone();
        let pcm = timeline_16k(project, paths, &hold, &emit)?;
        let lines: Vec<(f64, f64)> = caps.iter().map(|c| (c.start.secs(), c.end.secs())).collect();
        let labels = mochi_analysis::speakers::label_lines(&pcm, &lines, &mochi_models::file_path(&dir, &m.files[0]), 0.5, &CANCEL, |p| emit(50.0 + p / 2.0))
            .map_err(|e| if CANCEL.load(Ordering::Relaxed) { "cancelled".to_string() } else { format!("{e:#}") })?;
        for (c, l) in caps.iter_mut().zip(labels) {
            c.speaker = l;
        }
        Ok(caps)
    })
    .await
    .map_err(|e| e.to_string())?
}

fn anyhow_none(bad: bool, code: &str) -> Result<(), String> {
    if bad { Err(code.into()) } else { Ok(()) }
}

/// `mochi-llm.exe`: cạnh app (bản cài), hoặc bản release trong `target/` khi chạy bản dev.
fn llm_helper() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    [dir.join("mochi-llm.exe"), dir.join("..").join("release").join("mochi-llm.exe")].into_iter().find(|p| p.is_file())
}

/// E26: gợi ý tiêu đề / chương / tóm tắt từ phụ đề của project. Chỉ là đề xuất.
#[tauri::command]
#[specta::specta]
pub async fn llm_suggest(app: AppHandle, vietnamese: bool) -> Result<mochi_analysis::llm::LlmSuggestion, String> {
    let m = mochi_models::get(LLM_MODEL).ok_or("thiếu model")?;
    let dir = crate::models_app::models_dir(&app);
    if !mochi_models::is_installed(&dir, m) {
        return Err("modelMissing".into());
    }
    let helper = llm_helper().ok_or("thiếu mochi-llm.exe")?;
    let (project, _) = session_snapshot(&app)?;
    anyhow_none(!project.captions.iter().any(|c| !c.text.trim().is_empty()), "noCaptions")?;
    let duration = mochi_export::settings::duration_of(&project).secs();
    CANCEL.store(false, Ordering::Relaxed);
    let hold = crate::captions_app::recording_flag();
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        mochi_models::verify(&dir, m)?;
        // Đang quay → chờ (S10).
        while hold.load(Ordering::Relaxed) && !CANCEL.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
        let r = mochi_analysis::llm::suggest(&helper, &mochi_models::file_path(&dir, &m.files[0]), &project.captions, vietnamese, duration, &CANCEL, |p| {
            let _ = AnalysisProgress { stage: "llm".into(), pct: p }.emit(&handle);
        })
        .map_err(|e| {
            let s = format!("{e:#}");
            if CANCEL.load(Ordering::Relaxed) { "cancelled".to_string() } else if s.contains("noCaptions") { "noCaptions".to_string() } else { s }
        })?;
        tracing::info!("E26: {:.1} s, {} token đầu vào, {} tiêu đề, {} chương", r.seconds, r.prompt_tokens, r.titles.len(), r.chapters.len());
        Ok(r)
    })
    .await
    .map_err(|e| e.to_string())?
}
