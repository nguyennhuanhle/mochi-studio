//! R15 (v2): tự tạm dừng khi không có thao tác — không chuột / phím (GetLastInputInfo) **và** không có
//! tiếng nói trên mic trong N phút.

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// Biên độ đỉnh coi là "có tiếng nói" (~ −30 dBFS); tiếng ồn nền phòng thường dưới mức này.
const VOICE_PEAK: f32 = 0.03;

/// Số giây kể từ lần cuối có thao tác chuột / bàn phím trong phiên đăng nhập này.
#[cfg(windows)]
pub fn input_idle() -> Duration {
    use windows::Win32::{
        System::SystemInformation::GetTickCount,
        UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
    };
    let mut info = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    if !unsafe { GetLastInputInfo(&mut info) }.as_bool() {
        return Duration::ZERO;
    }
    // Bộ đếm tick quay vòng sau 49,7 ngày → trừ theo kiểu quay vòng.
    Duration::from_millis(unsafe { GetTickCount() }.wrapping_sub(info.dwTime) as u64)
}

#[cfg(not(windows))]
pub fn input_idle() -> Duration {
    Duration::ZERO
}

/// Thời điểm gần nhất mic có tiếng nói (dùng chung giữa luồng đọc mẫu và vòng theo dõi).
#[derive(Clone)]
pub struct VoiceClock(Arc<Mutex<Instant>>);

impl Default for VoiceClock {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(Instant::now())))
    }
}

impl VoiceClock {
    pub fn silent_for(&self) -> Duration {
        self.0.lock().unwrap().elapsed()
    }

    /// Cập nhật từ một khối mẫu mic (định dạng của cpal).
    pub fn feed(&self, data: &[u8], format: cpal::SampleFormat) {
        let peak = match format {
            cpal::SampleFormat::F32 => data.chunks_exact(4).map(|b| f32::from_ne_bytes([b[0], b[1], b[2], b[3]]).abs()).fold(0.0, f32::max),
            cpal::SampleFormat::I16 => {
                data.chunks_exact(2).map(|b| (i16::from_ne_bytes([b[0], b[1]]) as f32 / 32768.0).abs()).fold(0.0, f32::max)
            }
            cpal::SampleFormat::I32 => data
                .chunks_exact(4)
                .map(|b| (i32::from_ne_bytes([b[0], b[1], b[2], b[3]]) as f32 / 2_147_483_648.0).abs())
                .fold(0.0, f32::max),
            // Định dạng lạ: coi như có tiếng (không bao giờ tự tạm dừng nhầm).
            _ => 1.0,
        };
        if peak >= VOICE_PEAK {
            *self.0.lock().unwrap() = Instant::now();
        }
    }
}
