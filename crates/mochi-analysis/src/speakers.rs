//! E25 / B4 (v2): tách người nói theo dòng phụ đề. Mỗi dòng đủ dài → embedding giọng (3D-Speaker CAM++,
//! Apache-2.0, tải khi người dùng đồng ý) từ đặc trưng fbank kiểu Kaldi → gom cụm (liên kết trung bình,
//! khoảng cách cosine) → "Người 1 / Người 2…" theo thứ tự xuất hiện. Dòng quá ngắn gán theo cụm gần nhất.
//! Chỉ một cụm → không gắn nhãn (ca lỗi E25).

use anyhow::Context;
use ort::{session::Session, value::TensorRef};
use realfft::RealFftPlanner;
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

pub const RATE: usize = 16_000;
const FRAME: usize = 400; // 25 ms
const SHIFT: usize = 160; // 10 ms
const NFFT: usize = 512;
const MELS: usize = 80;
/// Dòng phụ đề ngắn hơn → không tính embedding riêng (gán theo cụm gần nhất).
const MIN_SECS: f64 = 0.8;

fn mel(f: f64) -> f64 {
    1127.0 * (1.0 + f / 700.0).ln()
}

/// Bộ lọc mel tam giác kiểu Kaldi (20 Hz → Nyquist).
fn mel_banks() -> Vec<Vec<(usize, f32)>> {
    let (lo, hi) = (mel(20.0), mel(RATE as f64 / 2.0));
    let step = (hi - lo) / (MELS + 1) as f64;
    (0..MELS)
        .map(|m| {
            let (l, c, r) = (lo + m as f64 * step, lo + (m + 1) as f64 * step, lo + (m + 2) as f64 * step);
            (0..NFFT / 2)
                .filter_map(|k| {
                    let f = mel(k as f64 * RATE as f64 / NFFT as f64);
                    let w = if f > l && f <= c { (f - l) / (c - l) } else if f > c && f < r { (r - f) / (r - c) } else { 0.0 };
                    (w > 0.0).then_some((k, w as f32))
                })
                .collect()
        })
        .collect()
}

/// Fbank 80 chiều (log năng lượng mel), khung 25 ms / bước 10 ms, cửa sổ Povey, tiền nhấn 0,97, bỏ DC;
/// mẫu giữ nguyên trong [-1, 1] (model CAM++ của sherpa-onnx đặt normalize_samples = 1); trừ trung bình theo thời gian (global-mean).
pub fn fbank(pcm: &[f32]) -> Vec<[f32; MELS]> {
    if pcm.len() < FRAME {
        return vec![];
    }
    let banks = mel_banks();
    let window: Vec<f32> = (0..FRAME).map(|i| (0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / (FRAME - 1) as f64).cos()).powf(0.85) as f32).collect();
    let mut planner = RealFftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(NFFT);
    let (mut buf, mut spec) = (fft.make_input_vec(), fft.make_output_vec());
    let n = 1 + (pcm.len() - FRAME) / SHIFT;
    let mut out = Vec::with_capacity(n);
    for t in 0..n {
        let frame: Vec<f32> = pcm[t * SHIFT..t * SHIFT + FRAME].to_vec();
        let mean = frame.iter().sum::<f32>() / FRAME as f32;
        buf.iter_mut().for_each(|v| *v = 0.0);
        for i in 0..FRAME {
            let x = frame[i] - mean;
            let prev = if i == 0 { x } else { frame[i - 1] - mean };
            buf[i] = (x - 0.97 * prev) * window[i];
        }
        if fft.process(&mut buf, &mut spec).is_err() {
            continue;
        }
        let power: Vec<f32> = spec.iter().map(|c| c.norm_sqr()).collect();
        let mut row = [0f32; MELS];
        for (m, bank) in banks.iter().enumerate() {
            let e: f32 = bank.iter().map(|(k, w)| power[*k] * w).sum();
            row[m] = e.max(f32::EPSILON).ln();
        }
        out.push(row);
    }
    let mut mean = [0f32; MELS];
    for r in &out {
        for m in 0..MELS {
            mean[m] += r[m] / out.len() as f32;
        }
    }
    for r in &mut out {
        for m in 0..MELS {
            r[m] -= mean[m];
        }
    }
    out
}

pub struct Embedder {
    session: Session,
}

impl Embedder {
    pub fn open(model: &Path) -> anyhow::Result<Self> {
        cap_camera_effects::initialize_onnx_runtime()?;
        let session = Session::builder()
            .context("ONNX session builder")?
            .with_intra_threads(4)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .commit_from_file(model)
            .context("không mở được model CAM++")?;
        Ok(Self { session })
    }

