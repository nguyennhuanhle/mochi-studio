//! E19 / A8 (v2): tìm thông tin nhạy cảm trong chữ đọc được trên khung hình (OCR) và nối thành các vùng
//! che đi theo chữ khi màn hình cuộn. Chỉ là **đề xuất** — người dùng duyệt rồi mới áp dụng; chữ đọc được
//! không bao giờ được lưu vào project (chỉ vùng che + loại thông tin).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum SensitiveKind {
    Email,
    Phone,
    /// Chuỗi giống khóa API / token / mật khẩu sinh ngẫu nhiên.
    Secret,
    /// Số thẻ thanh toán (13–19 chữ số, đúng Luhn).
    Card,
    /// Từ khóa người dùng nhập.
    Keyword,
}

/// Một dòng chữ OCR trên khung (tọa độ chuẩn hóa 0–1 theo khung).
#[derive(Debug, Clone)]
pub struct TextLine {
    pub text: String,
    /// x0, y0, x1, y1.
    pub rect: [f32; 4],
    /// Khoảng ngang (x0, x1) của từng ký tự theo thứ tự `text.chars()` — từ cột CTC; rỗng = chia đều.
    pub chars: Vec<(f32, f32)>,
}

/// Một chỗ khớp trên một khung.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub kind: SensitiveKind,
    pub rect: [f32; 4],
    /// Chữ đã chuẩn hóa — chỉ dùng để nối các khung trong lúc phân tích, không trả ra ngoài.
    key: String,
    /// Bản che bớt cho danh sách duyệt (vd. "an***@gmail.com").
    pub masked: String,
}

#[derive(Debug, Clone, Default)]
pub struct Options {
    pub email: bool,
    pub phone: bool,
    pub secret: bool,
    pub card: bool,
    pub keywords: Vec<String>,
}

impl Options {
    pub fn all(keywords: Vec<String>) -> Self {
        Self { email: true, phone: true, secret: true, card: true, keywords }
    }
}

fn is_email_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || "._%+-".contains(c)
}

/// Các đoạn [a, b) (chỉ số ký tự) khớp email.
fn emails(chars: &[char]) -> Vec<(usize, usize)> {
    let mut out = vec![];
    for (i, &c) in chars.iter().enumerate() {
        if c != '@' {
            continue;
        }
        let mut a = i;
        while a > 0 && is_email_char(chars[a - 1]) {
            a -= 1;
        }
        let mut b = i + 1;
        while b < chars.len() && (chars[b].is_ascii_alphanumeric() || chars[b] == '.' || chars[b] == '-') {
            b += 1;
        }
        while b > i + 1 && chars[b - 1] == '.' {
            b -= 1;
        }
        let domain: String = chars[i + 1..b].iter().collect();
        let tld_ok = domain.rsplit_once('.').is_some_and(|(h, t)| !h.is_empty() && t.len() >= 2 && t.chars().all(|c| c.is_ascii_alphabetic()));
        if i > a && tld_ok {
            out.push((a, b));
        }
    }
    out
}

/// Dãy chữ số (cho phép khoảng trắng, chấm, gạch, ngoặc, + đầu) — trả về (a, b, chữ số).
fn digit_runs(chars: &[char]) -> Vec<(usize, usize, String)> {
    let mut out = vec![];
    let mut i = 0;
    while i < chars.len() {
        if !(chars[i].is_ascii_digit() || (chars[i] == '+' && chars.get(i + 1).is_some_and(|c| c.is_ascii_digit()))) {
            i += 1;
            continue;
        }
        let a = i;
        let mut digits = String::new();
        let mut last_digit = i;
        while i < chars.len() && (chars[i].is_ascii_digit() || " .-()+".contains(chars[i])) {
            if chars[i].is_ascii_digit() {
                digits.push(chars[i]);
                last_digit = i;
            }
            // Hai khoảng trắng liền / dấu câu liền nhau = hết dãy.
            if i + 1 < chars.len() && !chars[i].is_ascii_digit() && !chars[i + 1].is_ascii_digit() && chars[i + 1] != '(' && chars[i + 1] != '+' {
                break;
            }
            i += 1;
        }
        out.push((a, last_digit + 1, digits));
        i = last_digit + 1;
    }
    out
}

