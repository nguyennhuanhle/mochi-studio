//! Phase 7 lượt A (v2): kiểm thật trên dữ liệu tổng hợp, in số đo để người xem tự đánh giá.
//! - E04 giữ cao độ: âm 440 Hz từng đợt, clip 2× / 0,5×; đo tần số và thời điểm đợt âm sau bộ trộn
//!   (đúng `OfflineMixer` mà preview / xuất dùng).
//! - X09 chương: marker → văn bản YouTube + chương trong MP4 (đọc lại bằng ffprobe).
//! - X10 WebP / AVIF động: xuất thật qua tiến trình con như app, so dung lượng với GIF.
//! - E20 con trỏ / webcam / zoom: bản quay TỔNG HỢP, render bằng renderer của app.

use mochi_editor::EditorSession;
use mochi_preview::OfflineMixer;
use mochi_project::Ticks;
use mochi_timeline::EditOp;
use std::{collections::HashMap, path::PathBuf, process::Command, sync::Arc, time::Instant};

fn ffmpeg(args: &[&str]) -> anyhow::Result<()> {
    let ok = Command::new("ffmpeg").args(["-v", "error", "-y"]).args(args).status()?.success();
    anyhow::ensure!(ok, "ffmpeg {args:?} thất bại");
    Ok(())
}

fn e(err: impl std::fmt::Display) -> anyhow::Error {
    anyhow::anyhow!(err.to_string())
}

/// Tần số trội (Hz) của kênh trái trong `buf` (stereo xen kẽ) theo số lần cắt qua 0 đi lên.
fn freq(buf: &[f32]) -> f64 {
    let l: Vec<f32> = buf.iter().step_by(2).copied().collect();
    let ups = l.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
    ups as f64 / (l.len() as f64 / OfflineMixer::RATE as f64)
}

/// Thời điểm (giây, tính từ đầu `buf`) các đợt âm bắt đầu: RMS mỗi 5 ms vượt ngưỡng sau một khoảng lặng.
fn onsets(buf: &[f32]) -> Vec<f64> {
    let block = (OfflineMixer::RATE as usize / 200) * 2;
    let mut out = vec![];
    let mut quiet = true;
    for (i, b) in buf.chunks(block).enumerate() {
        let rms = (b.iter().map(|v| v * v).sum::<f32>() / b.len() as f32).sqrt();
        if quiet && rms > 0.05 {
            out.push(i as f64 * 0.005);
            quiet = false;
        } else if rms < 0.01 {
            quiet = true;
        }
    }
    out
}

pub async fn run() -> anyhow::Result<()> {
    let root = std::env::current_dir()?.join("recordings").join("phase7").join("a");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root)?;
    pitch(&root)?;
    export(&root)?;
    cursor_camera(&root).await?;
    Ok(())
}

/// Mũi tên con trỏ tổng hợp 32×32 (đen viền trắng) — không cần ảnh từ bản quay thật.
pub(crate) fn synthetic_arrow(path: &std::path::Path) -> anyhow::Result<()> {
    let mut img = image::RgbaImage::new(32, 32);
    for y in 0..32u32 {
        for x in 0..32u32 {
            // Tam giác vuông đỉnh (0,0): trong nếu x <= y/1.6 và y < 28.
            let inside = (x as f64) <= y as f64 / 1.6 && y < 28;
            let edge = inside && ((x as f64) >= y as f64 / 1.6 - 1.5 || x == 0 || y >= 26);
            if inside {
                img.put_pixel(x, y, if edge { image::Rgba([255, 255, 255, 255]) } else { image::Rgba([0, 0, 0, 255]) });
            }
        }
    }
    img.save(path)?;
    Ok(())
}

/// Số điểm ảnh khác nhau (tổng chênh RGB > 24).
pub(crate) fn changed(a: &[u8], b: &[u8]) -> usize {
    a.chunks_exact(4).zip(b.chunks_exact(4)).filter(|(p, q)| (0..3).map(|c| (p[c] as i32 - q[c] as i32).abs()).sum::<i32>() > 24).count()
}

/// Tâm vùng KHÔNG bị spotlight làm tối (= vị trí con trỏ trên khung), tỉ lệ 0–1.
fn lit_center(plain: &[u8], spot: &[u8], w: u32, h: u32) -> (f64, f64) {
    let (mut sx, mut sy, mut n) = (0f64, 0f64, 0f64);
    for (i, (p, q)) in plain.chunks_exact(4).zip(spot.chunks_exact(4)).enumerate() {
        let lp: i32 = p[..3].iter().map(|v| *v as i32).sum();
        let lq: i32 = q[..3].iter().map(|v| *v as i32).sum();
        if lp > 60 && (lp - lq).abs() < 24 {
            sx += (i as u32 % w) as f64;
            sy += (i as u32 / w) as f64;
            n += 1.0;
        }
    }
    (sx / n.max(1.0) / w as f64, sy / n.max(1.0) / h as f64)
}

