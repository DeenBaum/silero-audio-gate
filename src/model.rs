use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadPhase {
    Connecting,
    Downloading,
    Verifying,
    Retrying,
}

#[derive(Debug, Clone)]
pub struct DownloadEvent {
    pub label: String,
    pub phase: DownloadPhase,
    pub downloaded: u64,
    pub total: Option<u64>,
    pub attempt: u32,
    pub max_attempts: u32,
    pub detail: Option<String>,
}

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

fn digest_hex_upper(digest: &[u8]) -> String {
    let mut text = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut text, "{byte:02X}");
    }
    text
}

fn download_to_file(
    url: &str,
    timeout_secs: u64,
    target: &Path,
    label: &str,
    attempt: u32,
    max_attempts: u32,
    known_total: Option<u64>,
    on_progress: &mut dyn FnMut(DownloadEvent),
    validate: impl FnOnce(u64, &str) -> Result<(), String>,
) -> Result<(), String> {
    on_progress(DownloadEvent {
        label: label.to_string(),
        phase: DownloadPhase::Connecting,
        downloaded: 0,
        total: known_total,
        attempt,
        max_attempts,
        detail: None,
    });
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(timeout_secs)))
        .build()
        .into();
    let mut response = agent
        .get(url)
        .header("User-Agent", format!("{APP_NAME}/1.0"))
        .call()
        .map_err(|e| e.to_string())?;
    let total = response.body().content_length().or(known_total);
    on_progress(DownloadEvent {
        label: label.to_string(),
        phase: DownloadPhase::Downloading,
        downloaded: 0,
        total,
        attempt,
        max_attempts,
        detail: None,
    });

    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = target.with_file_name(format!(
        "{}.download",
        target.file_name().and_then(|n| n.to_str()).unwrap_or("model")
    ));

    let result = (|| -> Result<(), String> {
        let mut file = fs::File::create(&tmp).map_err(|e| e.to_string())?;
        let mut reader = response
            .body_mut()
            .with_config()
            .limit(64 * 1024 * 1024)
            .reader();
        let mut hasher = Sha256::new();
        let mut downloaded = 0u64;
        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            hasher.update(&buf[..n]);
            downloaded += n as u64;
            on_progress(DownloadEvent {
                label: label.to_string(),
                phase: DownloadPhase::Downloading,
                downloaded,
                total,
                attempt,
                max_attempts,
                detail: None,
            });
        }
        file.flush().map_err(|e| e.to_string())?;
        drop(file);

        on_progress(DownloadEvent {
            label: label.to_string(),
            phase: DownloadPhase::Verifying,
            downloaded,
            total,
            attempt,
            max_attempts,
            detail: None,
        });
        let digest = hasher.finalize();
        validate(downloaded, &digest_hex_upper(&digest[..]))?;
        fs::rename(&tmp, target).map_err(|e| e.to_string())
    })();

    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn model_candidates(filename: &str, subdir: Option<&str>) -> Vec<PathBuf> {
    let mut roots = vec![data_dir(), exe_dir()];
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd);
    }
    roots
        .into_iter()
        .map(|root| {
            let dir = root.join("models");
            let dir = match subdir {
                Some(name) => dir.join(name),
                None => dir,
            };
            dir.join(filename)
        })
        .collect()
}

fn silero_candidates(explicit: Option<&Path>) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(path) = explicit {
        candidates.push(path.to_path_buf());
    }
    candidates.extend(model_candidates(SILERO_MODEL_FILE, None));
    candidates
}

/// Finds the Silero VAD ONNX model or downloads it.
pub fn ensure_model(
    explicit: Option<&Path>,
    on_progress: &mut dyn FnMut(DownloadEvent),
) -> Result<PathBuf, String> {
    for candidate in silero_candidates(explicit) {
        if let Ok(meta) = fs::metadata(&candidate)
            && meta.is_file()
            && meta.len() > SILERO_MIN_SIZE
        {
            return Ok(candidate);
        }
    }

    let target = data_dir().join("models").join(SILERO_MODEL_FILE);
    let label = "Silero VAD model";
    let max_attempts = SILERO_MODEL_URLS.len() as u32;
    let mut last_error = String::from("no download attempted");
    for (idx, url) in SILERO_MODEL_URLS.iter().enumerate() {
        let attempt = idx as u32 + 1;
        let result = download_to_file(
            url,
            60,
            &target,
            label,
            attempt,
            max_attempts,
            None,
            on_progress,
            |size, _sha256| {
                if size >= SILERO_MIN_SIZE {
                    Ok(())
                } else {
                    Err(format!("Downloaded file is too small ({size} bytes)."))
                }
            },
        );
        match result {
            Ok(()) => return Ok(target),
            Err(err) => {
                last_error = err;
                if attempt < max_attempts {
                    on_progress(DownloadEvent {
                        label: label.to_string(),
                        phase: DownloadPhase::Retrying,
                        downloaded: 0,
                        total: None,
                        attempt: attempt + 1,
                        max_attempts,
                        detail: Some(last_error.clone()),
                    });
                }
            }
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
    match denoise_model_info(model_id) {
        Some(info) => model_candidates(info.file, Some("dpdfnet")),
        None => Vec::new(),
    }
}

pub fn find_dpdfnet_model(model_id: &str) -> Option<PathBuf> {
    let info = denoise_model_info(model_id)?;
    dpdfnet_candidates(model_id).into_iter().find(|candidate| {
        matches!(
            fs::metadata(candidate),
            Ok(meta) if meta.is_file() && meta.len() == info.size
        )
    })
}

pub fn ensure_dpdfnet_model(
    model_id: &str,
    on_progress: &mut dyn FnMut(DownloadEvent),
) -> Result<PathBuf, String> {
    let Some(info) = denoise_model_info(model_id) else {
        return Err(format!("Unknown DPDFNet model: {model_id}"));
    };
    if let Some(path) = find_dpdfnet_model(model_id) {
        return Ok(path);
    }

    let target = data_dir()
        .join("models")
        .join("dpdfnet")
        .join(info.file);
    let url = DPDFNET_MODEL_URL.replace("{filename}", info.file);
    let label = format!("Noise suppression model {}", info.label);
    let max_attempts = 3;
    let mut last_error = String::from("no download attempted");
    for attempt in 1..=max_attempts {
        let result = download_to_file(
            &url,
            180,
            &target,
            &label,
            attempt,
            max_attempts,
            Some(info.size),
            on_progress,
            |size, sha256| {
                if size != info.size {
                    return Err(format!(
                        "Unexpected file size ({size} instead of {} bytes).",
                        info.size
                    ));
                }
                if sha256 != info.sha256 {
                    return Err("Checksum mismatch (SHA-256).".to_string());
                }
                Ok(())
            },
        );
        match result {
            Ok(()) => return Ok(target),
            Err(err) => {
                last_error = err;
                if attempt < max_attempts {
                    on_progress(DownloadEvent {
                        label: label.clone(),
                        phase: DownloadPhase::Retrying,
                        downloaded: 0,
                        total: Some(info.size),
                        attempt: attempt + 1,
                        max_attempts,
                        detail: Some(last_error.clone()),
                    });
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
