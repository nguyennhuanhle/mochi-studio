//! Nhận diện tiếng nói bằng Silero VAD v6 (MIT, 2,3 MB, đi kèm app) qua ONNX Runtime đã có sẵn.
//! Đầu vào 16 kHz mono; mỗi khối 512 mẫu (32 ms) cho một xác suất có tiếng nói.

use anyhow::Context;
use ort::{session::Session, value::TensorRef};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

const MODEL: &[u8] = include_bytes!("../assets/silero_vad.onnx");
pub const RATE: usize = 16_000;
pub const CHUNK: usize = 512;
/// Mô hình cần 64 mẫu cuối của khối trước làm ngữ cảnh.
const CONTEXT: usize = 64;
pub const CHUNK_SECS: f64 = CHUNK as f64 / RATE as f64;

/// Xác suất có tiếng nói của từng khối 32 ms. `hold` bật (đang quay) → đứng chờ; `cancel` → dừng.
pub fn speech_probs(pcm: &[f32], cancel: &AtomicBool, hold: &Arc<AtomicBool>, mut progress: impl FnMut(f32)) -> anyhow::Result<Vec<f32>> {
    cap_camera_effects::initialize_onnx_runtime()?;
    let mut session = Session::builder()
        .context("ONNX session builder")?
        .with_intra_threads(1)
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .commit_from_memory(MODEL)
        .context("không mở được model Silero VAD")?;
    let mut state = vec![0f32; 2 * 128];
    let mut input = vec![0f32; CONTEXT + CHUNK];
    let sr = [RATE as i64];
    let n = pcm.len() / CHUNK;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        while hold.load(Ordering::Relaxed) && !cancel.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        anyhow::ensure!(!cancel.load(Ordering::Relaxed), "cancelled");
        input.copy_within(CHUNK.., 0);
        input[CONTEXT..].copy_from_slice(&pcm[i * CHUNK..(i + 1) * CHUNK]);
        let outputs = session
            .run(ort::inputs![
                "input" => TensorRef::from_array_view(([1usize, CONTEXT + CHUNK], &*input))?,
                "state" => TensorRef::from_array_view(([2usize, 1, 128], &*state))?,
                "sr" => TensorRef::from_array_view(([0usize; 0], &sr[..]))?,
            ])
            .context("Silero VAD")?;
        let (_, p) = outputs["output"].try_extract_tensor::<f32>()?;
        out.push(p[0]);
        let (_, s) = outputs["stateN"].try_extract_tensor::<f32>()?;
        state.copy_from_slice(s);
        if i % 500 == 0 {
            progress(i as f32 / n.max(1) as f32 * 100.0);
        }
    }
    Ok(out)
}

/// Các đoạn có tiếng nói (giây) từ xác suất từng khối — ngưỡng có trễ như Silero gợi ý: vào ≥ 0,5,
/// ra < 0,35; nghỉ ngắn hơn `min_gap` không tính là kết thúc; đoạn nói ngắn hơn 0,25 s bị bỏ.
pub fn speech_segments(probs: &[f32], min_gap: f64) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = Vec::new();
    let mut start: Option<usize> = None;
    let mut last_speech = 0usize;
    for (i, &p) in probs.iter().enumerate() {
        if p >= 0.5 {
            if start.is_none() {
                start = Some(i);
            }
            last_speech = i;
        } else if p < 0.35
            && let Some(s) = start
            && (i - last_speech) as f64 * CHUNK_SECS >= min_gap
        {
            out.push((s as f64 * CHUNK_SECS, (last_speech + 1) as f64 * CHUNK_SECS));
            start = None;
        }
    }
    if let Some(s) = start {
        out.push((s as f64 * CHUNK_SECS, (last_speech + 1) as f64 * CHUNK_SECS));
    }
    out.retain(|(a, b)| b - a >= 0.25);
    out
}
