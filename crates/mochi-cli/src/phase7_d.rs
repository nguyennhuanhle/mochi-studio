//! Phase 7 lượt D (v2): âm thanh và thương hiệu — kiểm thật, in số đo.
//! 1. E11 / A7 "làm sạch giọng (mạnh)": giọng đọc Windows (ra file WAV, không phát loa) trộn ồn hồng
//!    (giống quạt) + tiếng gõ phím tổng hợp. So bản gốc / RNNoise / DPDFNet: ồn còn lại trong khoảng
//!    lặng, độ méo giọng (SNR so với giọng sạch), độ lệch thời gian (tìm độ trễ khớp nhất), tốc độ.

use cap_audio::AudioData;
use std::{path::Path, process::Command, sync::atomic::AtomicBool};

fn ffmpeg(args: &[&str]) -> anyhow::Result<()> {
    let ok = Command::new("ffmpeg").args(["-v", "error", "-y"]).args(args).status()?.success();
    anyhow::ensure!(ok, "ffmpeg {args:?} thất bại");
    Ok(())
}

/// Đọc WAV float 48 kHz mono qua ffmpeg (f32le thô).
fn read_mono(path: &Path) -> anyhow::Result<Vec<f32>> {
    let raw = path.with_extension("f32");
    ffmpeg(&["-i", path.to_str().unwrap(), "-ac", "1", "-ar", "48000", "-f", "f32le", raw.to_str().unwrap()])?;
    let b = std::fs::read(&raw)?;
    std::fs::remove_file(&raw).ok();
    Ok(b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect())
}

fn rms_db(buf: &[f32]) -> f32 {
    let ms = buf.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / buf.len().max(1) as f64;
    if ms <= 1e-12 { -120.0 } else { (10.0 * ms.log10()) as f32 }
}

/// SNR (dB) của `y` so với giọng sạch `s` trên đoạn [a, b) mẫu, với `y` dịch `lag` mẫu; kèm hệ số tỉ lệ
/// tối ưu (bỏ qua chênh âm lượng toàn cục).
fn snr(s: &[f32], y: &[f32], a: usize, b: usize, lag: i64) -> f64 {
    let at = |i: usize| y.get((i as i64 + lag).max(0) as usize).copied().unwrap_or(0.0) as f64;
    let (mut sy, mut yy, mut ss) = (0.0, 0.0, 0.0);
    for i in a..b {
        sy += s[i] as f64 * at(i);
        yy += at(i) * at(i);
        ss += (s[i] as f64).powi(2);
    }
    let g = if yy > 0.0 { sy / yy } else { 0.0 };
    let err: f64 = (a..b).map(|i| (s[i] as f64 - g * at(i)).powi(2)).sum();
    10.0 * (ss / err.max(1e-12)).log10()
}

pub async fn run() -> anyhow::Result<()> {
    let root = std::env::current_dir()?.join("recordings").join("phase7").join("d");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root)?;
    voice(&root)?;
    brand(&root).await?;
    Ok(())
}

fn voice(root: &Path) -> anyhow::Result<()> {
    println!("== E11 / A7 làm sạch giọng (mạnh) — giọng đọc Windows + ồn quạt + gõ phím, không phát loa ==");
    let wav = root.join("speech.wav");
    let script = format!(
        "Add-Type -AssemblyName System.Speech; $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
         $s.SelectVoice('Microsoft Zira Desktop'); $s.SetOutputToWaveFile('{}'); \
         $p = New-Object System.Speech.Synthesis.PromptBuilder; $p.AppendBreak([TimeSpan]::FromMilliseconds(2000)); \
         $p.AppendText('Welcome to Mochi Studio. Today we will record the screen and clean up the voice.'); \
         $p.AppendBreak([TimeSpan]::FromMilliseconds(1500)); $p.AppendText('The fan is loud, and the keyboard is noisy.'); \
         $p.AppendBreak([TimeSpan]::FromMilliseconds(1000)); $s.Speak($p); $s.Dispose()",
        wav.display()
    );
    anyhow::ensure!(Command::new("powershell").args(["-NoProfile", "-Command", &script]).status()?.success(), "TTS lỗi");
    let clean = read_mono(&wav)?;
    for (label, fan, keys) in [("ồn nhẹ", 0.06, 0.25), ("ồn nặng", 0.25, 0.6)] {
        println!("-- {label}: ồn hồng biên độ {fan}, gõ phím {keys} --");
        compare(root, &wav, &clean, fan, keys, label == "ồn nặng")?;
    }
    mixer(root, &clean)
}