fn luhn(d: &str) -> bool {
    let mut sum = 0;
    for (i, c) in d.chars().rev().enumerate() {
        let mut v = c.to_digit(10).unwrap_or(0);
        if i % 2 == 1 {
            v *= 2;
            if v > 9 {
                v -= 9;
            }
        }
        sum += v;
    }
    sum % 10 == 0
}

/// Số điện thoại: Việt Nam (0 / +84 / 84 + 9 số, đầu 3/5/7/8/9; bàn 02x) hoặc quốc tế (+ và 8–15 số).
fn is_phone(raw: &[char], digits: &str) -> bool {
    let plus = raw.first() == Some(&'+');
    let vn = |rest: &str| rest.len() == 9 && rest.starts_with(['3', '5', '7', '8', '9']) || rest.len() == 10 && rest.starts_with('2');
    if let Some(rest) = digits.strip_prefix("84")
        && (plus || digits.len() == 11)
        && vn(rest)
    {
        return true;
    }
    if let Some(rest) = digits.strip_prefix('0')
        && vn(rest)
    {
        return true;
    }
    plus && (8..=15).contains(&digits.len())
}

/// Token giống khóa bí mật: tiền tố đã biết, hoặc ≥ 20 ký tự [A-Za-z0-9_-] có cả chữ và số, ít nhất 2 loại
/// chữ (hoa / thường / số), không phải từ thường.
fn secrets(chars: &[char]) -> Vec<(usize, usize)> {
    const PREFIXES: [&str; 10] = ["sk-", "sk_live_", "pk_live_", "ghp_", "gho_", "github_pat_", "xoxb-", "xoxp-", "AKIA", "AIza"];
    let tok = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    let mut out = vec![];
    let mut i = 0;
    while i < chars.len() {
        if !tok(chars[i]) {
            i += 1;
            continue;
        }
        let a = i;
        while i < chars.len() && (tok(chars[i]) || (chars[i] == '.' && chars.get(i + 1).is_some_and(|c| tok(*c)))) {
            i += 1;
        }
        let s: String = chars[a..i].iter().collect();
        let known = PREFIXES.iter().any(|p| s.starts_with(p)) && s.len() >= 16;
        let (lower, upper, digit) = (s.chars().any(|c| c.is_ascii_lowercase()), s.chars().any(|c| c.is_ascii_uppercase()), s.chars().any(|c| c.is_ascii_digit()));
        let classes = [lower, upper, digit].iter().filter(|x| **x).count();
        let random = s.len() >= 20 && digit && classes >= 2 && !s.contains("--") && s.chars().filter(|c| c.is_ascii_digit()).count() >= 3;
        // JWT: ba phần base64url nối bằng dấu chấm, bắt đầu "eyJ".
        let jwt = s.starts_with("eyJ") && s.matches('.').count() == 2 && s.len() >= 30;
        if known || random || jwt {
            out.push((a, i));
        }
    }
    out
}

fn fold(s: &str) -> Vec<char> {
    s.chars().flat_map(char::to_lowercase).collect()
}

/// Che bớt cho danh sách duyệt: giữ 2 ký tự đầu (email: cả tên miền; số: 2 số cuối).
fn mask(kind: SensitiveKind, s: &str) -> String {
    let n = s.chars().count();
    match kind {
        SensitiveKind::Email => match s.split_once('@') {
            Some((u, d)) => format!("{}***@{d}", u.chars().take(2).collect::<String>()),
            None => "***".into(),
        },
        SensitiveKind::Phone | SensitiveKind::Card => format!("***{}", s.chars().filter(char::is_ascii_digit).skip(s.chars().filter(char::is_ascii_digit).count().saturating_sub(2)).collect::<String>()),
        SensitiveKind::Secret => format!("{}*** ({n})", s.chars().take(4).collect::<String>()),
        SensitiveKind::Keyword => s.to_string(),
    }
}

/// Vùng của ký tự [a, b) trong dòng (theo cột CTC nếu có, không thì chia đều), nới 12 % chiều cao.
fn sub_rect(line: &TextLine, a: usize, b: usize, n: usize) -> [f32; 4] {
    let [x0, y0, x1, y1] = line.rect;
    let (l, r) = if line.chars.len() == n && b > a {
        (line.chars[a].0, line.chars[b - 1].1)
    } else {
        let w = (x1 - x0) / n.max(1) as f32;
        (x0 + w * a as f32, x0 + w * b as f32)
    };
    let pad = (y1 - y0) * 0.12;
    [(l - pad).max(0.0), (y0 - pad).max(0.0), (r + pad).min(1.0), (y1 + pad).min(1.0)]
}

