//! E19 / A8 (v2): đọc chữ trên khung hình, chạy trên máy qua ONNX Runtime đã có. Đọc được tiếng Việt có
//! dấu (quyết định C-3):
//! - Dò dòng chữ: PP-OCRv5 mobile det (PaddlePaddle, Apache-2.0) — bản đồ xác suất "có chữ" kiểu DB.
//!   Chữ giao diện nằm ngang nên lấy vùng liên thông + nới theo công thức "unclip" của DB thay cho đa
//!   giác xoay.
//! - Đọc dòng: EasyOCR `latin_g2` (JaidedAI, Apache-2.0; bản ONNX của sceptre) — CRNN + CTC, đủ 146 chữ
//!   tiếng Việt có dấu + đ. Như EasyOCR: chỉ giữ ký tự tiếng Việt + chữ số + ký hiệu ASCII (bỏ chữ
//!   ngoại như å, ø dễ đọc nhầm). Vị trí từng ký tự lấy theo cột CTC → vùng che vừa khít chỗ khớp.
//! Hai model tải khi người dùng đồng ý (`mochi-models`, id `ocr-vi`, có kiểm SHA-256).

use crate::redact::TextLine;
use anyhow::Context;
use ort::{session::Session, value::TensorRef};
use std::path::Path;

const CHARS: &str = include_str!("../assets/latin_g2_chars.txt");
const VI: &str = include_str!("../assets/vi_chars.txt");
const SYMBOLS: &str = "0123456789!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~ ";

/// Ngưỡng của PP-OCRv5 mobile det (inference.yml): điểm ảnh 0,3; điểm trung bình vùng 0,6; nới 1,5.
const THRESH: f32 = 0.3;
const BOX_THRESH: f32 = 0.6;
const UNCLIP: f32 = 1.5;
const REC_H: u32 = 64;

pub struct Ocr {
    det: Session,
    rec: Session,
    /// Lớp i (≥ 1) = ký tự `classes[i]`; lớp 0 = trống (CTC blank).
    classes: Vec<char>,
    allowed: Vec<bool>,
}

fn session(path: &Path) -> anyhow::Result<Session> {
    Session::builder()
        .context("ONNX session builder")?
        .with_intra_threads(4)
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .commit_from_file(path)
        .with_context(|| format!("không mở được model {}", path.display()))
}

impl Ocr {
    pub fn open(det: &Path, rec: &Path) -> anyhow::Result<Self> {
        cap_camera_effects::initialize_onnx_runtime()?;
        let mut classes = vec!['\0'];
        classes.extend(CHARS.chars());
        let allowed = classes.iter().enumerate().map(|(i, c)| i > 0 && (VI.contains(*c) || SYMBOLS.contains(*c))).collect();
        Ok(Self { det: session(det)?, rec: session(rec)?, classes, allowed })
    }

    /// Các dòng chữ trên ảnh RGBA `w`×`h` (tọa độ chuẩn hóa 0–1).
    pub fn read(&mut self, rgba: &[u8], w: u32, h: u32) -> anyhow::Result<Vec<TextLine>> {
        let boxes = self.detect(rgba, w, h)?;
        let gray: Vec<u8> = rgba.chunks_exact(4).map(|p| ((p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114) / 1000) as u8).collect();
        let mut out = Vec::with_capacity(boxes.len());
        for b in boxes {
            // Một dòng đọc lỗi → bỏ dòng đó, không dừng cả khung (ca lỗi E19).
            match self.recognize(&gray, w, h, b) {
                Ok(Some(line)) => out.push(line),
                Ok(None) => {}
                Err(e) => tracing::debug!("OCR bỏ một dòng: {e:#}"),
            }
        }
        Ok(out)
    }

    /// Vùng chữ (x0, y0, x1, y1) theo pixel của ảnh gốc.
    fn detect(&mut self, rgba: &[u8], w: u32, h: u32) -> anyhow::Result<Vec<[u32; 4]>> {
        let (dw, dh) = (((w + 16) / 32 * 32).clamp(32, 4000), ((h + 16) / 32 * 32).clamp(32, 4000));
        let img = image::RgbaImage::from_raw(w, h, rgba.to_vec()).context("ảnh sai kích thước")?;
        let img = if (dw, dh) == (w, h) { img } else { image::imageops::resize(&img, dw, dh, image::imageops::FilterType::Triangle) };
        // BGR, chuẩn hóa ImageNet theo thứ tự kênh của PaddleOCR (ảnh đọc bằng OpenCV).
        let (mean, std) = ([0.485f32, 0.456, 0.406], [0.229f32, 0.224, 0.225]);
        let plane = (dw * dh) as usize;
        let mut x = vec![0f32; 3 * plane];
        for (i, p) in img.pixels().enumerate() {
            let bgr = [p[2], p[1], p[0]];
            for c in 0..3 {
                x[c * plane + i] = (bgr[c] as f32 / 255.0 - mean[c]) / std[c];
            }
        }
        let outputs = self.det.run(ort::inputs!["x" => TensorRef::from_array_view(([1usize, 3, dh as usize, dw as usize], &*x))?]).context("OCR dò chữ")?;
        let (_, prob) = outputs[0].try_extract_tensor::<f32>()?;
        let (sx, sy) = (w as f32 / dw as f32, h as f32 / dh as f32);
        Ok(components(prob, dw as usize, dh as usize)
            .into_iter()
            .filter_map(|(x0, y0, x1, y1, score)| {
                let (bw, bh) = ((x1 - x0 + 1) as f32, (y1 - y0 + 1) as f32);
                if bw.min(bh) < 3.0 || score < BOX_THRESH {
                    return None;
                }
                let d = bw * bh * UNCLIP / (2.0 * (bw + bh));
                let r = [
                    ((x0 as f32 - d) * sx).max(0.0) as u32,
                    ((y0 as f32 - d) * sy).max(0.0) as u32,
                    (((x1 + 1) as f32 + d) * sx).min(w as f32) as u32,
                    (((y1 + 1) as f32 + d) * sy).min(h as f32) as u32,
                ];
                (r[2] > r[0] + 4 && r[3] > r[1] + 4).then_some(r)
            })
            .collect())
    }

