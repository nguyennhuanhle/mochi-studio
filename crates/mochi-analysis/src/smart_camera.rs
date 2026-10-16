//! E24 / B3 (v2): phân tích cho webcam thông minh trên một bản quay (thời gian trong media — các segment
//! nối liền như Cap):
//! - khung webcam bám mặt: dò mặt (YuNet) ~4 khung / giây trên video webcam → `face::framing` làm mượt;
//! - đoạn có tiếng nói trên mic (Silero VAD) → editor tính đoạn im lặng theo ngưỡng người dùng chọn;
//! - đoạn con trỏ đi vào góc webcam (≥ 0,5 s) → webcam dời sang góc đối diện theo chiều ngang.
//! Chỉ là dữ liệu đề xuất lưu kèm clip; bật / tắt từng phần ở bảng thuộc tính.

use crate::face::{FaceDetector, framing};
use anyhow::Context;
use mochi_project::Corner;
use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

/// Bước lấy mẫu khung webcam (giây).
const FACE_STEP: f64 = 0.25;

struct Seg {
    len: f64,
    display: PathBuf,
    camera: Option<PathBuf>,
    /// (đường dẫn mic, lệch so với hình — giây).
    mic: Option<(PathBuf, f64)>,
    cursor: cap_project::CursorEvents,
}

fn segments(dir: &Path) -> anyhow::Result<Vec<Seg>> {
    let meta = cap_project::RecordingMeta::load_for_project(dir).map_err(|e| anyhow::anyhow!("{e}"))?;
    let studio = meta.studio_meta().context("không phải bản quay studio")?;
    let len = |p: &Path| mochi_project::media::probe(p).map(|m| m.duration.secs()).unwrap_or(0.0);
    Ok(match studio {
        cap_project::StudioRecordingMeta::SingleSegment { segment } => {
            let display = meta.path(&segment.display.path);
            let d0 = segment.display.start_time.unwrap_or(0.0);
            vec![Seg {
                len: len(&display),
                display,
                camera: segment.camera.as_ref().map(|c| meta.path(&c.path)),
                mic: segment.audio.as_ref().map(|a| (meta.path(&a.path), a.start_time.unwrap_or(0.0) - d0)),
                cursor: segment.cursor.as_ref().and_then(|p| cap_project::CursorEvents::load_from_file(&meta.path(p)).ok()).unwrap_or_default(),
            }]
        }
        cap_project::StudioRecordingMeta::MultipleSegments { inner } => inner
            .segments
            .iter()
            .map(|s| {
                let display = meta.path(&s.display.path);
                let d0 = s.display.start_time.unwrap_or(0.0);
                Seg {
                    len: len(&display),
                    display,
                    camera: s.camera.as_ref().map(|c| meta.path(&c.path)),
                    mic: s.mic.as_ref().map(|a| (meta.path(&a.path), a.start_time.unwrap_or(0.0) - d0)),
                    cursor: s.cursor_events(&meta),
                }
            })
            .collect(),
    })
}

/// Kết quả phân tích (giây trong media).
#[derive(Debug, Clone, Default)]
pub struct SmartData {
    pub has_camera: bool,
    pub has_mic: bool,
    /// (giây, tâm x, tâm y, cỡ).
    pub framing: Vec<(f64, f32, f32, f32)>,
    /// Số mẫu webcam có thấy mặt / tổng số mẫu.
    pub faces_seen: (usize, usize),
    pub speech: Vec<(f64, f64)>,
    pub avoid: Vec<(f64, f64, Corner)>,
}

