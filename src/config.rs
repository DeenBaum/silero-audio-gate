use serde::Serialize;
use serde_json::Value;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use crate::model::DENOISE_MODELS;

pub const APP_NAME: &str = "Silero VAD Audio-Gate";

pub const VAD_SR: u32 = 16000;
pub const VAD_WINDOW: usize = 512;
pub const VAD_CONTEXT: usize = 64;
pub const VAD_FRAME_MS: f32 = 1000.0 * VAD_WINDOW as f32 / VAD_SR as f32;
pub const BLOCK_MS: f32 = 10.0;

pub const DEFAULT_THRESHOLD: f32 = 0.50;
pub const DEFAULT_PRE_ROLL_MS: u32 = 250;
pub const DEFAULT_HANGOVER_MS: u32 = 300;
pub const DEFAULT_NEG_OFFSET: f32 = 0.15;
pub const DEFAULT_DENOISE_MODEL: &str = "dpdfnet2_48khz_hr";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Settings {
    pub version: u32,
    pub input_device: String,
    pub output_device: String,
    pub threshold: f32,
    pub pre_roll_ms: u32,
    pub hangover_ms: u32,
    pub gate_disabled: bool,
    pub denoise_enabled: bool,
    pub denoise_model: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: 1,
            input_device: String::new(),
            output_device: String::new(),
            threshold: DEFAULT_THRESHOLD,
            pre_roll_ms: DEFAULT_PRE_ROLL_MS,
            hangover_ms: DEFAULT_HANGOVER_MS,
            gate_disabled: false,
            denoise_enabled: false,
            denoise_model: DEFAULT_DENOISE_MODEL.to_string(),
        }
    }
}

fn coerce_float(value: Option<&Value>, default: f32, low: f32, high: f32) -> f32 {
    let number = match value {
        Some(Value::Number(n)) => n.as_f64(),
        Some(Value::String(s)) => s.trim().replace(',', ".").parse::<f64>().ok(),
        _ => None,
    };
    match number {
        Some(n) if n.is_finite() => n.clamp(low as f64, high as f64) as f32,
        _ => default,
    }
}

fn coerce_int(value: Option<&Value>, default: u32, low: u32, high: u32) -> u32 {
    let number = match value {
        Some(Value::Number(n)) => n.as_f64(),
        Some(Value::String(s)) => s.trim().replace(',', ".").parse::<f64>().ok(),
        _ => None,
    };
    match number {
        Some(n) if n.is_finite() => n.round().clamp(low as f64, high as f64) as u32,
        _ => default,
    }
}

fn coerce_bool(value: Option<&Value>, default: bool) -> bool {
    match value {
        Some(Value::Bool(b)) => *b,
        _ => default,
    }
}

impl Settings {
    pub fn sanitized(mut self) -> Self {
        self.version = 1;
        self.threshold = self.threshold.clamp(0.01, 0.99);
        if !self.threshold.is_finite() {
            self.threshold = DEFAULT_THRESHOLD;
        }
        self.pre_roll_ms = self.pre_roll_ms.min(2000);
        self.hangover_ms = self.hangover_ms.min(2000);
        if !DENOISE_MODELS.iter().any(|m| m.id == self.denoise_model) {
            self.denoise_model = DEFAULT_DENOISE_MODEL.to_string();
        }
        self
    }

    pub fn from_json_str(text: &str) -> Self {
        let mut settings = Settings::default();
        let Ok(raw) = serde_json::from_str::<Value>(text) else {
            return settings;
        };
        let Some(map) = raw.as_object() else {
            return settings;
        };
        settings.threshold = coerce_float(
            map.get("threshold"),
            DEFAULT_THRESHOLD,
            0.01,
            0.99,
        );
        settings.pre_roll_ms = coerce_int(
            map.get("pre_roll_ms"),
            DEFAULT_PRE_ROLL_MS,
            0,
            2000,
        );
        settings.hangover_ms = coerce_int(
            map.get("hangover_ms"),
            DEFAULT_HANGOVER_MS,
            0,
            2000,
        );
        for key in ["input_device", "output_device"] {
            if let Some(Value::String(value)) = map.get(key) {
                match key {
                    "input_device" => settings.input_device = value.clone(),
                    _ => settings.output_device = value.clone(),
                }
            }
        }
        settings.gate_disabled = coerce_bool(map.get("gate_disabled"), false);
        settings.denoise_enabled = coerce_bool(map.get("denoise_enabled"), false);
        if let Some(Value::String(model)) = map.get("denoise_model")
            && DENOISE_MODELS.iter().any(|m| m.id == model)
        {
            settings.denoise_model = model.clone();
        }
        settings
    }

