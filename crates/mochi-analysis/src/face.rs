//! E24 / B3 (v2): dò mặt trên khung webcam bằng YuNet 2023mar (OpenCV Zoo, MIT, 0,23 MB, đi kèm app)
//! qua ONNX Runtime đã có. Đầu vào 640×640 BGR (giữ nguyên 0–255); ảnh được thu nhỏ giữ tỉ lệ rồi đệm
//! đen phải / dưới. Đầu ra 3 tầng lưới (bước 8 / 16 / 32): điểm = √(cls × obj), hộp = (cột + dx, hàng +
//! dy) × bước, rộng / cao = e^(dw / dh) × bước — như `FaceDetectorYN` của OpenCV.

use anyhow::Context;
use ort::{session::Session, value::TensorRef};

const MODEL: &[u8] = include_bytes!("../assets/yunet_2023mar.onnx");
const SIZE: usize = 640;

/// Một khuôn mặt (tọa độ chuẩn hóa 0–1 theo khung webcam).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Face {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub score: f32,
}

impl Face {
    pub fn center(&self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
}

pub struct FaceDetector {
    session: Session,
}

fn iou(a: &Face, b: &Face) -> f32 {
    let (x0, y0) = (a.x.max(b.x), a.y.max(b.y));
    let (x1, y1) = ((a.x + a.w).min(b.x + b.w), (a.y + a.h).min(b.y + b.h));
    let inter = (x1 - x0).max(0.0) * (y1 - y0).max(0.0);
    inter / (a.w * a.h + b.w * b.h - inter).max(1e-9)
}

impl FaceDetector {
    pub fn new() -> anyhow::Result<Self> {
        cap_camera_effects::initialize_onnx_runtime()?;
        let session = Session::builder()
            .context("ONNX session builder")?
            .with_intra_threads(2)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .commit_from_memory(MODEL)
            .context("không mở được model YuNet")?;
        Ok(Self { session })
    }

    /// Các mặt trên ảnh RGBA `w`×`h`, điểm ≥ `min_score`, đã lọc trùng (NMS 0,3), mặt to nhất trước.
    pub fn detect(&mut self, rgba: &[u8], w: u32, h: u32, min_score: f32) -> anyhow::Result<Vec<Face>> {
        let scale = SIZE as f32 / w.max(h) as f32;
        let (sw, sh) = (((w as f32 * scale).round() as u32).max(1), ((h as f32 * scale).round() as u32).max(1));
        let img = image::RgbaImage::from_raw(w, h, rgba.to_vec()).context("ảnh sai kích thước")?;
        let img = image::imageops::resize(&img, sw, sh, image::imageops::FilterType::Triangle);
        let plane = SIZE * SIZE;
        let mut x = vec![0f32; 3 * plane];
        for (px, py, p) in img.enumerate_pixels() {
            let i = py as usize * SIZE + px as usize;
            x[i] = p[2] as f32;
            x[plane + i] = p[1] as f32;
            x[2 * plane + i] = p[0] as f32;
        }
        let out = self.session.run(ort::inputs!["input" => TensorRef::from_array_view(([1usize, 3, SIZE, SIZE], &*x))?]).context("YuNet")?;
        let mut faces = vec![];
        for stride in [8usize, 16, 32] {
            let get = |name: String| -> anyhow::Result<Vec<f32>> { Ok(out[name.as_str()].try_extract_tensor::<f32>()?.1.to_vec()) };
            let (cls, obj, bbox) = (get(format!("cls_{stride}"))?, get(format!("obj_{stride}"))?, get(format!("bbox_{stride}"))?);
            let cols = SIZE / stride;
            for (i, (c, o)) in cls.iter().zip(&obj).enumerate() {
                let score = (c.clamp(0.0, 1.0) * o.clamp(0.0, 1.0)).sqrt();
                if score < min_score {
                    continue;
                }
                let (r, col) = (i / cols, i % cols);
                let b = &bbox[i * 4..i * 4 + 4];
                let (cx, cy) = ((col as f32 + b[0]) * stride as f32, (r as f32 + b[1]) * stride as f32);
                let (bw, bh) = (b[2].exp() * stride as f32, b[3].exp() * stride as f32);
                // Về tọa độ ảnh gốc (bỏ phần đệm), chuẩn hóa.
                let f = Face {
                    x: ((cx - bw / 2.0) / scale / w as f32).clamp(0.0, 1.0),
                    y: ((cy - bh / 2.0) / scale / h as f32).clamp(0.0, 1.0),
                    w: (bw / scale / w as f32).min(1.0),
                    h: (bh / scale / h as f32).min(1.0),
                    score,
                };
                if f.w > 0.0 && f.h > 0.0 {
                    faces.push(f);
                }
            }
        }
        faces.sort_by(|a, b| b.score.total_cmp(&a.score));
        let mut kept: Vec<Face> = vec![];
        for f in faces {
            if kept.iter().all(|k| iou(k, &f) < 0.3) {
                kept.push(f);
            }
        }
        kept.sort_by(|a, b| (b.w * b.h).total_cmp(&(a.w * a.h)));
        Ok(kept)
    }
}

/// Khung cắt webcam bám theo mặt, mượt theo thời gian: `samples` = (giây, mặt to nhất nếu thấy).
/// Trả về (giây, tâm x, tâm y, cỡ) — cỡ = phần cạnh ngắn của khung webcam giữ lại (0,35–1). Đoạn không
/// thấy mặt giữ khung thường (tâm giữa, cỡ 1) — ca lỗi E24. Làm mượt bằng trung bình mũ hai chiều
/// (hằng số thời gian `smooth` giây) để khung không giật.
pub fn framing(samples: &[(f64, Option<Face>)], aspect: f32, smooth: f64) -> Vec<(f64, f32, f32, f32)> {
    let raw: Vec<(f64, f32, f32, f32)> = samples
        .iter()
        .map(|(t, f)| match f {
            Some(f) => {
                let (cx, cy) = f.center();
                // Mặt chiếm ~45 % chiều cao khung cắt; khung cắt vuông theo cạnh ngắn của webcam.
                let short = if aspect >= 1.0 { f.h } else { f.w * aspect };
                let size = (short / 0.45).clamp(0.35, 1.0);
                (*t, cx, cy - f.h * 0.08, size)
            }
            None => (*t, 0.5, 0.5, 1.0),
        })
        .collect();
    if raw.len() < 2 {
        return raw;
    }
    let mut out = raw.clone();
    for pass in 0..2 {
        let idx: Vec<usize> = if pass == 0 { (0..out.len()).collect() } else { (0..out.len()).rev().collect() };
        let mut prev: Option<(f64, f32, f32, f32)> = None;
        for i in idx {
            if let Some(p) = prev {
                let dt = (out[i].0 - p.0).abs();
                let a = (1.0 - (-dt / smooth.max(1e-3)).exp()) as f32;
                out[i].1 = p.1 + (out[i].1 - p.1) * a;
                out[i].2 = p.2 + (out[i].2 - p.2) * a;
                out[i].3 = p.3 + (out[i].3 - p.3) * a;
            }
            prev = Some(out[i]);
        }
    }
    out
}
