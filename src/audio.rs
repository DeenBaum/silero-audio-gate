use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, Device, SampleFormat, Stream, StreamConfig};
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, bounded};
use crossbeam_queue::ArrayQueue;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::gate::{GateProcessor, ProcessorConfig, SharedStatus};

pub const PREFERRED_OUTPUTS: [&str; 9] = [
    "cable input",
    "unitra speaker",
    "virtual cable",
    "virtual audio cable",
    "voicemeeter input",
    "voicemeeter aux input",
    "voicemeeter vaio3 input",
    "voiceemeter input",
    "vac",
];

#[derive(Clone)]
pub struct DeviceInfo {
    pub device: Device,
    pub name: String,
    pub label: String,
    pub max_channels: u16,
    pub default_sr: u32,
}

pub fn enumerate_devices() -> Result<(Vec<DeviceInfo>, Vec<DeviceInfo>), String> {
    let host = cpal::default_host();
    let devices = host
        .devices()
        .map_err(|e| format!("Audio devices could not be queried: {e}"))?;

    let mut inputs = Vec::new();
    let mut outputs = Vec::new();
    let mut name_counts: std::collections::HashMap<String, usize> =
        std::collections::HashMap::new();

    for device in devices {
        let name = device
            .description()
            .map(|d| d.name().to_string())
            .unwrap_or_else(|_| device.to_string());
        let count = name_counts.entry(name.clone()).or_insert(0);
        *count += 1;
        let label = if *count > 1 {
            format!("{name} (#{})", *count - 1)
        } else {
            name.clone()
        };

        if let Ok(ranges) = device.supported_input_configs() {
            let ranges: Vec<_> = ranges.collect();
            let max_channels = ranges.iter().map(|r| r.channels()).max().unwrap_or(0);
            if max_channels > 0 {
                let default_sr = device
                    .default_input_config()
                    .map(|c| c.sample_rate())
                    .unwrap_or_else(|_| {
                        ranges
                            .first()
                            .map(|r| r.max_sample_rate())
                            .unwrap_or(48_000)
                    });
                inputs.push(DeviceInfo {
                    device: device.clone(),
                    name: name.clone(),
                    label: label.clone(),
                    max_channels,
                    default_sr,
                });
            }
        }
        if let Ok(ranges) = device.supported_output_configs() {
            let ranges: Vec<_> = ranges.collect();
            let max_channels = ranges.iter().map(|r| r.channels()).max().unwrap_or(0);
            if max_channels > 0 {
                let default_sr = device
                    .default_output_config()
                    .map(|c| c.sample_rate())
                    .unwrap_or_else(|_| {
                        ranges
                            .first()
                            .map(|r| r.max_sample_rate())
                            .unwrap_or(48_000)
                    });
                outputs.push(DeviceInfo {
                    device,
                    name,
                    label,
                    max_channels,
                    default_sr,
                });
            }
        }
    }
    Ok((inputs, outputs))
}

pub fn preferred_input_index(inputs: &[DeviceInfo]) -> Option<usize> {
    inputs
        .iter()
        .position(|dev| {
            let name = dev.name.to_lowercase();
            (name.contains("mikrofon") || name.contains("microphone"))
                && !["steam", "voicemeeter", "cable", "virtual"]
                    .iter()
                    .any(|k| name.contains(k))
        })
        .or_else(|| (!inputs.is_empty()).then_some(0))
}

pub fn preferred_output_index(outputs: &[DeviceInfo]) -> Option<usize> {
    for keyword in PREFERRED_OUTPUTS {
        if let Some(idx) = outputs
            .iter()
            .position(|dev| dev.name.to_lowercase().contains(keyword))
        {
            return Some(idx);
        }
    }
    (!outputs.is_empty()).then_some(0)
}

