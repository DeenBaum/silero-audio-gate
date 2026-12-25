use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use crate::config::{APP_NAME, data_dir, exe_dir};

pub const SILERO_MODEL_URLS: [&str; 2] = [
    "https://raw.githubusercontent.com/snakers4/silero-vad/57053ec6ef95ab4704d380e3ff5b98c2f093586c/src/silero_vad/data/silero_vad.onnx",
    "https://raw.githubusercontent.com/snakers4/silero-vad/master/src/silero_vad/data/silero_vad.onnx",
];
pub const SILERO_MODEL_FILE: &str = "silero_vad.onnx";
pub const SILERO_MIN_SIZE: u64 = 100_000;

pub const DPDFNET_MODEL_URL: &str = "https://huggingface.co/Ceva-IP/DPDFNet/resolve/main/onnx/{filename}";

pub struct DenoiseModelInfo {
    pub id: &'static str,
    pub label: &'static str,
    pub file: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

pub const DENOISE_MODELS: [DenoiseModelInfo; 6] = [
    DenoiseModelInfo {
        id: "dpdfnet2_48khz_hr",
        label: "DPDFNet-2 (48 kHz)",
        file: "dpdfnet2_48khz_hr.onnx",
        size: 10_493_337,
        sha256: "7F0575A5CEC0BA4FFD8F8BD657E06D007E4CCDD955D76FAAB922B9D3291DC14B",
    },
    DenoiseModelInfo {
        id: "dpdfnet8_48khz_hr",
        label: "DPDFNet-8 (48 kHz)",
        file: "dpdfnet8_48khz_hr.onnx",
        size: 14_857_107,
        sha256: "7B3AFBB260A08FE9AF3D16E3BDA992971BE1E7E951D1DEE7C2D235F5C43F5631",
    },
    DenoiseModelInfo {
        id: "baseline",
        label: "DPDFNet Baseline (16 kHz)",
        file: "baseline.onnx",
        size: 8_722_707,
        sha256: "371D26182AFF0E1E0D31354E24C81F79CD57458F5A7DD003FC10A7EBF64255E0",
    },
    DenoiseModelInfo {
        id: "dpdfnet2",
        label: "DPDFNet-2 (16 kHz)",
        file: "dpdfnet2.onnx",
        size: 10_178_747,
        sha256: "4F0EE28935B4A32ABECC717D745416976565834D839601ACF43031094B4DC94C",
    },
    DenoiseModelInfo {
        id: "dpdfnet4",
        label: "DPDFNet-4 (16 kHz)",
        file: "dpdfnet4.onnx",
        size: 11_633_337,
        sha256: "42A386D3601922F474C4309927E1F471CCE422E9BD8E3FD3967BB943BAC36C01",
    },
    DenoiseModelInfo {
        id: "dpdfnet8",
        label: "DPDFNet-8 (16 kHz)",
        file: "dpdfnet8.onnx",
        size: 14_542_517,
        sha256: "899D4F23F3FF86EDBFFA8C537E4BCBDC49DA1B4E84E0EF390611E0604A3B26CB",
    },
];

pub fn denoise_model_info(id: &str) -> Option<&'static DenoiseModelInfo> {
    DENOISE_MODELS.iter().find(|m| m.id == id)
}

fn fetch_bytes(url: &str, timeout_secs: u64) -> Result<Vec<u8>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(timeout_secs)))
        .build()
        .into();
    let mut response = agent
        .get(url)
        .header("User-Agent", format!("{APP_NAME}/1.0"))
        .call()
        .map_err(|e| e.to_string())?;
    response
        .body_mut()
        .with_config()
        .limit(64 * 1024 * 1024)
        .read_to_vec()
        .map_err(|e| e.to_string())
}

fn sha256_hex_upper(path: &Path) -> Result<String, String> {
    let data = fs::read(path).map_err(|e| e.to_string())?;
    let digest = Sha256::digest(&data);
    let mut text = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut text, "{byte:02X}");
    }
    Ok(text)
}

fn write_atomic(target: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = target.with_file_name(format!(
        "{}.download",
        target.file_name().and_then(|n| n.to_str()).unwrap_or("model")
    ));
    {
        let mut file = fs::File::create(&tmp).map_err(|e| e.to_string())?;
        file.write_all(bytes).map_err(|e| e.to_string())?;
        file.flush().map_err(|e| e.to_string())?;
    }
    fs::rename(&tmp, target).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        e.to_string()
    })
}

