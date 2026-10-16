//! E13 / E16 (v2): căn mốc thời gian từng chữ của phụ đề theo các đoạn có tiếng nói (VAD).
//!
//! Mốc chữ của Whisper (kể cả DTW, nhất là model nhỏ) có thể rơi vào khoảng lặng, lệch cả giây với chữ
//! ngắn đứng cạnh khoảng nghỉ dài ("ừm…"). Cắt theo chữ khi đó sẽ cắt nhầm. Ở đây:
//! - chữ bắt đầu trong khoảng lặng được dời vào đoạn có tiếng nói gần nhất (trước hoặc sau);
//! - chữ kết thúc không quá cuối đoạn tiếng nói chứa nó, không quá chữ kế tiếp;
//! - thứ tự các chữ luôn giữ nguyên; dòng phụ đề ôm lấy chữ đầu → chữ cuối.

use mochi_project::{Caption, Ticks};

const MIN_GAP: f64 = 0.02;
/// Chữ dời vào cuối một đoạn tiếng nói: đặt ở tối đa 0,4 s cuối đoạn đó.
const TAIL: f64 = 0.4;
const MAX_WORD: f64 = 1.2;

fn containing(speech: &[(f64, f64)], t: f64) -> Option<(f64, f64)> {
    speech.iter().copied().find(|(a, b)| t >= *a && t <= *b)
}

pub fn align(captions: &mut [Caption], speech: &[(f64, f64)]) {
    if speech.is_empty() {
        return;
    }
    // Lượt 1: điểm bắt đầu (giữ độ dài ban đầu của chữ để tính điểm kết thúc).
    let mut prev = f64::NEG_INFINITY;
    let mut lens = Vec::new();
    for c in captions.iter_mut() {
        for w in c.words.iter_mut() {
            let s = w.start.secs();
            lens.push((w.end - w.start).secs().max(0.0));
            let mut t = if containing(speech, s).is_some() {
                s
            } else {
                let before = speech.iter().rev().find(|(_, b)| *b <= s).copied();
                let after = speech.iter().find(|(a, _)| *a >= s).copied();
                match (before, after) {
                    (Some(p), Some(n)) if s - p.1 <= n.0 - s => (p.1 - TAIL.min(p.1 - p.0)).max(p.0),
                    (Some(p), None) => (p.1 - TAIL.min(p.1 - p.0)).max(p.0),
                    (_, Some(n)) => n.0,
                    (None, None) => s,
                }
            };
            t = t.max(prev + MIN_GAP);
            w.start = Ticks::from_secs(t);
            prev = t;
        }
    }
    // Lượt 2: điểm kết thúc (cần điểm bắt đầu của chữ kế tiếp đã căn xong).
    let starts: Vec<f64> = captions.iter().flat_map(|c| c.words.iter().map(|w| w.start.secs())).collect();
    let mut i = 0;
    for c in captions.iter_mut() {
        for w in c.words.iter_mut() {
            let s = starts[i];
            let next = starts.get(i + 1).copied().unwrap_or(f64::INFINITY);
            let seg_end = containing(speech, s).map_or(f64::INFINITY, |x| x.1);
            let e = (s + lens[i]).min(seg_end).min(next).min(s + MAX_WORD).max(s + MIN_GAP);
            w.end = Ticks::from_secs(e);
            i += 1;
        }
        if let (Some(f), Some(l)) = (c.words.first(), c.words.last()) {
            c.start = f.start;
            c.end = Ticks(l.end.0.max(f.start.0 + Ticks::from_secs(0.3).0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mochi_project::CaptionWord;

    #[test]
    fn words_in_silence_snap_to_nearest_speech() {
        let w = |s: f64, t: &str| CaptionWord { start: Ticks::from_secs(s), end: Ticks::from_secs(s + 0.3), text: t.into(), p: None };
        let mut caps = vec![Caption {
            id: "c".into(),
            start: Ticks::ZERO,
            end: Ticks::from_secs(9.0),
            text: String::new(),
            // "Studio" và "um" có mốc nằm trong khoảng lặng (giống Whisper tiny ở kịch bản phase7-b).
            words: vec![w(1.76, "Welcome"), w(3.42, "Studio"), w(5.50, "um"), w(7.78, "press")],
            speaker: None,
        }];
        align(&mut caps, &[(1.6, 3.1), (4.32, 4.64), (7.52, 9.38)]);
        let got: Vec<(f64, f64)> = caps[0].words.iter().map(|w| ((w.start.secs() * 100.0).round() / 100.0, (w.end.secs() * 100.0).round() / 100.0)).collect();
        assert_eq!(got, vec![(1.76, 2.06), (2.7, 3.0), (4.32, 4.62), (7.78, 8.08)]);
    }
}
