//! Việc sau khi dừng quay và các tiện ích hệ thống tệp.

use std::path::{Path, PathBuf};
use tracing::{info, warn};

/// Xóa các thư mục `.recovery-<uuid>/` mà Cap để lại sau khi finalize thành công
/// (docs/round-0.md phát hiện #3). Chỉ xóa khi không còn `.recovery-publication.json`,
/// tức là việc thay segment đã hoàn tất và không cần rollback.
pub fn cleanup_recovery_workspaces(recording_dir: &Path) {
    if recording_dir.join(".recovery-publication.json").exists() {
        warn!("Còn .recovery-publication.json — giữ lại workspace phục hồi");
        return;
    }
    let Ok(entries) = std::fs::read_dir(recording_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let is_workspace = path.is_dir()
            && path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(".recovery-"));
        if is_workspace {
            match std::fs::remove_dir_all(&path) {
                Ok(()) => info!("Đã dọn {}", path.display()),
                Err(e) => warn!("Không dọn được {}: {e}", path.display()),
            }
        }
    }
}

/// R18 (v2): bộ đệm phát lại đã bỏ các segment đầu → đánh số lại `segment-*` còn lại thành 0, 1, 2… và sửa
/// đường dẫn trong `recording-meta.json` (bước hoàn tất / phục hồi của Cap coi segment thứ i là `segment-i`).
/// Gọi sau khi actor đã dừng, trước `remux_if_needed`.
pub fn renumber_segments(recording_dir: &Path) -> std::io::Result<()> {
    let segments = recording_dir.join("content/segments");
    let mut idx: Vec<u32> = std::fs::read_dir(&segments)?
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.strip_prefix("segment-")?.parse().ok())
        .collect();
    idx.sort_unstable();
    if idx.iter().enumerate().all(|(i, k)| i as u32 == *k) {
        return Ok(());
    }
    // Đổi tên theo thứ tăng dần: đích i ≤ nguồn k và các số nhỏ hơn đã trống.
    for (i, k) in idx.iter().enumerate() {
        if i as u32 != *k {
            std::fs::rename(segments.join(format!("segment-{k}")), segments.join(format!("segment-{i}")))?;
        }
    }
    let map: std::collections::HashMap<u32, u32> = idx.iter().enumerate().map(|(i, k)| (*k, i as u32)).collect();
    let meta_path = recording_dir.join("recording-meta.json");
    let mut meta: serde_json::Value = serde_json::from_slice(&std::fs::read(&meta_path)?)?;
    fix_paths(&mut meta, &map);
    let tmp = recording_dir.join("recording-meta.json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(&meta)?)?;
    std::fs::rename(tmp, meta_path)?;
    info!("Đã đánh số lại {} segment của bộ đệm", idx.len());
    Ok(())
}

/// Thay "segments/segment-<k>" bằng "segments/segment-<map[k]>" trong mọi chuỗi.
fn fix_paths(v: &mut serde_json::Value, map: &std::collections::HashMap<u32, u32>) {
    match v {
        serde_json::Value::String(s) => {
            for sep in ['/', '\\'] {
                let marker = format!("segments{sep}segment-");
                if let Some(pos) = s.find(&marker) {
                    let start = pos + marker.len();
                    let digits: String = s[start..].chars().take_while(|c| c.is_ascii_digit()).collect();
                    if let Some(new) = digits.parse::<u32>().ok().and_then(|k| map.get(&k)) {
                        s.replace_range(start..start + digits.len(), &new.to_string());
                    }
                }
            }
        }
        serde_json::Value::Array(a) => a.iter_mut().for_each(|x| fix_paths(x, map)),
        serde_json::Value::Object(o) => o.values_mut().for_each(|x| fix_paths(x, map)),
        _ => {}
    }
}

/// Đặt tên hiển thị của bản quay (Cap luôn ghi "Cap <ngày>").
pub fn set_pretty_name(recording_dir: &Path, name: &str) {
    match cap_project::RecordingMeta::load_for_project(recording_dir) {
        Ok(mut meta) => {
            meta.pretty_name = name.to_string();
            if let Err(e) = meta.save_for_project() {
                warn!("Không lưu được tên bản quay: {e:?}");
            }
        }
        Err(e) => warn!("Không đọc được recording-meta.json: {e}"),
    }
}

/// Xóa một gói `*.mochi` — chỉ khi nó nằm ngay trong `output_root`.
pub fn remove_project_dir(output_root: &Path, project_dir: &Path) -> std::io::Result<()> {
    let root = output_root.canonicalize()?;
    let dir = project_dir.canonicalize()?;
    let is_child = dir.parent() == Some(root.as_path());
    let is_project = dir.extension().and_then(|e| e.to_str()) == Some("mochi");
    if !is_child || !is_project {
        return Err(std::io::Error::other(format!(
            "từ chối xóa {} (không phải gói .mochi trong thư mục lưu)",
            dir.display()
        )));
    }
    // Thread decoder có thể đóng file chậm một nhịp sau khi trình phát thả nguồn → thử lại ngắn.
    let mut last = None;
    for _ in 0..15 {
        match std::fs::remove_dir_all(&dir) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => last = Some(e),
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    Err(last.unwrap())
}

pub fn dir_size(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => dir_size(&e.path()),
            Ok(m) => m.len(),
            Err(_) => 0,
        })
        .sum()
}

/// (id, rộng, cao vật lý, rộng, cao logic) của mọi màn hình — đổi là biết có cắm / rút / đổi độ
/// phân giải, và đổi DPI (độ phân giải giữ nguyên nhưng cỡ logic đổi).
pub fn display_snapshot() -> Vec<(String, u64, u64, u64, u64)> {
    let mut v: Vec<_> = scap_targets::Display::list()
        .into_iter()
        .map(|d| {
            let size = d.physical_size();
            let logical = d.logical_size();
            (
                d.id().to_string(),
                size.map_or(0, |s| s.width() as u64),
                size.map_or(0, |s| s.height() as u64),
                logical.map_or(0, |s| s.width().round() as u64),
                logical.map_or(0, |s| s.height().round() as u64),
            )
        })
        .collect();
    v.sort();
    v
}

/// Tên file hợp lệ trên Windows: bỏ ký tự cấm, tên dành riêng, khoảng trắng/dấu chấm cuối.
pub fn sanitize_file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches(['.', ' ']).to_string();
    let reserved = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "LPT1", "LPT2", "LPT3",
    ];
    if trimmed.is_empty() || reserved.contains(&trimmed.to_uppercase().as_str()) {
        "Mochi recording".to_string()
    } else {
        trimmed.chars().take(120).collect()
    }
}

pub fn project_dir_of(recording_dir: &Path) -> Option<PathBuf> {
    // <project>.mochi/recordings/<id>
    recording_dir.parent()?.parent().map(Path::to_path_buf)
}