async fn cursor_camera(root: &std::path::Path) -> anyhow::Result<()> {
    use mochi_project::{ClipContent, RecordingFx, ZoomSegment, ZoomTarget};
    println!("== E20 con trỏ / webcam / zoom (bản quay tổng hợp 8 s) ==");
    let arrow = root.join("arrow.png");
    synthetic_arrow(&arrow)?;
    let dir = root.join("Rec.mochi");
    let rec = crate::fake_recording::make(&dir, &arrow)?;

    // Bỏ qua click lẻ: click ở 2,0 + 2,4 s (cùng chỗ) và 6,0 s (chỗ khác, đơn lẻ).
    let all = mochi_project::autozoom::generate_with(&rec, false).map_err(e)?;
    let filtered = mochi_project::autozoom::generate_with(&rec, true).map_err(e)?;
    let fmt = |v: &[ZoomSegment]| v.iter().map(|z| format!("{:.1}–{:.1}s", z.start.secs(), z.end.secs())).collect::<Vec<_>>().join(", ");
    println!("  zoom tự động: bình thường {} vùng [{}]; bỏ qua click lẻ {} vùng [{}]", all.len(), fmt(&all), filtered.len(), fmt(&filtered));

    let mut s = EditorSession::open(&dir).map_err(e)?;
    let clip = s.project().clips[0].clone();
    let ClipContent::Recording { fx } = &clip.content else { anyhow::bail!("không phải clip quay") };
    let paths: HashMap<String, PathBuf> = s.project().media.iter().filter_map(|m| s.media_path(&m.id).map(|p| (m.id.clone(), p))).collect();
    let gpu = mochi_render::GpuContext::new()?;
    let mut renderer = mochi_render::Renderer::new(gpu.clone());
    let (w, h) = (s.project().canvas.width, s.project().canvas.height);
    let base = {
        let mut f: RecordingFx = fx.clone();
        f.cursor.hide_when_idle = false;
        f.zoom.segments.clear();
        f
    };
    let mut render = async |s: &mut EditorSession, f: &RecordingFx, secs: f64| -> anyhow::Result<Vec<u8>> {
        s.apply(&EditOp::SetRecordingFx { clip_id: clip.id.clone(), fx: f.clone() }).map_err(e)?;
        let (tex, _) = renderer.render(s.project(), &paths, Ticks::from_secs(secs), true).await;
        Ok(mochi_render::read_texture_rgba(&gpu, &tex))
    };

    // Quay về vị trí đầu: vị trí con trỏ (qua spotlight) ở đầu và cuối clip.
    let end = clip.duration().secs() - 0.05;
    for back in [false, true] {
        let mut f = base.clone();
        f.cursor.return_to_start = back;
        let mut pos = vec![];
        for t in [0.05, end] {
            let plain = render(&mut s, &f, t).await?;
            let mut g = f.clone();
            g.cursor.spotlight.enabled = true;
            g.cursor.spotlight.dim = 0.85;
            g.cursor.spotlight.size = 8.0;
            let spot = render(&mut s, &g, t).await?;
            pos.push(lit_center(&plain, &spot, w, h));
        }
        let d = ((pos[0].0 - pos[1].0).powi(2) + (pos[0].1 - pos[1].1).powi(2)).sqrt();
        println!(
            "  quay về vị trí đầu = {back:<5}: con trỏ lúc {:.2} s ở ({:.3}, {:.3}), lúc {end:.2} s ở ({:.3}, {:.3}) → lệch {d:.3}",
            0.05, pos[0].0, pos[0].1, pos[1].0, pos[1].1
        );
    }

    // Nghiêng: khác biệt khi con trỏ đang di chuyển (0,9 s), không đổi khi đứng yên (3,0 s).
    let mut tilt = base.clone();
    tilt.cursor.tilt = true;
    for t in [0.9, 3.0] {
        let a = render(&mut s, &base, t).await?;
        let b = render(&mut s, &tilt, t).await?;
        println!("  nghiêng con trỏ lúc {t} s ({}): điểm ảnh đổi = {}", if t < 1.8 { "đang di chuyển" } else { "đứng yên" }, changed(&a, &b));
    }

    // Webcam khi zoom: vùng zoom 2–4 s; so cỡ 70 % (mặc định cũ) với 100 % và 40 %.
    let mut zoomed = base.clone();
    zoomed.zoom.segments = vec![ZoomSegment {
        id: "z".into(),
        start: Ticks::from_secs(2.0),
        end: Ticks::from_secs(4.0),
        amount: 2.0,
        target: ZoomTarget::Follow,
        auto: false,
    }];
    for t in [3.0, 6.0] {
        let mut a = zoomed.clone();
        a.camera.zoom_scale = 70.0;
        let ref70 = render(&mut s, &a, t).await?;
        for scale in [100.0, 40.0] {
            let mut b = zoomed.clone();
            b.camera.zoom_scale = scale;
            let img = render(&mut s, &b, t).await?;
            println!("  webcam {scale:.0} % so với 70 % lúc {t} s ({}): điểm ảnh đổi = {}", if t < 4.0 { "đang zoom" } else { "không zoom" }, changed(&ref70, &img));
        }
    }
    Ok(())
}

