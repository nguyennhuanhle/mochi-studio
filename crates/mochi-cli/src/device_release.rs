//! Lỗi người dùng gặp (2026-10-16): quay có webcam / mic xong, Mochi vẫn giữ thiết bị → xem trước webcam
//! đen, app khác không dùng được. Kịch bản: quay vùng 64×64 + webcam + mic 3 giây bằng `RecorderService`
//! (như app), dừng, chờ 1,5 s rồi đọc registry "đang dùng camera / micro" của Windows cho chính tiến trình
//! này (LastUsedTimeStop = 0 → vẫn đang giữ). Lặp lại với một lần hủy quay. Xóa bản quay sau khi đo.

use mochi_recorder::{CaptureTarget, KeystrokeMode, RecorderService, RecordingConfig, RecordingQuality, targets};
use std::{process::Command, time::Duration};

/// "giữ" / "đã nhả" cho webcam và mic của tiến trình này, đọc từ ConsentStore.
fn usage() -> String {
    let exe = std::env::current_exe().unwrap_or_default().display().to_string().replace('\\', "#");
    let script = format!(
        "foreach ($k in 'webcam','microphone') {{ $p = 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\' + $k + '\\NonPackaged\\{exe}'; \
         $v = (Get-ItemProperty -LiteralPath $p -ErrorAction SilentlyContinue).LastUsedTimeStop; \
         if ($null -eq $v) {{ \"$k=chưa dùng\" }} elseif ($v -eq 0) {{ \"$k=ĐANG GIỮ\" }} else {{ \"$k=đã nhả\" }} }}"
    );
    let out = Command::new("powershell").args(["-NoProfile", "-Command", &script]).output();
    out.map(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default()
}

pub async fn run(camera: &str, mic: &str) -> anyhow::Result<()> {
    let root = std::env::current_dir()?.join("recordings").join("device-release");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root)?;
    let devices = targets::list_devices();
    let cam = devices.cameras.iter().find(|c| c.name.contains(camera)).ok_or_else(|| anyhow::anyhow!("không thấy webcam chứa \"{camera}\""))?;
    let mic_name = devices.mics.iter().find(|m| m.contains(mic)).ok_or_else(|| anyhow::anyhow!("không thấy mic chứa \"{mic}\""))?.clone();
    let display = targets::list_displays().into_iter().next().expect("không có màn hình");
    let config = RecordingConfig {
        target: CaptureTarget::Area { display_id: display.id, x: 0.0, y: 0.0, width: 64.0, height: 64.0 },
        mic: Some(mic_name),
        camera: Some(cam.id.clone()),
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
        target_project: None,
        replay_buffer_secs: 0,
    };
    let service = RecorderService::new();
    for (label, cancel) in [("dừng (F10)", false), ("hủy (Shift+F10)", true)] {
        service.start(config.clone(), "Release".into()).await.map_err(|e| anyhow::anyhow!("{e:?}"))?;
        tokio::time::sleep(Duration::from_secs(3)).await;
        println!("  đang quay: {}", usage());
        if cancel {
            service.cancel().await.map_err(|e| anyhow::anyhow!("{e:?}"))?;
        } else {
            let r = service.stop().await.map_err(|e| anyhow::anyhow!("{e:?}"))?;
            println!("  bản quay {:.1} s", r.duration_ms / 1000.0);
        }
        tokio::time::sleep(Duration::from_millis(1500)).await;
        println!("  sau khi {label}: {}", usage());
    }
    let _ = std::fs::remove_dir_all(&root);
    println!("  đã xóa bản quay thử");
    Ok(())
}
