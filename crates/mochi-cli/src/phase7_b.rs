//! Phase 7 lượt B (v2): "sửa bằng chữ" — kiểm thật, in số đo.
//! 1. Giọng đọc Windows (ra file WAV, không phát loa) gồm 3 câu xen khoảng nghỉ 0,4 / 2,5 / 3 s và một
//!    tiếng "um": Silero VAD → khoảng lặng ≥ 1 s; Whisper tiny giữ từ đệm → từ đệm; áp `editRanges` →
//!    độ dài timeline, phụ đề dời theo.
//! 2. Bản quay tổng hợp: màn hình đứng yên 0–5 s, đổi hình 5–6 s, đứng yên 6–9 s; chuột chỉ động 0–1 s;
//!    gõ 12 phím lúc 6,2–8,6 s → mong đợi: đứng yên ~1,5–5 s, gõ phím ~6,2–8,7 s (E18).

use mochi_editor::EditorSession;
use mochi_project::{Ticks, TimeRange};
use mochi_timeline::EditOp;
use std::{
    collections::HashMap,
    path::PathBuf,
    process::Command,
    sync::{Arc, atomic::AtomicBool},
};

fn e(err: impl std::fmt::Display) -> anyhow::Error {
    anyhow::anyhow!(err.to_string())
}

fn ffmpeg(args: &[&str]) -> anyhow::Result<()> {
    let ok = Command::new("ffmpeg").args(["-v", "error", "-y"]).args(args).status()?.success();
    anyhow::ensure!(ok, "ffmpeg {args:?} thất bại");
    Ok(())
}

fn fmt(v: &[(f64, f64)]) -> String {
    v.iter().map(|(a, b)| format!("{a:.2}–{b:.2}")).collect::<Vec<_>>().join(", ")
}

pub async fn run() -> anyhow::Result<()> {
    let root = std::env::current_dir()?.join("recordings").join("phase7").join("b");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root)?;
    speech(&root).await?;
    screen(&root)?;
    Ok(())
}