/// Chooses an F32 stream configuration with at most two channels and one of the
/// preferred sample rates.
fn choose_config(device: &Device, is_input: bool, default_sr: u32) -> Result<(u16, u32), String> {
    let ranges: Vec<_> = if is_input {
        device
            .supported_input_configs()
            .map_err(|e| format!("Input formats could not be queried: {e}"))?
            .collect()
    } else {
        device
            .supported_output_configs()
            .map_err(|e| format!("Output formats could not be queried: {e}"))?
            .collect()
    };
    let f32_ranges: Vec<_> = ranges
        .into_iter()
        .filter(|r| r.sample_format() == SampleFormat::F32)
        .collect();
    if f32_ranges.is_empty() {
        return Err(
            "The device does not support 32-bit float audio streams in shared mode.".to_string(),
        );
    }
    let max_channels = f32_ranges.iter().map(|r| r.channels()).max().unwrap_or(1);
    let mut channels_to_try = vec![max_channels.min(2).max(1)];
    if !channels_to_try.contains(&1) {
        channels_to_try.push(1);
    }
    let mut rates = Vec::new();
    for sr in [default_sr, 48_000, 44_100, 32_000, 16_000, 96_000] {
        if sr > 0 && !rates.contains(&sr) {
            rates.push(sr);
        }
    }
    for channels in channels_to_try {
        for &rate in &rates {
            if f32_ranges.iter().any(|r| {
                r.channels() == channels
                    && r.min_sample_rate() <= rate
                    && rate <= r.max_sample_rate()
            }) {
                return Ok((channels, rate));
            }
        }
    }
    Err(format!(
        "No supported sample rate was found for the {} (tested: {} Hz).",
        if is_input { "input" } else { "output" },
        rates
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    ))
}

pub struct EngineParams {
    pub model_path: PathBuf,
    pub input_device: Device,
    pub output_device: Device,
    pub threshold: f32,
    pub pre_roll_ms: u32,
    pub hangover_ms: u32,
    pub gate_enabled: bool,
    pub denoise_model_path: Option<PathBuf>,
}

pub struct AudioEngine {
    pub status: Arc<SharedStatus>,
    pub sr_in: u32,
    pub sr_out: u32,
    pub in_ch: u16,
    pub out_ch: u16,
    input_stream: Option<Stream>,
    output_stream: Option<Stream>,
    worker: Option<JoinHandle<()>>,
    stop: Arc<AtomicBool>,
}

