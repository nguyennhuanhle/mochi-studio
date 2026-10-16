//! R17 / E23 / X12 (v2): hướng dẫn từng bước.
//! - Ghi bước (opt-in): chỉ ghi bước (thanh "Dừng" nhỏ, không lọt vào ảnh) hoặc cùng lúc quay video (bật
//!   riêng cho lần quay đó ở trang quay). Mỗi click: chụp màn hình chứa chỗ click, tên / loại phần tử dưới
//!   con trỏ (UI Automation; không đọc nội dung ô nhập, không lấy tên ô mật khẩu). Click vào cửa sổ của
//!   chính Mochi không tính.
//! - Mỗi hướng dẫn là một thư mục `…/Guides/<tên>.mochi-guide/` (`guide.json` + ảnh); sửa ở `/guide`,
//!   xuất HTML / Markdown / Word / PDF vào `export/` của thư mục đó.

use base64::Engine;
use mochi_guide::{Element, Guide, GuideStep, Labels};
use mochi_recorder::RecorderState;
use serde::Serialize;
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};
use tauri_specta::Event;

pub const STEPS_BAR: &str = "steps-bar";

struct Session {
    dir: PathBuf,
    guide: Guide,
    started: Instant,
    paused_total: Duration,
    paused_at: Option<Instant>,
    stop: Arc<AtomicBool>,
    video: bool,
}

#[derive(Default)]
pub struct StepsState {
    session: Arc<Mutex<Option<Session>>>,
    /// Trang quay bật "ghi bước" cho lần quay sắp tới (chỉ lần đó).
    armed: AtomicBool,
}

/// Số bước đã ghi.
#[derive(Debug, Clone, Serialize, specta::Type, tauri_specta::Event)]
#[serde(rename_all = "camelCase")]
pub struct StepsProgress {
    pub count: u32,
}

/// Ghi bước (chỉ ghi bước) xong → mở trình sửa.
#[derive(Debug, Clone, Serialize, specta::Type, tauri_specta::Event)]
#[serde(rename_all = "camelCase")]
pub struct StepsDone {
    pub dir: PathBuf,
}

fn guides_root(app: &AppHandle) -> PathBuf {
    let settings = app.state::<crate::settings::SettingsState>();
    crate::recorder_app::output_root(app, &settings).join("Guides")
}

fn new_guide_dir(app: &AppHandle) -> Result<(PathBuf, String), String> {
    let root = guides_root(app);
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let title = format!("Mochi {}", chrono::Local::now().format("%Y-%m-%d %H-%M-%S"));
    let dir = root.join(format!("{title}.mochi-guide"));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok((dir, title))
}