async fn speech(root: &std::path::Path) -> anyhow::Result<()> {
    println!("== E17 khoảng lặng + từ đệm (giọng đọc Windows, không phát loa) ==");
    let wav = root.join("speech.wav");
    let parts = [
        ("Welcome to Mochi Studio.", 400),
        ("Um,", 2500),
        ("press F nine to start recording.", 3000),
        ("When you stop, the editor opens.", 0),
    ];
    let prompt: String = parts
        .iter()
        .map(|(s, ms)| format!("$p.AppendText('{s}'); $p.AppendBreak([TimeSpan]::FromMilliseconds({ms}));"))
        .collect();
    let script = format!(
        "Add-Type -AssemblyName System.Speech; $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
         $s.SelectVoice('Microsoft Zira Desktop'); $s.SetOutputToWaveFile('{}'); \
         $p = New-Object System.Speech.Synthesis.PromptBuilder; $p.AppendBreak([TimeSpan]::FromMilliseconds(1500)); {prompt} $s.Speak($p); $s.Dispose()",
        wav.display()
    );
    anyhow::ensure!(Command::new("powershell").args(["-NoProfile", "-Command", &script]).status()?.success(), "TTS lỗi");
    let stereo = root.join("speech48.wav");
    ffmpeg(&["-i", wav.to_str().unwrap(), "-ac", "2", "-ar", "48000", stereo.to_str().unwrap()])?;

    let dir = root.join("Speech.mochi");
    let mut s = EditorSession::create(&dir, "Speech").map_err(e)?;
    anyhow::ensure!(s.import(&[stereo.clone()]).imported.len() == 1, "import lỗi");
    let media = s.project().media[0].id.clone();
    s.apply(&EditOp::AddClip { media_id: media, track_id: None, start: Ticks::ZERO }).map_err(e)?;
    let paths: HashMap<String, PathBuf> = s.project().media.iter().filter_map(|m| s.media_path(&m.id).map(|p| (m.id.clone(), p))).collect();
    let total = s.project().clips[0].duration().secs();

    // Như app: trộn timeline → 16 kHz → Silero VAD.
    let mixer = mochi_preview::OfflineMixer::new(Arc::new(s.project().clone()), &paths);
    let n = (total * 48000.0) as usize;
    let mut pcm48 = vec![0f32; n * 2];
    mixer.fill(Ticks::ZERO, &mut pcm48);
    let pcm16 = mochi_captions::to_16k_mono(&pcm48);
    let hold = Arc::new(AtomicBool::new(false));
    let t0 = std::time::Instant::now();
    let probs = mochi_analysis::vad::speech_probs(&pcm16, &AtomicBool::new(false), &hold, |_| {})?;
    let speech = mochi_analysis::vad::speech_segments(&probs, 0.3);
    println!("  độ dài {total:.2} s; VAD {:.2} s cho {} khối; đoạn có tiếng nói: {}", t0.elapsed().as_secs_f64(), probs.len(), fmt(&speech));
    let sil = mochi_analysis::silences(&speech, total, 1.0, 0.2);
    println!("  khoảng lặng ≥ 1 s (chừa 0,2 s): {}", fmt(&sil.iter().map(|x| (x.start.secs(), x.end.secs())).collect::<Vec<_>>()));

    // Whisper tiny (đã tải ở v1) với lời nhắc giữ từ đệm.
    let appdata = std::env::var("APPDATA")?;
    let mdir = std::path::Path::new(&appdata).join("studio.mochi.desktop").join("models");
    let m = mochi_captions::model("tiny").unwrap();
    let mut caps = vec![];
    if mochi_captions::is_installed(&mdir, m) {
        mochi_captions::verify(&mdir, m).map_err(e)?;
        for keep in [false, true] {
            let c = mochi_captions::transcribe(&mochi_captions::model_path(&mdir, m), &pcm16, Some("en"), keep, Ticks::ZERO, Arc::new(AtomicBool::new(false)), hold.clone(), |_| {})
                .map_err(e)?;
            let mut c = c;
            // Như app: căn mốc chữ theo VAD ngay sau khi phiên âm.
            mochi_analysis::align::align(&mut c, &speech);
            println!(
                "  Whisper (giữ từ đệm = {keep}): {}",
                c.iter().flat_map(|c| c.words.iter()).map(|w| format!("{}@{:.2}[p {:.2}]", w.text, w.start.secs(), w.p.unwrap_or(0.0))).collect::<Vec<_>>().join(" ")
            );
            if keep {
                caps = c;
            }
        }
    } else {
        println!("  (chưa có model Whisper tiny — bỏ qua phần từ đệm)");
    }
    let fillers = mochi_analysis::fillers::find(&caps, &speech);
    println!(
        "  từ đệm: {}",
        fillers.iter().map(|f| format!("\"{}\" {:.2}–{:.2} {:?}{}", f.label, f.start.secs(), f.end.secs(), f.kind, if f.checked { " (chọn sẵn)" } else { "" })).collect::<Vec<_>>().join("; ")
    );

    // Áp: cắt mọi khoảng lặng + từ đệm chọn sẵn, một bước hoàn tác.
    if !caps.is_empty() {
        s.apply(&EditOp::SetCaptions { captions: caps }).map_err(e)?;
    }
    let cuts: Vec<TimeRange> = sil.iter().chain(fillers.iter().filter(|f| f.checked)).map(|x| TimeRange { start: x.start, end: x.end }).collect();
    let before_caps: Vec<String> = s.project().captions.iter().map(|c| format!("{:.2} {}", c.start.secs(), c.text)).collect();
    s.apply(&EditOp::EditRanges { cuts: cuts.clone(), speed_ranges: vec![], speed: 1.0 }).map_err(e)?;
    let after = mochi_timeline::timeline_duration(s.project()).secs();
    println!("  áp {} đoạn cắt: timeline {total:.2} s → {after:.2} s (cắt {:.2} s)", cuts.len(), cuts.iter().map(|c| (c.end - c.start).secs()).sum::<f64>());
    println!("  phụ đề trước: {before_caps:?}");
    println!("  phụ đề sau:   {:?}", s.project().captions.iter().map(|c| format!("{:.2} {}", c.start.secs(), c.text)).collect::<Vec<_>>());
    s.undo().map_err(e)?;
    println!("  hoàn tác một bước → timeline {:.2} s", mochi_timeline::timeline_duration(s.project()).secs());
    // Lưu (có phụ đề, chưa cắt) cho bài tự chụp giao diện v2b.
    s.save(false).map_err(e)?;
    Ok(())
}

