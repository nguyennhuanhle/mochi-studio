//! C01–C03 (v2): vai trò "Người chụp ảnh".
//! - C01: phím tắt / nút → chụp nguyên màn hình chứa con trỏ ("đóng băng"), cửa sổ phủ cho kéo chọn vùng,
//!   bấm chọn cửa sổ hoặc Enter = cả màn hình → cắt từ ảnh đóng băng → lưu PNG → mở trình chú thích.
//! - C02: chụp cuộn — cuộn cửa sổ dưới vùng đã chọn, chụp lại, ghép (`mochi_analysis::stitch`); thanh "Dừng"
//!   nhỏ không lọt vào ảnh. Không cho khi đang quay video (cuộn làm hỏng bản quay).
//! - C03: lưu ảnh chú thích thành file MỚI (không bao giờ ghi đè ảnh gốc) + dữ liệu chú thích để sửa lại.

use crate::recorder_app::RecorderAppState;
use base64::Engine;
use mochi_recorder::{RecorderState, snip::SnipWindow, targets::DisplayInfo};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, State, WebviewUrl, WebviewWindowBuilder};
use tauri_specta::Event;

pub const SNIP: &str = "snip";
pub const SCROLL_BAR: &str = "scroll-bar";

struct Frozen {
    display: DisplayInfo,
    image: image::RgbaImage,
    windows: Vec<SnipWindow>,
    /// Cửa sổ chính bị thu nhỏ để chụp (nút trong app) → mở lại sau.
    restore_main: bool,
}

#[derive(Default)]
pub struct SnipState {
    frozen: Mutex<Option<Frozen>>,
    stop: AtomicBool,
}

/// Ảnh đã lưu (mở trình chú thích). `note`: "end" | "noMatch" | "blocked" | "stopped" | "limit" (chụp cuộn).
#[derive(Debug, Clone, Serialize, specta::Type, tauri_specta::Event)]
#[serde(rename_all = "camelCase")]
pub struct SnipSaved {
    pub path: PathBuf,
    pub note: Option<String>,
}

