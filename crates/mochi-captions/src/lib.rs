//! E13 / S07 (v1): phụ đề local — phiên âm bằng whisper.cpp (chạy trên CPU của máy), không gửi tiếng
//! đi đâu (K-S1). Model chỉ được tải khi người dùng đồng ý (biết trước dung lượng), bằng `curl.exe`
//! có sẵn của Windows — app không nhúng thư viện HTTP nào. Kèm đọc / ghi SRT, VTT (X05).

pub mod subtitles;

use mochi_project::{Caption, CaptionWord, Ticks};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

/// Model whisper.cpp (đa ngôn ngữ — có tiếng Việt). Danh mục, tải và kiểm mã băm nằm ở `mochi-models`
/// (S09); ở đây chỉ đổi tên ngắn "tiny" / "base" / "small" của UI sang mục trong danh mục.
pub type ModelInfo = mochi_models::ModelInfo;

pub const MODEL_IDS: [&str; 3] = ["tiny", "base", "small"];

pub fn model(id: &str) -> Option<&'static ModelInfo> {
    MODEL_IDS.contains(&id).then(|| mochi_models::get(&format!("whisper-{id}"))).flatten()
}

pub fn model_path(dir: &Path, m: &ModelInfo) -> PathBuf {
    mochi_models::file_path(dir, &m.files[0])
}

/// Model đã có trên máy (đúng dung lượng; mã băm kiểm bằng `verify` trước khi dùng).
pub fn is_installed(dir: &Path, m: &ModelInfo) -> bool {
    mochi_models::is_installed(dir, m)
}

/// Kiểm SHA-256 trước khi phiên âm (sai → xóa tệp, báo tải lại).
pub fn verify(dir: &Path, m: &ModelInfo) -> Result<(), String> {
    mochi_models::verify(dir, m).map_err(|e| match e.as_str() {
        "hash" => "tệp model bị hỏng (sai mã băm) — đã xóa, hãy tải lại".to_string(),
        "missing" => "model chưa được tải".to_string(),
        _ => e,
    })
}

/// whisper.cpp được build với AVX2 / FMA / F16C; CPU thiếu → chạy sẽ chết ngay (SIGILL) → chặn trước.
pub fn cpu_supported() -> Result<(), String> {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        if std::is_x86_feature_detected!("avx2") && std::is_x86_feature_detected!("fma") && std::is_x86_feature_detected!("f16c") {
            return Ok(());
        }
        Err("CPU thiếu AVX2 / FMA / F16C — không chạy được phiên âm local.".into())
    }
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    {
        Ok(())
    }
}

/// Tải model bằng `curl.exe` của Windows vào `dir` (kiểm SHA-256). `progress(byte, tổng)`.
/// Hủy giữa chừng → xóa tệp dở. Không có mạng → lỗi rõ ràng, phần còn lại của app vẫn chạy.
pub fn download(dir: &Path, m: &ModelInfo, cancel: Arc<AtomicBool>, progress: impl FnMut(u64, u64)) -> Result<PathBuf, String> {
    mochi_models::download(dir, m, cancel, progress).map_err(|e| match e.as_str() {
        "cancelled" => "đã hủy".to_string(),
        "offline" => "không tải được model (máy đang offline hoặc máy chủ không phản hồi)".to_string(),
        "hash" => "tệp model tải về bị hỏng (sai mã băm)".to_string(),
        _ => e,
    })?;
    Ok(model_path(dir, m))
}

