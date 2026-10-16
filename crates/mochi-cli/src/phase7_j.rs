//! Phase 7 lượt J (v2): AI trên transcript — kiểm thật, in số đo.
//! 1. E25 tách người nói: hội thoại bằng giọng đọc Windows (ra file WAV, không phát loa) — 2 người (David /
//!    Zira) và 3 người (+ Hazel) nói xen kẽ; một người (chỉ David) → không gắn nhãn. In nhãn từng dòng so với
//!    người nói thật. Model CAM++: `MOCHI_SPK_MODEL` (đường dẫn file .onnx).
//! 2. E26 (nếu có `MOCHI_LLM_MODEL` + mochi-llm.exe): gợi ý tiêu đề / chương / tóm tắt từ transcript tổng hợp.

use std::{path::Path, process::Command, sync::atomic::AtomicBool};

fn ffmpeg(args: &[&str]) -> anyhow::Result<()> {
    let ok = Command::new("ffmpeg").args(["-v", "error", "-y"]).args(args).status()?.success();
    anyhow::ensure!(ok, "ffmpeg {args:?} thất bại");
    Ok(())
}

/// Một câu bằng giọng `voice` → 16 kHz mono.
fn say(root: &Path, voice: &str, text: &str, n: usize) -> anyhow::Result<Vec<f32>> {
    let wav = root.join(format!("line-{n}.wav"));
    let script = format!(
        "Add-Type -AssemblyName System.Speech; $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; $s.SelectVoice('{voice}'); $s.SetOutputToWaveFile('{}'); $s.Speak('{}'); $s.Dispose()",
        wav.display(),
        text.replace('\'', "''")
    );
    anyhow::ensure!(Command::new("powershell").args(["-NoProfile", "-Command", &script]).status()?.success(), "TTS lỗi");
    let raw = wav.with_extension("f32");
    ffmpeg(&["-i", wav.to_str().unwrap(), "-ac", "1", "-ar", "16000", "-f", "f32le", raw.to_str().unwrap()])?;
    let b = std::fs::read(&raw)?;
    let _ = std::fs::remove_file(&raw);
    let _ = std::fs::remove_file(&wav);
    Ok(b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect())
}

const LINES: [&str; 8] = [
    "Welcome back to the weekly product meeting.",
    "Thanks. Let us start with the new recording features.",
    "The editor now cuts silences and filler words automatically.",
    "That sounds great. How long does the analysis take on a laptop?",
    "About ten seconds for a five minute video, all on the device.",
    "And the captions can show who is speaking in each line.",
    "Exactly, and you can rename each speaker in the captions dialog.",
    "Perfect. Let us ship it in the next release.",
];

fn dialogue(root: &Path, voices: &[&str]) -> anyhow::Result<(Vec<f32>, Vec<(f64, f64)>, Vec<usize>)> {
    let mut pcm = vec![0f32; 8_000];
    let mut lines = vec![];
    let mut who = vec![];
    for (i, text) in LINES.iter().enumerate() {
        let v = i % voices.len();
        let s = say(root, voices[v], text, i)?;
        let a = pcm.len() as f64 / 16_000.0;
        pcm.extend_from_slice(&s);
        lines.push((a, pcm.len() as f64 / 16_000.0));
        who.push(v);
        pcm.extend(std::iter::repeat_n(0.0, 6_400));
    }
    Ok((pcm, lines, who))
}

