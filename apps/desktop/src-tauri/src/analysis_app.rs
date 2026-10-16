//! E17 / E18 (v2): "Tìm đoạn thừa" — phân tích nền (khoảng lặng, từ đệm, đoạn gõ phím / đứng yên) trả
//! về danh sách đề xuất để người dùng duyệt; áp dụng bằng op `editRanges` (một bước hoàn tác).
//! Luật Hệ thống: không phân tích nặng trong lúc quay → đứng chờ tới khi dừng quay (S10).

use crate::editor_app::EditorAppState;
use mochi_analysis::{Suggestion, activity};
use mochi_project::{MediaKind, Ticks};
use serde::{Deserialize, Serialize};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

#[derive(Debug, Clone, Serialize, specta::Type, tauri_specta::Event)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisProgress {
    /// "audio" | "speech" | "screen"
    pub stage: String,
    pub pct: f32,
}

#[derive(Debug, Clone, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisOptions {
    pub silences: bool,
    /// Khoảng lặng ngắn nhất (giây) và phần chừa lại mỗi đầu.
    pub min_silence: f64,
    pub keep_pad: f64,
    pub fillers: bool,
    pub speedups: bool,
    /// Đoạn đứng yên ngắn nhất (giây).
    pub min_idle: f64,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisResult {
    pub suggestions: Vec<Suggestion>,
    /// Project có phụ đề (từ đệm cần phụ đề có mốc từng chữ).
    pub has_words: bool,
    /// Có bản quay nào ghi phím không (đoạn gõ phím cần dữ liệu phím).
    pub has_keys: bool,
    pub has_recordings: bool,
}

static CANCEL: std::sync::LazyLock<Arc<AtomicBool>> = std::sync::LazyLock::new(|| Arc::new(AtomicBool::new(false)));

#[tauri::command]
#[specta::specta]
pub fn analysis_cancel() {
    CANCEL.store(true, Ordering::Relaxed);
}