fn screen(root: &std::path::Path) -> anyhow::Result<()> {
    println!("== E18 đoạn đứng yên / gõ phím (bản quay tổng hợp 9 s) ==");
    let arrow = root.join("arrow.png");
    image::RgbaImage::from_pixel(16, 16, image::Rgba([0, 0, 0, 255])).save(&arrow)?;
    let dir = root.join("Screen.mochi");
    let rec = crate::fake_recording::make(&dir, &arrow)?;
    let seg = rec.join("content/segments/segment-0");
    // Hình: đứng yên 0–5 s, đổi 5–6 s, đứng yên 6–9 s; keyframe mỗi 1 s.
    ffmpeg(&[
        "-f", "lavfi", "-i", "color=c=0x334455:size=1920x1080:rate=30:duration=5",
        "-f", "lavfi", "-i", "testsrc2=size=1920x1080:rate=30:duration=1",
        "-f", "lavfi", "-i", "color=c=0x556677:size=1920x1080:rate=30:duration=3",
        "-filter_complex", "[0][1][2]concat=n=3:v=1:a=0", "-g", "30", "-pix_fmt", "yuv420p",
        seg.join("display.mp4").to_str().unwrap(),
    ])?;
    // Chuột chỉ di chuyển 0–1 s; gõ 12 phím lúc 6,2–8,6 s.
    let moves: Vec<_> = (0..=10).map(|i| serde_json::json!({"active_modifiers": [], "cursor_id": "0", "time_ms": i as f64 * 100.0, "x": 0.2 + i as f64 * 0.02, "y": 0.3})).collect();
    std::fs::write(seg.join("cursor.json"), serde_json::to_vec(&serde_json::json!({"clicks": [], "moves": moves}))?)?;
    let keys: Vec<_> = (0..12)
        .flat_map(|i| {
            let t = 6200.0 + i as f64 * 220.0;
            [serde_json::json!({"key": "a", "keyCode": "KeyA", "timeMs": t, "down": true}), serde_json::json!({"key": "a", "keyCode": "KeyA", "timeMs": t + 60.0, "down": false})]
        })
        .collect();
    std::fs::write(seg.join("keyboard.json"), serde_json::to_vec(&serde_json::json!({"presses": keys}))?)?;
    let meta_path = rec.join("recording-meta.json");
    let mut meta: serde_json::Value = serde_json::from_slice(&std::fs::read(&meta_path)?)?;
    meta["segments"][0]["keyboard"] = "content/segments/segment-0/keyboard.json".into();
    std::fs::write(&meta_path, serde_json::to_vec_pretty(&meta)?)?;

    let a = mochi_analysis::activity::analyze(&rec, &AtomicBool::new(false))?;
    println!("  có dữ liệu phím: {}; đang thao tác: {}", a.has_keys, fmt(&a.busy));
    println!("  màn hình đứng yên (giữa keyframe): {}", fmt(&a.still));
    println!("  gõ phím: {}", fmt(&a.typing));
    let quiet = mochi_analysis::activity::subtract(&a.still, &a.busy);
    let sugg = mochi_analysis::speedups(&a.typing, &quiet, &[], 2.0);
    println!(
        "  đề xuất tăng tốc: {}",
        sugg.iter().map(|x| format!("{:?} {:.2}–{:.2}{}", x.kind, x.start.secs(), x.end.secs(), if x.checked { " (chọn sẵn)" } else { "" })).collect::<Vec<_>>().join("; ")
    );
    Ok(())
}
