//! C02 (v2): ghép ảnh chụp cuộn trang. Mỗi lần cuộn chụp lại cùng một vùng; tìm độ dời dọc giữa hai
//! khung bằng chữ ký từng hàng (xám, ~96 cột), bỏ qua phần trên / dưới đứng yên (thanh tiêu đề, thanh
//! công cụ, footer cố định), rồi nối phần mới lộ ra. Không tìm được chỗ nối → dừng, giữ phần đã ghép.

/// Số cột lấy mẫu cho chữ ký hàng.
const COLS: usize = 96;
/// Sai khác trung bình (xám 0–255) tối đa để coi là khớp.
const MATCH: f32 = 2.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Thêm được n hàng mới.
    Appended(u32),
    /// Khung giống hệt khung trước — hết trang.
    End,
    /// Không tìm được chỗ nối.
    NoMatch,
}

pub struct Stitcher {
    width: u32,
    height: u32,
    /// Phần thân đã ghép (RGBA).
    body: Vec<u8>,
    footer: Vec<u8>,
    top: u32,
    bottom: u32,
    first: bool,
    last: Vec<u8>,
    last_sig: Vec<f32>,
}

fn signature(rgba: &[u8], w: u32, h: u32) -> Vec<f32> {
    let cols: Vec<u32> = (0..COLS).map(|i| (i as u32 * 2 + 1) * w / (COLS as u32 * 2)).collect();
    let mut out = Vec::with_capacity(h as usize * COLS);
    for y in 0..h {
        for &x in &cols {
            let i = ((y * w + x) * 4) as usize;
            out.push(rgba[i] as f32 * 0.299 + rgba[i + 1] as f32 * 0.587 + rgba[i + 2] as f32 * 0.114);
        }
    }
    out
}

fn row_diff(a: &[f32], ra: u32, b: &[f32], rb: u32) -> f32 {
    let (a, b) = (&a[ra as usize * COLS..(ra as usize + 1) * COLS], &b[rb as usize * COLS..(rb as usize + 1) * COLS]);
    a.iter().zip(b).map(|(p, q)| (p - q).abs()).sum::<f32>() / COLS as f32
}

impl Stitcher {
    pub fn new(first: &[u8], width: u32, height: u32) -> Self {
        Self { width, height, body: first.to_vec(), footer: vec![], top: 0, bottom: 0, first: true, last: first.to_vec(), last_sig: signature(first, width, height) }
    }

    pub fn height(&self) -> u32 {
        (self.body.len() + self.footer.len()) as u32 / (self.width * 4)
    }

    pub fn push(&mut self, frame: &[u8]) -> Step {
        let (w, h) = (self.width, self.height);
        let sig = signature(frame, w, h);
        let same = |r: u32| row_diff(&self.last_sig, r, &sig, r) < 0.5;
        if (0..h).all(same) {
            return Step::End;
        }
        if self.first {
            // Phần trên / dưới không đổi khi cuộn = cố định (tối đa 1/3 khung mỗi phía).
            self.top = (0..h / 3).take_while(|&r| same(r)).count() as u32;
            self.bottom = (0..h / 3).take_while(|&r| same(h - 1 - r)).count() as u32;
        }
        let (t, b) = (self.top, self.bottom);
        let content = h.saturating_sub(t + b);
        if content < 48 {
            return Step::NoMatch;
        }
        // Độ dời o: hàng r của khung mới = hàng r + o của khung trước (trong vùng nội dung).
        let mut best = (f32::MAX, 0u32);
        for o in 1..content.saturating_sub(24) {
            let overlap = content - o;
            let step = (overlap / 160).max(1);
            let (mut sum, mut n) = (0f32, 0u32);
            let mut r = 0;
            while r < overlap {
                sum += row_diff(&self.last_sig, t + r + o, &sig, t + r);
                n += 1;
                if n % 16 == 0 && sum / n as f32 > best.0 {
                    break;
                }
                r += step;
            }
            let d = sum / n.max(1) as f32;
            if d < best.0 {
                best = (d, o);
            }
        }
        if best.0 > MATCH || best.1 == 0 {
            return Step::NoMatch;
        }
        let o = best.1;
        let row = (w * 4) as usize;
        if self.first {
            // Tách footer cố định của khung đầu; thân = phần còn lại.
            let cut = (h - b) as usize * row;
            self.footer = self.body.split_off(cut);
            self.first = false;
        }
        // Hàng mới lộ ra: [t + content − o, t + content) của khung mới.
        let from = (t + content - o) as usize * row;
        let to = (t + content) as usize * row;
        self.body.extend_from_slice(&frame[from..to]);
        self.last = frame.to_vec();
        self.last_sig = sig;
        Step::Appended(o)
    }

    /// Ảnh ghép xong (RGBA, rộng, cao).
    pub fn finish(mut self) -> (Vec<u8>, u32, u32) {
        let h = self.height();
        self.body.extend_from_slice(&self.footer);
        (self.body, self.width, h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Trang dài 2000 hàng (hoa văn giả ngẫu nhiên theo hàng), header 40 hàng + footer 30 hàng cố định.
    fn page(w: u32) -> Vec<u8> {
        let mut v = Vec::with_capacity((w * 2000 * 4) as usize);
        let mut s: u32 = 12345;
        for y in 0..2000u32 {
            for x in 0..w {
                s = s.wrapping_mul(1_103_515_245).wrapping_add(12345);
                let base = ((y * 37 + x / 7) % 255) as u8;
                let noise = (s >> 24) as u8 / 8;
                v.extend_from_slice(&[base.wrapping_add(noise), (y % 200) as u8, (x % 250) as u8, 255]);
            }
        }
        v
    }

    fn view(page: &[u8], w: u32, scroll: u32) -> Vec<u8> {
        let row = (w * 4) as usize;
        let mut out = vec![];
        out.extend(std::iter::repeat_n([20u8, 30, 200, 255], (w * 40) as usize).flatten());
        out.extend_from_slice(&page[scroll as usize * row..(scroll + 430) as usize * row]);
        out.extend(std::iter::repeat_n([240u8, 240, 240, 255], (w * 30) as usize).flatten());
        out
    }

    #[test]
    fn stitches_with_fixed_header_and_footer() {
        let w = 300;
        let p = page(w);
        let mut st = Stitcher::new(&view(&p, w, 0), w, 500);
        let mut scroll = 0;
        loop {
            let next = (scroll + 173).min(2000 - 430);
            let r = st.push(&view(&p, w, next));
            if next == scroll {
                assert_eq!(r, Step::End);
                break;
            }
            assert_eq!(r, Step::Appended(next - scroll), "cuộn {scroll} → {next}");
            scroll = next;
        }
        let (img, iw, ih) = st.finish();
        assert_eq!((iw, ih), (w, 40 + 2000 + 30));
        let row = (w * 4) as usize;
        assert_eq!(&img[40 * row..(40 + 2000) * row], &p[..], "thân ghép phải đúng trang gốc");
        assert_eq!(&img[..4], &[20, 30, 200, 255]);
        assert_eq!(&img[img.len() - 4..], &[240, 240, 240, 255]);
    }

    #[test]
    fn unrelated_frame_is_no_match() {
        let w = 200;
        let p = page(w);
        let mut st = Stitcher::new(&view(&p, w, 0), w, 500);
        let mut other = view(&p, w, 900);
        for px in other.chunks_exact_mut(4).skip((w * 40) as usize).take((w * 430) as usize) {
            px[0] = 255 - px[0];
            px[1] = px[1] / 3;
        }
        assert_eq!(st.push(&other), Step::NoMatch);
    }
}