    pub fn to_json_string(&self) -> String {
        let mut text = serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string());
        text.push('\n');
        text
    }
}

fn expand_tilde(value: &str) -> PathBuf {
    if let Some(rest) = value.strip_prefix("~/")
        && let Ok(home) = env::var("HOME")
    {
        return PathBuf::from(home).join(rest);
    }
    PathBuf::from(value)
}

pub fn exe_dir() -> PathBuf {
    env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Data folder for config and downloaded models. Defaults to the folder next to
/// the executable; can be redirected with SILERO_VAD_AUDIO_GATE_DATA_DIR.
pub fn data_dir() -> PathBuf {
    if let Ok(override_dir) = env::var("SILERO_VAD_AUDIO_GATE_DATA_DIR")
        && !override_dir.trim().is_empty()
    {
        return expand_tilde(override_dir.trim());
    }
    exe_dir()
}

pub fn config_path() -> PathBuf {
    data_dir().join("config.json")
}

pub fn load_config() -> Settings {
    load_config_from(&config_path())
}

pub fn load_config_from(path: &Path) -> Settings {
    match fs::read_to_string(path) {
        Ok(text) => Settings::from_json_str(&text),
        Err(_) => Settings::default(),
    }
}

pub fn save_config(settings: &Settings) {
    let _ = save_config_to(settings, &config_path());
}

pub fn save_config_to(settings: &Settings, path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_file_name(format!(
        "{}.tmp",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("config")
    ));
    fs::write(&tmp, settings.to_json_string())?;
    fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_roundtrip_preserves_keys_and_values() {
        let settings = Settings {
            version: 1,
            input_device: "Microphone (USB)".into(),
            output_device: "CABLE Input (VB-Audio Virtual Cable)".into(),
            threshold: 0.65,
            pre_roll_ms: 120,
            hangover_ms: 450,
            gate_disabled: true,
            denoise_enabled: true,
            denoise_model: "dpdfnet4".into(),
        };
        let json = settings.to_json_string();
        let parsed: Value = serde_json::from_str(&json).unwrap();
        for key in [
            "version",
            "input_device",
            "output_device",
            "threshold",
            "pre_roll_ms",
            "hangover_ms",
            "gate_disabled",
            "denoise_enabled",
            "denoise_model",
        ] {
            assert!(parsed.get(key).is_some(), "missing key {key}");
        }
        let restored = Settings::from_json_str(&json);
        assert_eq!(restored, settings);
    }

    #[test]
    fn settings_load_coerces_and_clamps_invalid_values() {
        let json = r#"{
            "threshold": "1.7",
            "pre_roll_ms": -20,
            "hangover_ms": "99999",
            "gate_disabled": "yes",
            "denoise_model": "does_not_exist",
            "input_device": 42
        }"#;
        let settings = Settings::from_json_str(json);
        assert_eq!(settings.threshold, 0.99);
        assert_eq!(settings.pre_roll_ms, 0);
        assert_eq!(settings.hangover_ms, 2000);
        assert!(!settings.gate_disabled);
        assert_eq!(settings.denoise_model, DEFAULT_DENOISE_MODEL);
        assert_eq!(settings.input_device, "");
    }

    #[test]
    fn settings_load_bad_json_returns_defaults() {
        let settings = Settings::from_json_str("{not json");
        assert_eq!(settings, Settings::default());
    }
}
