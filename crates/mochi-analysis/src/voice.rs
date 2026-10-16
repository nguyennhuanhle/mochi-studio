//! E11 / A7 (v2): "Làm sạch giọng (mạnh)" bằng DPDFNet-2 48 kHz HR (Ceva, Apache-2.0, 10,5 MB, đi kèm
//! app) qua ONNX Runtime đã có. Model chạy từng khung phổ (STFT 960 mẫu, bước 480, cửa sổ Vorbis) và
//! giữ trạng thái giữa các khung; phần STFT / ISTFT làm ở đây, theo đúng gói tham chiếu `dpdfnet`
//! (librosa `center=True`, đệm phản xạ). Đầu ra trễ đúng `DELAY` mẫu → bỏ phần trễ để khớp hình.

use anyhow::Context;
use ort::{session::Session, value::TensorRef};
use realfft::{RealFftPlanner, num_complex::Complex};
use std::sync::atomic::{AtomicBool, Ordering};

const MODEL: &[u8] = include_bytes!("../assets/dpdfnet2_48khz_hr.onnx");
pub const RATE: usize = 48_000;
const WIN: usize = 960;
const HOP: usize = 480;
const BINS: usize = WIN / 2 + 1;
/// Trễ của cả chuỗi (đệm giữa 480 + trễ của model 1 920) — như gói tham chiếu bỏ `2 × WIN` sau ISTFT.
const DELAY: usize = HOP + 2 * WIN;

fn vorbis() -> Vec<f32> {
    let half = WIN as f64 / 2.0;
    (0..WIN)
        .map(|i| {
            let s = (0.5 * std::f64::consts::PI * (i as f64 + 0.5) / half).sin();
            (0.5 * std::f64::consts::PI * s * s).sin() as f32
        })
        .collect()
}

/// Trạng thái đầu: số 0, trừ hai phần chuẩn hóa ERB / phổ lấy từ metadata của model.
fn initial_state(session: &Session) -> anyhow::Result<Vec<f32>> {
    let meta = session.metadata().map_err(|e| anyhow::anyhow!("{e}"))?;
    let get = |k: &str| meta.custom(k).with_context(|| format!("model DPDFNet thiếu metadata {k}"));
    let size: usize = get("state_size")?.parse()?;
    let mut state = vec![0f32; size];
    let mut at = 0;
    for key in ["erb_norm_init", "spec_norm_init"] {
        for v in get(key)?.split(',') {
            anyhow::ensure!(at < size, "metadata DPDFNet sai kích thước");
            state[at] = v.trim().parse()?;
            at += 1;
        }
    }
    Ok(state)
}

/// Đoạn chia để chạy song song (model chạy từng khung nên một luồng chỉ ~5× thời gian thực).
pub const CHUNK_SECS: f64 = 30.0;
/// Mỗi đoạn chạy mồi trước 2 s (trạng thái RNN + chuẩn hóa hội tụ) rồi bỏ đi.
const PREROLL: usize = 2 * RATE;
/// Hai đoạn liền nhau chồng 50 ms, trộn chéo tuyến tính để không có tiếng "tách" ở chỗ nối.
const XFADE: usize = RATE / 20;

/// Làm sạch một kênh 48 kHz, chia đoạn `CHUNK_SECS` chạy song song. `hold` bật (đang quay) → đứng chờ;
/// `cancel` → dừng. `progress(phần đã xong 0..1)`.
pub fn clean_mono(x: &[f32], cancel: &AtomicBool, hold: &AtomicBool, progress: impl FnMut(f32)) -> anyhow::Result<Vec<f32>> {
    clean_mono_with(x, CHUNK_SECS, cancel, hold, progress)
}

