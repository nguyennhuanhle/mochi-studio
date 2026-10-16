//! S09 (v2): model AI tải thêm — một danh mục chung (dung lượng + SHA-256 từng tệp), tải bằng `curl.exe`
//! có sẵn của Windows **chỉ khi người dùng đồng ý** (app không nhúng thư viện HTTP — K-S1), kiểm mã băm
//! trước khi dùng, xóa được từng model.
//!
//! Tệp đã kiểm được đánh dấu bằng `<tệp>.sha256` (chứa mã băm) để lần sau khỏi băm lại tệp lớn.

use sha2::{Digest, Sha256};
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

#[derive(Debug, Clone, Copy, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ModelFile {
    pub name: &'static str,
    #[serde(skip)]
    pub url: &'static str,
    #[specta(type = f64)]
    pub bytes: u64,
    #[serde(skip)]
    pub sha256: &'static str,
}

#[derive(Debug, Clone, Copy, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub id: &'static str,
    /// Tính năng dùng model: "captions" (E13), "speakers" (E25), "llm" (E26), "track" (E28), "ocr" (E19).
    pub feature: &'static str,
    /// Giấy phép trọng số (hiện ở hộp thoại tải).
    pub license: &'static str,
    pub files: &'static [ModelFile],
}

impl ModelInfo {
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.bytes).sum()
    }
}

macro_rules! whisper {
    ($id:literal, $file:literal, $bytes:literal, $sha:literal) => {
        ModelInfo {
            id: $id,
            feature: "captions",
            license: "MIT",
            files: &[ModelFile { name: $file, url: concat!("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/", $file), bytes: $bytes, sha256: $sha }],
        }
    };
}

/// Danh mục model. Mã băm lấy từ con trỏ Git LFS của kho gốc (đã đối chiếu với tệp tải thật).
pub const CATALOG: &[ModelInfo] = &[
    whisper!("whisper-tiny", "ggml-tiny.bin", 77_691_713, "be07e048e1e599ad46341c8d2a135645097a538221678b7acdd1b1919c6e1b21"),
    whisper!("whisper-base", "ggml-base.bin", 147_951_465, "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe"),
    whisper!("whisper-small", "ggml-small.bin", 487_601_967, "1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b"),
    // E25 (v2): embedding giọng nói 3D-Speaker CAM++ (bản ONNX của sherpa-onnx) — tách người nói.
    ModelInfo {
        id: "speakers-campplus",
        feature: "speakers",
        license: "Apache-2.0",
        files: &[ModelFile {
            name: "speakers-campplus-zh-en-advanced.onnx",
            url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-recongition-models/3dspeaker_speech_campplus_sv_zh_en_16k-common_advanced.onnx",
            bytes: 28_281_164,
            sha256: "aa3cfc16963a10586a9393f5035d6d6b57e98d358b347f80c2a30bf4f00ceba2",
        }],
    },
    // E26 (v2): mô hình ngôn ngữ Qwen3.5-2B (GGUF Q4_K_M, lượng tử hóa bởi bartowski) — ghim commit.
    ModelInfo {
        id: "llm-qwen3.5-2b",
        feature: "llm",
        license: "Apache-2.0",
        files: &[ModelFile {
            name: "llm-qwen3.5-2b-q4_k_m.gguf",
            url: "https://huggingface.co/bartowski/Qwen_Qwen3.5-2B-GGUF/resolve/7d26695454df6de5fbcce2e58681e62dae06ce43/Qwen_Qwen3.5-2B-Q4_K_M.gguf",
            bytes: 1_396_198_496,
            sha256: "57a1085840f497d764a7fc5d346922dbde961efb54cc792ea81d694fd846a1d8",
        }],
    },
    // E19 (v2): đọc chữ tiếng Việt trên khung hình. Ghim đúng bản (commit) trên HuggingFace.
    ModelInfo {
        id: "ocr-vi",
        feature: "ocr",
        license: "Apache-2.0",
        files: &[
            ModelFile {
                name: "ocr-ppocrv5-mobile-det.onnx",
                url: "https://huggingface.co/PaddlePaddle/PP-OCRv5_mobile_det_onnx/resolve/e6f4fa85f00e168c862bc462aebca69eef9b3d3d/inference.onnx",
                bytes: 4_826_518,
                sha256: "a431985659dc921974177a95adcfbb90fd9e51989a5e04d70d0b75f597b6e61d",
            },
            ModelFile {
                name: "ocr-easyocr-latin-g2.onnx",
                url: "https://huggingface.co/xberg-io/sceptre-latin_g2/resolve/94d0e80dfd8d7c6a290468b1013727b3ee7fb3b1/latin_g2.onnx",
                bytes: 15_400_080,
                sha256: "69ff1f543bb2b733708d4ab9e25d7dd3a9a25033da163698236211e36df4c787",
            },
        ],
    },
];

pub fn get(id: &str) -> Option<&'static ModelInfo> {
    CATALOG.iter().find(|m| m.id == id)
}

pub fn file_path(dir: &Path, f: &ModelFile) -> PathBuf {
    dir.join(f.name)
}