/// Mọi chỗ khớp trong các dòng của một khung.
pub fn find_hits(lines: &[TextLine], opt: &Options) -> Vec<Hit> {
    let mut out = vec![];
    for line in lines {
        let chars: Vec<char> = line.text.chars().collect();
        let n = chars.len();
        let push = |kind, a: usize, b: usize, out: &mut Vec<Hit>| {
            let s: String = chars[a..b].iter().collect();
            let key: String = s.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_lowercase).collect();
            out.push(Hit { kind, rect: sub_rect(line, a, b, n), masked: mask(kind, &s), key });
        };
        let mut taken: Vec<(usize, usize)> = vec![];
        if opt.email {
            for (a, b) in emails(&chars) {
                taken.push((a, b));
                push(SensitiveKind::Email, a, b, &mut out);
            }
        }
        let free = |a: usize, b: usize, taken: &[(usize, usize)]| !taken.iter().any(|&(x, y)| a < y && x < b);
        for (a, b, digits) in digit_runs(&chars) {
            if !free(a, b, &taken) {
                continue;
            }
            if opt.card && (13..=19).contains(&digits.len()) && luhn(&digits) {
                taken.push((a, b));
                push(SensitiveKind::Card, a, b, &mut out);
            } else if opt.phone && is_phone(&chars[a..b], &digits) {
                taken.push((a, b));
                push(SensitiveKind::Phone, a, b, &mut out);
            }
        }
        if opt.secret {
            for (a, b) in secrets(&chars) {
                if free(a, b, &taken) {
                    taken.push((a, b));
                    push(SensitiveKind::Secret, a, b, &mut out);
                }
            }
        }
        // Từ khóa: không phân biệt hoa thường, giữ nguyên dấu tiếng Việt (OCR đọc được tiếng Việt — C-3).
        let low = fold(&line.text);
        for kw in &opt.keywords {
            let k = fold(kw.trim());
            if k.is_empty() || k.len() > low.len() {
                continue;
            }
            let mut i = 0;
            while i + k.len() <= low.len() {
                if low[i..i + k.len()] == k[..] && low.len() == n {
                    push(SensitiveKind::Keyword, i, i + k.len(), &mut out);
                    i += k.len();
                } else {
                    i += 1;
                }
            }
        }
    }
    out
}

/// Một vùng che đề xuất: loại, bản che bớt, và vị trí theo thời gian (giây trên timeline).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RedactTrack {
    pub kind: SensitiveKind,
    pub masked: String,
    pub start: f64,
    pub end: f64,
    /// (giây, x0, y0, x1, y1) ở các khung đã đọc.
    pub samples: Vec<(f64, [f32; 4])>,
}