pub fn clean_mono_with(x: &[f32], chunk_secs: f64, cancel: &AtomicBool, hold: &AtomicBool, mut progress: impl FnMut(f32)) -> anyhow::Result<Vec<f32>> {
    let chunk = ((chunk_secs * RATE as f64) as usize).max(RATE);
    if x.len() <= chunk + chunk / 4 {
        return run(x, cancel, hold, &mut progress);
    }
    let starts: Vec<usize> = (0..x.len()).step_by(chunk).collect();
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 6);
    let done = std::sync::atomic::AtomicUsize::new(0);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let total = x.len() + starts.len() * (PREROLL + XFADE);
    let mut parts: Vec<Option<Vec<f32>>> = vec![None; starts.len()];
    let results = std::sync::Mutex::new(Vec::new());
    let failed = AtomicBool::new(false);
    std::thread::scope(|sc| {
        for _ in 0..threads.min(starts.len()) {
            sc.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= starts.len() || failed.load(Ordering::Relaxed) {
                        break;
                    }
                    let s = starts[i];
                    let from = s.saturating_sub(PREROLL);
                    let to = (s + chunk + XFADE).min(x.len());
                    let r = run(&x[from..to], cancel, hold, &mut |_| {}).map(|y| y[s - from..].to_vec());
                    done.fetch_add(to - from, Ordering::Relaxed);
                    if r.is_err() {
                        failed.store(true, Ordering::Relaxed);
                    }
                    results.lock().unwrap().push((i, r));
                }
            });
        }
        // Báo tiến độ từ luồng gọi.
        while done.load(Ordering::Relaxed) < total && !failed.load(Ordering::Relaxed) && results.lock().unwrap().len() < starts.len() {
            progress(done.load(Ordering::Relaxed) as f32 / total as f32);
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
    });
    for (i, r) in results.into_inner().unwrap() {
        parts[i] = Some(r?);
    }
    let mut out = vec![0f32; x.len()];
    for (i, part) in parts.into_iter().enumerate() {
        let part = part.context("thiếu đoạn")?;
        let s = starts[i];
        for (k, v) in part.iter().enumerate() {
            let at = s + k;
            if at >= out.len() {
                break;
            }
            // Đầu đoạn (trừ đoạn đầu) trộn chéo với đuôi đoạn trước.
            if i > 0 && k < XFADE {
                let w = (k as f32 + 0.5) / XFADE as f32;
                out[at] = out[at] * (1.0 - w) + v * w;
            } else {
                out[at] = *v;
            }
        }
    }
    progress(1.0);
    Ok(out)
}