impl AudioEngine {
    pub fn start(params: EngineParams) -> Result<Self, String> {
        let default_input_sr = params
            .input_device
            .default_input_config()
            .map(|c| c.sample_rate())
            .unwrap_or(48_000);
        let (in_ch, sr_in) = choose_config(&params.input_device, true, default_input_sr)?;
        let default_output_sr = params
            .output_device
            .default_output_config()
            .map(|c| c.sample_rate())
            .unwrap_or(48_000);
        let (out_ch, sr_out) =
            choose_config(&params.output_device, false, default_output_sr)?;

        let in_blocksize = ((sr_in as f32 * crate::config::BLOCK_MS) / 1000.0)
            .round()
            .max(1.0) as usize;
        let out_blocksize = ((sr_out as f32 * crate::config::BLOCK_MS) / 1000.0)
            .round()
            .max(1.0) as usize;

        let status = Arc::new(SharedStatus::new());
        status.set_gate_enabled(params.gate_enabled);
        status.set_running(true);

        let out_queue: Arc<ArrayQueue<Vec<f32>>> = Arc::new(ArrayQueue::new(300));
        let (in_tx, in_rx): (Sender<Vec<f32>>, Receiver<Vec<f32>>) = bounded(100);
        let stop = Arc::new(AtomicBool::new(false));

        let config = ProcessorConfig {
            model_path: params.model_path,
            sr_in,
            sr_out,
            in_ch: in_ch as usize,
            out_ch: out_ch as usize,
            threshold: params.threshold,
            pre_roll_ms: params.pre_roll_ms,
            hangover_ms: params.hangover_ms,
            denoise_model_path: params.denoise_model_path,
            in_blocksize,
            out_blocksize,
        };
        let processor = GateProcessor::new(config, status.clone(), out_queue.clone())?;

        let worker_stop = stop.clone();
        let worker_status = status.clone();
        let worker = thread::spawn(move || {
            let mut processor = processor;
            while !worker_stop.load(Ordering::Relaxed) {
                match in_rx.recv_timeout(Duration::from_millis(50)) {
                    Ok(block) => {
                        if let Err(err) = processor.process_input_block(&block) {
                            worker_status.set_error(format!("Error in audio processing: {err}"));
                            break;
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => continue,
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        });

        let fixed_in_config = StreamConfig {
            channels: in_ch,
            sample_rate: sr_in,
            buffer_size: BufferSize::Fixed(in_blocksize as u32),
        };
        let input_stream = match build_input_stream(
            &params.input_device,
            fixed_in_config,
            in_ch,
            in_blocksize,
            in_tx.clone(),
            status.clone(),
        ) {
            Ok(stream) => stream,
            Err(first_err) => {
                let default_in_config = StreamConfig {
                    channels: in_ch,
                    sample_rate: sr_in,
                    buffer_size: BufferSize::Default,
                };
                build_input_stream(
                    &params.input_device,
                    default_in_config,
                    in_ch,
                    in_blocksize,
                    in_tx,
                    status.clone(),
                )
                .map_err(|second_err| format!("{first_err}; fallback: {second_err}"))?
            }
        };

        let fixed_out_config = StreamConfig {
            channels: out_ch,
            sample_rate: sr_out,
            buffer_size: BufferSize::Fixed(out_blocksize as u32),
        };
        let output_stream = match build_output_stream(
            &params.output_device,
            fixed_out_config,
            out_queue.clone(),
            status.clone(),
        ) {
            Ok(stream) => stream,
            Err(first_err) => {
                let default_out_config = StreamConfig {
                    channels: out_ch,
                    sample_rate: sr_out,
                    buffer_size: BufferSize::Default,
                };
                build_output_stream(
                    &params.output_device,
                    default_out_config,
                    out_queue,
                    status.clone(),
                )
                .map_err(|second_err| format!("{first_err}; fallback: {second_err}"))?
            }
        };

        if let Err(err) = output_stream.play() {
            stop.store(true, Ordering::Relaxed);
            let _ = worker.join();
            status.set_running(false);
            return Err(format!("Output stream could not start: {err}"));
        }
        if let Err(err) = input_stream.play() {
            let _ = output_stream.pause();
            stop.store(true, Ordering::Relaxed);
            let _ = worker.join();
            status.set_running(false);
            return Err(format!("Input stream could not start: {err}"));
        }

        Ok(Self {
            status,
            sr_in,
            sr_out,
            in_ch,
            out_ch,
            input_stream: Some(input_stream),
            output_stream: Some(output_stream),
            worker: Some(worker),
            stop,
        })
    }

    pub fn set_gate_enabled(&self, enabled: bool) {
        self.status.set_gate_enabled(enabled);
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(stream) = self.input_stream.take() {
            let _ = stream.pause();
        }
        if let Some(stream) = self.output_stream.take() {
            let _ = stream.pause();
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        self.status.set_running(false);
        self.status.set_speech_active(false);
        self.status.set_gate_open(false);
    }
}

fn build_input_stream(
    device: &Device,
    config: StreamConfig,
    channels: u16,
    in_blocksize: usize,
    tx: Sender<Vec<f32>>,
    status: Arc<SharedStatus>,
) -> Result<Stream, String> {
    let err_status = status.clone();
    let block_len = in_blocksize * channels as usize;
    let mut accum: Vec<f32> = Vec::with_capacity(block_len);
    device
        .build_input_stream::<f32, _, _>(
            config,
            move |data: &[f32], _info| {
                accum.extend_from_slice(data);
                while accum.len() >= block_len {
                    let block: Vec<f32> = accum.drain(..block_len).collect();
                    if tx.try_send(block).is_err() {
                        status.inc_in_dropped();
                    }
                }
            },
            move |err| {
                err_status.inc_in_overflows();
                err_status.set_error(format!("Audio input stream error: {err}"));
            },
            None,
        )
        .map_err(|e| format!("Input stream could not be opened: {e}"))
}

fn build_output_stream(
    device: &Device,
    config: StreamConfig,
    out_queue: Arc<ArrayQueue<Vec<f32>>>,
    status: Arc<SharedStatus>,
) -> Result<Stream, String> {
    let err_status = status.clone();
    let mut leftover: Vec<f32> = Vec::new();
    let mut leftover_pos = 0usize;
    device
        .build_output_stream::<f32, _, _>(
            config,
            move |data: &mut [f32], _info| {
                data.fill(0.0);
                let mut pos = 0usize;
                while pos < data.len() {
                    if leftover_pos >= leftover.len() {
                        match out_queue.pop() {
                            Some(block) => {
                                leftover = block;
                                leftover_pos = 0;
                            }
                            None => break,
                        }
                    }
                    let available = leftover.len() - leftover_pos;
                    let n = available.min(data.len() - pos);
                    data[pos..pos + n]
                        .copy_from_slice(&leftover[leftover_pos..leftover_pos + n]);
                    pos += n;
                    leftover_pos += n;
                }
                if leftover_pos >= leftover.len() {
                    leftover.clear();
                    leftover_pos = 0;
                }
            },
            move |err| {
                err_status.inc_out_status();
                err_status.set_error(format!("Audio output stream error: {err}"));
            },
            None,
        )
        .map_err(|e| format!("Output stream could not be opened: {e}"))
}
