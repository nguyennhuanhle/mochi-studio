//! E16–E18 (v2): cắt / tăng tốc NHIỀU đoạn timeline cùng lúc trên mọi track không khóa — một thao tác,
//! một bước hoàn tác. Phụ đề (cả mốc từng chữ) và marker dời / co theo.
//!
//! Cách làm: một ánh xạ thời gian `map(t)` tuyến tính từng khúc (cắt = hệ số 0, tăng tốc = 1 / tốc độ).
//! - Clip có media chạy theo thời gian (bản quay, video, tiếng): tách tại mép từng đoạn, mảnh nằm trong
//!   đoạn cắt bị bỏ, mảnh trong đoạn tăng tốc nhân tốc độ; mọi mảnh dời tới `map(start)`.
//! - Clip "co giãn được" (chữ, hình, ảnh, khung đứng): đặt lại đầu / cuối theo `map`.

use crate::{MAX_SPEED, MIN_CLIP, MIN_SPEED, TimelineError};
use mochi_project::{Caption, Clip, Project, Ticks, TimeRange};

/// Một khúc của ánh xạ: [start, end) trên timeline cũ, `factor` = độ dài mới / độ dài cũ (0 = cắt).
#[derive(Debug, Clone, Copy)]
struct Seg {
    start: Ticks,
    end: Ticks,
    factor: f64,
}

#[derive(Debug, Clone)]
pub(crate) struct Warp {
    segs: Vec<Seg>,
}