/// Qua đúng bộ trộn của preview / xuất: clip bật khử ồn mức mạnh; lần hai lấy từ cache trên đĩa.
fn mixer(root: &Path, clean: &[f32]) -> anyhow::Result<()> {
    use mochi_editor::EditorSession;
    use mochi_preview::OfflineMixer;
    use mochi_project::{AudioFx, Ticks};
    use mochi_timeline::EditOp;
    use std::{collections::HashMap, path::PathBuf, sync::Arc};
    let e = |x: String| anyhow::anyhow!(x);
    println!("-- qua bộ trộn xuất (OfflineMixer), file ồn nặng stereo --");
    let cache = root.join("voice-cache");
    mochi_preview::audiofx::configure_voice(cache.clone(), Arc::new(AtomicBool::new(false)));
    let stereo = root.join("noisy-stereo.wav");
    ffmpeg(&["-i", root.join("noisy.wav").to_str().unwrap(), "-ac", "2", stereo.to_str().unwrap()])?;
    let mut s = EditorSession::create(&root.join("Giong.mochi"), "Giong").map_err(|x| e(x.to_string()))?;
    anyhow::ensure!(s.import(&[stereo]).imported.len() == 1, "import lỗi");
    let media = s.project().media[0].id.clone();
    s.apply(&EditOp::AddClip { media_id: media, track_id: None, start: Ticks::ZERO }).map_err(|x| e(x.to_string()))?;
    let clip = s.project().clips[0].id.clone();
    let paths: HashMap<String, PathBuf> = s.project().media.iter().filter_map(|m| s.media_path(&m.id).map(|p| (m.id.clone(), p))).collect();
    let n = clean.len();
    let render = |p: &mochi_project::Project| -> Vec<f32> {
        let mixer = OfflineMixer::new(Arc::new(p.clone()), &paths);
        let mut buf = vec![0f32; n * 2];
        mixer.fill(Ticks::ZERO, &mut buf);
        buf.chunks_exact(2).map(|c| c[0]).collect()
    };
    for (name, fx) in [
        ("tắt", AudioFx::default()),
        ("chuẩn", AudioFx { denoise: true, ..Default::default() }),
        ("mạnh (lần 1)", AudioFx { denoise: true, denoise_strong: true, ..Default::default() }),
        ("mạnh (cache)", AudioFx { denoise: true, denoise_strong: true, ..Default::default() }),
    ] {
        s.apply(&EditOp::SetAudioFx { clip_id: clip.clone(), fx }).map_err(|x| e(x.to_string()))?;
        let t0 = std::time::Instant::now();
        let y = render(s.project());
        println!(
            "  {name:13} dựng tiếng {:.2} s | ồn khoảng lặng {:6.1} dB | SNR giọng {:5.1} dB",
            t0.elapsed().as_secs_f64(),
            rms_db(&y[14_400..86_400]),
            snr(clean, &y, 96_000, n - 48_000, 0)
        );
    }
    let files: Vec<_> = std::fs::read_dir(&cache)?.flatten().map(|f| (f.file_name(), f.metadata().map(|m| m.len()).unwrap_or(0))).collect();
    println!("  cache: {files:?} (mono 16 bit: {} byte mong đợi)", n * 2);
    Ok(())
}