/// Các khung (giây, RGBA, rộng, cao) cách nhau ~`step` giây, thu nhỏ còn tối đa 640 ngang.
fn sample_frames(path: &Path, step: f64, cancel: &AtomicBool, hold: &AtomicBool, mut each: impl FnMut(f64, &[u8], u32, u32) -> anyhow::Result<()>) -> anyhow::Result<()> {
    use ffmpeg::{format, media, software::scaling};
    let mut input = format::input(&path).with_context(|| format!("mở {}", path.display()))?;
    let stream = input.streams().best(media::Type::Video).context("không có luồng hình")?;
    let index = stream.index();
    let tb = f64::from(stream.time_base());
    let mut decoder = ffmpeg::codec::context::Context::from_parameters(stream.parameters())?.decoder().video()?;
    let mut scaler: Option<(scaling::Context, u32, u32)> = None;
    let (mut frame, mut rgba) = (ffmpeg::frame::Video::empty(), ffmpeg::frame::Video::empty());
    let mut next = 0.0;
    let mut take = |decoder: &mut ffmpeg::decoder::Video, next: &mut f64| -> anyhow::Result<()> {
        while decoder.receive_frame(&mut frame).is_ok() {
            if frame.format() == format::Pixel::None {
                continue;
            }
            let t = frame.timestamp().or(frame.pts()).map_or(0.0, |p| p as f64 * tb);
            if t + 1e-6 < *next {
                continue;
            }
            *next = t + step;
            let (sc, w, h) = match &mut scaler {
                Some(s) => s,
                None => {
                    let w = frame.width().min(640);
                    let h = ((frame.height() as u64 * w as u64 / frame.width().max(1) as u64) as u32).max(2);
                    scaler.insert((scaling::Context::get(frame.format(), frame.width(), frame.height(), format::Pixel::RGBA, w, h, scaling::Flags::BILINEAR)?, w, h))
                }
            };
            sc.run(&frame, &mut rgba)?;
            let stride = rgba.stride(0);
            let data = rgba.data(0);
            let px: Vec<u8> = (0..*h as usize).flat_map(|y| data[y * stride..y * stride + *w as usize * 4].to_vec()).collect();
            each(t, &px, *w, *h)?;
        }
        Ok(())
    };
    for (s, packet) in input.packets() {
        if s.index() != index {
            continue;
        }
        while hold.load(Ordering::Relaxed) && !cancel.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        anyhow::ensure!(!cancel.load(Ordering::Relaxed), "cancelled");
        if decoder.send_packet(&packet).is_ok() {
            take(&mut decoder, &mut next)?;
        }
    }
    decoder.send_eof().ok();
    take(&mut decoder, &mut next)?;
    Ok(())
}

/// Tiếng của file → 16 kHz một kênh (cho Silero VAD).
fn audio_16k(path: &Path) -> anyhow::Result<Vec<f32>> {
    use ffmpeg::{format, media, software::resampling, util::channel_layout::ChannelLayout};
    let mut input = format::input(&path).with_context(|| format!("mở {}", path.display()))?;
    let stream = input.streams().best(media::Type::Audio).context("không có luồng tiếng")?;
    let index = stream.index();
    let mut decoder = ffmpeg::codec::context::Context::from_parameters(stream.parameters())?.decoder().audio()?;
    let mut resampler: Option<resampling::Context> = None;
    let (mut frame, mut out_frame) = (ffmpeg::frame::Audio::empty(), ffmpeg::frame::Audio::empty());
    let mut pcm = Vec::new();
    let mut take = |decoder: &mut ffmpeg::decoder::Audio, pcm: &mut Vec<f32>| -> anyhow::Result<()> {
        while decoder.receive_frame(&mut frame).is_ok() {
            if frame.channel_layout().is_empty() {
                frame.set_channel_layout(ChannelLayout::default(frame.channels() as i32));
            }
            let rs = match &mut resampler {
                Some(r) => r,
                None => resampler.insert(resampling::Context::get(
                    frame.format(),
                    frame.channel_layout(),
                    frame.rate(),
                    format::Sample::F32(format::sample::Type::Packed),
                    ChannelLayout::MONO,
                    16_000,
                )?),
            };
            rs.run(&frame, &mut out_frame)?;
            let n = out_frame.samples();
            let bytes = &out_frame.data(0)[..n * 4];
            pcm.extend(bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])));
        }
        Ok(())
    };
    for (s, packet) in input.packets() {
        if s.index() == index && decoder.send_packet(&packet).is_ok() {
            take(&mut decoder, &mut pcm)?;
        }
    }
    decoder.send_eof().ok();
    take(&mut decoder, &mut pcm)?;
    Ok(pcm)
}

fn opposite(c: Corner) -> Corner {
    match c {
        Corner::TopLeft => Corner::TopRight,
        Corner::TopRight => Corner::TopLeft,
        Corner::BottomLeft => Corner::BottomRight,
        Corner::BottomRight => Corner::BottomLeft,
    }
}

/// Đoạn con trỏ nằm trong vùng góc webcam (tọa độ con trỏ chuẩn hóa 0–1 theo màn hình quay).
/// `box_w`, `box_h` = cỡ vùng webcam (kèm lề) theo tỉ lệ màn hình.
pub fn cursor_in_corner(moves: &[(f64, f64, f64)], corner: Corner, box_w: f64, box_h: f64, total: f64) -> Vec<(f64, f64)> {
    let inside = |x: f64, y: f64| {
        let hx = match corner {
            Corner::TopLeft | Corner::BottomLeft => x <= box_w,
            _ => x >= 1.0 - box_w,
        };
        let hy = match corner {
            Corner::TopLeft | Corner::TopRight => y <= box_h,
            _ => y >= 1.0 - box_h,
        };
        hx && hy
    };
    let mut runs: Vec<(f64, f64)> = vec![];
    for (i, &(t, x, y)) in moves.iter().enumerate() {
        let until = moves.get(i + 1).map_or(total, |m| m.0);
        if inside(x, y) && until > t {
            match runs.last_mut() {
                // Ra khỏi góc < 1 s rồi quay lại → coi như vẫn ở đó (webcam không nhảy qua lại).
                Some(last) if t - last.1 < 1.0 => last.1 = until,
                _ => runs.push((t, until)),
            }
        }
    }
    // Ở trong góc ≥ 0,5 s mới dời; dời trước 0,4 s (biết trước vì phân tích sau khi quay), giữ thêm 0,6 s.
    runs.into_iter().filter(|(a, b)| b - a >= 0.5).map(|(a, b)| ((a - 0.4).max(0.0), (b + 0.6).min(total))).collect()
}

