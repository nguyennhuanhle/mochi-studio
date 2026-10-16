use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Vùng quay (R01). Toạ độ `Area` là toạ độ LOGIC trên màn hình `display_id`, giống Cap.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CaptureTarget {
    Display {
        id: String,
    },
    Window {
        id: String,
    },
    Area {
        #[serde(rename = "displayId")]
        display_id: String,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    },
}

/// K-R3: mặc định không ghi phím. `ModifiersOnly` chỉ giữ tổ hợp có Ctrl/Alt/Win;
/// `All` ghi mọi phím và chỉ bật được sau hộp thoại cảnh báo ở UI.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum KeystrokeMode {
    #[default]
    Off,
    ModifiersOnly,
    All,
}

/// Mức chất lượng (bitrate) của bản quay. Chế độ studio luôn quay ở độ phân giải gốc
/// để zoom vẫn nét; độ phân giải đầu ra chọn lúc export (X01).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum RecordingQuality {
    Standard,
    #[default]
    High,
    Max,
}

impl From<RecordingQuality> for cap_recording::StudioQuality {
    fn from(q: RecordingQuality) -> Self {
        match q {
            RecordingQuality::Standard => Self::Compatibility,
            RecordingQuality::High => Self::Balanced,
            RecordingQuality::Max => Self::Ultra,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RecordingConfig {
    pub target: CaptureTarget,
    /// Tên mic (như trong danh sách thiết bị); None = không thu mic.
    pub mic: Option<String>,
    /// id webcam; None = không quay cam.
    pub camera: Option<String>,
    pub system_audio: bool,
    /// 30 hoặc 60 (R06).
    pub fps: u32,
    pub quality: RecordingQuality,
    /// Đếm ngược trước khi quay, 0 = tắt (R04).
    pub countdown_secs: u32,
    pub keystrokes: KeystrokeMode,
    /// Thư mục gốc chứa các bản quay (mỗi bản một thư mục con).
    pub output_root: PathBuf,
    /// R13: highlight con trỏ cho bản quay này (không vẽ lên màn hình lúc quay; thành mặc định
    /// của clip khi mở trong editor).
    #[serde(default)]
    pub cursor_highlight: mochi_project::CursorHighlight,
    /// R08: thêm nền & khung (auto-polish) cho clip mới. Tắt = xuất trọn khung hình đã quay.
    #[serde(default = "yes")]
    pub frame: bool,
    /// R10 (v1): khi quay cửa sổ và bật âm thanh hệ thống — chỉ thu tiếng của app sở hữu cửa sổ.
    #[serde(default)]
    pub app_audio_only: bool,
    /// R15 (v2): tự dừng sau N phút quay (không tính lúc tạm dừng). 0 = tắt.
    #[serde(default)]
    pub auto_stop_minutes: u32,
    /// R15 (v2): tự tạm dừng khi không có chuột / phím và không có tiếng nói trên mic trong N phút.
    /// 0 = tắt (mặc định — luật KHÔNG THỂ của R15).
    #[serde(default)]
    pub idle_pause_minutes: u32,
    /// R16 (v2): quay bổ sung vào gói project `.mochi` đang mở (None = tạo project mới như thường).
    /// Không bao giờ được nhớ lại cho lần quay sau.
    #[serde(default)]
    pub target_project: Option<PathBuf>,
    /// R18 (v2): bộ đệm phát lại — quay liên tục, chỉ giữ N giây gần nhất (30–300). 0 = quay thường.
    /// Không bao giờ được nhớ lại cho lần quay sau.
    #[serde(default)]
    pub replay_buffer_secs: u32,
}

fn yes() -> bool {
    true
}

impl RecordingConfig {
    pub fn clamp(mut self) -> Self {
        self.fps = if self.fps >= 45 { 60 } else { 30 };
        self.countdown_secs = self.countdown_secs.min(10);
        self.auto_stop_minutes = self.auto_stop_minutes.min(24 * 60);
        self.idle_pause_minutes = self.idle_pause_minutes.min(120);
        if self.replay_buffer_secs > 0 {
            // Bộ đệm: không đếm ngược, không tự dừng / tự tạm dừng, luôn là project mới.
            self.replay_buffer_secs = self.replay_buffer_secs.clamp(30, 300);
            self.countdown_secs = 0;
            self.auto_stop_minutes = 0;
            self.idle_pause_minutes = 0;
            self.target_project = None;
        }
        self
    }
}
