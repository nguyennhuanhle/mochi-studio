//! E04 (v2): đổi tốc độ clip mà giữ nguyên cao độ giọng (co giãn thời gian bằng Signalsmith Stretch, MIT).
//!
//! Chỉ co giãn đúng đoạn media mà clip dùng (cộng một chút đệm hai đầu), tạo một lần ở nền (preview) hoặc
//! ngay lúc xuất, rồi bộ trộn đọc bản đã co giãn thay cho bản gốc. Preview và xuất dùng chung kết quả (S06).

use cap_audio::AudioData;
use mochi_project::Clip;

/// Đệm hai đầu đoạn co giãn (giây): tránh mép bị nhỏ dần do cửa sổ FFT khi clip cắt sát.
const PAD_SECS: f64 = 0.25;

/// Clip cần bản co giãn không, và khóa cache của bản đó (theo media, khử ồn, tốc độ, đoạn media).
pub fn key(clip: &Clip) -> Option<String> {
    if !clip.keep_pitch || clip.hold.is_some() || (clip.speed - 1.0).abs() < 1e-6 {
        return None;
    }
    let media = clip.media_id.as_ref()?;
    Some(format!(
        "{media}|{}|{:.5}|{}|{}",
        crate::audio::denoise_key(media, clip).unwrap_or_default(),
        clip.speed,
        clip.source_in.0,
        clip.source_out.0
    ))
}

/// Co giãn mẫu xen kẽ `[a, b)` (khung) của `data` thành `(b - a) / speed` khung. None khi đoạn quá ngắn
/// cho bộ co giãn (vài chục ms) — bộ trộn khi đó đọc bản gốc.
pub fn stretch_range(data: &AudioData, a: usize, b: usize, speed: f64) -> Option<AudioData> {
    let ch = data.channels().max(1) as usize;
    let b = b.min(data.sample_count());
    if b <= a {
        return None;
    }
    let input = &data.samples()[a * ch..b * ch];
    let out_frames = ((b - a) as f64 / speed).round() as usize;
    let mut st = signalsmith_stretch::Stretch::preset_default(ch as u32, AudioData::SAMPLE_RATE);
    if out_frames < st.output_latency() * 2 + 16 {
        return None;
    }
    let mut out = vec![0f32; out_frames * ch];
    if !st.exact(input, &mut out) {
        return None;
    }
    Some(AudioData::from_samples(out, ch as u16))
}

/// Đoạn (giây trong media) cần co giãn cho clip: phần media clip dùng cộng đệm hai đầu.
pub fn media_window(clip: &Clip) -> (f64, f64) {
    ((clip.source_in.secs() - PAD_SECS).max(0.0), clip.source_out.secs() + PAD_SECS)
}
