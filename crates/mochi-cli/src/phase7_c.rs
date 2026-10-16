//! Phase 7 lượt C (v2): R16 quay bổ sung vào project đang mở.
//! 1. Chèn một bản quay tổng hợp vào giữa project (có chữ, phụ đề, marker phía sau) → in vị trí clip.
//! 2. Quay CỬA SỔ THỬ của chính kịch bản (không quay màn hình người dùng, không thu tiếng) thẳng vào gói
//!    project: bản quay nằm trong `recordings/` của gói, không tạo project mới; hủy một lần quay khác →
//!    chỉ thư mục bản quay mới bị xóa, project còn nguyên. Mọi thứ bị xóa sau khi đo.
//! 3. R12 nét vẽ: render bản quay tổng hợp có một nét (trước / đang vẽ / xong / khi zoom / mờ dần / ẩn);
//!    quay cửa sổ thử rồi gửi một nét → nét được ghi theo tọa độ khung cửa sổ, vào project khi mở.

use crate::follow_window::spawn_test_window;
use mochi_editor::EditorSession;
use mochi_project::Ticks;
use mochi_recorder::{CaptureTarget, KeystrokeMode, RecorderService, RecordingConfig, RecordingQuality};
use mochi_timeline::EditOp;
use std::time::Duration;
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE},
};

fn e(err: impl std::fmt::Display) -> anyhow::Error {
    anyhow::anyhow!(err.to_string())
}

