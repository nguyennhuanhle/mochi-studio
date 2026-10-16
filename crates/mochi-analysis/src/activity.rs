//! E18 (v2): đoạn đang gõ phím và đoạn màn hình đứng yên của một bản quay (thời gian TRONG MEDIA, các
//! segment nối liền).
//!
//! - Gõ phím: chuỗi ≥ 6 lần nhấn phím, cách nhau < 1,5 s, kéo dài ≥ 2 s (cần dữ liệu ghi phím R09).
//! - Đứng yên: giữa hai khung khóa (keyframe) liên tiếp màn hình gần như không đổi (so ảnh thu nhỏ
//!   64×36 xám) **và** không có chuột / phím. Chỉ giải mã keyframe (2 s / khung với bản quay của Cap)
//!   nên nhanh — đổi lại độ mịn thời gian là khoảng cách giữa hai keyframe.

use anyhow::Context;
use std::path::{Path, PathBuf};

const TYPING_MIN_KEYS: usize = 6;
const TYPING_MAX_GAP: f64 = 1.5;
pub const TYPING_MIN_LEN: f64 = 2.0;
/// Mỗi sự kiện chuột / phím coi là "đang thao tác" ±0,5 s quanh nó.
const BUSY_PAD: f64 = 0.5;
/// Chuột dịch chuyển dưới mức này (tỉ lệ màn hình) coi như đứng yên (rung tay, làm tròn).
const MOVE_EPS: f64 = 0.002;
/// Chênh lệch trung bình (0–255) giữa hai ảnh thu nhỏ dưới mức này = màn hình đứng yên.
const STATIC_DIFF: f64 = 1.5;

#[derive(Debug, Clone, Default)]
pub struct RecordingActivity {
    /// Đoạn gõ phím (giây trong media).
    pub typing: Vec<(f64, f64)>,
    /// Đoạn có chuột / phím (đã nới ±0,5 s, đã gộp).
    pub busy: Vec<(f64, f64)>,
    /// Đoạn màn hình đứng yên giữa hai keyframe.
    pub still: Vec<(f64, f64)>,
    /// Bản quay có dữ liệu phím không (không có → không tìm được đoạn gõ phím).
    pub has_keys: bool,
    pub duration: f64,
}

struct Segment {
    display: PathBuf,
    cursor: cap_project::CursorEvents,
    keyboard: cap_project::KeyboardEvents,
    len: f64,
}

fn segments(dir: &Path) -> anyhow::Result<Vec<Segment>> {
    let meta = cap_project::RecordingMeta::load_for_project(dir).map_err(|e| anyhow::anyhow!("{e}"))?;
    let studio = meta.studio_meta().context("không phải bản quay studio")?;
    let len = |p: &Path| mochi_project::media::probe(p).map(|m| m.duration.secs()).unwrap_or(0.0);
    Ok(match studio {
        cap_project::StudioRecordingMeta::SingleSegment { segment } => {
            let display = meta.path(&segment.display.path);
            let cursor = segment
                .cursor
                .as_ref()
                .and_then(|p| cap_project::CursorEvents::load_from_file(&meta.path(p)).ok())
                .unwrap_or_default();
            vec![Segment { len: len(&display), display, cursor, keyboard: Default::default() }]
        }
        cap_project::StudioRecordingMeta::MultipleSegments { inner } => inner
            .segments
            .iter()
            .map(|s| {
                let display = meta.path(&s.display.path);
                Segment { len: len(&display), display, cursor: s.cursor_events(&meta), keyboard: s.keyboard_events(&meta) }
            })
            .collect(),
    })
}

