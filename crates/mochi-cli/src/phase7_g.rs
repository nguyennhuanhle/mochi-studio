//! Phase 7 lượt G (v2): renderer — kiểm thật, in số đo, trên bản quay tổng hợp 8 s (testsrc2 + webcam
//! SMPTE bars + con trỏ dựng sẵn; không quay màn hình / webcam thật).
//! 1. E27 dải kiểu: khối 3–5 s nền màu xanh, đệm 25, không bo góc, chuyển 0,4 s → màu góc khung và mép
//!    trái nội dung theo thời gian (đổi dần trong đoạn chuyển, giữ nguyên ngoài khối).
//! 2. E24 webcam thông minh: phân tích thật (webcam là dải màu → không được báo có mặt), rồi đặt dữ liệu
//!    tổng hợp để kiểm phần dựng hình: khung bám mặt (vùng webcam đổi theo thời gian), tự ẩn khi im lặng,
//!    né con trỏ (webcam sang góc trái trong đoạn né).

use mochi_editor::EditorSession;
use mochi_project::{BackgroundKind, ClipContent, Corner, CornerRange, FramePoint, RecordingFx, StyleBlock, Ticks, TimeRange};
use mochi_timeline::EditOp;
use std::{collections::HashMap, path::PathBuf, sync::atomic::AtomicBool};

fn e(x: impl std::fmt::Display) -> anyhow::Error {
    anyhow::anyhow!(x.to_string())
}