/// Nối các chỗ khớp qua các khung lấy mẫu cách nhau `step` giây: cùng chữ + gần vị trí cũ nhất → cùng
/// vùng che. Mất dấu quá 2 bước → kết thúc vùng. Vùng phủ thêm nửa bước mỗi đầu.
pub fn link(frames: &[(f64, Vec<Hit>)], step: f64) -> Vec<RedactTrack> {
    struct Open {
        key: String,
        track: RedactTrack,
        last: f64,
    }
    let center = |r: &[f32; 4]| ((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0);
    let mut open: Vec<Open> = vec![];
    let mut done = vec![];
    for (t, hits) in frames {
        let mut used = vec![false; open.len()];
        for h in hits {
            let best = open
                .iter()
                .enumerate()
                .filter(|(i, o)| !used[*i] && o.track.kind == h.kind && same_text(&o.key, &h.key) && t - o.last <= 2.0 * step + 1e-9)
                .min_by(|(_, a), (_, b)| {
                    let d = |o: &Open| {
                        let (p, q) = (center(&o.track.samples.last().unwrap().1), center(&h.rect));
                        (p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)
                    };
                    d(a).total_cmp(&d(b))
                })
                .map(|(i, _)| i);
            match best {
                Some(i) => {
                    used[i] = true;
                    open[i].track.samples.push((*t, h.rect));
                    open[i].last = *t;
                }
                None => {
                    used.push(true);
                    open.push(Open { key: h.key.clone(), last: *t, track: RedactTrack { kind: h.kind, masked: h.masked.clone(), start: *t, end: *t, samples: vec![(*t, h.rect)] } });
                }
            }
        }
        let (keep, close): (Vec<Open>, Vec<Open>) = open.into_iter().partition(|o| t - o.last <= 2.0 * step + 1e-9);
        done.extend(close);
        open = keep;
    }
    done.extend(open);
    let mut out: Vec<RedactTrack> = done
        .into_iter()
        .map(|mut o| {
            o.track.start = (o.track.samples.first().unwrap().0 - step / 2.0).max(0.0);
            o.track.end = o.last + step / 2.0;
            o.track
        })
        .collect();
    out.sort_by(|a, b| a.start.total_cmp(&b.start));
    out
}

/// Ảnh thu nhỏ 192×108 xám (trung bình từng ô) để biết khung có đổi so với khung đã đọc không. Một dòng
/// chữ nhỏ dời chỗ vẫn làm vài ô đổi rõ → so từng ô, không so trung bình cả khung.
fn thumb(rgba: &[u8], w: u32, h: u32) -> Vec<u8> {
    let (tw, th) = (192u32, 108u32);
    let mut out = vec![0u8; (tw * th) as usize];
    for ty in 0..th {
        let (y0, y1) = (ty * h / th, ((ty + 1) * h / th).max(ty * h / th + 1).min(h));
        for tx in 0..tw {
            let (x0, x1) = (tx * w / tw, ((tx + 1) * w / tw).max(tx * w / tw + 1).min(w));
            let (mut sum, mut n) = (0u32, 0u32);
            for y in (y0..y1).step_by(2) {
                for x in (x0..x1).step_by(2) {
                    let i = ((y * w + x) * 4) as usize;
                    sum += (rgba[i] as u32 * 3 + rgba[i + 1] as u32 * 6 + rgba[i + 2] as u32) / 10;
                    n += 1;
                }
            }
            out[(ty * tw + tx) as usize] = (sum / n.max(1)) as u8;
        }
    }
    out
}

/// Khoảng cách sửa (Levenshtein) giữa hai chuỗi, theo ký tự.
fn edit_distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + usize::from(a[i - 1] != b[j - 1]));
        }
        prev = cur;
    }
    prev[b.len()]
}

/// Cùng một chữ dù OCR đọc lệch vài ký tự giữa các khung ("nguyen.van.a" / "nguyen.vana").
fn same_text(a: &str, b: &str) -> bool {
    let n = a.chars().count().max(b.chars().count()).max(1);
    a == b || edit_distance(a, b) * 4 <= n
}

/// Thống kê lần quét (hiện ở nhật ký / bài kiểm).
#[derive(Debug, Clone, Default)]
pub struct ScanStats {
    pub frames: usize,
    /// Khung phải chạy OCR (khung không đổi dùng lại kết quả khung trước).
    pub ocr_frames: usize,
    pub lines: usize,
}