/// Gộp các đoạn chồng / chạm nhau.
pub fn merge(mut v: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (a, b) in v {
        match out.last_mut() {
            Some(l) if a <= l.1 => l.1 = l.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

/// `a` trừ đi các đoạn `b` (cả hai đã gộp, tăng dần).
pub fn subtract(a: &[(f64, f64)], b: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    for &(s, e) in a {
        let mut cur = s;
        for &(bs, be) in b.iter().filter(|(bs, be)| *be > s && *bs < e) {
            if bs > cur {
                out.push((cur, bs));
            }
            cur = cur.max(be);
        }
        if cur < e {
            out.push((cur, e));
        }
    }
    out
}

/// Chuỗi gõ phím từ thời điểm nhấn phím (giây, tăng dần).
pub fn typing_runs(downs: &[f64]) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < downs.len() {
        let mut j = i;
        while j + 1 < downs.len() && downs[j + 1] - downs[j] < TYPING_MAX_GAP {
            j += 1;
        }
        if j + 1 - i >= TYPING_MIN_KEYS && downs[j] - downs[i] >= TYPING_MIN_LEN {
            out.push((downs[i], downs[j] + 0.3));
        }
        i = j + 1;
    }
    out
}

/// Phân tích một bản quay. `cancel` được kiểm giữa các keyframe.
pub fn analyze(dir: &Path, cancel: &std::sync::atomic::AtomicBool) -> anyhow::Result<RecordingActivity> {
    let mut act = RecordingActivity::default();
    let mut offset = 0.0;
    for seg in segments(dir)? {
        let downs: Vec<f64> = seg.keyboard.presses.iter().filter(|k| k.down).map(|k| offset + k.time_ms / 1000.0).collect();
        act.has_keys |= !downs.is_empty();
        act.typing.extend(typing_runs(&downs));
        act.busy.extend(downs.iter().map(|&t| (t - BUSY_PAD, t + BUSY_PAD)));
        act.busy.extend(seg.cursor.clicks.iter().map(|c| (offset + c.time_ms / 1000.0 - BUSY_PAD, offset + c.time_ms / 1000.0 + BUSY_PAD)));
        let mut last: Option<(f64, f64)> = None;
        for m in &seg.cursor.moves {
            if let Some((x, y)) = last
                && ((m.x - x).powi(2) + (m.y - y).powi(2)).sqrt() >= MOVE_EPS
            {
                let t = offset + m.time_ms / 1000.0;
                act.busy.push((t - BUSY_PAD, t + BUSY_PAD));
            }
            last = Some((m.x, m.y));
        }
        let frames = keyframe_thumbs(&seg.display, cancel)?;
        for w in frames.windows(2) {
            let ((t0, a), (t1, b)) = (&w[0], &w[1]);
            let diff = a.iter().zip(b).map(|(p, q)| (*p as f64 - *q as f64).abs()).sum::<f64>() / a.len().max(1) as f64;
            if diff < STATIC_DIFF {
                act.still.push((offset + t0, offset + t1));
            }
        }
        offset += seg.len;
    }
    act.duration = offset;
    act.typing = merge(act.typing);
    act.busy = merge(act.busy);
    act.still = merge(act.still);
    Ok(act)
}

/// Ảnh thu nhỏ 64×36 xám của mọi keyframe (thời điểm giây, điểm ảnh).
fn keyframe_thumbs(path: &Path, cancel: &std::sync::atomic::AtomicBool) -> anyhow::Result<Vec<(f64, Vec<u8>)>> {
    use ffmpeg::{format, media, software::scaling};
    const W: u32 = 64;
    const H: u32 = 36;
    let mut input = format::input(path).with_context(|| format!("mở {}", path.display()))?;
    let stream = input.streams().best(media::Type::Video).context("không có luồng hình")?;
    let index = stream.index();
    let tb = f64::from(stream.time_base());
    let mut decoder = ffmpeg::codec::context::Context::from_parameters(stream.parameters())?.decoder().video()?;
    let mut scaler: Option<scaling::Context> = None;
    let mut out = Vec::new();
    let mut frame = ffmpeg::frame::Video::empty();
    let mut gray = ffmpeg::frame::Video::empty();
    let mut take = |decoder: &mut ffmpeg::decoder::Video, out: &mut Vec<(f64, Vec<u8>)>| -> anyhow::Result<()> {
        while decoder.receive_frame(&mut frame).is_ok() {
            if frame.format() == format::Pixel::None {
                continue;
            }
            let sc = match &mut scaler {
                Some(s) => s,
                None => scaler.insert(scaling::Context::get(frame.format(), frame.width(), frame.height(), format::Pixel::GRAY8, W, H, scaling::Flags::AREA)?),
            };
            sc.run(&frame, &mut gray)?;
            let stride = gray.stride(0);
            let data = gray.data(0);
            let px: Vec<u8> = (0..H as usize).flat_map(|y| data[y * stride..y * stride + W as usize].to_vec()).collect();
            let t = frame.timestamp().or(frame.pts()).map_or(0.0, |p| p as f64 * tb);
            out.push((t, px));
        }
        Ok(())
    };
    for (s, packet) in input.packets() {
        if s.index() != index || !packet.is_key() {
            continue;
        }
        anyhow::ensure!(!cancel.load(std::sync::atomic::Ordering::Relaxed), "cancelled");
        if decoder.send_packet(&packet).is_err() {
            continue;
        }
        take(&mut decoder, &mut out)?;
    }
    let _ = decoder.send_eof();
    take(&mut decoder, &mut out)?;
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_and_interval_math() {
        // 8 phím trong 3 s → một chuỗi; 3 phím lẻ → không.
        let downs = [1.0, 1.4, 1.8, 2.2, 2.6, 3.0, 3.5, 4.0, 9.0, 9.3, 9.6];
        assert_eq!(typing_runs(&downs), vec![(1.0, 4.3)]);
        assert_eq!(merge(vec![(3.0, 4.0), (1.0, 2.0), (1.5, 3.5)]), vec![(1.0, 4.0)]);
        assert_eq!(subtract(&[(0.0, 10.0)], &[(2.0, 3.0), (5.0, 6.0)]), vec![(0.0, 2.0), (3.0, 5.0), (6.0, 10.0)]);
    }
}