pub async fn run() -> anyhow::Result<()> {
    let root = std::env::current_dir()?.join("recordings").join("phase7").join("g");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root)?;
    let arrow = root.join("arrow.png");
    crate::phase7_a::synthetic_arrow(&arrow)?;
    let dir = root.join("Style.mochi");
    let rec = crate::fake_recording::make(&dir, &arrow)?;
    let mut s = EditorSession::open(&dir).map_err(e)?;
    let clip = s.project().clips[0].clone();
    let ClipContent::Recording { fx } = &clip.content else { anyhow::bail!("không phải clip quay") };
    let mut base: RecordingFx = fx.clone();
    base.zoom.segments.clear();
    base.cursor.hide_when_idle = false;
    let paths: HashMap<String, PathBuf> = s.project().media.iter().filter_map(|m| s.media_path(&m.id).map(|p| (m.id.clone(), p))).collect();
    let gpu = mochi_render::GpuContext::new()?;
    let mut renderer = mochi_render::Renderer::new(gpu.clone());
    let (w, h) = (s.project().canvas.width, s.project().canvas.height);
    let mut render = async |s: &mut EditorSession, f: &RecordingFx, secs: f64| -> anyhow::Result<Vec<u8>> {
        s.apply(&EditOp::SetRecordingFx { clip_id: clip.id.clone(), fx: f.clone() }).map_err(e)?;
        let (tex, _) = renderer.render(s.project(), &paths, Ticks::from_secs(secs), true).await;
        Ok(mochi_render::read_texture_rgba(&gpu, &tex))
    };
    let px = |img: &[u8], x: u32, y: u32| {
        let i = ((y * w + x) * 4) as usize;
        [img[i], img[i + 1], img[i + 2]]
    };
    // Mép trái nội dung: điểm đầu tiên trên hàng giữa có màu khác hẳn màu nền ở mép.
    let content_left = |img: &[u8]| {
        let y = h / 2;
        let b = px(img, 2, y);
        (0..w / 2).find(|&x| px(img, x, y).iter().zip(b).map(|(p, q)| (*p as i32 - q as i32).abs()).sum::<i32>() > 60).unwrap_or(0)
    };

    println!("== E27 dải kiểu: khối 3–5 s (màu #2F9E6B, đệm 25, bo 0, chuyển 0,4 s) ==");
    let mut styled = base.clone();
    let mut bg = base.background.clone();
    bg.kind = BackgroundKind::Color;
    bg.color = "#2F9E6B".into();
    bg.padding = 25.0;
    bg.rounding = 0.0;
    styled.styles = vec![StyleBlock { id: "s1".into(), start: Ticks::from_secs(3.0), end: Ticks::from_secs(5.0), background: bg, cursor_size: Some(200.0), cursor_hidden: false, transition: 0.4 }];
    for t in [2.0, 2.95, 3.1, 3.2, 3.3, 3.5, 4.0, 4.65, 4.8, 4.95, 5.5] {
        let img = render(&mut s, &styled, t).await?;
        println!("  {t:>4.2} s: màu góc {:?} | mép trái nội dung x = {}", px(&img, 4, 4), content_left(&img));
    }
    let b = render(&mut s, &styled, 1.0).await?;
    let c = render(&mut s, &base, 1.0).await?;
    let same = b.iter().zip(&c).filter(|(p, q)| p != q).count();
    println!("  ngoài khối (1 s) so với không có dải kiểu: {same} điểm ảnh khác (mong đợi 0)");

    println!("== E24 webcam thông minh ==");
    let d = mochi_analysis::smart_camera::analyze(&rec, Corner::BottomRight, base.camera.size, &AtomicBool::new(false), &AtomicBool::new(false), |_| {})?;
    println!(
        "  phân tích thật: có webcam {}, có mic {}; thấy mặt {}/{} mẫu (webcam là dải màu → 0); {} đoạn nói; né con trỏ {:?}",
        d.has_camera,
        d.has_mic,
        d.faces_seen.0,
        d.faces_seen.1,
        d.speech.len(),
        d.avoid.iter().map(|(a, b, c)| format!("{a:.1}–{b:.1} → {c:?}")).collect::<Vec<_>>()
    );
    // Vùng webcam = chỗ khác nhau khi bật / tắt webcam.
    let mut off = base.clone();
    off.camera.visible = false;
    let bbox = |a: &[u8], b: &[u8]| {
        let (mut x0, mut y0, mut x1, mut y1, mut n) = (u32::MAX, u32::MAX, 0, 0, 0);
        for (i, (p, q)) in a.chunks_exact(4).zip(b.chunks_exact(4)).enumerate() {
            if (0..3).map(|k| (p[k] as i32 - q[k] as i32).abs()).sum::<i32>() > 30 {
                let (x, y) = (i as u32 % w, i as u32 / w);
                (x0, y0, x1, y1, n) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y), n + 1);
            }
        }
        if n == 0 { "không thấy".to_string() } else { format!("x {:.2}–{:.2}, y {:.2}–{:.2} ({n} điểm)", x0 as f64 / w as f64, x1 as f64 / w as f64, y0 as f64 / h as f64, y1 as f64 / h as f64) }
    };
    let no_cam1 = render(&mut s, &off, 1.0).await?;
    let no_cam5 = render(&mut s, &off, 5.0).await?;
    let plain1 = render(&mut s, &base, 1.0).await?;
    println!("  webcam thường lúc 1 s: {}", bbox(&plain1, &no_cam1));

    // Khung bám mặt (dữ liệu tổng hợp): tâm (0,2; 0,3) cỡ 0,5 lúc 0 s → (0,8; 0,7) lúc 8 s.
    let mut framed = base.clone();
    framed.camera.smart.analyzed = true;
    framed.camera.smart.frame_face = true;
    framed.camera.smart.framing = vec![FramePoint { t: 0.0, x: 0.2, y: 0.3, size: 0.5 }, FramePoint { t: 8.0, x: 0.8, y: 0.7, size: 0.5 }];
    let f1 = render(&mut s, &framed, 1.0).await?;
    let f5 = render(&mut s, &framed, 5.0).await?;
    let p5 = render(&mut s, &base, 5.0).await?;
    let diff = |a: &[u8], b: &[u8]| a.chunks_exact(4).zip(b.chunks_exact(4)).filter(|(p, q)| (0..3).map(|k| (p[k] as i32 - q[k] as i32).abs()).sum::<i32>() > 30).count();
    println!(
        "  khung bám mặt: so với webcam thường — 1 s: {} điểm khác, 5 s: {} điểm khác; khung 1 s so với 5 s: {} điểm khác (khung trượt theo mặt); vùng webcam vẫn ở {}",
        diff(&f1, &plain1),
        diff(&f5, &p5),
        diff(&f1, &f5),
        bbox(&f5, &no_cam5)
    );

    // Tự ẩn khi im lặng: có tiếng nói 0–2 s, ngưỡng 3 s → ẩn 2–8 s.
    let mut quiet = base.clone();
    quiet.camera.smart.analyzed = true;
    quiet.camera.smart.hide_when_silent = true;
    quiet.camera.smart.silence_secs = 3.0;
    quiet.camera.smart.speech = vec![TimeRange { start: Ticks::ZERO, end: Ticks::from_secs(2.0) }];
    let q1 = render(&mut s, &quiet, 1.0).await?;
    let q5 = render(&mut s, &quiet, 5.0).await?;
    println!("  tự ẩn khi im lặng (nói 0–2 s, ngưỡng 3 s): 1 s webcam {}; 5 s webcam {}", bbox(&q1, &no_cam1), bbox(&q5, &no_cam5));

    // Né con trỏ: đoạn 2–6 s webcam sang góc dưới trái.
    let mut avoid = base.clone();
    avoid.camera.smart.analyzed = true;
    avoid.camera.smart.avoid_cursor = true;
    avoid.camera.smart.avoid = vec![CornerRange { start: Ticks::from_secs(2.0), end: Ticks::from_secs(6.0), corner: Corner::BottomLeft }];
    let v1 = render(&mut s, &avoid, 1.0).await?;
    let v2 = render(&mut s, &avoid, 2.15).await?;
    let no_cam2 = render(&mut s, &off, 2.15).await?;
    let v4 = render(&mut s, &avoid, 4.0).await?;
    let no_cam4 = render(&mut s, &off, 4.0).await?;
    println!("  né con trỏ (2–6 s → dưới trái): 1 s {}; 2,15 s (đang trượt) {}; 4 s {}", bbox(&v1, &no_cam1), bbox(&v2, &no_cam2), bbox(&v4, &no_cam4));
    s.apply(&EditOp::SetRecordingFx { clip_id: clip.id.clone(), fx: framed.clone() }).map_err(e)?;
    s.save(false).map_err(e)?;
    Ok(())
}
