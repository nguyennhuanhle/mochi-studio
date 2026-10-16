//! E17 (v2): tìm từ đệm trong phụ đề (có mốc thời gian từng chữ).
//!
//! - "Chắc chắn" (chọn sẵn): ừm, ờ, ơ, ưm, hừm… / um, uh, erm, hmm…
//! - "Có thể" (không chọn sẵn): chữ vừa là từ đệm vừa là từ thật ("à", "ừ", "ah") khi đứng sau một
//!   khoảng nghỉ (cách chữ trước ≥ 0,3 s — từ thật "à" thường dính liền câu), và chữ ngắn nghe không rõ
//!   (độ tin cậy < 0,3).
//!
//! Mốc thời gian chữ của Whisper (kể cả DTW) có thể lệch cả giây với chữ ngắn đứng cạnh khoảng nghỉ dài.
//! Vì vậy nếu giữa chữ trước và chữ sau có đúng những đoạn có tiếng nói (VAD), từ đệm được "bắt dính"
//! vào đoạn tiếng nói gần nó nhất — cắt đúng chỗ có tiếng "ừm" thật.

use crate::{Suggestion, SuggestionKind};
use mochi_project::{Caption, Ticks};

const STRONG: &[&str] = &[
    "ừm", "ừmm", "ờ", "ờm", "ơ", "ơm", "ư", "ưm", "hừm", "hửm", "ầy", "um", "umm", "uh", "uhm", "uhh", "erm", "er", "hmm", "hm", "mm", "mmm",
];
const WEAK: &[&str] = &["à", "ừ", "ừa", "ah", "eh", "oh"];
/// Khoảng nghỉ để coi một chữ là "đứng riêng".
const ISOLATED: f64 = 0.3;
/// Lề cắt mỗi bên chữ (không lấn sang chữ kề bên).
const MARGIN: f64 = 0.03;

fn norm(w: &str) -> String {
    w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase()
}

/// `speech` = các đoạn có tiếng nói trên timeline (giây, tăng dần) — rỗng thì dùng nguyên mốc chữ.
pub fn find(captions: &[Caption], speech: &[(f64, f64)]) -> Vec<Suggestion> {
    let words: Vec<_> = captions.iter().flat_map(|c| c.words.iter()).collect();
    let mut out = Vec::new();
    for (i, w) in words.iter().enumerate() {
        let t = norm(&w.text);
        if t.is_empty() {
            continue;
        }
        let prev_end = i.checked_sub(1).map(|j| words[j].end);
        let next_start = words.get(i + 1).map(|n| n.start);
        let gap_before = prev_end.map_or(f64::INFINITY, |e| (w.start - e).secs());
        let isolated = gap_before >= ISOLATED;
        let (kind, checked, note) = if STRONG.contains(&t.as_str()) {
            (SuggestionKind::Filler, true, None)
        } else if WEAK.contains(&t.as_str()) && isolated {
            (SuggestionKind::MaybeFiller, false, Some("weak".to_string()))
        } else if w.p.is_some_and(|p| p < 0.3) && t.chars().count() <= 3 {
            (SuggestionKind::MaybeFiller, false, Some("lowConfidence".to_string()))
        } else {
            continue;
        };
        // Cửa sổ chứa chữ: từ hết chữ trước tới đầu chữ sau.
        let lo = prev_end.map_or(0.0, |e| e.secs());
        let hi = next_start.map_or(f64::INFINITY, |s| s.secs());
        let (ws, we) = speech
            .iter()
            .filter(|(a, b)| *a >= lo - 0.05 && *b <= hi + 0.05)
            .min_by(|x, y| (x.0 - w.start.secs()).abs().total_cmp(&(y.0 - w.start.secs()).abs()))
            .copied()
            .unwrap_or((w.start.secs(), w.end.secs()));
        // Cắt trọn chữ cộng chút lề, không lấn sang chữ trước / sau.
        let a = (ws - MARGIN).max(lo);
        let b = (we + MARGIN).min(hi);
        if b - a < 0.05 {
            continue;
        }
        out.push(Suggestion { start: Ticks::from_secs(a), end: Ticks::from_secs(b), kind, label: w.text.clone(), checked, note });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use mochi_project::CaptionWord;

    fn cap(words: &[(f64, f64, &str, f32)]) -> Caption {
        Caption {
            id: "c".into(),
            start: Ticks::from_secs(words[0].0),
            end: Ticks::from_secs(words.last().unwrap().1),
            text: String::new(),
            words: words
                .iter()
                .map(|&(a, b, t, p)| CaptionWord { start: Ticks::from_secs(a), end: Ticks::from_secs(b), text: t.into(), p: Some(p) })
                .collect(),
            speaker: None,
        }
    }

    #[test]
    fn strong_weak_and_unclear() {
        let c = cap(&[
            (0.0, 0.4, "Ừm,", 0.9),
            (0.5, 0.8, "hôm", 0.9),
            (0.8, 1.0, "nay", 0.9),
            (1.0, 1.2, "à", 0.9), // "à" dính liền câu → từ thật
            (1.9, 2.1, "à", 0.9), // đứng riêng → có thể là từ đệm
            (2.5, 2.7, "xyz", 0.1), // nghe không rõ
            (2.7, 3.0, "uh", 0.8),
        ]);
        let got: Vec<_> = find(&[c], &[]).into_iter().map(|s| (s.label, s.kind, s.checked)).collect();
        assert_eq!(
            got,
            vec![
                ("Ừm,".to_string(), SuggestionKind::Filler, true),
                ("à".to_string(), SuggestionKind::MaybeFiller, false),
                ("xyz".to_string(), SuggestionKind::MaybeFiller, false),
                ("uh".to_string(), SuggestionKind::Filler, true),
            ]
        );
        // Mốc chữ lệch vào khoảng nghỉ: bắt dính vào đoạn tiếng nói giữa hai chữ kề bên.
        let c = cap(&[(0.0, 1.0, "hello", 0.9), (3.0, 3.3, "um", 0.5), (5.0, 5.5, "world", 0.9)]);
        let s = find(&[c], &[(0.0, 1.0), (1.6, 1.9), (5.0, 5.5)]);
        assert_eq!(s.len(), 1);
        assert!((s[0].start.secs() - 1.57).abs() < 1e-6 && (s[0].end.secs() - 1.93).abs() < 1e-6, "{:?}", (s[0].start.secs(), s[0].end.secs()));
    }
}
