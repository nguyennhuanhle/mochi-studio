//! Phase 7 lượt K (v2): bộ đệm phát lại (R18) — quay CỬA SỔ THỬ của chính kịch bản (tiến trình PowerShell
//! riêng đổi màu theo thời gian: đỏ = 2 × số giây, không quay màn hình của người dùng, không thu tiếng),
//! lưu 30 giây gần nhất rồi đo màu khung đầu / cuối của project để biết bản lưu chứa đoạn nào. In số đo.
//! Mọi thứ tạo ra bị xóa sau khi đo.

use mochi_editor::EditorSession;
use mochi_project::{Ticks, sidecar::RecordingSidecar};
use mochi_recorder::{
    CaptureTarget, KeystrokeMode, RecorderError, RecorderEvent, RecorderService, RecordingConfig, RecordingQuality,
    BUFFER_DIR,
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_CLOSE},
    },
    core::w,
};

/// Cửa sổ thử đổi màu: đỏ = min(255, 2 × giây kể từ lúc mở), xanh lá = 255 − đỏ.
fn spawn_clock_window() -> anyhow::Result<(isize, std::process::Child)> {
    let script = "Add-Type -AssemblyName System.Windows.Forms; $f = New-Object System.Windows.Forms.Form; \
        $f.Text = 'Mochi replay test'; $f.FormBorderStyle = 'None'; $f.TopMost = $true; $f.StartPosition = 'Manual'; \
        $f.Location = New-Object System.Drawing.Point(0, 0); $f.Size = New-Object System.Drawing.Size(160, 120); \
        $sw = [System.Diagnostics.Stopwatch]::StartNew(); $t = New-Object System.Windows.Forms.Timer; $t.Interval = 50; \
        $t.Add_Tick({ $r = [Math]::Min(255, [int][Math]::Floor($sw.Elapsed.TotalSeconds * 2)); \
        $f.BackColor = [System.Drawing.Color]::FromArgb($r, 255 - $r, 60) }); $t.Start(); \
        [System.Windows.Forms.Application]::Run($f)";
    let child = Command::new("powershell").args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", script]).spawn()?;
    for _ in 0..100 {
        std::thread::sleep(Duration::from_millis(100));
        if let Ok(h) = unsafe { FindWindowW(None, w!("Mochi replay test")) }
            && !h.0.is_null()
        {
            return Ok((h.0 as isize, child));
        }
    }
    anyhow::bail!("không thấy cửa sổ thử")
}

fn segment_dirs(project: &Path) -> usize {
    walk(project).iter().filter(|p| p.is_dir() && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("segment-"))).count()
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                out.extend(walk(&p));
            }
            out.push(p);
        }
    }
    out
}

fn dir_bytes(dir: &Path) -> u64 {
    walk(dir).iter().filter_map(|p| p.metadata().ok()).filter(|m| m.is_file()).map(|m| m.len()).sum()
}