/// Tiến độ chụp cuộn (chiều cao đã ghép, pixel).
#[derive(Debug, Clone, Serialize, specta::Type, tauri_specta::Event)]
#[serde(rename_all = "camelCase")]
pub struct ScrollProgress {
    pub height: u32,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SnipInit {
    pub width: u32,
    pub height: u32,
    /// Ảnh đóng băng (JPEG) làm nền khi chọn.
    pub image: String,
    pub windows: Vec<SnipWindow>,
    /// Chụp cuộn bị khóa khi đang quay video.
    pub can_scroll: bool,
}

/// Vùng chọn (pixel vật lý của ảnh đóng băng).
#[derive(Debug, Clone, Copy, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SnipRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

fn screenshots_dir(app: &AppHandle) -> PathBuf {
    let settings = app.state::<crate::settings::SettingsState>();
    crate::recorder_app::output_root(app, &settings).join("Screenshots")
}

fn new_path(app: &AppHandle, suffix: &str) -> Result<PathBuf, String> {
    let dir = screenshots_dir(app);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stem = format!("Mochi {}{suffix}", chrono::Local::now().format("%Y-%m-%d %H-%M-%S"));
    let mut p = dir.join(format!("{stem}.png"));
    let mut n = 2;
    while p.exists() {
        p = dir.join(format!("{stem} ({n}).png"));
        n += 1;
    }
    Ok(p)
}

fn data_url(img: &image::RgbaImage, jpeg: bool) -> Result<String, String> {
    let mut buf = std::io::Cursor::new(Vec::new());
    if jpeg {
        image::DynamicImage::ImageRgba8(img.clone()).to_rgb8().write_to(&mut buf, image::ImageFormat::Jpeg).map_err(|e| e.to_string())?;
    } else {
        img.write_to(&mut buf, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    }
    let mime = if jpeg { "jpeg" } else { "png" };
    Ok(format!("data:image/{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(buf.into_inner())))
}

/// C01: chụp màn hình chứa con trỏ rồi mở cửa sổ chọn. Gọi từ phím tắt (giữ nguyên cửa sổ chính) hoặc nút
/// trong app (`hide_main`: thu nhỏ cửa sổ chính trước để không chụp chính nó).
pub async fn start(app: &AppHandle, hide_main: bool) -> Result<(), String> {
    if app.get_webview_window(SNIP).is_some() || app.get_webview_window(SCROLL_BAR).is_some() {
        return Ok(());
    }
    let main = app.get_webview_window(crate::recorder_app::MAIN);
    let restore_main = hide_main && main.as_ref().is_some_and(|m| m.is_visible().unwrap_or(false) && !m.is_minimized().unwrap_or(false));
    if restore_main && let Some(m) = &main {
        m.minimize().ok();
        // Chờ hiệu ứng thu nhỏ xong.
        tokio::time::sleep(std::time::Duration::from_millis(350)).await;
    }
    let (cx, cy) = mochi_recorder::snip::cursor_pos().unwrap_or((0, 0));
    let display = mochi_recorder::snip::display_at(cx, cy).ok_or("không thấy màn hình")?;
    // Bài tự kiểm (bản dev): ảnh tổng hợp thay cho màn hình thật, không liệt kê cửa sổ thật.
    let (image, windows) = match mochi_project::test_env("MOCHI_TEST_SNIP_IMAGE") {
        Some(p) => (image::open(p).map_err(|e| e.to_string())?.to_rgba8(), vec![]),
        None => (
            mochi_recorder::snip::capture_display(&display.id).await.map_err(|e| e.to_string())?,
            mochi_recorder::snip::windows_on(&display, &["Mochi — Teleprompter"]),
        ),
    };
    *app.state::<SnipState>().frozen.lock().unwrap() = Some(Frozen { display: display.clone(), image, windows, restore_main });
    let _g = crate::win_ops::lock().await;
    let window = WebviewWindowBuilder::new(app, SNIP, WebviewUrl::App("index.html".into()))
        .initialization_script("if (!location.hash || location.hash === '#/') location.hash = '#/snip';")
        .title("Mochi Studio")
        .decorations(false)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .focused(true)
        .visible(false)
        .build()
        .map_err(|e| e.to_string())?;
    window.set_position(PhysicalPosition::new(display.physical_x as i32, display.physical_y as i32)).ok();
    window.set_size(PhysicalSize::new(display.physical_width as u32, display.physical_height as u32)).ok();
    window.show().ok();
    window.set_focus().ok();
    Ok(())
}

/// Nút "Chụp màn hình" trong app.
#[tauri::command]
#[specta::specta]
pub async fn snip_open(app: AppHandle) -> Result<(), String> {
    start(&app, true).await
}

#[tauri::command]
#[specta::specta]
pub async fn snip_init(app: AppHandle) -> Result<SnipInit, String> {
    let recording = app.state::<RecorderAppState>().service.state().await != RecorderState::Idle;
    let state = app.state::<SnipState>();
    let guard = state.frozen.lock().unwrap();
    let f = guard.as_ref().ok_or("chưa chụp")?;
    Ok(SnipInit { width: f.image.width(), height: f.image.height(), image: data_url(&f.image, true)?, windows: f.windows.clone(), can_scroll: !recording })
}

async fn finish_windows(app: &AppHandle, restore: bool) {
    crate::win_ops::destroy(app, SNIP).await;
    if let Some(main) = app.get_webview_window(crate::recorder_app::MAIN)
        && restore
    {
        main.unminimize().ok();
        main.show().ok();
        main.set_focus().ok();
    }
}

/// Kết thúc chọn: `area` None = hủy; `scroll` = chụp cuộn vùng đã chọn.
#[tauri::command]
#[specta::specta]
pub async fn snip_finish(app: AppHandle, area: Option<SnipRect>, scroll: bool) -> Result<(), String> {
    let frozen = app.state::<SnipState>().frozen.lock().unwrap().take();
    let Some(f) = frozen else {
        finish_windows(&app, false).await;
        return Ok(());
    };
    let Some(r) = area else {
        finish_windows(&app, f.restore_main).await;
        return Ok(());
    };
    let (iw, ih) = (f.image.width(), f.image.height());
    let x = (r.x.max(0.0) as u32).min(iw.saturating_sub(1));
    let y = (r.y.max(0.0) as u32).min(ih.saturating_sub(1));
    let w = (r.w.max(1.0) as u32).min(iw - x);
    let h = (r.h.max(1.0) as u32).min(ih - y);
    if w < 8 || h < 8 {
        finish_windows(&app, f.restore_main).await;
        return Err("vùng quá nhỏ".into());
    }
    if scroll {
        if app.state::<RecorderAppState>().service.state().await != RecorderState::Idle {
            finish_windows(&app, f.restore_main).await;
            return Err("recording".into());
        }
        finish_windows(&app, false).await;
        let app2 = app.clone();
        tauri::async_runtime::spawn(async move {
            let result = scroll_capture(&app2, &f.display, (x, y, w, h)).await;
            close_scroll_bar(&app2).await;
            if f.restore_main {
                finish_windows(&app2, true).await;
            }
            match result {
                Ok((path, note)) => {
                    show_main(&app2);
                    SnipSaved { path, note: Some(note) }.emit(&app2).ok();
                }
                Err(e) => tracing::warn!("chụp cuộn lỗi: {e}"),
            }
        });
        return Ok(());
    }
    let crop = image::imageops::crop_imm(&f.image, x, y, w, h).to_image();
    let path = new_path(&app, "")?;
    crop.save(&path).map_err(|e| e.to_string())?;
    finish_windows(&app, f.restore_main).await;
    show_main(&app);
    SnipSaved { path, note: None }.emit(&app).ok();
    Ok(())
}

fn show_main(app: &AppHandle) {
    if let Some(main) = app.get_webview_window(crate::recorder_app::MAIN) {
        main.unminimize().ok();
        main.show().ok();
        main.set_focus().ok();
    }
}

async fn close_scroll_bar(app: &AppHandle) {
    crate::win_ops::destroy(app, SCROLL_BAR).await;
}

#[tauri::command]
#[specta::specta]
pub fn snip_scroll_stop(state: State<'_, SnipState>) {
    state.stop.store(true, Ordering::Relaxed);
}

/// Giới hạn ảnh cuộn (pixel) và số lần cuộn.
const MAX_HEIGHT: u32 = 30_000;
const MAX_STEPS: usize = 120;

/// C02: cuộn + chụp + ghép tới khi hết trang / không nối được / người dùng dừng / chạm giới hạn.
async fn scroll_capture(app: &AppHandle, display: &DisplayInfo, (x, y, w, h): (u32, u32, u32, u32)) -> Result<(PathBuf, String), String> {
    let state = app.state::<SnipState>();
    state.stop.store(false, Ordering::Relaxed);
    // Thanh "Đang chụp cuộn… Dừng" ở mép trên màn hình, không lọt vào ảnh chụp (Windows 10 2004+).
    let g = crate::win_ops::lock().await;
    if let Ok(bar) = WebviewWindowBuilder::new(app, SCROLL_BAR, WebviewUrl::App("index.html".into()))
        .initialization_script("if (!location.hash || location.hash === '#/') location.hash = '#/scroll-bar';")
        .title("Mochi Studio")
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .inner_size(360.0, 56.0)
        .focused(false)
        .visible(false)
        .build()
    {
        crate::capture_exclude::exclude(&bar);
        bar.set_position(PhysicalPosition::new(display.physical_x as i32 + (display.physical_width as i32 - 360) / 2, display.physical_y as i32 + 12)).ok();
        crate::capture_exclude::show(&bar);
    }
    drop(g);
    let grab = || async {
        let img = mochi_recorder::snip::capture_display(&display.id).await.map_err(|e| e.to_string())?;
        Ok::<Vec<u8>, String>(image::imageops::crop_imm(&img, x, y, w, h).to_image().into_raw())
    };
    let first = grab().await?;
    let mut st = mochi_analysis::stitch::Stitcher::new(&first, w, h);
    let (cx, cy) = (display.physical_x as i32 + (x + w / 2) as i32, display.physical_y as i32 + (y + h / 2) as i32);
    let mut note = "end";
    let mut ends = 0;
    for step in 0..MAX_STEPS {
        if state.stop.load(Ordering::Relaxed) {
            note = "stopped";
            break;
        }
        // Người dùng tự di chuột (khác chỗ app đặt) → dừng, không giành chuột.
        if step > 0 && mochi_recorder::snip::cursor_pos().is_some_and(|(px, py)| (px - cx).abs() > 4 || (py - cy).abs() > 4) {
            note = "stopped";
            break;
        }
        if !mochi_recorder::snip::scroll_at(cx, cy, 3) {
            note = "blocked";
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(450)).await;
        let frame = grab().await?;
        match st.push(&frame) {
            mochi_analysis::stitch::Step::Appended(_) => {
                ends = 0;
                ScrollProgress { height: st.height() }.emit(app).ok();
            }
            mochi_analysis::stitch::Step::End => {
                // Lần đầu đã không cuộn được → cửa sổ không nhận thao tác (quyền admin / không cuộn được).
                if step == 0 {
                    note = "blocked";
                    break;
                }
                ends += 1;
                if ends >= 2 {
                    note = "end";
                    break;
                }
            }
            mochi_analysis::stitch::Step::NoMatch => {
                note = "noMatch";
                break;
            }
        }
        if st.height() >= MAX_HEIGHT {
            note = "limit";
            break;
        }
    }
    let (rgba, iw, ih) = st.finish();
    let img = image::RgbaImage::from_raw(iw, ih, rgba).ok_or("ảnh ghép lỗi")?;
    let path = new_path(app, " (cuộn)")?;
    img.save(&path).map_err(|e| e.to_string())?;
    Ok((path, note.to_string()))
}

// ---------------- C03: trình chú thích ----------------

fn sidecar(original: &Path) -> PathBuf {
    let stem = original.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    original.with_file_name(format!("{stem}.mochi-annot.json"))
}

/// Ảnh gốc dạng data URL (PNG / JPEG giữ nguyên định dạng).
#[tauri::command]
#[specta::specta]
pub fn annot_read(path: PathBuf) -> Result<String, String> {
    let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
    let mime = match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("jpg" | "jpeg") => "jpeg",
        Some("webp") => "webp",
        Some("gif") => "gif",
        Some("bmp") => "bmp",
        _ => "png",
    };
    Ok(format!("data:image/{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

/// Dữ liệu chú thích đã lưu cạnh ảnh gốc (để sửa lại), nếu có.
#[tauri::command]
#[specta::specta]
pub fn annot_load(path: PathBuf) -> Option<String> {
    std::fs::read_to_string(sidecar(&path)).ok()
}

/// Lưu ảnh đã chú thích thành file MỚI cạnh ảnh gốc (`… (chú thích).png|jpg`) + dữ liệu chú thích.
/// Ảnh gốc không bao giờ bị ghi đè.
#[tauri::command]
#[specta::specta]
pub fn annot_save(source: PathBuf, jpg: bool, data: String, annotations: String) -> Result<PathBuf, String> {
    let b64 = data.split_once(',').map_or(data.as_str(), |(_, b)| b);
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64).map_err(|e| e.to_string())?;
    let stem = source.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Mochi".into());
    let ext = if jpg { "jpg" } else { "png" };
    let out = source.with_file_name(format!("{stem} (chú thích).{ext}"));
    if out == source {
        return Err("không ghi đè ảnh gốc".into());
    }
    std::fs::write(&out, bytes).map_err(|e| e.to_string())?;
    std::fs::write(sidecar(&source), annotations).map_err(|e| e.to_string())?;
    Ok(out)
}