#[tauri::command]
#[specta::specta]
pub async fn analysis_suggest(app: AppHandle, options: AnalysisOptions) -> Result<AnalysisResult, String> {
    let state = app.state::<EditorAppState>();
    let (project, paths) = state
        .with_session(|s| {
            let p = s.project().clone();
            let paths: std::collections::HashMap<String, std::path::PathBuf> =
                p.media.iter().filter_map(|x| s.media_path(&x.id).map(|path| (x.id.clone(), path))).collect();
            (p, paths)
        })
        .ok_or("chưa mở project")?;
    CANCEL.store(false, Ordering::Relaxed);
    let hold = crate::captions_app::recording_flag();
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let emit = |stage: &str, pct: f32| {
            let _ = AnalysisProgress { stage: stage.into(), pct }.emit(&handle);
        };
        let cancelled = || CANCEL.load(Ordering::Relaxed);
        let end = mochi_export::settings::duration_of(&project);
        let total = end.secs();
        let mut out = Vec::new();

        // Tiếng nói trên toàn timeline (đúng bộ trộn của preview / xuất).
        let need_speech = options.silences || options.speedups || options.fillers;
        let speech = if need_speech {
            emit("audio", 0.0);
            let mixer = mochi_preview::OfflineMixer::new(Arc::new(project.clone()), &paths);
            let samples = (end.0 / mochi_preview::OfflineMixer::TICKS_PER_SAMPLE).max(0) as usize;
            let mut pcm48 = vec![0f32; samples * 2];
            let chunk = mochi_preview::OfflineMixer::RATE as usize * 10;
            let mut at = 0usize;
            while at < samples {
                if cancelled() {
                    return Err("cancelled".to_string());
                }
                if hold.load(Ordering::Relaxed) {
                    std::thread::sleep(std::time::Duration::from_millis(200));
                    continue;
                }
                let n = chunk.min(samples - at);
                mixer.fill(Ticks(at as i64 * mochi_preview::OfflineMixer::TICKS_PER_SAMPLE), &mut pcm48[at * 2..(at + n) * 2]);
                at += n;
                emit("audio", at as f32 / samples.max(1) as f32 * 100.0);
            }
            let pcm16 = mochi_captions::to_16k_mono(&pcm48);
            drop(pcm48);
            let probs = mochi_analysis::vad::speech_probs(&pcm16, &CANCEL, &hold, |p| emit("speech", p)).map_err(|e| e.to_string())?;
            mochi_analysis::vad::speech_segments(&probs, 0.3)
        } else {
            vec![]
        };

        // Bản quay: thao tác chuột / phím, đoạn gõ phím, màn hình đứng yên (đổi sang thời gian timeline).
        let recordings: Vec<_> = project.media.iter().filter(|m| m.kind == MediaKind::Recording && project.clips.iter().any(|c| c.media_id.as_deref() == Some(&m.id))).collect();
        let (mut busy, mut typing, mut still, mut has_keys) = (vec![], vec![], vec![], false);
        if options.silences || options.speedups {
            for (i, m) in recordings.iter().enumerate() {
                let Some(dir) = paths.get(&m.id) else { continue };
                emit("screen", i as f32 / recordings.len().max(1) as f32 * 100.0);
                while hold.load(Ordering::Relaxed) && !cancelled() {
                    std::thread::sleep(std::time::Duration::from_millis(200));
                }
                match activity::analyze(dir, &CANCEL) {
                    Ok(a) => {
                        has_keys |= a.has_keys;
                        busy.extend(mochi_analysis::to_timeline(&project, &m.id, &a.busy));
                        typing.extend(mochi_analysis::to_timeline(&project, &m.id, &a.typing));
                        let quiet = activity::subtract(&a.still, &a.busy);
                        still.extend(mochi_analysis::to_timeline(&project, &m.id, &quiet));
                    }
                    Err(e) if cancelled() => return Err(e.to_string()),
                    Err(e) => tracing::warn!("phân tích {} lỗi: {e:#}", m.name),
                }
            }
        }
        let busy = activity::merge(busy);

        if options.silences {
            for mut s in mochi_analysis::silences(&speech, total, options.min_silence, options.keep_pad) {
                // Khoảng lặng mà trên màn hình vẫn có thao tác → không chọn sẵn (có thể đang trình diễn).
                if mochi_analysis::overlaps(&busy, s.start.secs(), s.end.secs()) {
                    s.checked = false;
                    s.note = Some("activity".into());
                }
                out.push(s);
            }
        }
        if options.fillers {
            out.extend(mochi_analysis::fillers::find(&project.captions, &speech));
        }
        if options.speedups {
            out.extend(mochi_analysis::speedups(&activity::merge(typing), &activity::merge(still), &speech, options.min_idle));
        }
        out.sort_by_key(|s| s.start);
        Ok(AnalysisResult {
            suggestions: out,
            has_words: project.captions.iter().any(|c| !c.words.is_empty()),
            has_keys,
            has_recordings: !recordings.is_empty(),
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// E19 (v2): tùy chọn "Tìm thông tin nhạy cảm".
#[derive(Debug, Clone, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RedactOptions {
    pub email: bool,
    pub phone: bool,
    pub secret: bool,
    pub card: bool,
    /// Từ khóa người dùng nhập (tối đa 50, mỗi từ ≥ 2 ký tự).
    pub keywords: Vec<String>,
    /// Đọc mỗi bao nhiêu giây (0,25–1).
    pub step: f64,
}

const OCR_MODEL: &str = "ocr-vi";

/// Model OCR đã có trên máy chưa (+ dung lượng để hỏi tải).
#[tauri::command]
#[specta::specta]
pub fn redact_model(app: AppHandle) -> (bool, f64) {
    let m = mochi_models::get(OCR_MODEL).expect("danh mục có ocr-vi");
    (mochi_models::is_installed(&crate::models_app::models_dir(&app), m), m.bytes() as f64)
}

/// Tải model OCR (người dùng đã đồng ý ở UI, biết trước dung lượng). Tiến độ qua `AnalysisProgress` "download".
#[tauri::command]
#[specta::specta]
pub async fn redact_download_model(app: AppHandle) -> Result<(), String> {
    let m = mochi_models::get(OCR_MODEL).ok_or("thiếu model")?;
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

/// E19 (v2): dựng từng khung của timeline (đúng renderer của xuất), đọc chữ (OCR trên máy, không gửi đi
/// đâu), tìm thông tin nhạy cảm, nối thành vùng che đi theo chữ. Chỉ trả đề xuất — áp dụng ở UI (op `batch`).
#[tauri::command]
#[specta::specta]
pub async fn redact_suggest(app: AppHandle, options: RedactOptions) -> Result<Vec<mochi_analysis::redact::RedactTrack>, String> {
    let m = mochi_models::get(OCR_MODEL).ok_or("thiếu model")?;
    let dir = crate::models_app::models_dir(&app);
    if !mochi_models::is_installed(&dir, m) {
        return Err("ocrModelMissing".into());
    }
    let state = app.state::<EditorAppState>();
    let (project, paths) = state
        .with_session(|s| {
            let p = s.project().clone();
            let paths: std::collections::HashMap<String, std::path::PathBuf> =
                p.media.iter().filter_map(|x| s.media_path(&x.id).map(|path| (x.id.clone(), path))).collect();
            (p, paths)
        })
        .ok_or("chưa mở project")?;
    CANCEL.store(false, Ordering::Relaxed);
    let hold = crate::captions_app::recording_flag();
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        mochi_models::verify(&dir, m)?;
        let mut ocr = mochi_analysis::ocr::Ocr::open(&mochi_models::file_path(&dir, &m.files[0]), &mochi_models::file_path(&dir, &m.files[1])).map_err(|e| format!("{e:#}"))?;
        let gpu = mochi_render::GpuContext::new().map_err(|e| format!("{e:#}"))?;
        let mut renderer = mochi_render::Renderer::new(gpu.clone());
        // Khung lớn hơn 1920 ngang → dựng thu nhỏ (chữ giao diện vẫn đủ to để đọc).
        let (cw, ch) = (project.canvas.width.max(2), project.canvas.height.max(2));
        let (w, h) = if cw > 1920 { (1920, ((ch as u64 * 1920 / cw as u64) as u32).max(2) & !1) } else { (cw, ch) };
        let total = mochi_export::settings::duration_of(&project).secs();
        let words: Vec<String> = options.keywords.iter().map(|k| k.trim().chars().take(80).collect::<String>()).filter(|k: &String| k.chars().count() >= 2).take(50).collect();
        let opt = mochi_analysis::redact::Options { email: options.email, phone: options.phone, secret: options.secret, card: options.card, keywords: words };
        let frame = |t: f64| {
            let (tex, _) = tauri::async_runtime::block_on(renderer.render_sized(&project, &paths, Ticks::from_secs(t), true, Some((w, h))));
            Some((mochi_render::read_texture_rgba(&gpu, &tex), w, h))
        };
        let started = std::time::Instant::now();
        let (tracks, stats) = mochi_analysis::redact::scan(total, options.step.clamp(0.25, 1.0), frame, &mut ocr, &opt, &CANCEL, &hold, |p| {
            let _ = AnalysisProgress { stage: "ocr".into(), pct: p }.emit(&handle);
        })
        .map_err(|e| if CANCEL.load(Ordering::Relaxed) { "cancelled".to_string() } else { format!("{e:#}") })?;
        // Không ghi chữ đọc được vào nhật ký (quyền riêng tư) — chỉ số lượng.
        tracing::info!("E19: {} khung, OCR {} khung, {} vùng, {:.1} s", stats.frames, stats.ocr_frames, tracks.len(), started.elapsed().as_secs_f64());
        Ok(tracks)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Project + đường dẫn media của phiên đang mở.
fn open_project(app: &AppHandle) -> Result<(mochi_project::Project, std::collections::HashMap<String, std::path::PathBuf>), String> {
    app.state::<EditorAppState>()
        .with_session(|s| {
            let p = s.project().clone();
            let paths = p.media.iter().filter_map(|x| s.media_path(&x.id).map(|path| (x.id.clone(), path))).collect();
            (p, paths)
        })
        .ok_or_else(|| "chưa mở project".to_string())
}

/// Cỡ dựng thu nhỏ theo chiều ngang `max_w` (chẵn).
fn small_size(p: &mochi_project::Project, max_w: u32) -> (u32, u32) {
    let (cw, ch) = (p.canvas.width.max(2), p.canvas.height.max(2));
    if cw > max_w { (max_w, ((ch as u64 * max_w as u64 / cw as u64) as u32).max(2) & !1) } else { (cw, ch) }
}

/// E28 (v2): khung hình tại giây `at` (đã dựng, như xuất) để người dùng khoanh vật thể — data URL JPEG.
#[tauri::command]
#[specta::specta]
pub async fn track_frame(app: AppHandle, at: f64) -> Result<String, String> {
    use base64::Engine;
    let (project, paths) = open_project(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let gpu = mochi_render::GpuContext::new().map_err(|e| format!("{e:#}"))?;
        let mut renderer = mochi_render::Renderer::new(gpu.clone());
        let (w, h) = small_size(&project, 1280);
        let (tex, _) = tauri::async_runtime::block_on(renderer.render_sized(&project, &paths, Ticks::from_secs(at), true, Some((w, h))));
        let rgba = mochi_render::read_texture_rgba(&gpu, &tex);
        let img = image::RgbaImage::from_raw(w, h, rgba).ok_or("khung hỏng")?;
        let mut buf = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img).to_rgb8().write_to(&mut buf, image::ImageFormat::Jpeg).map_err(|e| e.to_string())?;
        Ok(format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(buf.into_inner())))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// E28 (v2): bám vật thể khoanh ở giây `at` (`rect` = x0, y0, x1, y1 chuẩn hóa theo khung) tới hết clip hình
/// đang ở đầu đọc (tối đa 10 phút), 10 khung / giây trên khung dựng rộng 640. Không tự che: UI cho xem rồi
/// mới áp dụng (một bước hoàn tác). Tiến độ "track"; đang quay → chờ; hủy bằng `analysis_cancel`.
#[tauri::command]
#[specta::specta]
pub async fn track_object(app: AppHandle, at: f64, rect: [f32; 4]) -> Result<mochi_analysis::track::ObjectTrack, String> {
    let (project, paths) = open_project(&app)?;
    let total = mochi_export::settings::duration_of(&project).secs();
    let t = Ticks::from_secs(at);
    let video: std::collections::HashSet<&str> =
        project.tracks.iter().filter(|tr| tr.kind == mochi_project::TrackKind::Video && !tr.hidden).map(|tr| tr.id.as_str()).collect();
    let clip_end = project
        .clips
        .iter()
        .filter(|c| video.contains(c.track_id.as_str()) && c.start <= t && t < c.end())
        .map(|c| c.end().secs())
        .fold(None, |a: Option<f64>, b| Some(a.map_or(b, |a| a.max(b))));
    let end = clip_end.unwrap_or(total).min(total).min(at + 600.0);
    if end - at < 0.1 {
        return Err("atEnd".into());
    }
    CANCEL.store(false, Ordering::Relaxed);
    let hold = crate::captions_app::recording_flag();
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let gpu = mochi_render::GpuContext::new().map_err(|e| format!("{e:#}"))?;
        let mut renderer = mochi_render::Renderer::new(gpu.clone());
        let (w, h) = small_size(&project, 640);
        let frame = |t: f64| {
            let (tex, _) = tauri::async_runtime::block_on(renderer.render_sized(&project, &paths, Ticks::from_secs(t), true, Some((w, h))));
            Some((mochi_render::read_texture_rgba(&gpu, &tex), w, h))
        };
        let started = std::time::Instant::now();
        let r = mochi_analysis::track::follow(at, end - 0.05, 0.1, rect, frame, &CANCEL, &hold, |p| {
            let _ = AnalysisProgress { stage: "track".into(), pct: p }.emit(&handle);
        })
        .map_err(|e| if CANCEL.load(Ordering::Relaxed) { "cancelled".to_string() } else { format!("{e:#}") })?;
        tracing::info!("E28: bám {:.1}–{:.1} s, {} mẫu, mất dấu {:?}, {:.1} s", r.start, r.end, r.samples.len(), r.lost_at, started.elapsed().as_secs_f64());
        Ok(r)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// E24 (v2): phân tích webcam thông minh cho một clip bản quay (khung theo mặt, tiếng nói trên mic, đoạn né
/// con trỏ). Trả về `SmartCamera` đã điền dữ liệu (giữ các ô bật / tắt hiện tại) — UI ghi vào clip bằng
/// `setRecordingFx`. Tiến độ qua `AnalysisProgress` "camera"; đang quay → chờ; hủy bằng `analysis_cancel`.
#[tauri::command]
#[specta::specta]
pub async fn smart_camera_analyze(app: AppHandle, clip_id: String) -> Result<mochi_project::SmartCamera, String> {
    let state = app.state::<EditorAppState>();
    let (dir, camera) = state
        .with_session(|s| {
            let c = s.project().clips.iter().find(|c| c.id == clip_id)?;
            let mochi_project::ClipContent::Recording { fx } = &c.content else { return None };
            Some((s.media_path(c.media_id.as_deref()?)?, fx.camera.clone()))
        })
        .flatten()
        .ok_or("không thấy clip bản quay")?;
    CANCEL.store(false, Ordering::Relaxed);
    let hold = crate::captions_app::recording_flag();
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let d = mochi_analysis::smart_camera::analyze(&dir, camera.corner, camera.size, &CANCEL, &hold, |p| {
            let _ = AnalysisProgress { stage: "camera".into(), pct: p }.emit(&handle);
        })
        .map_err(|e| if CANCEL.load(Ordering::Relaxed) { "cancelled".to_string() } else { format!("{e:#}") })?;
        tracing::info!("E24: mặt {}/{} mẫu, {} đoạn nói, {} đoạn né con trỏ", d.faces_seen.0, d.faces_seen.1, d.speech.len(), d.avoid.len());
        let t = |s: f64| Ticks::from_secs(s);
        Ok(mochi_project::SmartCamera {
            framing: d.framing.iter().map(|&(t, x, y, size)| mochi_project::FramePoint { t, x, y, size }).collect(),
            speech: d.speech.iter().map(|&(a, b)| mochi_project::TimeRange { start: t(a), end: t(b) }).collect(),
            avoid: d.avoid.iter().map(|&(a, b, corner)| mochi_project::CornerRange { start: t(a), end: t(b), corner }).collect(),
            analyzed: true,
            ..camera.smart
        })
    })
    .await
    .map_err(|e| e.to_string())?
}