fn start_session(app: &AppHandle, video: bool) -> Result<(), String> {
    let state = app.state::<StepsState>();
    if state.session.lock().unwrap().is_some() {
        return Ok(());
    }
    let (dir, title) = new_guide_dir(app)?;
    let guide = Guide::new(&title);
    guide.save(&dir).map_err(|e| e.to_string())?;
    let stop = Arc::new(AtomicBool::new(false));
    *state.session.lock().unwrap() = Some(Session { dir, guide, started: Instant::now(), paused_total: Duration::ZERO, paused_at: None, stop: stop.clone(), video });
    // "Làm nóng" UI Automation (app Chromium / Electron dựng cây accessibility khi được hỏi lần đầu).
    std::thread::spawn(|| {
        mochi_recorder::steps::com_init();
        if let Some((x, y)) = mochi_recorder::snip::cursor_pos() {
            let _ = mochi_recorder::steps::element_at(x, y);
        }
    });
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    mochi_recorder::steps::watch_clicks(stop, move |c| {
        let _ = tx.send(c);
    });
    let app = app.clone();
    let session = state.session.clone();
    tauri::async_runtime::spawn(async move {
        let own = std::process::id();
        while let Some(click) = rx.recv().await {
            // Đang tạm dừng (quay video) / phiên đã kết thúc → bỏ.
            let (dir, t) = {
                let guard = session.lock().unwrap();
                let Some(s) = guard.as_ref() else { break };
                if s.paused_at.is_some() {
                    continue;
                }
                (s.dir.clone(), click.at.duration_since(s.started).saturating_sub(s.paused_total).as_secs_f64())
            };
            if click.double {
                if let Some(s) = session.lock().unwrap().as_mut()
                    && let Some(last) = s.guide.steps.last_mut()
                {
                    last.double = true;
                    let _ = s.guide.save(&s.dir);
                }
                continue;
            }
            let (x, y) = (click.x, click.y);
            // Click vào cửa sổ của chính Mochi (thanh Dừng, thanh quay…) không tính.
            if mochi_recorder::steps::window_pid_at(x, y) == Some(own) {
                continue;
            }
            let info = tokio::task::spawn_blocking(move || {
                mochi_recorder::steps::com_init();
                mochi_recorder::steps::element_at_settled(x, y)
            })
            .await
            .ok()
            .flatten();
            let Some(display) = mochi_recorder::snip::display_at(x, y) else { continue };
            let image = match mochi_recorder::snip::capture_display(&display.id).await {
                Ok(i) => i,
                Err(e) => {
                    tracing::warn!("ghi bước: chụp màn hình lỗi: {e:?}");
                    continue;
                }
            };
            let mut guard = session.lock().unwrap();
            let Some(s) = guard.as_mut() else { break };
            let n = s.guide.steps.len() + 1;
            let file = format!("step-{n:03}.png");
            if let Err(e) = image.save(dir.join(&file)) {
                tracing::warn!("ghi bước: lưu ảnh lỗi: {e}");
                continue;
            }
            s.guide.steps.push(GuideStep {
                id: format!("s{n}-{}", chrono::Local::now().timestamp_millis()),
                t,
                image: file,
                x: ((x as f64 - display.physical_x) / display.physical_width.max(1.0)).clamp(0.0, 1.0),
                y: ((y as f64 - display.physical_y) / display.physical_height.max(1.0)).clamp(0.0, 1.0),
                element: info.map(|i| Element { name: i.name, kind: i.kind }),
                double: false,
                text: String::new(),
                full: false,
            });
            let _ = s.guide.save(&s.dir);
            let count = s.guide.steps.len() as u32;
            drop(guard);
            StepsProgress { count }.emit(&app).ok();
        }
    });
    Ok(())
}

/// Kết thúc phiên; trả về thư mục hướng dẫn (None nếu không có bước nào → xóa thư mục rỗng).
fn stop_session(app: &AppHandle, source_project: Option<PathBuf>) -> Option<PathBuf> {
    let s = app.state::<StepsState>().session.lock().unwrap().take()?;
    s.stop.store(true, Ordering::Relaxed);
    let mut guide = s.guide;
    if guide.steps.is_empty() {
        let _ = std::fs::remove_dir_all(&s.dir);
        return None;
    }
    guide.source_project = source_project;
    let _ = guide.save(&s.dir);
    Some(s.dir)
}

/// Trang quay: bật / tắt ghi bước cho lần quay sắp bắt đầu.
#[tauri::command]
#[specta::specta]
pub fn steps_arm(app: AppHandle, on: bool) {
    app.state::<StepsState>().armed.store(on, Ordering::Relaxed);
}

/// Theo trạng thái quay video: bắt đầu (nếu đã bật), tạm dừng / tiếp tục cùng bản quay.
pub fn on_recorder_state(app: &AppHandle, state: RecorderState) {
    let st = app.state::<StepsState>();
    match state {
        RecorderState::Recording => {
            let resumed = {
                let mut guard = st.session.lock().unwrap();
                match guard.as_mut() {
                    Some(s) => {
                        if let Some(p) = s.paused_at.take() {
                            s.paused_total += p.elapsed();
                        }
                        true
                    }
                    None => false,
                }
            };
            if !resumed && st.armed.load(Ordering::Relaxed) {
                start_session(app, true).ok();
            }
        }
        RecorderState::Paused => {
            if let Some(s) = st.session.lock().unwrap().as_mut()
                && s.paused_at.is_none()
            {
                s.paused_at = Some(Instant::now());
            }
        }
        RecorderState::Idle => {
            // Hủy quay: về Idle mà không có "Finished" → sau 3 s phiên video vẫn còn = bị hủy → bỏ.
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_secs(3)).await;
                on_recording_cancelled(&app);
            });
        }
        _ => {}
    }
}