async fn replay(root: &Path) -> anyhow::Result<()> {
    let (hwnd, mut child) = spawn_clock_window()?;
    let service = RecorderService::new();
    let r = replay_inner(root, hwnd, &service).await;
    if r.is_err() {
        let _ = service.cancel().await;
    }
    unsafe {
        let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
    std::thread::sleep(Duration::from_millis(500));
    let _ = child.kill();
    r
}

async fn replay_inner(root: &Path, hwnd: isize, service: &RecorderService) -> anyhow::Result<()> {
    let opened = Instant::now();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let mut events = service.subscribe();
    let config = RecordingConfig {
        target: CaptureTarget::Window { id: (hwnd as u64).to_string() },
        mic: None,
        camera: None,
        system_audio: false,
        fps: 30,
        quality: RecordingQuality::Standard,
        countdown_secs: 3,
        keystrokes: KeystrokeMode::Off,
        output_root: root.to_path_buf(),
        cursor_highlight: Default::default(),
        frame: false,
        app_audio_only: false,
        auto_stop_minutes: 5,
        idle_pause_minutes: 0,
        target_project: None,
        replay_buffer_secs: 30,
    };
    println!("== R18 bộ đệm 30 s, quay cửa sổ thử 75 s (cuộn segment mỗi 20 s) ==");
    service.start(config, "Replay".into()).await.map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let buf = root.join(BUFFER_DIR);
    let t0 = Instant::now();
    let mut next = 5.0;
    while t0.elapsed() < Duration::from_secs(75) {
        match tokio::time::timeout(Duration::from_millis(200), events.recv()).await {
            Ok(Ok(RecorderEvent::Stats { stats })) if t0.elapsed().as_secs_f64() >= next => {
                next += 10.0;
                println!(
                    "  {:>4.0} s: đồng hồ {:>5.1} s · bộ đệm {:>4.1}/{} s · segment trong actor {} · thư mục segment trên ổ {} · {:.1} MB",
                    t0.elapsed().as_secs_f64(),
                    stats.elapsed_ms / 1000.0,
                    stats.buffer_held_secs,
                    stats.buffer_limit_secs,
                    stats.segments,
                    segment_dirs(&buf),
                    dir_bytes(&buf) as f64 / 1e6
                );
            }
            Ok(Ok(RecorderEvent::Warning { warning })) => println!("  cảnh báo {warning:?}"),
            Ok(Ok(RecorderEvent::StateChanged { state })) if t0.elapsed() > Duration::from_secs(1) => println!("  trạng thái {state:?}"),
            _ => {}
        }
    }
    let window_secs_at_save = opened.elapsed().as_secs_f64();
    let rec = service.save_replay("Replay test".into()).await.map_err(|e| anyhow::anyhow!("{e:?}"))?;
    println!("  lưu lúc cửa sổ thử ở giây {window_secs_at_save:.1} (mất {:.1} s cả lưu + chạy lại bộ đệm)", opened.elapsed().as_secs_f64() - window_secs_at_save);
    println!("  project: {} · thời lượng báo {:.1} s · segment còn {}", rec.project_dir.display(), rec.duration_ms / 1000.0, segment_dirs(&rec.project_dir));
    // Bấm lưu ngay khi bộ đệm vừa chạy lại → "chưa có gì để lưu".
    match service.save_replay("Rỗng".into()).await {
        Err(RecorderError::ReplayEmpty) => println!("  lưu ngay sau khi chạy lại: từ chối ReplayEmpty (đúng)"),
        other => println!("  lưu ngay sau khi chạy lại: {other:?} (SAI)"),
    }
    let side = RecordingSidecar::read(&rec.recording_dir);
    println!("  mochi-recording.json: trim_start = {:.2} s", side.trim_start);
    println!("  trạng thái sau khi lưu: {:?}; thư mục bộ đệm mới có {} segment", service.state().await, segment_dirs(&buf));

    // Đo nội dung: khung đầu / cuối của clip → màu → giây trên đồng hồ cửa sổ thử.
    let s = EditorSession::open(&rec.project_dir).map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let clip = s.project().clips[0].clone();
    let dur = clip.duration().secs();
    println!("  clip: source_in {:.2} s · dài {:.2} s · canvas {}×{}", clip.source_in.secs(), dur, s.project().canvas.width, s.project().canvas.height);
    let paths: HashMap<String, PathBuf> = s.project().media.iter().filter_map(|m| s.media_path(&m.id).map(|p| (m.id.clone(), p))).collect();
    let gpu = mochi_render::GpuContext::new()?;
    let mut renderer = mochi_render::Renderer::new(gpu.clone());
    let (w, h) = (s.project().canvas.width, s.project().canvas.height);
    let mut at = async |secs: f64| -> f64 {
        let (tex, _) = renderer.render(s.project(), &paths, Ticks::from_secs(secs), true).await;
        let img = mochi_render::read_texture_rgba(&gpu, &tex);
        let i = (((h / 2) * w + w / 2) * 4) as usize;
        img[i] as f64 / 2.0
    };
    let first = at(0.05).await;
    let last = at(dur - 0.1).await;
    println!("  khung đầu: đồng hồ cửa sổ ≈ {first:.1} s · khung cuối ≈ {last:.1} s · khoảng = {:.1} s (mong đợi ≈ 30)", last - first);
    println!("  khung cuối cách lúc bấm lưu {:.1} s", window_secs_at_save - last);
    drop(s);

    tokio::time::sleep(Duration::from_secs(4)).await;
    // Dừng bộ đệm = tắt, xóa dữ liệu đệm; bản đã lưu còn nguyên.
    let r = service.stop().await;
    println!("  dừng bộ đệm: {:?} · thư mục bộ đệm còn: {} · project đã lưu còn: {}", r.err(), buf.exists(), rec.project_dir.join("project.json").is_file());
    let left: Vec<_> = std::fs::read_dir(root)?.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
    println!("  trong thư mục lưu: {left:?}");

    // Bộ đệm sót (app tắt đột ngột) → xóa lúc khởi động.
    std::fs::create_dir_all(buf.join("Replay.mochi/recordings/x"))?;
    RecorderService::clear_buffer(root);
    println!("  bộ đệm sót sau clear_buffer còn: {}", buf.exists());
    Ok(())
}

/// E28: video tổng hợp 1280×720 8 s — nền sọc màu đứng yên, "vật thể" testsrc2 160×160 (hình động bên trong)
/// đi chéo x = 200 + 80t, y = 150 + 30t và biến mất từ giây 5. Khoanh ở giây 1, bám, áp dụng như UI, đo.
async fn follow_object(root: &Path) -> anyhow::Result<()> {
    use mochi_project::{ClipContent, Easing, Keyframe};
    use mochi_timeline::EditOp;
    println!("== E28 che bám vật thể (video tổng hợp, vật thể biến mất ở giây 5) ==");
    let dir = root.join("follow");
    std::fs::create_dir_all(&dir)?;
    let video = dir.join("moving.mp4");
    let ok = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "smptehdbars=size=1280x720:rate=30:duration=8", "-f", "lavfi", "-i", "testsrc2=size=160x160:rate=30:duration=8"])
        .args(["-filter_complex", "[0][1]overlay=x='200+80*t':y='150+30*t':enable='lt(t,5)'", "-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .arg(&video)
        .status()?
        .success();
    anyhow::ensure!(ok, "ffmpeg lỗi");
    let e = |e: mochi_editor::EditorError| anyhow::anyhow!("{e:?}");
    // Bản sao cho bài tự chụp `v2k` (recordings/phase7/ui/Follow.mochi, giữ lại như các lượt trước).
    {
        let ui = root.parent().unwrap().join("ui");
        let _ = std::fs::remove_dir_all(ui.join("Follow.mochi"));
        std::fs::create_dir_all(&ui)?;
        let v = ui.join("follow-moving.mp4");
        std::fs::copy(&video, &v)?;
        let mut u = EditorSession::create(&ui.join("Follow.mochi"), "Follow").map_err(e)?;
        u.import(std::slice::from_ref(&v));
        let id = u.project().media[0].id.clone();
        u.apply(&EditOp::AddClip { media_id: id, track_id: None, start: Ticks::ZERO }).map_err(e)?;
        u.save(true).map_err(e)?;
    }
    let mut s = EditorSession::create(&dir.join("Follow.mochi"), "Follow").map_err(e)?;
    let r = s.import(std::slice::from_ref(&video));
    anyhow::ensure!(!r.imported.is_empty(), "không nhập được video");
    let media_id = s.project().media[0].id.clone();
    s.apply(&EditOp::AddClip { media_id, track_id: None, start: Ticks::ZERO }).map_err(e)?;
    let project = s.project().clone();
    let paths: HashMap<String, PathBuf> = project.media.iter().filter_map(|m| s.media_path(&m.id).map(|p| (m.id.clone(), p))).collect();
    println!("  canvas {}×{}", project.canvas.width, project.canvas.height);

    let gpu = mochi_render::GpuContext::new()?;
    let mut renderer = mochi_render::Renderer::new(gpu.clone());
    let (w, h) = (640u32, 360u32);
    let none = std::sync::atomic::AtomicBool::new(false);
    let started = Instant::now();
    let rect = [280.0 / 1280.0, 180.0 / 720.0, 440.0 / 1280.0, 340.0 / 720.0];
    let tr = {
        let frame = |t: f64| {
            let (tex, _) = futures::executor::block_on(renderer.render_sized(&project, &paths, Ticks::from_secs(t), true, Some((w, h))));
            Some((mochi_render::read_texture_rgba(&gpu, &tex), w, h))
        };
        mochi_analysis::track::follow(1.0, 7.95, 0.1, rect, frame, &none, &none, |_| {})?
    };
    println!(
        "  bám {:.1} → {:.1} s · mất dấu ở {:?} (mong đợi ≈ 5,0) · {} điểm giữ lại · {:.1} s chạy (bản debug)",
        tr.start,
        tr.end,
        tr.lost_at,
        tr.samples.len(),
        started.elapsed().as_secs_f64()
    );
    for &(t, [x0, y0, x1, y1]) in tr.samples.iter().filter(|(t, _)| (t * 10.0).round() as i64 % 10 == 0 || *t == tr.end) {
        let (ex, ey) = (200.0 + 80.0 * t, 150.0 + 30.0 * t);
        println!(
            "    {t:.1} s: hộp x {:.0}–{:.0}, y {:.0}–{:.0} px · đúng: x {ex:.0}–{:.0}, y {ey:.0}–{:.0} · lệch tâm {:.1} px",
            x0 * 1280.0,
            x1 * 1280.0,
            y0 * 720.0,
            y1 * 720.0,
            ex + 160.0,
            ey + 160.0,
            (((x0 + x1) as f64 * 640.0 - (ex + 80.0)).powi(2) + ((y0 + y1) as f64 * 360.0 - (ey + 80.0)).powi(2)).sqrt()
        );
    }

    // Áp dụng như UI: vùng che pixelate + keyframe theo tâm / cỡ, marker ở chỗ mất dấu; một bước hoàn tác.
    let [x0, y0, x1, y1] = tr.samples[0].1.map(|v| v as f64);
    let (w0, h0, cx0, cy0) = (x1 - x0, y1 - y0, (x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let keyframes: Vec<Keyframe> = tr
        .samples
        .iter()
        .map(|&(t, b)| {
            let [a, b2, c, d] = b.map(|v| v as f64);
            Keyframe { at: Ticks::from_secs(t - tr.start), x: 0.5 + ((a + c) / 2.0 - cx0), y: 0.5 + ((b2 + d) / 2.0 - cy0), scale: ((c - a) / w0).max((d - b2) / h0), rotation: 0.0, opacity: 1.0, easing: Easing::Linear }
        })
        .collect();
    let mut ops = vec![EditOp::AddOverlay {
        content: ClipContent::Blur { x: x0, y: y0, width: w0, height: h0, pixelate: true, strength: 0.3 },
        start: Ticks::from_secs(tr.start),
        duration: Ticks::from_secs(tr.end - tr.start + 0.1),
        track_id: None,
        transition_in: None,
        transition_out: None,
        transform: None,
        keyframes: Some(keyframes),
    }];
    if let Some(at) = tr.lost_at {
        ops.push(EditOp::AddMarker { at: Ticks::from_secs(at), label: "Mất dấu vật thể — khoanh lại".into() });
    }
    let before = s.project().clone();
    s.apply(&EditOp::Batch { ops }).map_err(e)?;
    let p = s.project().clone();
    let blur = p.clips.iter().find(|c| matches!(c.content, ClipContent::Blur { .. })).unwrap();
    println!("  sau áp dụng: vùng che {:.1}–{:.1} s, {} keyframe · marker: {:?}", blur.start.secs(), blur.end().secs(), blur.keyframes.len(), p.markers.iter().map(|m| (m.at.secs(), m.label.clone())).collect::<Vec<_>>());

    // Đo: trong hộp đúng của vật thể, khung có che khác khung gốc bao nhiêu; ngoài hộp có đổi không.
    let paths2: HashMap<String, PathBuf> = p.media.iter().filter_map(|m| s.media_path(&m.id).map(|x| (m.id.clone(), x))).collect();
    for t in [1.5f64, 3.0, 4.5] {
        let (a, _) = renderer.render_sized(&before, &paths2, Ticks::from_secs(t), true, Some((1280, 720))).await;
        let a = mochi_render::read_texture_rgba(&gpu, &a);
        let (b, _) = renderer.render_sized(&p, &paths2, Ticks::from_secs(t), true, Some((1280, 720))).await;
        let b = mochi_render::read_texture_rgba(&gpu, &b);
        let (ex, ey) = (200.0 + 80.0 * t, 150.0 + 30.0 * t);
        let (mut din, mut nin, mut dout, mut nout) = (0f64, 0u32, 0f64, 0u32);
        for y in (0..720).step_by(2) {
            for x in (0..1280).step_by(2) {
                let i = (y * 1280 + x) * 4;
                let d = (0..3).map(|k| (a[i + k] as f64 - b[i + k] as f64).abs()).sum::<f64>() / 3.0;
                let (fx, fy) = (x as f64, y as f64);
                if fx >= ex + 8.0 && fx < ex + 152.0 && fy >= ey + 8.0 && fy < ey + 152.0 {
                    din += d;
                    nin += 1;
                } else if fx < ex - 40.0 || fx > ex + 200.0 || fy < ey - 40.0 || fy > ey + 200.0 {
                    dout += d;
                    nout += 1;
                }
            }
        }
        println!("    {t:.1} s: chênh trung bình trong vật thể {:.1} / 255 · ngoài vùng {:.2} / 255", din / nin as f64, dout / nout as f64);
    }
    s.undo().map_err(e)?;
    let u = s.project();
    println!("  Ctrl+Z một lần: còn vùng che {} · còn marker {}", u.clips.iter().any(|c| matches!(c.content, ClipContent::Blur { .. })), u.markers.len());
    Ok(())
}

pub async fn run() -> anyhow::Result<()> {
    let root = std::env::current_dir()?.join("recordings").join("phase7").join("k");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root)?;
    let only_follow = std::env::var("MOCHI_K_ONLY_FOLLOW").is_ok();
    let r = if only_follow { Ok(()) } else { replay(&root).await };
    let r = match r {
        Ok(()) => follow_object(&root).await,
        e => e,
    };
    let _ = std::fs::remove_dir_all(&root);
    println!("  đã xóa bản quay thử");
    r
}
