//! mochi-analysis — phân tích nền cho "sửa bằng chữ" (v2): mọi kết quả chỉ là **đề xuất** để người dùng
//! duyệt (luật KHÔNG THỂ của E17 / E18), không bao giờ tự sửa project.
//!
//! - `vad`: nhận diện tiếng nói (Silero VAD) trên tiếng đã trộn của timeline.
//! - `align`: căn mốc thời gian từng chữ của phụ đề theo đoạn có tiếng nói.
//! - `silences`: khoảng lặng dài hơn ngưỡng (E17).
//! - `fillers`: từ đệm trong phụ đề (E17).
//! - `activity`: đoạn gõ phím / màn hình đứng yên của bản quay (E18).

pub mod activity;
pub mod align;
pub mod face;
pub mod fillers;
pub mod llm;
pub mod ocr;
pub mod redact;
pub mod smart_camera;
pub mod speakers;
pub mod stitch;
pub mod track;
pub mod vad;
pub mod voice;

use mochi_project::Ticks;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum SuggestionKind {
    /// Khoảng lặng (không có tiếng nói).
    Silence,
    /// Từ đệm chắc chắn ("ừm", "uh"…).
    Filler,
    /// Có thể là từ đệm ("à", "ừ" đứng riêng, chữ nghe không rõ) — mặc định không chọn.
    MaybeFiller,
    /// Đoạn đang gõ phím (E18).
    Typing,
    /// Màn hình đứng yên, không thao tác, không tiếng nói (E18).
    Idle,
}

/// Một đề xuất cắt / tăng tốc trên timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub start: Ticks,
    pub end: Ticks,
    pub kind: SuggestionKind,
    /// Chữ (từ đệm) hoặc ghi chú ngắn.
    pub label: String,
    /// Mặc định có được chọn trong danh sách duyệt không.
    pub checked: bool,
    /// Ghi chú vì sao không chọn sẵn (vd. có thao tác trên màn hình trong khoảng lặng).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// E17: khoảng lặng ≥ `min_len` giây giữa / quanh các đoạn có tiếng nói, chừa `pad` giây mỗi đầu.
/// `total` = độ dài timeline (giây).
pub fn silences(speech: &[(f64, f64)], total: f64, min_len: f64, pad: f64) -> Vec<Suggestion> {
    let mut gaps = Vec::new();
    let mut at = 0.0;
    for &(a, b) in speech {
        if a > at {
            gaps.push((at, a));
        }
        at = at.max(b);
    }
    if total > at {
        gaps.push((at, total));
    }
    gaps.into_iter()
        .filter(|(a, b)| b - a >= min_len)
        .filter_map(|(a, b)| {
            // Đầu / cuối timeline không cần chừa đệm.
            let a2 = if a <= 0.0 { 0.0 } else { a + pad };
            let b2 = if b >= total { total } else { b - pad };
            (b2 - a2 >= 0.1).then(|| Suggestion {
                start: Ticks::from_secs(a2),
                end: Ticks::from_secs(b2),
                kind: SuggestionKind::Silence,
                label: format!("{:.1}s", b - a),
                checked: true,
                note: None,
            })
        })
        .collect()
}

/// Các đoạn (giây trong media `media_id`) → đoạn trên timeline, theo mọi clip của media đó (tính cả
/// tốc độ clip; clip đứng hình bỏ qua).
pub fn to_timeline(project: &mochi_project::Project, media_id: &str, spans: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    for c in project.clips.iter().filter(|c| c.media_id.as_deref() == Some(media_id) && c.hold.is_none()) {
        let (si, so) = (c.source_in.secs(), c.source_out.secs());
        for &(a, b) in spans {
            let (a, b) = (a.max(si), b.min(so));
            if b > a {
                let t = |x: f64| c.start.secs() + (x - si) / c.speed;
                out.push((t(a), t(b)));
            }
        }
    }
    activity::merge(out)
}

/// Có giao với đoạn nào trong `v` (đã gộp) không.
pub fn overlaps(v: &[(f64, f64)], a: f64, b: f64) -> bool {
    v.iter().any(|&(x, y)| y > a && x < b)
}

/// E18: đề xuất tăng tốc — đoạn gõ phím (bỏ chọn sẵn nếu đang nói) và đoạn đứng yên không tiếng nói
/// dài ≥ `min_len` giây. `speech` = đoạn có tiếng nói trên timeline.
pub fn speedups(typing: &[(f64, f64)], still_quiet: &[(f64, f64)], speech: &[(f64, f64)], min_len: f64) -> Vec<Suggestion> {
    let mut out: Vec<Suggestion> = typing
        .iter()
        .filter(|(a, b)| b - a >= activity::TYPING_MIN_LEN)
        .map(|&(a, b)| {
            let talking = overlaps(speech, a, b);
            Suggestion {
                start: Ticks::from_secs(a),
                end: Ticks::from_secs(b),
                kind: SuggestionKind::Typing,
                label: format!("{:.1}s", b - a),
                checked: !talking,
                note: talking.then(|| "speech".to_string()),
            }
        })
        .collect();
    out.extend(activity::subtract(still_quiet, speech).into_iter().filter(|(a, b)| b - a >= min_len).map(|(a, b)| Suggestion {
        start: Ticks::from_secs(a),
        end: Ticks::from_secs(b),
        kind: SuggestionKind::Idle,
        label: format!("{:.1}s", b - a),
        checked: true,
        note: None,
    }));
    out.sort_by_key(|s| s.start);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silences_with_padding_and_edges() {
        let s = silences(&[(1.0, 3.0), (3.4, 5.0), (8.0, 9.0)], 12.0, 1.0, 0.2);
        let got: Vec<(f64, f64)> = s.iter().map(|x| ((x.start.secs() * 10.0).round() / 10.0, (x.end.secs() * 10.0).round() / 10.0)).collect();
        // 0–1 (đầu timeline không đệm, chừa 0,2 trước lời nói), 5–8 (đệm 0,2), 9–12 (cuối); 3,0–3,4 quá ngắn.
        assert_eq!(got, vec![(0.0, 0.8), (5.2, 7.8), (9.2, 12.0)]);
    }
}
