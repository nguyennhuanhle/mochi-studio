//! mochi-recorder — dịch vụ quay của Mochi Studio (Người quay: R01–R08).
//!
//! Bọc pipeline studio của Cap (`cap-recording`) bằng máy trạng thái riêng để thực thi
//! các luật trong use-cases.md: K-R1 (một phiên), K-R2 (không đổi cấu hình khi quay),
//! K-R3 (ghi phím phải opt-in), K-R4 (dung lượng ổ).

mod activity;
pub mod app_audio;
mod config;
pub mod disk;
pub mod draw;
mod error;
mod events;
pub mod finalize;
mod follow;
pub mod idle;
pub mod meter;
pub mod recovery;
pub mod snip;
pub mod steps;
mod service;
pub mod targets;

pub use config::{CaptureTarget, KeystrokeMode, RecordingConfig, RecordingQuality};
pub use error::{DeviceKind, RecorderError};
pub use events::{
    FinishedRecording, RecorderEvent, RecorderState, RecorderWarning, RecordingStats,
};
pub use service::{BUFFER_DIR, FinishedPaths, RecorderService};

/// "#RRGGBB" hợp lệ (màu nét vẽ gửi từ lớp vẽ).
pub(crate) fn config_color_ok(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|x| x.is_ascii_hexdigit())
}
