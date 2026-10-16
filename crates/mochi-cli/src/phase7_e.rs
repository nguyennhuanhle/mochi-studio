//! Phase 7 lượt E (v2): E19 tìm thông tin nhạy cảm — kiểm thật, in số đo.
//! Project tổng hợp: nền sáng + các dòng chữ do chính renderer vẽ (Segoe UI, cỡ chữ giao diện), một dòng
//! email + số điện thoại **cuộn** từ dưới lên, các dòng khóa API / số thẻ / từ khóa đứng yên, một dòng
//! bình thường (không được báo). Quét như app (dựng khung → OCR → tìm → nối), áp vùng che (một op `batch`,
//! vùng che có keyframe), dựng lại và đọc lại: chữ nhạy cảm không còn đọc được.
//! Model: thư mục `MOCHI_OCR_DIR` hoặc thư mục models của app (`%APPDATA%\studio.mochi.desktop\models`).

use mochi_analysis::redact::{self, Options, RedactTrack};
use mochi_editor::EditorSession;
use mochi_project::{ClipContent, Keyframe, ShapeKind, Ticks, Transform};
use mochi_timeline::EditOp;
use std::{collections::HashMap, path::PathBuf, sync::atomic::AtomicBool};

fn e(x: impl std::fmt::Display) -> anyhow::Error {
    anyhow::anyhow!(x.to_string())
}