fn ffprobe(args: &[&str], file: &std::path::Path) -> String {
    Command::new("ffprobe")
        .args(["-v", "error"])
        .args(args)
        .arg(file)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

fn export(root: &std::path::Path) -> anyhow::Result<()> {
    use crate::export_cmd;
    use mochi_export::{ExportFormat, ExportQuality, chapters};
    println!("== X09 chương từ marker ==");
    let src = root.join("testsrc.mp4");
    ffmpeg(&["-f", "lavfi", "-i", "testsrc2=size=640x360:rate=30:duration=12", "-pix_fmt", "yuv420p", src.to_str().unwrap()])?;
    let dir = root.join("Chapters.mochi");
    let mut s = EditorSession::create(&dir, "Chapters").map_err(e)?;
    anyhow::ensure!(s.import(&[src.clone()]).imported.len() == 1, "import lỗi");
    let media = s.project().media[0].id.clone();
    s.apply(&EditOp::AddClip { media_id: media, track_id: None, start: Ticks::ZERO }).map_err(e)?;
    for (at, label) in [(0.2, "Mở đầu"), (4.0, "Phần 1: cài đặt"), (8.0, "Phần 2")] {
        s.apply(&EditOp::AddMarker { at: Ticks::from_secs(at), label: label.into() }).map_err(e)?;
    }
    s.save(false).map_err(e)?;
    drop(s);
    let (project, paths) = export_cmd::load(&dir)?;
    let range = mochi_project::TimeRange { start: Ticks::ZERO, end: Ticks::from_secs(12.0) };
    let list = chapters::from_markers(&project, range, "Intro");
    println!("  văn bản YouTube:
{}", list.text.lines().map(|l| format!("    {l}")).collect::<Vec<_>>().join("
"));
    println!("  cảnh báo YouTube: {:?}", list.warnings);
    let mut st = export_cmd::settings(&root.join("chapters.mp4"));
    st.short_side = 360;
    st.subtitles = false;
    st.chapters = true;
    st.chapter_intro = "Intro".into();
    let run = export_cmd::export(&project, &paths, &st, &[], |_| false);
    anyhow::ensure!(run.result.is_ok(), "xuất MP4 lỗi: {:?}", run.result.err().map(|e| export_cmd::err(&e)));
    let ch = ffprobe(&["-show_entries", "chapter=start_time,end_time:chapter_tags=title", "-of", "csv=p=0"], &root.join("chapters.mp4"));
    println!("  chương trong MP4 (ffprobe: bắt đầu, kết thúc, tên):");
    for l in ch.lines() {
        println!("    {l}");
    }

    println!("== X10 WebP / AVIF động (so với GIF), 4 s, 360p, 15 fps ==");
    for (fmt, ext) in [(ExportFormat::Gif, "gif"), (ExportFormat::Webp, "webp"), (ExportFormat::Avif, "avif")] {
        let out = root.join(format!("anim.{ext}"));
        let mut st = export_cmd::settings(&out);
        st.format = fmt;
        st.short_side = 360;
        st.fps = 15;
        st.quality = ExportQuality::High;
        st.subtitles = false;
        st.range = export_cmd::range(0.0, 4.0);
        let run = export_cmd::export(&project, &paths, &st, &[], |_| false);
        match run.result {
            Ok(_) => {
                let bytes = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
                let codec = ffprobe(&["-select_streams", "v:0", "-show_entries", "stream=codec_name,width,height", "-of", "csv=p=0"], &out);
                println!("  {ext:<5}: {:>8.1} KB, {:.1} s, ffprobe: {codec}", bytes as f64 / 1024.0, run.wall);
            }
            Err(err) => println!("  {ext:<5}: LỖI {}", export_cmd::err(&err)),
        }
    }
    // WebP giữ nền trong suốt: project chỉ có một dòng chữ (không có lớp nền).
    let dir = root.join("Alpha.mochi");
    let mut s = EditorSession::create(&dir, "Alpha").map_err(e)?;
    s.apply(&EditOp::AddOverlay {
        content: mochi_project::ClipContent::Text {
            text: "Mochi".into(),
            font: String::new(),
            size_px: 120.0,
            color: "#FFD54A".into(),
            background: None,
        },
        start: Ticks::ZERO,
        duration: Ticks::from_secs(2.0),
        track_id: None,
        transition_in: None,
        transition_out: None,
        transform: None,
        keyframes: None,
    })
    .map_err(e)?;
    s.save(false).map_err(e)?;
    drop(s);
    let (project, paths) = export_cmd::load(&dir)?;
    let out = root.join("alpha.webp");
    let mut st = export_cmd::settings(&out);
    st.format = ExportFormat::Webp;
    st.short_side = 360;
    st.fps = 10;
    st.subtitles = false;
    let run = export_cmd::export(&project, &paths, &st, &[], |_| false);
    println!("  alpha.webp (chỉ có chữ, nền trống): {}", if run.result.is_ok() { "xuất xong — đọc điểm ảnh bằng scripts kiểm" } else { "LỖI" });
    Ok(())
}

fn pitch(root: &std::path::Path) -> anyhow::Result<()> {
    println!("== E04 giữ cao độ khi đổi tốc độ ==");
    // 12 s: đợt 440 Hz dài 0,6 s ở giây 2, 4, 6, 8, 10 của media.
    let tone = root.join("tone.wav");
    ffmpeg(&[
        "-f", "lavfi", "-i",
        "aevalsrc='if(between(mod(t,2),0,0.6)*gte(t,2),0.5*sin(2*PI*440*t),0)':s=48000:d=12",
        "-ac", "2", tone.to_str().unwrap(),
    ])?;
    let dir = root.join("Pitch.mochi");
    let mut s = EditorSession::create(&dir, "Pitch").map_err(e)?;
    anyhow::ensure!(s.import(&[tone.clone()]).imported.len() == 1, "import lỗi");
    let media = s.project().media[0].id.clone();
    s.apply(&EditOp::AddClip { media_id: media, track_id: None, start: Ticks::ZERO }).map_err(e)?;
    let clip = s.project().clips[0].id.clone();
    let paths: HashMap<String, PathBuf> =
        s.project().media.iter().filter_map(|m| s.media_path(&m.id).map(|p| (m.id.clone(), p))).collect();

    for speed in [2.0, 0.5, 1.0] {
        s.apply(&EditOp::SetClipSpeed { clip_id: clip.clone(), speed }).map_err(e)?;
        for keep in [true, false] {
            s.apply(&EditOp::SetClipAudio {
                clip_id: clip.clone(),
                volume_db: None,
                fade_in: None,
                fade_out: None,
                muted: None,
                keep_pitch: Some(keep),
            })
            .map_err(e)?;
            let p = s.project().clone();
            let len = p.clips[0].duration().secs();
            let t0 = Instant::now();
            let mixer = OfflineMixer::new(Arc::new(p), &paths);
            let prep = t0.elapsed().as_secs_f64();
            let mut buf = vec![0f32; (len * OfflineMixer::RATE as f64) as usize * 2];
            mixer.fill(Ticks::ZERO, &mut buf);
            // Tần số đo trong đợt âm đầu tiên (bỏ 20 % hai mép).
            let on = onsets(&buf);
            let f = on.first().map(|&t| {
                let burst = 0.6 / speed;
                let a = ((t + burst * 0.2) * OfflineMixer::RATE as f64) as usize * 2;
                let b = ((t + burst * 0.8) * OfflineMixer::RATE as f64) as usize * 2;
                freq(&buf[a..b.min(buf.len())])
            });
            let expect: Vec<String> = [2.0, 4.0, 6.0, 8.0, 10.0].iter().map(|t| format!("{:.2}", t / speed)).collect();
            println!(
                "  tốc độ {speed}× giữ cao độ = {keep:<5}: clip {len:.2} s, tần số {} Hz, đợt âm bắt đầu ở {:?} s (mong đợi {:?}), chuẩn bị {prep:.2} s",
                f.map(|f| format!("{f:.0}")).unwrap_or("—".into()),
                on.iter().map(|t| format!("{t:.2}")).collect::<Vec<_>>(),
                expect,
            );
        }
    }
    Ok(())
}