/// Phân tích một bản quay. `corner` / `size_pct` = vị trí / cỡ webcam hiện tại (để biết góc cần né).
pub fn analyze(dir: &Path, corner: Corner, size_pct: f64, cancel: &AtomicBool, hold: &AtomicBool, mut progress: impl FnMut(f32)) -> anyhow::Result<SmartData> {
    let segs = segments(dir)?;
    let total: f64 = segs.iter().map(|s| s.len).sum();
    let mut data = SmartData { has_camera: segs.iter().any(|s| s.camera.is_some()), has_mic: segs.iter().any(|s| s.mic.is_some()), ..Default::default() };
    let mut detector = if data.has_camera { Some(FaceDetector::new()?) } else { None };
    let mut faces: Vec<(f64, Option<crate::face::Face>)> = vec![];
    let mut aspect = 16.0 / 9.0;
    let mut offset = 0.0;
    for (i, s) in segs.iter().enumerate() {
        let base = i as f32 / segs.len().max(1) as f32;
        // Webcam → mặt.
        if let (Some(cam), Some(det)) = (&s.camera, detector.as_mut()) {
            sample_frames(cam, FACE_STEP, cancel, hold, |t, rgba, w, h| {
                aspect = w as f32 / h as f32;
                let f = det.detect(rgba, w, h, 0.6)?.into_iter().next();
                faces.push((offset + t, f));
                progress((base + (t / s.len.max(0.1)) as f32 * 0.7 / segs.len() as f32) * 100.0);
                Ok(())
            })?;
        }
        // Mic → đoạn có tiếng nói.
        if let Some((mic, shift)) = &s.mic {
            let pcm = audio_16k(mic)?;
            let probs = crate::vad::speech_probs(&pcm, cancel, &std::sync::Arc::new(AtomicBool::new(false)), |_| {})?;
            for (a, b) in crate::vad::speech_segments(&probs, 0.3) {
                let (a, b) = ((offset + shift + a).clamp(offset, offset + s.len), (offset + shift + b).clamp(offset, offset + s.len));
                if b > a {
                    data.speech.push((a, b));
                }
            }
        }
        // Con trỏ → đoạn né góc webcam. Vùng webcam ≈ size% cạnh ngắn màn hình (+ lề 3 %).
        let (sw, sh) = mochi_project::media::probe(&s.display).ok().and_then(|m| m.video).map(|v| (v.width as f64, v.height as f64)).unwrap_or((1920.0, 1080.0));
        let side = size_pct.clamp(10.0, 50.0) / 100.0 * sw.min(sh);
        let moves: Vec<(f64, f64, f64)> = s.cursor.moves.iter().map(|m| (m.time_ms / 1000.0, m.x, m.y)).collect();
        for (a, b) in cursor_in_corner(&moves, corner, side / sw + 0.03, side / sh + 0.03, s.len) {
            data.avoid.push((offset + a, offset + b, opposite(corner)));
        }
        offset += s.len;
        progress(((i + 1) as f32 / segs.len().max(1) as f32) * 100.0);
    }
    data.faces_seen = (faces.iter().filter(|(_, f)| f.is_some()).count(), faces.len());
    // Không thấy mặt ở mẫu nào → không có khung (UI báo, webcam giữ khung thường).
    data.framing = if data.faces_seen.0 > 0 { framing(&faces, aspect, 0.6) } else { vec![] };
    let _ = total;
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_in_corner_needs_half_a_second_and_bridges_short_exits() {
        // Vào góc dưới phải lúc 1 s, ra 1,4 s, vào lại 1,8 s tới 3 s; một lần lướt qua 0,2 s lúc 5 s.
        let moves = [(0.0, 0.5, 0.5), (1.0, 0.95, 0.95), (1.4, 0.5, 0.5), (1.8, 0.95, 0.9), (3.0, 0.4, 0.4), (5.0, 0.97, 0.97), (5.2, 0.3, 0.3)];
        let r = cursor_in_corner(&moves, Corner::BottomRight, 0.2, 0.3, 8.0);
        assert_eq!(r.len(), 1, "{r:?}");
        assert!((r[0].0 - 0.6).abs() < 1e-9 && (r[0].1 - 3.6).abs() < 1e-9, "{r:?}");
    }
}