fn compare(root: &Path, wav: &Path, clean: &[f32], fan: f64, keys: f64, save: bool) -> anyhow::Result<()> {
    let n = clean.len();
    let secs = n as f64 / 48_000.0;
    // Ồn hồng −32 dBFS (quạt) + tiếng gõ phím: xung ngắn 4 ms tắt dần, 7 lần / giây.
    let noisy_wav = root.join("noisy.wav");
    ffmpeg(&[
        "-i", wav.to_str().unwrap(),
        "-f", "lavfi", "-i", &format!("anoisesrc=color=pink:amplitude={fan}:s=48000:d={secs:.3}:seed=7"),
        "-f", "lavfi", "-i", &format!("aevalsrc='{keys}*sin(2*PI*2300*t)*exp(-mod(t,0.143)*900)*lt(mod(t,0.143),0.02)':s=48000:d={secs:.3}"),
        "-filter_complex", "[0]aresample=48000[v];[v][1][2]amix=inputs=3:normalize=0", "-ac", "1", noisy_wav.to_str().unwrap(),
    ])?;
    let noisy = read_mono(&noisy_wav)?;
    let n = n.min(noisy.len());
    let (clean, noisy) = (&clean[..n], &noisy[..n]);

    // Đoạn giọng (theo năng lượng giọng sạch) và đoạn chỉ có ồn (0,3–1,8 s, trước câu đầu).
    let (gap_a, gap_b) = (14_400, 86_400);
    let speech_a = 96_000;
    let speech_b = n - 48_000;

    let t0 = std::time::Instant::now();
    let rn = mochi_preview::audiofx::denoise(&AudioData::from_samples(noisy.to_vec(), 1)).samples().to_vec();
    let t_rn = t0.elapsed().as_secs_f64();
    let stop = AtomicBool::new(false);
    let t0 = std::time::Instant::now();
    let dp = mochi_analysis::voice::clean(noisy, 1, &stop, &AtomicBool::new(false), |_| {})?;
    let t_dp = t0.elapsed().as_secs_f64();
    // Chia đoạn 4 s chạy song song (bản dài dùng đoạn 30 s) — so với bản chạy liền.
    let t0 = std::time::Instant::now();
    let dp4 = mochi_analysis::voice::clean_mono_with(noisy, 4.0, &stop, &AtomicBool::new(false), |_| {})?;
    let t_dp4 = t0.elapsed().as_secs_f64();
    let diff: Vec<f32> = dp.iter().zip(&dp4).map(|(a, b)| a - b).collect();
    println!(
        "  chia đoạn 4 s song song: {t_dp4:.2} s ({:.0}× thời gian thực); khác bản chạy liền {:.1} dB so với giọng (SNR giọng {:.1} dB)",
        secs / t_dp4,
        rms_db(&diff) - rms_db(&dp),
        snr(clean, &dp4, speech_a, speech_b, 0)
    );

    for (name, y) in [("Gốc (có ồn)", noisy), ("RNNoise (chuẩn)", &rn[..]), ("DPDFNet (mạnh)", &dp[..])] {
        let best = (-480i64..=480).step_by(24).max_by(|a, b| snr(clean, y, speech_a, speech_b, *a).total_cmp(&snr(clean, y, speech_a, speech_b, *b))).unwrap();
        println!(
            "  {name:16} ồn trong khoảng lặng {:6.1} dB | SNR giọng {:5.1} dB (lệch 0) | độ trễ khớp nhất {:+.1} ms",
            rms_db(&y[gap_a..gap_b]),
            snr(clean, y, speech_a, speech_b, 0),
            best as f64 / 48.0
        );
    }
    println!("  giọng sạch: {:.1} dB trong đoạn nói; độ dài {secs:.2} s", rms_db(&clean[speech_a..speech_b]));
    println!("  tốc độ: RNNoise {t_rn:.2} s ({:.0}× thời gian thực), DPDFNet {t_dp:.2} s ({:.0}× thời gian thực)", secs / t_rn, secs / t_dp);
    let out = |p: &str, v: &[f32]| -> anyhow::Result<()> {
        let raw = root.join(format!("{p}.f32"));
        std::fs::write(&raw, v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>())?;
        ffmpeg(&["-f", "f32le", "-ar", "48000", "-ac", "1", "-i", raw.to_str().unwrap(), root.join(format!("{p}.wav")).to_str().unwrap()])?;
        std::fs::remove_file(raw).ok();
        Ok(())
    };
    if save {
        out("noisy", noisy)?;
        out("rnnoise", &rn)?;
        out("dpdfnet", &dp)?;
        println!("  file nghe thử: {}", root.display());
    }
    Ok(())
}