fn marker(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(".sha256");
    PathBuf::from(s)
}

/// Mọi tệp của model có trên máy, đúng dung lượng (chưa chắc đã kiểm mã băm — xem `verify`).
pub fn is_installed(dir: &Path, m: &ModelInfo) -> bool {
    m.files.iter().all(|f| std::fs::metadata(file_path(dir, f)).is_ok_and(|md| md.len() == f.bytes))
}

pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Kiểm mã băm mọi tệp của model trước khi dùng (tệp đã kiểm rồi → đọc dấu, không băm lại).
/// Sai mã băm → xóa tệp, trả lỗi "hash" (UI mời tải lại).
pub fn verify(dir: &Path, m: &ModelInfo) -> Result<(), String> {
    for f in m.files {
        let p = file_path(dir, f);
        if std::fs::metadata(&p).map(|md| md.len()).ok() != Some(f.bytes) {
            return Err("missing".into());
        }
        if std::fs::read_to_string(marker(&p)).is_ok_and(|s| s.trim() == f.sha256) {
            continue;
        }
        let got = sha256_file(&p).map_err(|e| e.to_string())?;
        if got != f.sha256 {
            tracing::warn!("S09: {} sai mã băm ({got}) → xóa", p.display());
            let _ = std::fs::remove_file(&p);
            let _ = std::fs::remove_file(marker(&p));
            return Err("hash".into());
        }
        let _ = std::fs::write(marker(&p), f.sha256);
    }
    Ok(())
}

/// Tải model vào `dir` bằng `curl.exe` (tệp `.partial`, kiểm SHA-256, rồi đổi tên). `progress(byte, tổng)`.
/// Hủy → xóa tệp dở. Offline → lỗi "offline"; mọi thứ khác của app vẫn chạy.
pub fn download(dir: &Path, m: &ModelInfo, cancel: Arc<AtomicBool>, mut progress: impl FnMut(u64, u64)) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let total = m.bytes();
    let mut done = 0u64;
    for f in m.files {
        let out = file_path(dir, f);
        if verify_one(&out, f) {
            done += f.bytes;
            continue;
        }
        let mut partial = out.as_os_str().to_owned();
        partial.push(".partial");
        let partial = PathBuf::from(partial);
        let _ = std::fs::remove_file(&partial);
        let mut child = Command::new("curl.exe")
            .args(["-L", "--fail", "--silent", "--show-error", "--retry", "2", "-o"])
            .arg(&partial)
            .arg(f.url)
            .spawn()
            .map_err(|e| format!("curl.exe: {e}"))?;
        let status = loop {
            if cancel.load(Ordering::Relaxed) {
                let _ = child.kill();
                let _ = child.wait();
                let _ = std::fs::remove_file(&partial);
                return Err("cancelled".into());
            }
            if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
                break s;
            }
            progress(done + std::fs::metadata(&partial).map(|m| m.len()).unwrap_or(0), total);
            std::thread::sleep(Duration::from_millis(250));
        };
        if !status.success() {
            let _ = std::fs::remove_file(&partial);
            return Err("offline".into());
        }
        let got = sha256_file(&partial).map_err(|e| e.to_string())?;
        if got != f.sha256 {
            let _ = std::fs::remove_file(&partial);
            return Err("hash".into());
        }
        let _ = std::fs::remove_file(&out);
        std::fs::rename(&partial, &out).map_err(|e| e.to_string())?;
        let _ = std::fs::write(marker(&out), f.sha256);
        done += f.bytes;
    }
    progress(total, total);
    Ok(())
}

fn verify_one(path: &Path, f: &ModelFile) -> bool {
    std::fs::metadata(path).is_ok_and(|md| md.len() == f.bytes) && std::fs::read_to_string(marker(path)).is_ok_and(|s| s.trim() == f.sha256)
}

/// Xóa model khỏi máy (Cài đặt → Model AI).
pub fn remove(dir: &Path, m: &ModelInfo) -> Result<(), String> {
    for f in m.files {
        let p = file_path(dir, f);
        for q in [p.clone(), marker(&p)] {
            if q.exists() {
                std::fs::remove_file(&q).map_err(|e| e.to_string())?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verify_marks_and_rejects() {
        static FILES: [ModelFile; 1] = [ModelFile {
            name: "x.bin",
            url: "",
            bytes: 3,
            // sha256("abc")
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        }];
        let m = ModelInfo { id: "x", feature: "t", license: "MIT", files: &FILES };
        let dir = std::env::temp_dir().join(format!("mochi-models-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("x.bin"), b"abc").unwrap();
        assert!(is_installed(&dir, &m));
        assert_eq!(verify(&dir, &m), Ok(()));
        assert!(dir.join("x.bin.sha256").exists());
        std::fs::write(dir.join("x.bin"), b"abd").unwrap();
        std::fs::remove_file(dir.join("x.bin.sha256")).unwrap();
        assert_eq!(verify(&dir, &m), Err("hash".into()));
        assert!(!dir.join("x.bin").exists(), "tệp sai mã băm phải bị xóa");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