    fn recognize(&mut self, gray: &[u8], w: u32, h: u32, b: [u32; 4]) -> anyhow::Result<Option<TextLine>> {
        let (cw, ch) = (b[2] - b[0], b[3] - b[1]);
        let crop = image::GrayImage::from_fn(cw, ch, |x, y| image::Luma([gray[((b[1] + y) * w + b[0] + x) as usize]]));
        let nw = ((REC_H as f32 * cw as f32 / ch as f32).ceil() as u32).clamp(8, 4096);
        let img = image::imageops::resize(&crop, nw, REC_H, image::imageops::FilterType::CatmullRom);
        let x: Vec<f32> = img.pixels().map(|p| (p[0] as f32 / 255.0 - 0.5) / 0.5).collect();
        let outputs = self.rec.run(ort::inputs!["image" => TensorRef::from_array_view(([1usize, 1, REC_H as usize, nw as usize], &*x))?]).context("OCR đọc chữ")?;
        let (shape, logits) = outputs[0].try_extract_tensor::<f32>()?;
        let (t_len, n_cls) = (shape[1] as usize, shape[2] as usize);
        anyhow::ensure!(n_cls == self.classes.len(), "model OCR có {n_cls} lớp, cần {}", self.classes.len());
        // Argmax trên các lớp cho phép (softmax không đổi thứ tự → so logit trực tiếp).
        let best: Vec<usize> = (0..t_len)
            .map(|t| {
                let row = &logits[t * n_cls..(t + 1) * n_cls];
                (0..n_cls).filter(|&i| i == 0 || self.allowed[i]).max_by(|&a, &b| row[a].total_cmp(&row[b])).unwrap_or(0)
            })
            .collect();
        let mut text = String::new();
        let mut cols: Vec<(usize, usize)> = vec![];
        let mut prev = 0;
        for (t, &k) in best.iter().enumerate() {
            if k != 0 && k != prev {
                text.push(self.classes[k]);
                cols.push((t, t));
            } else if k != 0 && k == prev
                && let Some(c) = cols.last_mut()
            {
                c.1 = t;
            }
            prev = k;
        }
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        // Cột CTC → khoảng ngang của từng ký tự (nửa cột mỗi bên).
        let col_w = cw as f32 / t_len as f32;
        let lead = text.chars().take_while(|c| c.is_whitespace()).count();
        let chars: Vec<(f32, f32)> = cols
            .iter()
            .skip(lead)
            .take(trimmed.chars().count())
            .map(|&(a, z)| ((b[0] as f32 + (a as f32 - 0.5).max(0.0) * col_w) / w as f32, (b[0] as f32 + (z as f32 + 1.5) * col_w).min(b[2] as f32) / w as f32))
            .collect();
        Ok(Some(TextLine {
            text: trimmed.to_string(),
            rect: [b[0] as f32 / w as f32, b[1] as f32 / h as f32, b[2] as f32 / w as f32, b[3] as f32 / h as f32],
            chars,
        }))
    }
}

/// Vùng liên thông (4 hướng) của bản đồ xác suất > THRESH: (x0, y0, x1, y1, xác suất trung bình).
fn components(prob: &[f32], w: usize, h: usize) -> Vec<(usize, usize, usize, usize, f32)> {
    let mut seen = vec![false; w * h];
    let mut out = vec![];
    let mut stack = vec![];
    for start in 0..w * h {
        if seen[start] || prob[start] <= THRESH {
            continue;
        }
        let (mut x0, mut y0, mut x1, mut y1, mut sum, mut n) = (usize::MAX, usize::MAX, 0, 0, 0f64, 0usize);
        seen[start] = true;
        stack.push(start);
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            sum += prob[i] as f64;
            n += 1;
            let mut visit = |j: usize| {
                if !seen[j] && prob[j] > THRESH {
                    seen[j] = true;
                    stack.push(j);
                }
            };
            if x > 0 {
                visit(i - 1);
            }
            if x + 1 < w {
                visit(i + 1);
            }
            if y > 0 {
                visit(i - w);
            }
            if y + 1 < h {
                visit(i + w);
            }
        }
        if out.len() < 4000 {
            out.push((x0, y0, x1, y1, (sum / n as f64) as f32));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn charset_covers_vietnamese() {
        let classes: Vec<char> = super::CHARS.chars().collect();
        assert_eq!(classes.len(), 351);
        assert!("ăâđêôơưếộữỹĐẮỰ".chars().all(|c| classes.contains(&c)));
    }
}
