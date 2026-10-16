//! R15 (v2): tự dừng sau N phút và tự tạm dừng khi không có thao tác — quay CỬA SỔ THỬ của chính kịch bản
//! (tiến trình PowerShell riêng, không quay màn hình của người dùng, không thu tiếng), in thời điểm sự kiện.
//! Bản quay bị xóa sau khi đo.

use crate::follow_window::spawn_test_window;
use mochi_recorder::{CaptureTarget, KeystrokeMode, RecorderEvent, RecorderService, RecorderState, RecordingConfig, RecordingQuality};
use std::time::{Duration, Instant};
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE},
};

async fn session(root: &std::path::Path, id: &str, auto_stop: u32, idle: u32, limit: Duration) -> anyhow::Result<()> {
    let service = RecorderService::new();
    let mut events = service.subscribe();
    let config = RecordingConfig {
        target: CaptureTarget::Window { id: id.into() },
        mic: None,
        camera: None,
        system_audio: false,
        fps: 30,
        quality: RecordingQuality::Standard,
        countdown_secs: 0,
        keystrokes: KeystrokeMode::Off,
        output_root: root.to_path_buf(),
        cursor_highlight: Default::default(),
        frame: true,
        app_audio_only: false,
        auto_stop_minutes: auto_stop,
        idle_pause_minutes: idle,
        target_project: None, replay_buffer_secs: 0,
    };
    service.start(config, "R15".into()).await.map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let t0 = Instant::now();
    let mut last_print = Instant::now();
    loop {
        match tokio::time::timeout(Duration::from_millis(500), events.recv()).await {
            Ok(Ok(RecorderEvent::Warning { warning })) => println!("  {:>5.1} s: cảnh báo {warning:?}", t0.elapsed().as_secs_f64()),
            Ok(Ok(RecorderEvent::StateChanged { state })) => {
                println!("  {:>5.1} s: trạng thái {state:?}", t0.elapsed().as_secs_f64());
                if state == RecorderState::Paused && idle > 0 {
                    // Tự tạm dừng đã xảy ra → dừng hẳn để kết thúc bài đo.
                    let _ = service.stop().await;
                }
                if state == RecorderState::Idle {
                    break;
                }
            }
            Ok(Ok(RecorderEvent::Finished { recording })) => {
                println!("  {:>5.1} s: đã lưu bản quay {:.1} s", t0.elapsed().as_secs_f64(), recording.duration_ms / 1000.0)
            }
            _ => {}
        }
        if last_print.elapsed() >= Duration::from_secs(15) {
            last_print = Instant::now();
            println!("  {:>5.1} s: chuột / phím rảnh {:.0} s", t0.elapsed().as_secs_f64(), mochi_recorder::idle::input_idle().as_secs_f64());
        }
        if t0.elapsed() > limit {
            println!("  hết {:.0} s chưa có sự kiện mong đợi → dừng tay", limit.as_secs_f64());
            let _ = service.stop().await;
        }
    }
    Ok(())
}

pub async fn run() -> anyhow::Result<()> {
    let root = std::env::current_dir()?.join("recordings").join("phase7").join("r15");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root)?;
    let (hwnd, mut child) = spawn_test_window()?;
    let id = (hwnd as u64).to_string();
    tokio::time::sleep(Duration::from_millis(500)).await;

    println!("== R15 tự dừng sau 1 phút (quay cửa sổ thử) ==");
    session(&root, &id, 1, 0, Duration::from_secs(80)).await?;
    println!("== R15 tự tạm dừng khi không có thao tác 1 phút (không mic) — phụ thuộc việc bạn có dùng chuột / phím không ==");
    session(&root, &id, 0, 1, Duration::from_secs(150)).await?;

    unsafe {
        let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
    std::thread::sleep(Duration::from_millis(500));
    let _ = child.kill();
    let _ = std::fs::remove_dir_all(&root);
    println!("  đã xóa bản quay thử");
    Ok(())
}