/// Quay video xong: lưu hướng dẫn kèm project vừa tạo.
pub fn on_recording_finished(app: &AppHandle, project_dir: &std::path::Path) {
    let st = app.state::<StepsState>();
    st.armed.store(false, Ordering::Relaxed);
    let video = st.session.lock().unwrap().as_ref().is_some_and(|s| s.video);
    if video {
        stop_session(app, Some(project_dir.to_path_buf()));
    }
}

/// Hủy bản quay → bỏ cả hướng dẫn đang ghi kèm.
pub fn on_recording_cancelled(app: &AppHandle) {
    let st = app.state::<StepsState>();
    st.armed.store(false, Ordering::Relaxed);
    let video = st.session.lock().unwrap().as_ref().is_some_and(|s| s.video);
    if video
        && let Some(s) = st.session.lock().unwrap().take()
    {
        s.stop.store(true, Ordering::Relaxed);
        let _ = std::fs::remove_dir_all(&s.dir);
    }
}

/// "Ghi hướng dẫn từng bước" (không quay video): thu nhỏ cửa sổ chính, hiện thanh "Dừng".
#[tauri::command]
#[specta::specta]
pub async fn steps_start_only(app: AppHandle) -> Result<(), String> {
    if app.state::<crate::recorder_app::RecorderAppState>().service.state().await != RecorderState::Idle {
        return Err("busy".into());
    }
    start_session(&app, false)?;
    if let Some(main) = app.get_webview_window(crate::recorder_app::MAIN) {
        main.minimize().ok();
    }
    let _g = crate::win_ops::lock().await;
    if let Ok(bar) = WebviewWindowBuilder::new(&app, STEPS_BAR, WebviewUrl::App("index.html".into()))
        .initialization_script("if (!location.hash || location.hash === '#/') location.hash = '#/steps-bar';")
        .title("Mochi Studio")
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .inner_size(340.0, 56.0)
        .focused(false)
        .visible(false)
        .build()
    {
        crate::capture_exclude::exclude(&bar);
        if let Some(d) = mochi_recorder::targets::list_displays().into_iter().next() {
            bar.set_position(PhysicalPosition::new(d.physical_x as i32 + (d.physical_width as i32 - 340) / 2, d.physical_y as i32 + 12)).ok();
        }
        crate::capture_exclude::show(&bar);
    }
    Ok(())
}

/// Dừng ghi bước (chỉ ghi bước) → mở trình sửa.
#[tauri::command]
#[specta::specta]
pub async fn steps_stop(app: AppHandle) -> Option<PathBuf> {
    crate::win_ops::destroy(&app, STEPS_BAR).await;
    let dir = stop_session(&app, None);
    if let Some(main) = app.get_webview_window(crate::recorder_app::MAIN) {
        main.unminimize().ok();
        main.show().ok();
        main.set_focus().ok();
    }
    if let Some(d) = &dir {
        StepsDone { dir: d.clone() }.emit(&app).ok();
    }
    dir
}

#[tauri::command]
#[specta::specta]
pub fn guide_load(dir: PathBuf) -> Result<Guide, String> {
    Guide::load(&dir).map_err(|e| format!("{e:#}"))
}

#[tauri::command]
#[specta::specta]
pub fn guide_save(dir: PathBuf, guide: Guide) -> Result<(), String> {
    if !dir.join(mochi_guide::FILE).is_file() {
        return Err("không phải thư mục hướng dẫn".into());
    }
    // Chỉ giữ bước có ảnh trong thư mục (không cho trỏ ra ngoài).
    let ok = guide.steps.iter().all(|s| !s.image.contains(['/', '\\']) && dir.join(&s.image).is_file());
    if !ok {
        return Err("ảnh bước không hợp lệ".into());
    }
    guide.save(&dir).map_err(|e| format!("{e:#}"))
}