/// Gộp các đoạn chồng / chạm nhau, bỏ đoạn quá ngắn.
fn merged(ranges: &[TimeRange]) -> Vec<(Ticks, Ticks)> {
    let mut rs: Vec<(Ticks, Ticks)> = ranges.iter().map(|r| (Ticks(r.start.0.max(0)), r.end)).filter(|(a, b)| b.0 - a.0 >= MIN_CLIP.0).collect();
    rs.sort_by_key(|r| r.0);
    let mut out: Vec<(Ticks, Ticks)> = Vec::new();
    for (a, b) in rs {
        match out.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

impl Warp {
    /// Đoạn cắt (`cuts`) và đoạn đổi tốc độ (`speeds`, nhân tốc độ với `speed`). Chỗ chồng nhau thì cắt
    /// thắng (phần tăng tốc nằm trong đoạn cắt bị bỏ).
    pub(crate) fn new(cuts: &[TimeRange], speeds: &[TimeRange], speed: f64) -> Self {
        let cuts = merged(cuts);
        let mut segs: Vec<Seg> = cuts.iter().map(|&(start, end)| Seg { start, end, factor: 0.0 }).collect();
        for (mut a, b) in merged(speeds) {
            // Bỏ phần nằm trong đoạn cắt.
            let inside: Vec<(Ticks, Ticks)> = cuts.iter().copied().filter(|(ca, cb)| *cb > a && *ca < b).collect();
            for (ca, cb) in inside {
                if ca > a && ca.0 - a.0 >= MIN_CLIP.0 {
                    segs.push(Seg { start: a, end: ca, factor: 1.0 / speed });
                }
                a = a.max(cb);
            }
            if b.0 - a.0 >= MIN_CLIP.0 {
                segs.push(Seg { start: a, end: b, factor: 1.0 / speed });
            }
        }
        segs.sort_by_key(|s| s.start);
        Self { segs }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.segs.is_empty()
    }

    pub(crate) fn first_start(&self) -> Option<Ticks> {
        self.segs.first().map(|s| s.start)
    }

    /// Thời điểm mới của `t`.
    pub(crate) fn map(&self, t: Ticks) -> Ticks {
        let mut shift = 0f64;
        for s in &self.segs {
            if t <= s.start {
                break;
            }
            let len = (s.end.0 - s.start.0) as f64;
            if t < s.end {
                let inside = (t.0 - s.start.0) as f64;
                return Ticks((t.0 as f64 - shift - inside * (1.0 - s.factor)).round() as i64);
            }
            shift += len * (1.0 - s.factor);
        }
        Ticks((t.0 as f64 - shift).round() as i64)
    }

    /// Các mép đoạn nằm hẳn bên trong (a, b).
    fn cuts_inside(&self, a: Ticks, b: Ticks) -> Vec<Ticks> {
        self.segs
            .iter()
            .flat_map(|s| [s.start, s.end])
            .filter(|&t| t.0 > a.0 + MIN_CLIP.0 && t.0 < b.0 - MIN_CLIP.0)
            .collect()
    }

    /// Đoạn chứa trọn [a, b) (nếu có).
    fn seg_covering(&self, a: Ticks, b: Ticks) -> Option<Seg> {
        self.segs.iter().copied().find(|s| a >= s.start && b <= s.end)
    }
}

/// Clip phát theo thời gian của media (không co giãn tự do được).
fn rigid(c: &Clip) -> bool {
    c.media_id.is_some() && c.hold.is_none() && !matches!(c.content, mochi_project::ClipContent::Image)
}

/// Áp ánh xạ lên toàn project.
pub(crate) fn apply(p: &mut Project, warp: &Warp) -> Result<(), TimelineError> {
    let Some(first) = warp.first_start() else {
        return Err(TimelineError::Invalid { detail: "không có đoạn nào".into() });
    };
    // Track khóa có clip từ đoạn đầu trở đi → không thể dời / cắt mà giữ khớp hình và tiếng.
    if let Some(t) = p
        .tracks
        .iter()
        .filter(|t| t.locked)
        .find(|t| p.clips.iter().any(|c| c.track_id == t.id && c.end() > first))
    {
        return Err(TimelineError::TrackLocked { track_id: t.id.clone() });
    }

    let mut out: Vec<Clip> = Vec::with_capacity(p.clips.len());
    for c in std::mem::take(&mut p.clips) {
        if !rigid(&c) {
            let (a, b) = (warp.map(c.start), warp.map(c.end()));
            if b.0 - a.0 < MIN_CLIP.0 {
                continue;
            }
            let mut c = c;
            let old = c.duration();
            c.start = a;
            c.source_out = c.source_in + Ticks(((b.0 - a.0) as f64 * c.speed).round() as i64);
            // Keyframe theo thời gian trong clip: co giãn cùng tỉ lệ.
            let k = (b.0 - a.0) as f64 / old.0.max(1) as f64;
            for kf in &mut c.keyframes {
                kf.at = Ticks((kf.at.0 as f64 * k).round() as i64);
            }
            out.push(c);
            continue;
        }
        // Tách clip tại mép các đoạn rơi vào bên trong nó.
        let mut pieces = vec![c.clone()];
        for at in warp.cuts_inside(c.start, c.end()) {
            let last = pieces.pop().unwrap();
            let (l, r) = split_clip(&last, at);
            pieces.push(l);
            pieces.push(r);
        }
        for mut piece in pieces {
            match warp.seg_covering(piece.start, piece.end()) {
                Some(seg) if seg.factor == 0.0 => continue,
                Some(seg) => {
                    let s = piece.speed / seg.factor;
                    if !(MIN_SPEED - 1e-9..=MAX_SPEED + 1e-9).contains(&s) {
                        return Err(TimelineError::Invalid { detail: format!("tốc độ {s:.2}× vượt giới hạn {MIN_SPEED}–{MAX_SPEED}×") });
                    }
                    piece.speed = s.clamp(MIN_SPEED, MAX_SPEED);
                    piece.start = warp.map(piece.start);
                }
                None => piece.start = warp.map(piece.start),
            }
            let dur = piece.duration();
            piece.fade_in = Ticks(piece.fade_in.0.min(dur.0));
            piece.fade_out = Ticks(piece.fade_out.0.min(dur.0));
            out.push(piece);
        }
    }
    p.clips = out;

    for m in &mut p.markers {
        m.at = warp.map(m.at);
    }
    p.captions = std::mem::take(&mut p.captions).into_iter().filter_map(|c| warp_caption(c, warp)).collect();
    Ok(())
}

/// R16 (v2): chèn khoảng trống dài `len` tại `at` trên mọi track không khóa (để chèn bản quay bổ sung):
/// clip có media cắt ngang `at` bị tách, mọi thứ từ `at` trở đi dời sau `len`; phụ đề, marker dời theo.
pub(crate) fn insert_gap(p: &mut Project, at: Ticks, len: Ticks) -> Result<(), TimelineError> {
    if len.0 < MIN_CLIP.0 {
        return Err(TimelineError::Invalid { detail: "khoảng chèn quá ngắn".into() });
    }
    if let Some(t) = p.tracks.iter().filter(|t| t.locked).find(|t| p.clips.iter().any(|c| c.track_id == t.id && c.end() > at)) {
        return Err(TimelineError::TrackLocked { track_id: t.id.clone() });
    }
    let mut out = Vec::with_capacity(p.clips.len() + 4);
    for c in std::mem::take(&mut p.clips) {
        let crosses = c.start.0 + MIN_CLIP.0 < at.0 && at.0 < c.end().0 - MIN_CLIP.0;
        if rigid(&c) && crosses {
            let (l, mut r) = split_clip(&c, at);
            r.start = r.start + len;
            out.push(l);
            out.push(r);
        } else {
            let mut c = c;
            if c.start >= at {
                c.start = c.start + len;
            }
            out.push(c);
        }
    }
    p.clips = out;
    for m in p.markers.iter_mut().filter(|m| m.at >= at) {
        m.at = m.at + len;
    }
    for c in &mut p.captions {
        for w in c.words.iter_mut().filter(|w| w.start >= at) {
            w.start = w.start + len;
            w.end = w.end + len;
        }
        if c.start >= at {
            c.start = c.start + len;
            c.end = c.end + len;
        } else if c.end > at {
            c.end = c.end + len;
        }
    }
    Ok(())
}

/// Tách bản sao `c` tại `at` (timeline) → (trái, phải), giống thao tác cắt clip.
fn split_clip(c: &Clip, at: Ticks) -> (Clip, Clip) {
    let cut_src = c.source_time_at(at);
    let mut left = c.clone();
    left.source_out = cut_src;
    left.fade_out = Ticks::ZERO;
    left.transition_out = None;
    let mut right = c.clone();
    right.id = uuid::Uuid::new_v4().to_string();
    right.start = at;
    right.source_in = cut_src;
    right.fade_in = Ticks::ZERO;
    right.transition_in = None;
    (left, right)
}

/// Dời / co một dòng phụ đề. Chữ nằm trọn trong đoạn cắt bị bỏ (và viết lại câu từ các chữ còn lại);
/// dòng không còn gì → bỏ.
fn warp_caption(mut c: Caption, warp: &Warp) -> Option<Caption> {
    if !c.words.is_empty() {
        let before = c.words.len();
        c.words.retain(|w| warp.map(w.end).0 - warp.map(w.start).0 > 0 || w.end <= w.start);
        if c.words.is_empty() {
            return None;
        }
        if c.words.len() != before {
            c.text = c.words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
        }
        for w in &mut c.words {
            w.start = warp.map(w.start);
            w.end = warp.map(w.end);
        }
    }
    let (a, b) = (warp.map(c.start), warp.map(c.end));
    if b.0 - a.0 < MIN_CLIP.0 {
        return None;
    }
    c.start = a;
    c.end = b;
    Some(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(a: f64, b: f64) -> TimeRange {
        TimeRange { start: Ticks::from_secs(a), end: Ticks::from_secs(b) }
    }

    #[test]
    fn map_cut_and_speed() {
        let w = Warp::new(&[r(2.0, 3.0), r(5.0, 7.0), r(6.0, 8.0)], &[], 1.0);
        // Gộp 5–7 và 6–8 thành 5–8.
        assert_eq!(w.map(Ticks::from_secs(1.0)), Ticks::from_secs(1.0));
        assert_eq!(w.map(Ticks::from_secs(2.5)), Ticks::from_secs(2.0));
        assert_eq!(w.map(Ticks::from_secs(4.0)), Ticks::from_secs(3.0));
        assert_eq!(w.map(Ticks::from_secs(9.0)), Ticks::from_secs(5.0));
        let s = Warp::new(&[], &[r(2.0, 6.0)], 4.0);
        assert_eq!(s.map(Ticks::from_secs(4.0)), Ticks::from_secs(2.5));
        assert_eq!(s.map(Ticks::from_secs(10.0)), Ticks::from_secs(7.0));
        // Cắt 3–4 nằm trong đoạn tăng tốc 2–6: 2–3 (×4) → 0,25 s, 3–4 bỏ, 4–6 (×4) → 0,5 s.
        let m = Warp::new(&[r(3.0, 4.0)], &[r(2.0, 6.0)], 4.0);
        assert_eq!(m.map(Ticks::from_secs(10.0)), Ticks::from_secs(6.75));
    }
}