/// 48 kHz stereo xen kẽ → 16 kHz mono (lọc thông thấp FIR 7 kHz rồi lấy 1/3 mẫu).
pub fn to_16k_mono(stereo_48k: &[f32]) -> Vec<f32> {
    let mono: Vec<f32> = stereo_48k.chunks_exact(2).map(|p| (p[0] + p[1]) * 0.5).collect();
    const TAPS: usize = 31;
    let fc = 7000.0 / 48000.0;
    let kernel: Vec<f32> = (0..TAPS)
        .map(|i| {
            let n = i as f64 - (TAPS as f64 - 1.0) / 2.0;
            let sinc = if n == 0.0 { 2.0 * fc } else { (2.0 * std::f64::consts::PI * fc * n).sin() / (std::f64::consts::PI * n) };
            let w = 0.54 - 0.46 * (2.0 * std::f64::consts::PI * i as f64 / (TAPS as f64 - 1.0)).cos();
            (sinc * w) as f32
        })
        .collect();
    let sum: f32 = kernel.iter().sum();
    (0..mono.len() / 3)
        .map(|j| {
            let c = j * 3;
            kernel
                .iter()
                .enumerate()
                .map(|(k, w)| {
                    let idx = c as i64 + k as i64 - (TAPS as i64 / 2);
                    if idx < 0 || idx as usize >= mono.len() { 0.0 } else { mono[idx as usize] * w }
                })
                .sum::<f32>()
                / sum
        })
        .collect()
}

/// Phiên âm `pcm` (16 kHz mono) → phụ đề có thời gian từng chữ. `language` = "vi", "en"… hoặc None (tự nhận).
/// `offset` cộng vào mọi mốc (vị trí của đoạn tiếng trên timeline).
/// E17 (v2): lời nhắc đầu (initial prompt) chứa sẵn từ đệm — whisper vốn hay bỏ "ừm, à, uh"; có lời
/// nhắc này thì giữ lại để có thể tự tìm và xóa. Chỉ dùng khi biết ngôn ngữ.
pub fn filler_prompt(language: Option<&str>) -> Option<&'static str> {
    match language {
        Some("vi") => Some("Ừm, à, ờ… thì, ừ, kiểu như là… ờm, vậy đó."),
        Some("en") => Some("Umm, uh, like, you know… hmm, er, so, uh, yeah."),
        _ => None,
    }
}