/// Ảnh của bước (bản đã chú thích nếu có) dạng data URL JPEG (xem nhanh trong trình sửa).
#[tauri::command]
#[specta::specta]
pub fn guide_image(dir: PathBuf, image: String) -> Result<String, String> {
    if image.contains(['/', '\\']) {
        return Err("tên ảnh không hợp lệ".into());
    }
    let step = GuideStep { id: String::new(), t: 0.0, image, x: 0.0, y: 0.0, element: None, double: false, text: String::new(), full: true };
    let path = mochi_guide::step_image_path(&dir, &step);
    let img = image::open(&path).map_err(|e| e.to_string())?.thumbnail(1280, 1280).to_rgb8();
    let mut buf = std::io::Cursor::new(Vec::new());
    img.write_to(&mut buf, image::ImageFormat::Jpeg).map_err(|e| e.to_string())?;
    Ok(format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(buf.into_inner())))
}

/// X12: xuất vào `export/` của thư mục hướng dẫn. `format`: "html" | "md" | "docx" | "pdf".
#[tauri::command]
#[specta::specta]
pub async fn guide_export(dir: PathBuf, format: String, labels: Labels) -> Result<PathBuf, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let guide = Guide::load(&dir).map_err(|e| format!("{e:#}"))?;
        let out_dir = dir.join("export");
        std::fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
        let name: String = guide.title.chars().map(|c| if r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).collect();
        let out = out_dir.join(format!("{}.{}", name.trim(), if format == "md" { "md" } else { &format }));
        let r = match format.as_str() {
            "html" => mochi_guide::export_html(&dir, &guide, &labels, &out),
            "md" => mochi_guide::export_markdown(&dir, &guide, &labels, &out),
            "docx" => mochi_guide::export_docx(&dir, &guide, &labels, &out),
            "pdf" => mochi_guide::export_pdf(&dir, &guide, &labels, &out),
            _ => return Err("định dạng không hỗ trợ".to_string()),
        };
        r.map_err(|e| format!("{e:#}"))?;
        Ok(out)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Một hướng dẫn trong danh sách (trang chủ / editor).
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct GuideInfo {
    pub dir: PathBuf,
    pub title: String,
    pub steps: u32,
    pub created_at: String,
    pub source_project: Option<PathBuf>,
}

/// Các hướng dẫn trong thư mục `Guides` (mới nhất trước).
#[tauri::command]
#[specta::specta]
pub fn guides_list(app: AppHandle) -> Vec<GuideInfo> {
    let mut out: Vec<GuideInfo> = std::fs::read_dir(guides_root(&app))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let dir = e.path();
            let g = Guide::load(&dir).ok()?;
            Some(GuideInfo { title: g.title, steps: g.steps.len() as u32, created_at: g.created_at, source_project: g.source_project, dir })
        })
        .collect();
    out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    out
}

/// Mở thư mục / file bằng Explorer.
#[tauri::command]
#[specta::specta]
pub fn guide_reveal(app: AppHandle, path: PathBuf) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    app.opener().reveal_item_in_dir(&path).map_err(|e| e.to_string())
}

/// Bài tự kiểm (chỉ khi đang chạy chế độ tự chụp): phần tử UI Automation tại (x, y) — để kiểm đọc tên nút
/// trên chính cửa sổ Mochi (không đọc cửa sổ khác). Ngoài chế độ tự kiểm luôn trả None.
#[tauri::command]
#[specta::specta]
pub async fn steps_probe(x: i32, y: i32) -> Option<(String, String, bool)> {
    mochi_project::test_env("MOCHI_UI_SNAPSHOT")?;
    let own = mochi_recorder::steps::window_pid_at(x, y) == Some(std::process::id());
    let info = tokio::task::spawn_blocking(move || {
        mochi_recorder::steps::com_init();
        mochi_recorder::steps::element_at_settled(x, y)
    })
    .await
    .ok()
    .flatten()?;
    Some((info.name, info.kind, own))
}