async fn brand(root: &Path) -> anyhow::Result<()> {
    use mochi_editor::EditorSession;
    use mochi_project::{BackgroundKind, ClipContent, Corner, ShapeKind, Ticks, Transform, Transition, TransitionKind, Watermark};
    use mochi_timeline::EditOp;
    use std::{collections::HashMap, path::PathBuf, sync::Arc};
    let e = |x: &dyn std::fmt::Display| anyhow::anyhow!(x.to_string());
    println!("== E21 / A11 thương hiệu (bản quay tổng hợp 8 s) ==");
    let arrow = root.join("arrow.png");
    crate::phase7_a::synthetic_arrow(&arrow)?;
    let dir = root.join("Brand.mochi");
    crate::fake_recording::make(&dir, &arrow)?;
    let mut s = EditorSession::open(&dir).map_err(|x| e(&x))?;
    let clip = s.project().clips[0].clone();
    // Logo 200×100: nửa trái đỏ, nửa phải xanh.
    let logo = root.join("logo.png");
    let img = image::RgbaImage::from_fn(200, 100, |x, _| if x < 100 { image::Rgba([230, 40, 60, 255]) } else { image::Rgba([40, 90, 230, 255]) });
    img.save(&logo)?;
    let gpu = mochi_render::GpuContext::new()?;
    let mut renderer = mochi_render::Renderer::new(gpu.clone());
    let (w, h) = (s.project().canvas.width, s.project().canvas.height);
    let paths = |s: &EditorSession| -> HashMap<String, PathBuf> { s.project().media.iter().filter_map(|m| s.media_path(&m.id).map(|p| (m.id.clone(), p))).collect() };
    let mut render = async |s: &EditorSession, secs: f64| -> Vec<u8> {
        let (tex, _) = renderer.render(s.project(), &paths(s), Ticks::from_secs(secs), true).await;
        mochi_render::read_texture_rgba(&gpu, &tex)
    };
    let bbox = |a: &[u8], b: &[u8]| -> Option<(f64, f64, f64, f64)> {
        let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
        for (i, (p, q)) in a.chunks_exact(4).zip(b.chunks_exact(4)).enumerate() {
            if (0..3).map(|c| (p[c] as i32 - q[c] as i32).abs()).sum::<i32>() > 24 {
                let (x, y) = (i as u32 % w, i as u32 / w);
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            }
        }
        (x1 >= x0).then(|| (x0 as f64 / w as f64, y0 as f64 / h as f64, (x1 + 1) as f64 / w as f64, (y1 + 1) as f64 / h as f64))
    };
    let px = |img: &[u8], x: f64, y: f64| {
        let i = (((y * h as f64) as u32).min(h - 1) * w + ((x * w as f64) as u32).min(w - 1)) as usize * 4;
        [img[i], img[i + 1], img[i + 2]]
    };

    println!("-- logo / watermark --");
    let plain = render(&s, 3.0).await;
    s.set_logo(&logo).map_err(|x| e(&x))?;
    let media = s.project().watermark.as_ref().map(|w| w.media_id.clone()).unwrap_or_default();
    let mut top_right = None;
    for corner in [Corner::TopLeft, Corner::TopRight, Corner::BottomLeft, Corner::BottomRight] {
        let wm = Watermark { media_id: media.clone(), corner, size: 0.15, opacity: 1.0, margin: 0.03 };
        s.apply(&EditOp::SetWatermark { watermark: Some(wm) }).map_err(|x| e(&x))?;
        let img = render(&s, 3.0).await;
        match bbox(&plain, &img) {
            Some((x0, y0, x1, y1)) => {
                if corner == Corner::TopRight {
                    top_right = Some((x0, y0, x1, y1));
                }
                println!(
                    "  {corner:?}: vùng đổi x {x0:.3}–{x1:.3}, y {y0:.3}–{y1:.3} (rộng {:.3}, mong đợi 0,150; cao/rộng {:.2}, mong đợi 0,50); màu trái {:?}, phải {:?}",
                    x1 - x0,
                    (y1 - y0) * h as f64 / ((x1 - x0) * w as f64),
                    px(&img, x0 + (x1 - x0) * 0.25, (y0 + y1) / 2.0),
                    px(&img, x0 + (x1 - x0) * 0.75, (y0 + y1) / 2.0)
                )
            }
            None => println!("  {corner:?}: KHÔNG THẤY LOGO"),
        }
    }
    let wm = |opacity: f64| Watermark { media_id: media.clone(), corner: Corner::TopRight, size: 0.15, opacity, margin: 0.03 };
    s.apply(&EditOp::SetWatermark { watermark: Some(wm(0.3)) }).map_err(|x| e(&x))?;
    let faint = render(&s, 3.0).await;
    s.apply(&EditOp::SetWatermark { watermark: Some(wm(1.0)) }).map_err(|x| e(&x))?;
    let full = render(&s, 3.0).await;
    if let Some((x0, y0, x1, y1)) = top_right {
        let (x, y) = (x0 + (x1 - x0) * 0.25, (y0 + y1) / 2.0);
        let d = |a: &[u8]| {
            let (p, q) = (px(a, x, y), px(&plain, x, y));
            (0..3).map(|c| (p[c] as i32 - q[c] as i32).abs()).sum::<i32>() as f64
        };
        println!("  độ mờ 0,3 / 1,0: chênh so với không logo {:.0} / {:.0} → tỉ lệ {:.2} (mong đợi ~0,3)", d(&faint), d(&full), d(&faint) / d(&full).max(1.0));
    }
    let used = s.project().media.len();
    s.remove_media(&media, true).map_err(|x| e(&x))?;
    println!("  xóa ảnh logo khỏi media: watermark = {:?}, media {used} → {}", s.project().watermark.as_ref().map(|w| &w.media_id), s.project().media.len());

    println!("-- nền gradient động --");
    let ClipContent::Recording { fx } = &clip.content else { anyhow::bail!("không phải clip quay") };
    let corner_diff = |a: &[u8], b: &[u8]| -> usize {
        a.chunks_exact(4)
            .zip(b.chunks_exact(4))
            .enumerate()
            .filter(|(i, _)| (*i as u32 % w) < w / 20 && (*i as u32 / w) < h / 20)
            .filter(|(_, (p, q))| (0..3).map(|c| (p[c] as i32 - q[c] as i32).abs()).sum::<i32>() > 6)
            .count()
    };
    for (name, kind, brand) in [
        ("gradient thường", BackgroundKind::Gradient, false),
        ("gradient động (mẫu 0)", BackgroundKind::Animated, false),
        ("gradient động màu thương hiệu", BackgroundKind::Animated, true),
    ] {
        let mut f = fx.clone();
        f.background.kind = kind;
        f.background.animated_brand = brand;
        f.background.color = "#E2557B".into();
        f.background.color2 = "#1D1B26".into();
        f.zoom.segments.clear();
        s.apply(&EditOp::SetRecordingFx { clip_id: clip.id.clone(), fx: f }).map_err(|x| e(&x))?;
        let a = render(&s, 1.0).await;
        let b = render(&s, 3.0).await;
        let n = (w * h / 40) as usize;
        let avg = a.chunks_exact(4).take(n).fold([0u64; 3], |mut acc, p| {
            (0..3).for_each(|c| acc[c] += p[c] as u64);
            acc
        });
        println!(
            "  {name:30}: điểm ảnh nền (góc 5 %) đổi giữa 1 s và 3 s = {}; màu trung bình dải trên = ({}, {}, {})",
            corner_diff(&a, &b),
            avg[0] / n as u64,
            avg[1] / n as u64,
            avg[2] / n as u64
        );
    }

    println!("-- nhạc nền thư viện lặp cho vừa video --");
    let rec_media = clip.media_id.clone().unwrap();
    for k in 1..4 {
        s.apply(&EditOp::AddClip { media_id: rec_media.clone(), track_id: Some(clip.track_id.clone()), start: Ticks::from_secs(8.0 * k as f64) }).map_err(|x| e(&x))?;
    }
    let lib = std::env::current_dir()?.join("apps/desktop/src-tauri/resources/music/bright.ogg");
    s.add_music(&lib, "Nhạc nền").map_err(|x| e(&x))?;
    let video_end = mochi_timeline::timeline_duration(s.project());
    let music_track = s.project().tracks.iter().find(|t| t.name == "Nhạc nền").cloned().unwrap();
    let chain = |s: &EditorSession| {
        let mut v: Vec<_> = s.project().clips.iter().filter(|c| c.track_id == music_track.id).map(|c| (c.start.secs(), c.end().secs(), c.fade_out.secs())).collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v.iter().map(|(a, b, f)| format!("{a:.2}–{b:.2} (mờ {f:.1} s)")).collect::<Vec<_>>()
    };
    println!("  video {:.1} s; track \"{}\" ducking {} {:.0} dB; clip: {:?}", video_end.secs(), music_track.name, music_track.duck, music_track.volume_db, chain(&s));
    let mixer = mochi_preview::OfflineMixer::new(Arc::new(s.project().clone()), &paths(&s));
    let n = (video_end.secs() * 48_000.0) as usize;
    let mut buf = vec![0f32; n * 2];
    mixer.fill(Ticks::ZERO, &mut buf);
    let win = |t: f64| rms_db(&buf[((t * 48_000.0) as usize * 2)..(((t + 0.05) * 48_000.0) as usize * 2).min(buf.len())]);
    let seam = s.project().clips.iter().filter(|c| c.track_id == music_track.id).map(|c| c.end().secs()).fold(f64::MAX, f64::min);
    let k = (seam * 48_000.0).round() as usize;
    // Bản sao thứ hai phải phát lại đúng từng mẫu của bản đầu (lặp liền, không hụt / lệch).
    let diff = (0..48_000).map(|i| (buf[(k + i) * 2] - buf[i * 2]).abs()).fold(0f32, f32::max);
    let tail = rms_db(&buf[(k - 480) * 2..k * 2]);
    let head = rms_db(&buf[k * 2..(k + 480) * 2]);
    println!("  chỗ nối {seam:.4} s (file giải mã 19,2000 s): 10 ms trước / sau {tail:.1} / {head:.1} dB; 1 s sau chỗ nối khác 1 s đầu bản 1 tối đa {diff:.5}");
    println!("  độ to 28,0 s / 31,0 s / 31,9 s (mờ dần cuối): {:.1} / {:.1} / {:.1} dB", win(28.0), win(31.0), win(31.9));
    s.apply(&EditOp::AddClip { media_id: rec_media.clone(), track_id: Some(clip.track_id.clone()), start: Ticks::from_secs(32.0) }).map_err(|x| e(&x))?;
    let first = s.project().clips.iter().filter(|c| c.track_id == music_track.id).min_by_key(|c| c.start).unwrap().id.clone();
    s.apply(&EditOp::LoopToFill { clip_id: first }).map_err(|x| e(&x))?;
    println!("  video dài thêm → 40 s, bấm lại \"lặp cho vừa video\": {:?}", chain(&s));

    println!("-- mẫu intro (một bước hoàn tác) --");
    let before = (s.project().clips.len(), mochi_timeline::timeline_duration(s.project()).secs());
    let secs = Ticks::from_secs;
    let tr = |kind, d: f64| Some(Transition { kind, duration: secs(d) });
    let text = |t: &str, size: f64| ClipContent::Text { text: t.into(), font: "Segoe UI".into(), size_px: size, color: "#FFFFFF".into(), background: None };
    let at = |y: f64| Some(Transform { x: 0.5, y, scale: 1.0, opacity: 1.0, rotation: 0.0 });
    let intro = EditOp::Batch {
        ops: vec![
            EditOp::InsertGap { at: Ticks::ZERO, duration: secs(4.0) },
            EditOp::AddOverlay {
                content: ClipContent::Shape { shape: ShapeKind::Rectangle, x0: 0.0, y0: 0.0, x1: 1.0, y1: 1.0, stroke: "#E2557B".into(), stroke_width: 0.0, fill: Some("#E2557B".into()) },
                start: Ticks::ZERO,
                duration: secs(4.0),
                track_id: None,
                transition_in: None,
                transition_out: tr(TransitionKind::Fade, 0.5),
                transform: None,
                keyframes: None,
            },
            EditOp::AddOverlay { content: text("Mochi Studio", 96.0), start: secs(0.3), duration: secs(3.4), track_id: None, transition_in: tr(TransitionKind::SlideUp, 0.6), transition_out: tr(TransitionKind::Fade, 0.4), transform: at(0.45), keyframes: None },
            EditOp::AddOverlay { content: text("Hướng dẫn nhanh", 48.0), start: secs(0.8), duration: secs(2.9), track_id: None, transition_in: tr(TransitionKind::Fade, 0.6), transition_out: tr(TransitionKind::Fade, 0.4), transform: at(0.6), keyframes: None },
        ],
    };
    s.apply(&intro).map_err(|x| e(&x))?;
    let mid = (s.project().clips.len(), mochi_timeline::timeline_duration(s.project()).secs());
    let img = render(&s, 2.0).await;
    let bg = px(&img, 0.1, 0.5);
    s.undo().map_err(|x| e(&x))?;
    let after = (s.project().clips.len(), mochi_timeline::timeline_duration(s.project()).secs());
    println!(
        "  trước: {} clip, {:.1} s → chèn intro: {} clip, {:.1} s (màu nền lúc 2 s: {bg:?}, mong đợi E2557B = [226, 85, 123]) → hoàn tác một lần: {} clip, {:.1} s",
        before.0, before.1, mid.0, mid.1, after.0, after.1
    );
    let bad = EditOp::Batch { ops: vec![EditOp::InsertGap { at: Ticks::ZERO, duration: secs(4.0) }, EditOp::LoopToFill { clip_id: "khong-co".into() }] };
    println!("  batch có bước lỗi → {:?}; timeline vẫn {:.1} s", s.apply(&bad).err().map(|x| x.to_string()), mochi_timeline::timeline_duration(s.project()).secs());
    Ok(())
}