pub fn transcribe(
    model_file: &Path,
    pcm: &[f32],
    language: Option<&str>,
    keep_fillers: bool,
    offset: Ticks,
    cancel: Arc<AtomicBool>,
    hold: Arc<AtomicBool>,
    progress: impl FnMut(i32) + 'static,
) -> Result<Vec<Caption>, String> {
    cpu_supported()?;
    use whisper_rs::{DtwMode, DtwModelPreset, DtwParameters, FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};
    // E16 / E17 (v2): mốc thời gian từng chữ bằng DTW (căn theo attention của model) — chính xác hơn
    // nhiều so với mốc mặc định (lệch cả giây quanh khoảng lặng), cần cho việc cắt theo chữ.
    let name = model_file.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let preset = if name.contains("tiny") {
        Some(DtwModelPreset::Tiny)
    } else if name.contains("base") {
        Some(DtwModelPreset::Base)
    } else if name.contains("small") {
        Some(DtwModelPreset::Small)
    } else {
        None
    };
    let mut cparams = WhisperContextParameters::default();
    if let Some(model_preset) = preset {
        cparams.dtw_parameters(DtwParameters { mode: DtwMode::ModelPreset { model_preset }, ..Default::default() });
    }
    let ctx = WhisperContext::new_with_params(model_file, cparams).map_err(|e| format!("không mở được model: {e}"))?;
    let mut state = ctx.create_state().map_err(|e| e.to_string())?;
    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 8) as i32;
    params.set_n_threads(threads);
    params.set_language(Some(language.unwrap_or("auto")));
    params.set_token_timestamps(true);
    if keep_fillers && let Some(prompt) = filler_prompt(language) {
        params.set_initial_prompt(prompt);
        // Không dựa vào câu trước — giảm lặp / bịa chữ khi có lời nhắc (khuyến nghị cho bản giữ từ đệm).
        params.set_no_context(true);
    }
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_timestamps(false);
    params.set_print_special(false);
    params.set_progress_callback_safe(progress);
    // whisper gọi hàm này đều đặn trong lúc tính: `hold` bật (đang quay) → đứng chờ tại đây, tức là
    // tạm dừng phiên âm cho tới khi dừng quay, không giành CPU với bản quay. Trả true = hủy.
    // Không dùng `set_abort_callback_safe` của whisper-rs 0.16: nó cất closure dạng
    // `Box<Box<dyn FnMut>>` nhưng trampoline đọc như closure cụ thể → đọc rác, whisper hủy ngẫu nhiên
    // ("failed to encode", mã −6).
    unsafe extern "C" fn should_abort(data: *mut std::ffi::c_void) -> bool {
        let flags = unsafe { &*(data as *const AbortFlags) };
        while flags.hold.load(Ordering::Relaxed) && !flags.cancel.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        flags.cancel.load(Ordering::Relaxed)
    }
    struct AbortFlags {
        cancel: Arc<AtomicBool>,
        hold: Arc<AtomicBool>,
    }
    // `flags` sống tới hết hàm, lâu hơn lời gọi `state.full` dùng con trỏ của nó.
    let flags = AbortFlags { cancel: cancel.clone(), hold };
    unsafe {
        params.set_abort_callback(Some(should_abort));
        params.set_abort_callback_user_data(&flags as *const AbortFlags as *mut std::ffi::c_void);
    }
    state.full(params, pcm).map_err(|e| if cancel.load(Ordering::Relaxed) { "đã hủy".to_string() } else { format!("phiên âm lỗi: {e}") })?;

    // whisper: mốc thời gian theo đơn vị 10 ms.
    let cs = |v: i64| offset + Ticks::from_secs(v as f64 / 100.0);
    let mut out = Vec::new();
    for seg in state.as_iter() {
        let text = seg.to_str_lossy().map(|s| s.trim().to_string()).unwrap_or_default();
        if text.is_empty() {
            continue;
        }
        let mut words: Vec<CaptionWord> = Vec::new();
        for i in 0..seg.n_tokens() {
            let Some(tok) = seg.get_token(i) else { continue };
            let piece = tok.to_str_lossy().map(|s| s.to_string()).unwrap_or_default();
            if piece.starts_with("[_") || piece.starts_with("<|") || piece.trim().is_empty() {
                continue;
            }
            let d = tok.token_data();
            // Có DTW → mốc của token là `t_dtw` (thời điểm token được nói); không có → t0.
            let at = if d.t_dtw >= 0 { d.t_dtw } else { d.t0 };
            // Token bắt đầu bằng khoảng trắng = chữ mới; còn lại nối vào chữ trước (một từ nhiều token).
            // E17 (v2): độ tin cậy của chữ = xác suất nhỏ nhất trong các token của nó.
            if piece.starts_with(' ') || words.is_empty() {
                words.push(CaptionWord { start: cs(at), end: cs(d.t1.max(at)), text: piece.trim().to_string(), p: Some(d.p) });
            } else if let Some(w) = words.last_mut() {
                w.text.push_str(&piece);
                w.end = cs(d.t1.max(at));
                w.p = Some(w.p.map_or(d.p, |p| p.min(d.p)));
            }
        }
        // Mốc DTW là điểm bắt đầu nói của chữ; chữ kết thúc trước chữ kế tiếp (không trùm khoảng nghỉ dài).
        for i in 0..words.len() {
            let next = words.get(i + 1).map(|n| n.start);
            let w = &mut words[i];
            if let Some(n) = next {
                w.end = Ticks(w.end.0.min(n.0).max(w.start.0));
            }
            // Một chữ hiếm khi dài quá 1,2 s.
            w.end = Ticks(w.end.0.min((w.start + Ticks::from_secs(1.2)).0));
        }
        out.push(Caption {
            id: format!("cap-{}", out.len() + 1),
            start: cs(seg.start_timestamp()),
            end: cs(seg.end_timestamp().max(seg.start_timestamp() + 1)),
            text,
            words,
            speaker: None,
        });
    }
    Ok(out)
}