pub async fn run() -> anyhow::Result<()> {
    let root = std::env::current_dir()?.join("recordings").join("phase7").join("j");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root)?;
    // Project hội thoại 2 người (David / Zira) + phụ đề khớp từng câu — cho bài tự chụp v2j.
    {
        let (pcm, lines, _) = dialogue(&root, &["Microsoft David Desktop", "Microsoft Zira Desktop"])?;
        let raw = root.join("talk.f32");
        std::fs::write(&raw, pcm.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>())?;
        let wav = root.join("talk.wav");
        ffmpeg(&["-f", "f32le", "-ar", "16000", "-ac", "1", "-i", raw.to_str().unwrap(), "-ar", "48000", "-ac", "2", wav.to_str().unwrap()])?;
        let _ = std::fs::remove_file(&raw);
        let mut s = mochi_editor::EditorSession::create(&root.join("Talk.mochi"), "Talk").map_err(|e| anyhow::anyhow!(e.to_string()))?;
        anyhow::ensure!(s.import(&[wav]).imported.len() == 1, "import lỗi");
        let media = s.project().media[0].id.clone();
        s.apply(&mochi_timeline::EditOp::AddClip { media_id: media, track_id: None, start: mochi_project::Ticks::ZERO }).map_err(|e| anyhow::anyhow!(e.to_string()))?;
        let caps = lines
            .iter()
            .enumerate()
            .map(|(i, (a, b))| mochi_project::Caption { id: format!("c{i}"), start: mochi_project::Ticks::from_secs(*a), end: mochi_project::Ticks::from_secs(*b), text: LINES[i].into(), words: vec![], speaker: None })
            .collect();
        s.apply(&mochi_timeline::EditOp::SetCaptions { captions: caps }).map_err(|e| anyhow::anyhow!(e.to_string()))?;
        s.save(false).map_err(|e| anyhow::anyhow!(e.to_string()))?;
        println!("== project hội thoại cho bài tự chụp: {} ==", root.join("Talk.mochi").display());
    }
    if let Some(model) = std::env::var_os("MOCHI_SPK_MODEL") {
        println!("== E25 tách người nói (giọng đọc Windows, không phát loa) ==");
        let model = std::path::PathBuf::from(model);
        for voices in [&["Microsoft David Desktop", "Microsoft Zira Desktop"][..], &["Microsoft David Desktop", "Microsoft Zira Desktop", "Microsoft Hazel Desktop"][..], &["Microsoft David Desktop"][..]] {
            let (pcm, lines, who) = dialogue(&root, voices)?;
            let t0 = std::time::Instant::now();
            for th in [0.5f32, 0.6] {
                let labels = mochi_analysis::speakers::label_lines(&pcm, &lines, &model, th, &AtomicBool::new(false), |_| {})?;
                // Đúng nếu cùng người thật ↔ cùng nhãn (không cần trùng số).
                let mut ok = 0;
                for i in 0..who.len() {
                    for j in 0..who.len() {
                        if i < j && ((who[i] == who[j]) == (labels[i] == labels[j])) {
                            ok += 1;
                        }
                    }
                }
                let pairs = who.len() * (who.len() - 1) / 2;
                println!(
                    "  {} người, ngưỡng {th}: nhãn {:?} (thật {:?}) — cặp đúng {ok}/{pairs}; {:.1} s",
                    voices.len(),
                    labels.iter().map(|l| l.map_or("-".to_string(), |x| (x + 1).to_string())).collect::<Vec<_>>(),
                    who.iter().map(|w| w + 1).collect::<Vec<_>>(),
                    t0.elapsed().as_secs_f64()
                );
            }
        }
    }
    if let (Some(model), Some(helper)) = (std::env::var_os("MOCHI_LLM_MODEL"), std::env::var_os("MOCHI_LLM_HELPER")) {
        println!("== E26 gợi ý tiêu đề / chương / tóm tắt (transcript tổng hợp ~3 phút, 4 chủ đề) ==");
        let script: [(f64, &str); 16] = [
            (0.0, "Xin chào, hôm nay mình hướng dẫn quay màn hình bằng Mochi Studio."),
            (6.0, "Video gồm bốn phần: cài đặt quay, quay thử, chỉnh sửa và xuất video."),
            (14.0, "Đầu tiên, mở trang Quay mới và chọn màn hình hoặc một cửa sổ."),
            (24.0, "Bạn có thể bật webcam, chọn micro và bật âm thanh hệ thống."),
            (36.0, "Nên chọn 60 khung hình mỗi giây nếu quay thao tác chuột nhanh."),
            (48.0, "Bây giờ bấm Bắt đầu quay, chờ đếm ngược ba giây."),
            (58.0, "Trong lúc quay, phím F9 để tạm dừng và F10 để dừng hẳn."),
            (72.0, "Quay xong, trình chỉnh sửa tự mở với hiệu ứng nền và zoom tự động."),
            (86.0, "Ở phần chỉnh sửa, bạn cắt các đoạn thừa bằng nút Tìm đoạn thừa."),
            (100.0, "Có thể thêm chữ, mũi tên và làm mờ thông tin nhạy cảm."),
            (114.0, "Phụ đề được tạo tự động ngay trên máy, không gửi lên mạng."),
            (128.0, "Cuối cùng là xuất video, bấm nút Xuất ở góc trên bên phải."),
            (140.0, "Chọn MP4 cho YouTube, hoặc GIF nếu muốn gửi nhanh qua chat."),
            (152.0, "Bạn cũng có thể ghi chương từ marker vào file MP4."),
            (166.0, "Vậy là xong, cảm ơn các bạn đã theo dõi."),
            (172.0, "Hẹn gặp lại ở video tiếp theo."),
        ];
        let caps: Vec<mochi_project::Caption> = script
            .iter()
            .enumerate()
            .map(|(i, (t, text))| mochi_project::Caption {
                id: format!("c{i}"),
                start: mochi_project::Ticks::from_secs(*t),
                end: mochi_project::Ticks::from_secs(t + 5.0),
                text: text.to_string(),
                words: vec![],
                speaker: None,
            })
            .collect();
        let r = mochi_analysis::llm::suggest(Path::new(&helper), Path::new(&model), &caps, true, 178.0, &AtomicBool::new(false), |_| {})?;
        println!("  {:.1} s, {} token đầu vào", r.seconds, r.prompt_tokens);
        println!("  tiêu đề: {:?}", r.titles);
        for c in &r.chapters {
            println!("  chương {:>5.0} s: {}", c.at, c.title);
        }
        println!("  tóm tắt: {}", r.summary);
    }
    Ok(())
}