    /// Embedding (đã chuẩn hóa độ dài = 1) của một đoạn tiếng 16 kHz.
    pub fn embed(&mut self, pcm: &[f32]) -> anyhow::Result<Vec<f32>> {
        let feats = fbank(pcm);
        anyhow::ensure!(!feats.is_empty(), "đoạn quá ngắn");
        let flat: Vec<f32> = feats.iter().flatten().copied().collect();
        let name = self.session.inputs()[0].name().to_string();
        let out = self.session.run(ort::inputs![name.as_str() => TensorRef::from_array_view(([1usize, feats.len(), MELS], &*flat))?]).context("CAM++")?;
        let (_, e) = out[0].try_extract_tensor::<f32>()?;
        let norm = e.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-9);
        Ok(e.iter().map(|v| v / norm).collect())
    }
}

fn cos(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// Gom cụm liên kết trung bình: gộp hai cụm giống nhau nhất (cosine trung bình) tới khi < `threshold`.
pub fn cluster(embs: &[Vec<f32>], threshold: f32) -> Vec<usize> {
    let mut clusters: Vec<Vec<usize>> = (0..embs.len()).map(|i| vec![i]).collect();
    loop {
        let mut best = (f32::MIN, 0, 0);
        for i in 0..clusters.len() {
            for j in i + 1..clusters.len() {
                let mut s = 0.0;
                for &a in &clusters[i] {
                    for &b in &clusters[j] {
                        s += cos(&embs[a], &embs[b]);
                    }
                }
                let s = s / (clusters[i].len() * clusters[j].len()) as f32;
                if s > best.0 {
                    best = (s, i, j);
                }
            }
        }
        if clusters.len() < 2 || best.0 < threshold {
            break;
        }
        let merged = clusters.remove(best.2);
        clusters[best.1].extend(merged);
    }
    let mut label = vec![0; embs.len()];
    for (c, members) in clusters.iter().enumerate() {
        for &m in members {
            label[m] = c;
        }
    }
    label
}

/// Người nói của từng dòng (giây trên `pcm` 16 kHz): None khi không xác định / chỉ một người nói.
pub fn label_lines(pcm: &[f32], lines: &[(f64, f64)], model: &Path, threshold: f32, cancel: &AtomicBool, mut progress: impl FnMut(f32)) -> anyhow::Result<Vec<Option<u32>>> {
    let mut emb = Embedder::open(model)?;
    let mut embs: Vec<Option<Vec<f32>>> = Vec::with_capacity(lines.len());
    for (i, &(a, b)) in lines.iter().enumerate() {
        anyhow::ensure!(!cancel.load(Ordering::Relaxed), "cancelled");
        let (s, e) = ((a * RATE as f64) as usize, ((b * RATE as f64) as usize).min(pcm.len()));
        embs.push(if b - a >= MIN_SECS && e > s { emb.embed(&pcm[s..e]).ok() } else { None });
        progress((i + 1) as f32 / lines.len().max(1) as f32 * 100.0);
    }
    let known: Vec<usize> = (0..embs.len()).filter(|&i| embs[i].is_some()).collect();
    let vecs: Vec<Vec<f32>> = known.iter().map(|&i| embs[i].clone().unwrap()).collect();
    if vecs.len() < 2 {
        return Ok(vec![None; lines.len()]);
    }
    let raw = cluster(&vecs, threshold);
    // Đánh số lại theo thứ tự xuất hiện.
    let mut order: Vec<usize> = vec![];
    for &c in &raw {
        if !order.contains(&c) {
            order.push(c);
        }
    }
    if order.len() < 2 {
        return Ok(vec![None; lines.len()]);
    }
    let mut out = vec![None; lines.len()];
    for (k, &i) in known.iter().enumerate() {
        out[i] = Some(order.iter().position(|&c| c == raw[k]).unwrap() as u32);
    }
    // Dòng ngắn: theo dòng có nhãn gần nhất về thời gian (thường cùng người đang nói).
    for i in 0..out.len() {
        if out[i].is_none() {
            let near = (0..out.len()).filter(|&j| out[j].is_some() && embs[j].is_some()).min_by(|&a, &b| {
                let d = |j: usize| (lines[j].0 - lines[i].0).abs();
                d(a).total_cmp(&d(b))
            });
            out[i] = near.and_then(|j| out[j]);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clusters_two_groups() {
        let a = |x: f32| vec![1.0, x, 0.0];
        let b = |x: f32| vec![0.0, x, 1.0];
        let n = |v: Vec<f32>| {
            let s = v.iter().map(|x| x * x).sum::<f32>().sqrt();
            v.into_iter().map(|x| x / s).collect::<Vec<_>>()
        };
        let e = vec![n(a(0.1)), n(b(0.1)), n(a(0.2)), n(b(0.0)), n(a(0.0))];
        let l = cluster(&e, 0.5);
        assert_eq!(l[0], l[2]);
        assert_eq!(l[0], l[4]);
        assert_eq!(l[1], l[3]);
        assert_ne!(l[0], l[1]);
    }

    #[test]
    fn fbank_shape() {
        let pcm: Vec<f32> = (0..16_000).map(|i| (i as f32 * 0.05).sin() * 0.3).collect();
        let f = fbank(&pcm);
        assert_eq!(f.len(), 1 + (16_000 - 400) / 160);
    }
}