/// Chạy model trên cả đoạn `x` (một luồng).
fn run(x: &[f32], cancel: &AtomicBool, hold: &AtomicBool, progress: &mut dyn FnMut(f32)) -> anyhow::Result<Vec<f32>> {
    if x.is_empty() {
        return Ok(Vec::new());
    }
    cap_camera_effects::initialize_onnx_runtime()?;
    let mut session = Session::builder()
        .context("ONNX session builder")?
        .with_intra_threads(1)
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .commit_from_memory(MODEL)
        .context("không mở được model DPDFNet")?;
    let mut state = initial_state(&session)?;

    // Đệm phản xạ HOP mẫu ở đầu (librosa center=True); cuối đệm 0 đủ để đẩy hết phần trễ ra.
    let tail = DELAY + WIN;
    let mut padded = Vec::with_capacity(x.len() + HOP + tail + HOP);
    padded.extend((1..=HOP).rev().map(|i| x.get(i).copied().unwrap_or(0.0)));
    padded.extend_from_slice(x);
    padded.resize(padded.len() + tail + HOP, 0.0);
    let frames = 1 + (padded.len() - WIN) / HOP;

    let window = vorbis();
    let mut planner = RealFftPlanner::<f32>::new();
    let fwd = planner.plan_fft_forward(WIN);
    let inv = planner.plan_fft_inverse(WIN);
    let (mut buf, mut spec) = (fwd.make_input_vec(), fwd.make_output_vec());
    let mut spec_in = vec![0f32; BINS * 2];
    let mut out = vec![0f32; HOP * (frames - 1) + WIN];
    for t in 0..frames {
        while hold.load(Ordering::Relaxed) && !cancel.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        anyhow::ensure!(!cancel.load(Ordering::Relaxed), "cancelled");
        let at = t * HOP;
        for k in 0..WIN {
            buf[k] = padded[at + k] * window[k];
        }
        fwd.process(&mut buf, &mut spec).map_err(|e| anyhow::anyhow!("{e}"))?;
        for (k, c) in spec.iter().enumerate() {
            spec_in[2 * k] = c.re;
            spec_in[2 * k + 1] = c.im;
        }
        let outputs = session
            .run(ort::inputs![
                "spec" => TensorRef::from_array_view(([1usize, 1, BINS, 2], &*spec_in))?,
                "state_in" => TensorRef::from_array_view(([state.len()], &*state))?,
            ])
            .context("DPDFNet")?;
        let (_, e) = outputs["spec_e"].try_extract_tensor::<f32>()?;
        for (k, c) in spec.iter_mut().enumerate() {
            *c = Complex::new(e[2 * k], e[2 * k + 1]);
        }
        let (_, s) = outputs["state_out"].try_extract_tensor::<f32>()?;
        state.copy_from_slice(s);
        // Bin 0 và bin Nyquist của phổ thực không có phần ảo.
        spec[0].im = 0.0;
        spec[BINS - 1].im = 0.0;
        inv.process(&mut spec, &mut buf).map_err(|e| anyhow::anyhow!("{e}"))?;
        // Vorbis ở bước nửa cửa sổ thỏa Princen–Bradley (tổng bình phương = 1) → chỉ cần chia 1/N.
        for k in 0..WIN {
            out[at + k] += buf[k] * window[k] / WIN as f32;
        }
        if t % 200 == 0 {
            progress(t as f32 / frames as f32);
        }
    }
    progress(1.0);
    Ok(out[DELAY..DELAY + x.len()].to_vec())
}

/// Làm sạch tiếng xen kênh 48 kHz. Các kênh gần như giống nhau (mic mono ghi ra stereo) → chạy một lần
/// trên kênh trộn; khác nhau → từng kênh.
pub fn clean(samples: &[f32], channels: usize, cancel: &AtomicBool, hold: &AtomicBool, mut progress: impl FnMut(f32)) -> anyhow::Result<Vec<f32>> {
    let ch = channels.max(1);
    let frames = samples.len() / ch;
    let chan = |c: usize| (0..frames).map(|i| samples[i * ch + c]).collect::<Vec<f32>>();
    let same = ch == 1 || {
        let (mut diff, mut energy) = (0f64, 0f64);
        for i in 0..frames {
            let a = samples[i * ch] as f64;
            for c in 1..ch {
                let d = samples[i * ch + c] as f64 - a;
                diff += d * d;
            }
            energy += a * a;
        }
        diff <= energy * 1e-4 * (ch - 1) as f64
    };
    let mut out = vec![0f32; frames * ch];
    if same {
        let mono: Vec<f32> = if ch == 1 { samples[..frames].to_vec() } else { (0..frames).map(|i| samples[i * ch..(i + 1) * ch].iter().sum::<f32>() / ch as f32).collect() };
        let y = clean_mono(&mono, cancel, hold, &mut progress)?;
        for i in 0..frames {
            out[i * ch..(i + 1) * ch].fill(y[i]);
        }
    } else {
        for c in 0..ch {
            let y = clean_mono(&chan(c), cancel, hold, |p| progress((c as f32 + p) / ch as f32))?;
            for i in 0..frames {
                out[i * ch + c] = y[i];
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vorbis_window_is_power_complementary() {
        let w = vorbis();
        for k in 0..HOP {
            let s = w[k] * w[k] + w[k + HOP] * w[k + HOP];
            assert!((s - 1.0).abs() < 1e-5, "{k}: {s}");
        }
    }
}