/// E19: quét timeline mỗi `step` giây từ 0 tới `total`: `frame(t)` dựng khung (RGBA, rộng, cao) tại `t`;
/// khung gần như không đổi so với khung đã đọc → dùng lại kết quả. `hold` bật (đang quay) → chờ;
/// `cancel` → dừng. Trả về các vùng che đề xuất đã nối qua các khung.
#[allow(clippy::too_many_arguments)]
pub fn scan(
    total: f64,
    step: f64,
    mut frame: impl FnMut(f64) -> Option<(Vec<u8>, u32, u32)>,
    ocr: &mut crate::ocr::Ocr,
    opt: &Options,
    cancel: &std::sync::atomic::AtomicBool,
    hold: &std::sync::atomic::AtomicBool,
    mut progress: impl FnMut(f32),
) -> anyhow::Result<(Vec<RedactTrack>, ScanStats)> {
    use std::sync::atomic::Ordering;
    let step = step.clamp(0.1, 5.0);
    let mut stats = ScanStats::default();
    let mut frames: Vec<(f64, Vec<Hit>)> = vec![];
    let mut last: Option<(Vec<u8>, Vec<Hit>)> = None;
    let n = (total / step).ceil().max(1.0) as usize;
    for k in 0..n {
        while hold.load(Ordering::Relaxed) && !cancel.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        anyhow::ensure!(!cancel.load(Ordering::Relaxed), "cancelled");
        let t = (k as f64 * step).min((total - 0.01).max(0.0));
        let Some((rgba, w, h)) = frame(t) else { continue };
        stats.frames += 1;
        let th = thumb(&rgba, w, h);
        let same = last.as_ref().is_some_and(|(p, _)| p.iter().zip(&th).all(|(a, b)| (*a as i32 - *b as i32).abs() <= 3));
        let hits = if same {
            last.as_ref().unwrap().1.clone()
        } else {
            stats.ocr_frames += 1;
            // Khung đọc lỗi → bỏ khung đó (ca lỗi E19), không dừng cả lần quét.
            let lines = ocr.read(&rgba, w, h).unwrap_or_else(|e| {
                tracing::warn!("OCR lỗi ở {t:.2} s: {e:#}");
                vec![]
            });
            stats.lines += lines.len();
            let hits = find_hits(&lines, opt);
            last = Some((th, hits.clone()));
            hits
        };
        frames.push((t, hits));
        progress((k + 1) as f32 / n as f32 * 100.0);
    }
    let mut tracks = link(&frames, step);
    for t in &mut tracks {
        t.end = t.end.min(total);
    }
    Ok((tracks, stats))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str, y: f32) -> TextLine {
        TextLine { text: text.into(), rect: [0.1, y, 0.9, y + 0.03], chars: vec![] }
    }

    #[test]
    fn finds_each_kind() {
        let lines = [
            line("Liên hệ: nguyen.van.a@congty.vn hoặc 0912 345 678", 0.1),
            line("Thẻ 4111 1111 1111 1111 hết hạn 12/28", 0.2),
            line("OPENAI_API_KEY=sk-proj-Ab12Cd34Ef56Gh78Ij90", 0.3),
            line("Mã dự án: Bánh Mì Đặc Biệt", 0.4),
            line("Phiên bản 2.0.1, năm 2026, giá 150.000đ", 0.5),
        ];
        let hits = find_hits(&lines, &Options::all(vec!["bánh mì".into()]));
        let kinds: Vec<_> = hits.iter().map(|h| (h.kind, h.masked.clone())).collect();
        assert!(kinds.contains(&(SensitiveKind::Email, "ng***@congty.vn".into())), "{kinds:?}");
        assert!(kinds.contains(&(SensitiveKind::Phone, "***78".into())), "{kinds:?}");
        assert!(kinds.contains(&(SensitiveKind::Card, "***11".into())), "{kinds:?}");
        assert!(kinds.iter().any(|(k, m)| *k == SensitiveKind::Secret && m.starts_with("sk-p")), "{kinds:?}");
        assert!(kinds.contains(&(SensitiveKind::Keyword, "Bánh Mì".into())), "{kinds:?}");
        // Số phiên bản, năm, giá tiền: không phải thông tin nhạy cảm.
        assert_eq!(hits.iter().filter(|h| h.rect[1] > 0.45).count(), 0, "{kinds:?}");
        // Vùng email nằm trong dòng, trước số điện thoại.
        let e = hits.iter().find(|h| h.kind == SensitiveKind::Email).unwrap();
        let p = hits.iter().find(|h| h.kind == SensitiveKind::Phone).unwrap();
        assert!(e.rect[0] > 0.1 && e.rect[2] < p.rect[0], "{:?} {:?}", e.rect, p.rect);
    }

    #[test]
    fn links_scrolling_text_into_one_track() {
        let h = |y: f32| find_hits(&[line("mail: an@vidu.com", y)], &Options::all(vec![]));
        let frames: Vec<(f64, Vec<Hit>)> = (0..6).map(|i| (i as f64 * 0.5, h(0.8 - i as f32 * 0.1))).chain([(5.0, h(0.2))]).collect();
        let tracks = link(&frames, 0.5);
        assert_eq!(tracks.len(), 2, "{tracks:?}");
        assert_eq!(tracks[0].samples.len(), 6);
        assert!((tracks[0].start - 0.0).abs() < 1e-9 && (tracks[0].end - 2.75).abs() < 1e-9);
        assert!(tracks[0].samples[5].1[1] < tracks[0].samples[0].1[1]);
    }
}