fn models_dir() -> PathBuf {
    std::env::var_os("MOCHI_OCR_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("studio.mochi.desktop").join("models"))
}

/// Như `RedactDialog.applyAll` bên UI: vùng ở khung đầu + keyframe dời tâm / đổi cỡ.
pub fn blur_ops(tracks: &[RedactTrack]) -> Vec<EditOp> {
    tracks
        .iter()
        .map(|r| {
            let [x0, y0, x1, y1] = r.samples[0].1;
            let (w0, h0) = ((x1 - x0).max(0.002) as f64, (y1 - y0).max(0.002) as f64);
            let (cx0, cy0) = (((x0 + x1) / 2.0) as f64, ((y0 + y1) / 2.0) as f64);
            let moved = r.samples.iter().any(|(_, [a, b, c, d])| (((a + c) / 2.0) as f64 - cx0).abs() > 0.002 || (((b + d) / 2.0) as f64 - cy0).abs() > 0.002);
            let keyframes = moved.then(|| {
                r.samples
                    .iter()
                    .map(|(t, [a, b, c, d])| Keyframe {
                        at: Ticks::from_secs((t - r.start).max(0.0)),
                        x: 0.5 + ((a + c) / 2.0) as f64 - cx0,
                        y: 0.5 + ((b + d) / 2.0) as f64 - cy0,
                        scale: (((c - a) as f64) / w0).max(((d - b) as f64) / h0),
                        rotation: 0.0,
                        opacity: 1.0,
                        easing: mochi_project::Easing::Linear,
                    })
                    .collect()
            });
            EditOp::AddOverlay {
                content: ClipContent::Blur { x: x0 as f64, y: y0 as f64, width: w0, height: h0, pixelate: true, strength: 0.3 },
                start: Ticks::from_secs(r.start),
                duration: Ticks::from_secs((r.end - r.start).max(0.1)),
                track_id: None,
                transition_in: None,
                transition_out: None,
                transform: None,
                keyframes,
            }
        })
        .collect()
}

pub async fn run() -> anyhow::Result<()> {
    let root = std::env::current_dir()?.join("recordings").join("phase7").join("e");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root)?;
    let dir = models_dir();
    let m = mochi_models::get("ocr-vi").unwrap();
    let (det, rec) = (mochi_models::file_path(&dir, &m.files[0]), mochi_models::file_path(&dir, &m.files[1]));
    anyhow::ensure!(det.is_file() && rec.is_file(), "thiếu model OCR ở {} (đặt MOCHI_OCR_DIR)", dir.display());
    mochi_models::verify(&dir, m).map_err(e)?;
    println!("== E19 tìm thông tin nhạy cảm (model ở {}) ==", dir.display());
    let mut ocr = mochi_analysis::ocr::Ocr::open(&det, &rec)?;

    let mut s = EditorSession::create(&root.join("Redact.mochi"), "Redact").map_err(e)?;
    let secs = Ticks::from_secs;
    let at = |y: f64| Transform { x: 0.5, y, scale: 1.0, opacity: 1.0, rotation: 0.0 };
    let text = |t: &str, size: f64| ClipContent::Text { text: t.into(), font: "Segoe UI".into(), size_px: size, color: "#1E1E24".into(), background: None };
    let add = |s: &mut EditorSession, content: ClipContent, tf: Option<Transform>, keyframes: Option<Vec<Keyframe>>| {
        s.apply(&EditOp::AddOverlay { content, start: Ticks::ZERO, duration: secs(6.0), track_id: None, transition_in: None, transition_out: None, transform: tf, keyframes }).map_err(e)
    };
    add(&mut s, ClipContent::Shape { shape: ShapeKind::Rectangle, x0: 0.0, y0: 0.0, x1: 1.0, y1: 1.0, stroke: "#FAFAFC".into(), stroke_width: 0.0, fill: Some("#FAFAFC".into()) }, None, None)?;
    // Dòng cuộn: y 0,85 → 0,15 trong 1–5 s (như cuộn trang).
    let kf = |t: f64, y: f64| Keyframe { at: secs(t), x: 0.5, y, scale: 1.0, rotation: 0.0, opacity: 1.0, easing: mochi_project::Easing::Linear };
    add(&mut s, text("Liên hệ: nguyen.van.a@congty.vn hoặc 0912 345 678", 26.0), None, Some(vec![kf(1.0, 0.85), kf(5.0, 0.15)]))?;
    add(&mut s, text("OPENAI_API_KEY=sk-proj-Ab3dEf9GhIjKlMnOpQrSt", 24.0), Some(at(0.32)), None)?;
    add(&mut s, text("Thẻ tín dụng: 4111 1111 1111 1111, hết hạn 09/28", 24.0), Some(at(0.44)), None)?;
    add(&mut s, text("Dự án Bánh Mì Đặc Biệt — tài liệu nội bộ", 24.0), Some(at(0.56)), None)?;
    add(&mut s, text("Phiên bản 2.0.1 phát hành năm 2026, giá 150.000đ", 24.0), Some(at(0.68)), None)?;
    let paths: HashMap<String, PathBuf> = HashMap::new();
    let gpu = mochi_render::GpuContext::new()?;
    let mut renderer = mochi_render::Renderer::new(gpu.clone());
    let (w, h) = (s.project().canvas.width, s.project().canvas.height);
    let total = mochi_timeline::timeline_duration(s.project()).secs();

    // Một khung: các dòng đọc được (cho thấy chất lượng đọc tiếng Việt).
    let (tex, _) = renderer.render(s.project(), &paths, secs(0.5), true).await;
    let rgba = mochi_render::read_texture_rgba(&gpu, &tex);
    image::RgbaImage::from_raw(w, h, rgba.clone()).unwrap().save(root.join("frame.png"))?;
    let t0 = std::time::Instant::now();
    let lines = ocr.read(&rgba, w, h)?;
    println!("-- OCR một khung {w}×{h}: {} dòng, {:.0} ms --", lines.len(), t0.elapsed().as_secs_f64() * 1000.0);
    for l in &lines {
        println!("  [{:.3} {:.3}] {}", l.rect[0], l.rect[1], l.text);
    }

    // Quét cả timeline như app.
    let project = s.project().clone();
    let opt = Options::all(vec!["bánh mì".into()]);
    let t0 = std::time::Instant::now();
    let (tracks, stats) = {
        let rt = tokio::runtime::Handle::current();
        let mut frame = |t: f64| {
            let (tex, _) = tokio::task::block_in_place(|| rt.block_on(renderer.render(&project, &paths, secs(t), true)));
            Some((mochi_render::read_texture_rgba(&gpu, &tex), w, h))
        };
        redact::scan(total, 0.5, &mut frame, &mut ocr, &opt, &AtomicBool::new(false), &AtomicBool::new(false), |_| {})?
    };
    println!(
        "-- quét {total:.1} s mỗi 0,5 s: {} khung, OCR {} khung (còn lại dùng lại), {} dòng, {:.1} s --",
        stats.frames,
        stats.ocr_frames,
        stats.lines,
        t0.elapsed().as_secs_f64()
    );
    for r in &tracks {
        let (a, b) = (r.samples.first().unwrap(), r.samples.last().unwrap());
        println!(
            "  {:?} {} | {:.2}–{:.2} s | {} mẫu | y {:.3} → {:.3}",
            r.kind,
            r.masked,
            r.start,
            r.end,
            r.samples.len(),
            (a.1[1] + a.1[3]) / 2.0,
            (b.1[1] + b.1[3]) / 2.0
        );
    }

    // Áp dụng (một bước hoàn tác) rồi đọc lại.
    let n0 = s.project().clips.len();
    s.apply(&EditOp::Batch { ops: blur_ops(&tracks) }).map_err(e)?;
    println!("-- áp {} vùng che: {} → {} clip --", tracks.len(), n0, s.project().clips.len());
    // Lộ = còn đọc ra đúng giá trị thật (chữ đã làm mờ có thể bị đọc thành chuỗi rác giống token — không tính).
    let secrets = ["nguyen.van.a@congty.vn", "0912345678", "sk-proj", "4111111111111111", "bánh mì"];
    let mut left = 0;
    for t in [0.5, 1.5, 2.0, 2.5, 3.0, 3.5, 4.0, 4.5, 5.0, 5.5] {
        let (tex, _) = renderer.render(s.project(), &paths, secs(t), true).await;
        let rgba = mochi_render::read_texture_rgba(&gpu, &tex);
        if t == 3.0 {
            image::RgbaImage::from_raw(w, h, rgba.clone()).unwrap().save(root.join("blurred.png"))?;
        }
        let lines = ocr.read(&rgba, w, h)?;
        let all: String = lines.iter().map(|l| l.text.to_lowercase().replace(' ', "")).collect::<Vec<_>>().join("|");
        let leaked: Vec<&str> = secrets.iter().copied().filter(|s| all.contains(&s.replace(' ', ""))).collect();
        let hits = redact::find_hits(&lines, &opt);
        left += leaked.len();
        println!("  sau khi che, {t} s: giá trị thật còn đọc được {leaked:?}; chuỗi khác bị báo {}", hits.len());
    }
    s.undo().map_err(e)?;
    // Giữ project (chưa che) cho bài tự chụp v2e.
    s.save(false).map_err(e)?;
    println!("  Ctrl+Z một lần → {} clip; tổng còn sót sau khi che: {left}", s.project().clips.len());
    println!("  ảnh: {}", root.display());
    Ok(())
}
