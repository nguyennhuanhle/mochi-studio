//! X09 (v2): chương video từ marker — danh sách `00:00 Tên` để dán vào mô tả YouTube, và chương ghi
//! vào file MP4 (VLC, mpv, QuickTime… đọc được).
//!
//! Luật chương của YouTube: mốc đầu ở 00:00, ít nhất 3 chương, tăng dần, mỗi chương ≥ 10 giây.

use mochi_project::{Project, Ticks, TimeRange};
use serde::{Deserialize, Serialize};

pub const YOUTUBE_MIN_CHAPTERS: usize = 3;
pub const YOUTUBE_MIN_SECS: f64 = 10.0;

/// Một chương; thời gian tính từ đầu đoạn xuất.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Chapter {
    pub start: Ticks,
    pub end: Ticks,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ChapterWarning {
    /// Không có marker nào trong đoạn xuất.
    NoMarkers,
    /// Ít hơn 3 chương.
    #[serde(rename_all = "camelCase")]
    TooFew { count: u32 },
    /// Có chương ngắn hơn 10 giây.
    #[serde(rename_all = "camelCase")]
    TooShort { title: String, secs: f64 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ChapterList {
    pub chapters: Vec<Chapter>,
    /// Văn bản để dán vào mô tả YouTube.
    pub text: String,
    /// YouTube sẽ không nhận chương nếu danh sách này khác rỗng (chương trong MP4 vẫn ghi được).
    pub warnings: Vec<ChapterWarning>,
}

/// Chương từ các marker nằm trong `range`. Nếu marker đầu không ở đầu đoạn, thêm chương `intro_title`
/// từ 00:00 (mốc đầu luôn ở 00:00 như YouTube yêu cầu). Không có marker → không có chương.
pub fn from_markers(project: &Project, range: TimeRange, intro_title: &str) -> ChapterList {
    let mut marks: Vec<(Ticks, String)> = project
        .markers
        .iter()
        .filter(|m| m.at >= range.start && m.at < range.end)
        .map(|m| (m.at - range.start, m.label.trim().to_string()))
        .collect();
    marks.sort_by_key(|m| m.0);
    marks.dedup_by_key(|m| m.0);
    let len = range.end - range.start;
    if marks.is_empty() {
        return ChapterList { chapters: vec![], text: String::new(), warnings: vec![ChapterWarning::NoMarkers] };
    }
    // Marker trong nửa giây đầu coi như ở 00:00.
    if marks[0].0.secs() < 0.5 {
        marks[0].0 = Ticks::ZERO;
    } else {
        marks.insert(0, (Ticks::ZERO, intro_title.to_string()));
    }
    let chapters: Vec<Chapter> = marks
        .iter()
        .enumerate()
        .map(|(i, (at, title))| Chapter {
            start: *at,
            end: marks.get(i + 1).map(|n| n.0).unwrap_or(len),
            title: if title.is_empty() { format!("{}", i + 1) } else { title.clone() },
        })
        .collect();
    let long = len.secs() >= 3600.0;
    let text = chapters.iter().map(|c| format!("{} {}", stamp(c.start, long), c.title)).collect::<Vec<_>>().join("\n");
    let mut warnings = vec![];
    if chapters.len() < YOUTUBE_MIN_CHAPTERS {
        warnings.push(ChapterWarning::TooFew { count: chapters.len() as u32 });
    }
    for c in &chapters {
        let secs = (c.end - c.start).secs();
        if secs < YOUTUBE_MIN_SECS {
            warnings.push(ChapterWarning::TooShort { title: c.title.clone(), secs: (secs * 10.0).round() / 10.0 });
        }
    }
    ChapterList { chapters, text, warnings }
}

/// `MM:SS` (hoặc `H:MM:SS` khi video từ 1 giờ), làm tròn xuống giây như YouTube.
fn stamp(t: Ticks, long: bool) -> String {
    let s = t.secs().max(0.0) as u64;
    if long {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mochi_project::Marker;

    fn project(marks: &[(f64, &str)]) -> Project {
        let mut p = mochi_project::new_project("t");
        p.markers = marks
            .iter()
            .enumerate()
            .map(|(i, (at, l))| Marker { id: i.to_string(), at: Ticks::from_secs(*at), label: l.to_string() })
            .collect();
        p
    }

    fn range(a: f64, b: f64) -> TimeRange {
        TimeRange { start: Ticks::from_secs(a), end: Ticks::from_secs(b) }
    }

    #[test]
    fn youtube_text_and_rules() {
        let p = project(&[(30.0, "Cài đặt"), (95.5, "Dùng thử"), (0.2, "Mở đầu")]);
        let l = from_markers(&p, range(0.0, 200.0), "Intro");
        assert_eq!(l.text, "00:00 Mở đầu\n00:30 Cài đặt\n01:35 Dùng thử");
        assert!(l.warnings.is_empty());
        // Marker đầu không ở 0 → thêm chương mở đầu; chương 2 s quá ngắn; chỉ 2 chương.
        let l = from_markers(&project(&[(2.0, "A")]), range(0.0, 60.0), "Intro");
        assert_eq!(l.text, "00:00 Intro\n00:02 A");
        assert_eq!(l.warnings.len(), 2);
        // Xuất một đoạn: thời gian tính lại từ đầu đoạn; giờ có dạng H:MM:SS.
        let l = from_markers(&project(&[(3700.0, "X"), (3720.0, "Y"), (3800.0, "Z")]), range(3700.0, 7400.0), "Intro");
        assert_eq!(l.text, "0:00:00 X\n0:00:20 Y\n0:01:40 Z");
        assert_eq!(from_markers(&project(&[]), range(0.0, 10.0), "Intro").warnings, vec![ChapterWarning::NoMarkers]);
    }
}