fn layout(s: &EditorSession) -> String {
    let p = s.project();
    let mut clips: Vec<_> = p.clips.iter().collect();
    clips.sort_by_key(|c| (c.track_id.clone(), c.start));
    clips
        .iter()
        .map(|c| {
            let track = p.tracks.iter().position(|t| t.id == c.track_id).unwrap_or(99);
            let media = c.media_id.as_ref().and_then(|m| p.media.iter().position(|x| &x.id == m)).map_or("chữ".to_string(), |i| format!("m{i}"));
            format!("T{track}:{media}@{:.2}–{:.2}", c.start.secs(), c.end().secs())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn recordings(pkg: &std::path::Path) -> usize {
    std::fs::read_dir(pkg.join("recordings")).map(|d| d.count()).unwrap_or(0)
}

pub async fn run() -> anyhow::Result<()> {
    let root = std::env::current_dir()?.join("recordings").join("phase7").join("c");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root)?;
    let arrow = root.join("arrow.png");
    image::RgbaImage::from_pixel(16, 16, image::Rgba([0, 0, 0, 255])).save(&arrow)?;

    println!("== R16 chèn bản quay vào giữa project (tổng hợp) ==");
    let pkg = root.join("Main.mochi");
    crate::fake_recording::make(&pkg, &arrow)?;
    let mut s = EditorSession::open(&pkg).map_err(e)?;
    let text = mochi_project::ClipContent::Text { text: "x".into(), font: String::new(), size_px: 40.0, color: "#FFFFFF".into(), background: None };
    s.apply(&EditOp::AddOverlay { content: text, start: Ticks::from_secs(5.0), duration: Ticks::from_secs(1.0), track_id: None, transition_in: None, transition_out: None, transform: None, keyframes: None }).map_err(e)?;
    s.apply(&EditOp::AddMarker { at: Ticks::from_secs(6.0), label: "sau".into() }).map_err(e)?;
    println!("  trước: {}; marker {:.2}", layout(&s), s.project().markers[0].at.secs());
    // Bản quay thứ hai trong cùng gói (giả lập một lần quay bổ sung đã xong).
    let tmp = root.join("Take2.mochi");
    let take = crate::fake_recording::make(&tmp, &arrow)?;
    let dest = pkg.join("recordings").join("take2");
    std::fs::rename(&take, &dest)?;
    s.insert_recording(&dest, Ticks::from_secs(3.0)).map_err(e)?;
    println!("  chèn 8 s tại 3,00 s: {}; marker {:.2}", layout(&s), s.project().markers[0].at.secs());
    s.undo().map_err(e)?;
    println!("  hoàn tác một bước: {}", layout(&s));
    s.save(false).map_err(e)?;
    drop(s);

    strokes_render(&root, &arrow).await?;

    println!("== R16 quay cửa sổ thử thẳng vào gói project ==");
    let (hwnd, mut child) = spawn_test_window()?;
    let id = (hwnd as u64).to_string();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let config = |target: Option<std::path::PathBuf>| RecordingConfig {
        target: CaptureTarget::Window { id: id.clone() },
        mic: None,
        camera: None,
        system_audio: false,
        fps: 30,
        quality: RecordingQuality::Standard,
        countdown_secs: 0,
        keystrokes: KeystrokeMode::Off,
        output_root: root.clone(),
        cursor_highlight: Default::default(),
        frame: true,
        app_audio_only: false,
        auto_stop_minutes: 0,
        idle_pause_minutes: 0,
        target_project: target, replay_buffer_secs: 0,
    };
    let service = RecorderService::new();
    let before = recordings(&pkg);
    service.start(config(Some(pkg.clone())), "Bổ sung".into()).await.map_err(|e| anyhow::anyhow!("{e:?}"))?;
    tokio::time::sleep(Duration::from_millis(2500)).await;
    let rec = service.stop().await.map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let projects: Vec<_> = std::fs::read_dir(&root)?.flatten().map(|d| d.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".mochi")).collect();
    println!(
        "  xong: into_project = {}, project_dir = gói đang mở: {}, bản quay nằm trong recordings/ của gói: {}, số bản quay {before} → {}, các gói trong thư mục: {projects:?}",
        rec.into_project,
        rec.project_dir == pkg,
        rec.recording_dir.parent() == Some(pkg.join("recordings").as_path()),
        recordings(&pkg)
    );
    let mut s = EditorSession::open(&pkg).map_err(e)?;
    s.insert_recording(&rec.recording_dir, Ticks::from_secs(2.0)).map_err(e)?;
    println!("  chèn tại 2,00 s: {}", layout(&s));
    s.save(false).map_err(e)?;
    drop(s);

    // Hủy một lần quay bổ sung: chỉ thư mục bản quay mới bị xóa.
    let n = recordings(&pkg);
    service.start(config(Some(pkg.clone())), "Bỏ".into()).await.map_err(|e| anyhow::anyhow!("{e:?}"))?;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    service.cancel().await.map_err(|e| anyhow::anyhow!("{e:?}"))?;
    println!(
        "  hủy quay bổ sung: số bản quay {n} → {}, project.json còn: {}",
        recordings(&pkg),
        pkg.join("project.json").is_file()
    );
    // Không cho xóa thứ không phải thư mục bản quay.
    println!("  discard_recording(gói project) bị từ chối: {}", RecorderService::discard_recording(&pkg).is_err());

    println!("== R12 nét vẽ: quay cửa sổ thử, gửi một nét qua dịch vụ quay ==");
    let rect = mochi_recorder::draw::window_rect(&id).ok_or_else(|| anyhow::anyhow!("không đọc được vị trí cửa sổ"))?;
    let disp = mochi_recorder::draw::display_for(&CaptureTarget::Window { id: id.clone() }).ok_or_else(|| anyhow::anyhow!("không thấy màn hình"))?;
    // Nét ngang qua giữa cửa sổ thử, tọa độ chuẩn hóa theo màn hình (như lớp vẽ gửi).
    let nx = |px: f64| (px - disp.physical_x) / disp.physical_width;
    let ny = |py: f64| (py - disp.physical_y) / disp.physical_height;
    let (cy, x0, x1) = (rect.y + rect.h / 2.0, rect.x + rect.w * 0.25, rect.x + rect.w * 0.75);
    let input = mochi_recorder::draw::StrokeInput {
        tool: mochi_project::StrokeTool::Pen,
        color: "#FF0000".into(),
        width: 0.5,
        hold_secs: Some(2.0),
        points: vec![[nx(x0), ny(cy), 0.0], [nx(x1), ny(cy), 300.0]],
    };
    service.start(config(None), "Vẽ".into()).await.map_err(|e| anyhow::anyhow!("{e:?}"))?;
    tokio::time::sleep(Duration::from_millis(1200)).await;
    let r = service.add_stroke(input).await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    let rec = service.stop().await.map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let side = mochi_project::sidecar::RecordingSidecar::read(&rec.recording_dir);
    let st = side.strokes.first();
    println!(
        "  gửi nét: {:?}; ghi được {} nét; bắt đầu {:.2} s; điểm (theo khung cửa sổ): {:?}",
        r.map(|_| "ok"),
        side.strokes.len(),
        st.map_or(-1.0, |s| s.start.secs()),
        st.map(|s| s.points.iter().map(|p| format!("({:.3}, {:.3})", p.x, p.y)).collect::<Vec<_>>())
    );
    let s = EditorSession::open(&rec.project_dir).map_err(e)?;
    let n = s.project().clips.iter().filter_map(|c| match &c.content {
        mochi_project::ClipContent::Recording { fx } => Some(fx.strokes.len()),
        _ => None,
    }).sum::<usize>();
    println!("  mở project mới: clip bản quay mang {n} nét");
    drop(s);

    unsafe {
        let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
    std::thread::sleep(Duration::from_millis(500));
    let _ = child.kill();
    let _ = std::fs::remove_dir_all(&root);
    println!("  đã xóa dữ liệu thử");
    Ok(())
}

/// Số điểm ảnh khác nhau + tâm của chúng (tỉ lệ khung).
fn diff(a: &[u8], b: &[u8], w: u32) -> (usize, f64, f64) {
    let (mut n, mut sx, mut sy) = (0usize, 0f64, 0f64);
    for (i, (p, q)) in a.chunks_exact(4).zip(b.chunks_exact(4)).enumerate() {
        if (0..3).map(|c| (p[c] as i32 - q[c] as i32).abs()).sum::<i32>() > 40 {
            n += 1;
            sx += (i as u32 % w) as f64;
            sy += (i as u32 / w) as f64;
        }
    }
    let h = (a.len() / 4) as f64 / w as f64;
    (n, sx / n.max(1) as f64 / w as f64, sy / n.max(1) as f64 / h)
}

async fn strokes_render(root: &std::path::Path, arrow: &std::path::Path) -> anyhow::Result<()> {
    use mochi_project::{RecordingFx, Stroke, StrokePoint, StrokeTool, ZoomSegment, ZoomTarget};
    println!("== R12 render nét vẽ (bản quay tổng hợp 8 s) ==");
    let dir = root.join("Strokes.mochi");
    crate::fake_recording::make(&dir, arrow)?;
    let mut s = EditorSession::open(&dir).map_err(e)?;
    let clip = s.project().clips[0].clone();
    let mochi_project::ClipContent::Recording { fx } = &clip.content else { anyhow::bail!("không phải clip quay") };
    let paths: std::collections::HashMap<String, std::path::PathBuf> =
        s.project().media.iter().filter_map(|m| s.media_path(&m.id).map(|p| (m.id.clone(), p))).collect();
    let gpu = mochi_render::GpuContext::new()?;
    let mut renderer = mochi_render::Renderer::new(gpu.clone());
    let w = s.project().canvas.width;
    let mut base: RecordingFx = fx.clone();
    base.zoom.segments.clear();
    base.cursor.hidden = true;
    // Một nét ngang ở giữa nửa trên màn hình, vẽ trong 1 s từ giây 2, hiện thêm 2 s.
    let stroke = Stroke {
        id: "s".into(),
        start: Ticks::from_secs(2.0),
        tool: StrokeTool::Pen,
        color: "#FF0000".into(),
        width: 1.0,
        hold: Some(Ticks::from_secs(2.0)),
        cleared_at: None,
        hidden: false,
        points: (0..=10).map(|i| StrokePoint { x: 0.3 + i as f64 * 0.04, y: 0.3, t: Ticks::from_secs(i as f64 * 0.1) }).collect(),
    };
    let mut render = async |s: &mut EditorSession, f: &RecordingFx, secs: f64| -> anyhow::Result<Vec<u8>> {
        s.apply(&EditOp::SetRecordingFx { clip_id: clip.id.clone(), fx: f.clone() }).map_err(e)?;
        let (tex, _) = renderer.render(s.project(), &paths, Ticks::from_secs(secs), true).await;
        Ok(mochi_render::read_texture_rgba(&gpu, &tex))
    };
    let with = |zoom: bool, hidden: bool| {
        let mut f = base.clone();
        f.strokes = vec![Stroke { hidden, ..stroke.clone() }];
        if zoom {
            f.zoom.segments = vec![ZoomSegment { id: "z".into(), start: Ticks::from_secs(3.0), end: Ticks::from_secs(5.0), amount: 2.0, target: ZoomTarget::Fixed { x: 0.5, y: 0.3 }, auto: false }];
        }
        f
    };
    for (t, label) in [(1.5, "trước khi vẽ"), (2.5, "đang vẽ (một nửa)"), (3.2, "vẽ xong"), (5.2, "đang mờ dần"), (6.0, "đã hết giờ")] {
        let plain = render(&mut s, &base, t).await?;
        let drawn = render(&mut s, &with(false, false), t).await?;
        let (n, cx, cy) = diff(&plain, &drawn, w);
        println!("  {t:.1} s ({label}): {n} điểm đổi, tâm ({cx:.3}, {cy:.3})");
    }
    // Khi zoom 2× vào (0,5; 0,3): nét phải dài ra gấp đôi và vẫn nằm đúng chỗ trên nội dung màn hình.
    let mut zbase = with(true, false);
    zbase.strokes.clear();
    let plain = render(&mut s, &zbase, 4.4).await?;
    let drawn = render(&mut s, &with(true, false), 4.4).await?;
    let (n, cx, cy) = diff(&plain, &drawn, w);
    println!("  4.4 s, zoom 2× (giữa đoạn zoom): {n} điểm đổi, tâm ({cx:.3}, {cy:.3})");
    let hidden = render(&mut s, &with(false, true), 3.2).await?;
    let plain = render(&mut s, &base, 3.2).await?;
    println!("  nét bị ẩn trong editor, 3.2 s: {} điểm đổi", diff(&plain, &hidden, w).0);
    Ok(())
}