fn silero_candidates(explicit: Option<&Path>) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(path) = explicit {
        candidates.push(path.to_path_buf());
    }
    let data = data_dir();
    candidates.push(data.join("models").join(SILERO_MODEL_FILE));
    candidates.push(exe_dir().join("models").join(SILERO_MODEL_FILE));
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("models").join(SILERO_MODEL_FILE));
    }
    candidates
}

/// Finds the Silero VAD ONNX model or downloads it (same URLs/size check as the
/// Python version).
pub fn ensure_model(explicit: Option<&Path>) -> Result<PathBuf, String> {
    for candidate in silero_candidates(explicit) {
        if let Ok(meta) = fs::metadata(&candidate)
            && meta.is_file()
            && meta.len() > SILERO_MIN_SIZE
        {
            return Ok(candidate);
        }
    }

    let target = data_dir().join("models").join(SILERO_MODEL_FILE);
    let mut last_error = String::from("no download attempted");
    for url in SILERO_MODEL_URLS {
        match fetch_bytes(url, 60) {
            Ok(bytes) if bytes.len() as u64 >= SILERO_MIN_SIZE => {
                match write_atomic(&target, &bytes) {
                    Ok(()) => return Ok(target),
                    Err(err) => last_error = err,
                }
            }
            Ok(bytes) => {
                last_error = format!("Downloaded file is too small ({} bytes).", bytes.len());
            }
            Err(err) => last_error = err,
        }
    }
    Err(format!(
        "The Silero VAD model could not be found or downloaded.\nExpected at: {}\n\
         Please download the file manually from\n\
         https://github.com/snakers4/silero-vad/raw/master/src/silero_vad/data/silero_vad.onnx\n\
         and place it at models/silero_vad.onnx.\n\nLast error: {last_error}",
        target.display()
    ))
}

pub fn dpdfnet_candidates(model_id: &str) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(info) = denoise_model_info(model_id) {
        let data = data_dir();
        candidates.push(data.join("models").join("dpdfnet").join(info.file));
        candidates.push(exe_dir().join("models").join("dpdfnet").join(info.file));
        if let Ok(cwd) = std::env::current_dir() {
            candidates.push(cwd.join("models").join("dpdfnet").join(info.file));
        }
    }
    candidates
}

pub fn ensure_dpdfnet_model<F: Fn(&str)>(
    model_id: &str,
    status: Option<F>,
) -> Result<PathBuf, String> {
    let Some(info) = denoise_model_info(model_id) else {
        return Err(format!("Unknown DPDFNet model: {model_id}"));
    };
    for candidate in dpdfnet_candidates(model_id) {
        if let Ok(meta) = fs::metadata(&candidate)
            && meta.is_file()
            && meta.len() == info.size
        {
            return Ok(candidate);
        }
    }

    let target = data_dir()
        .join("models")
        .join("dpdfnet")
        .join(info.file);
    let url = DPDFNET_MODEL_URL.replace("{filename}", info.file);
    if let Some(cb) = status.as_ref() {
        cb(&format!(
            "Downloading noise suppression model {} ...",
            info.label
        ));
    }
    let mut last_error = String::from("no download attempted");
    for attempt in 1..=3 {
        let result = fetch_bytes(&url, 180).and_then(|bytes| {
            if bytes.len() as u64 != info.size {
                return Err(format!(
                    "Unexpected file size ({} instead of {} bytes).",
                    bytes.len(),
                    info.size
                ));
            }
            let digest = Sha256::digest(&bytes);
            let hash: String = digest.iter().map(|b| format!("{b:02X}")).collect();
            if hash != info.sha256 {
                return Err("Checksum mismatch (SHA-256).".to_string());
            }
            write_atomic(&target, &bytes)
        });
        match result {
            Ok(()) => return Ok(target),
            Err(err) => {
                last_error = err;
                if attempt < 3 {
                    thread::sleep(Duration::from_millis(1500));
                }
            }
        }
    }
    Err(format!(
        "The noise suppression model {} could not be downloaded.\nURL: {url}\n\
         Expected file: {}\nPlease download the file manually and place it at that path.\n\n\
         Last error: {last_error}",
        info.label,
        target.display()
    ))
}

#[allow(dead_code)]
pub fn verify_sha256(path: &Path, expected: &str) -> Result<bool, String> {
    Ok(sha256_hex_upper(path)? == expected.to_uppercase())
}
