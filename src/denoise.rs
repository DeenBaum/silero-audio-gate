use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;
use ort::value::Tensor;
use rustfft::FftPlanner;
use rustfft::num_complex::Complex32;
use rustfft::Fft;
use std::path::Path;
use std::sync::Arc;

use crate::onnx;

fn vorbis_window(window_len: usize) -> Vec<f32> {
    let half = window_len as f64 / 2.0;
    (0..window_len)
        .map(|i| {
            let s = (0.5 * std::f64::consts::PI * (i as f64 + 0.5) / half).sin();
            (0.5 * std::f64::consts::PI * s * s).sin() as f32
        })
        .collect()
}

fn parse_csv_f32(text: &str) -> Result<Vec<f32>, String> {
    text.split(',')
        .map(|part| {
            part.trim()
                .parse::<f32>()
                .map_err(|e| format!("invalid number in model metadata: {e}"))
        })
        .collect()
}

fn parse_meta_int(session: &Session, key: &str) -> Result<usize, String> {
    let metadata = session
        .metadata()
        .map_err(|e| format!("Could not read DPDFNet metadata: {e}"))?;
    let raw = metadata
        .custom(key)
        .ok_or_else(|| format!("Unsupported DPDFNet ONNX model (missing metadata: {key})"))?;
    raw.trim()
        .parse::<usize>()
        .map_err(|e| format!("Invalid DPDFNet metadata {key}: {e}"))
}

fn parse_meta_csv(session: &Session, key: &str) -> Result<Vec<f32>, String> {
    let metadata = session
        .metadata()
        .map_err(|e| format!("Could not read DPDFNet metadata: {e}"))?;
    let raw = metadata
        .custom(key)
        .ok_or_else(|| format!("Unsupported DPDFNet ONNX model (missing metadata: {key})"))?;
    parse_csv_f32(&raw)
}

/// Streaming wrapper for DPDFNet speech enhancement ONNX models.
/// The STFT frontend follows the Python DPDFNetDenoiser implementation
/// (causal analysis/synthesis with Vorbis window, 50 % overlap).
pub struct DpdfNetDenoiser {
    session: Session,
    in_spec: String,
    in_state: String,
    out_spec: String,
    out_state: String,
    pub sample_rate: usize,
    pub win_len: usize,
    pub hop: usize,
    init_state: Vec<f32>,
    state: Vec<f32>,
    window: Vec<f32>,
    in_buf: Vec<f32>,
    out_buf: Vec<f32>,
    fft_fwd: Arc<dyn Fft<f32>>,
    fft_inv: Arc<dyn Fft<f32>>,
}

impl DpdfNetDenoiser {
    pub fn new(model_path: &Path) -> Result<Self, String> {
        let env = onnx::environment()?;
        let session = Session::builder(&env)
            .map_err(|e| format!("ONNX session builder failed: {e}"))?
            .with_intra_threads(1)
            .map_err(|e| format!("ONNX session option failed: {e}"))?
            .with_inter_threads(1)
            .map_err(|e| format!("ONNX session option failed: {e}"))?
            .with_optimization_level(GraphOptimizationLevel::All)
            .map_err(|e| format!("ONNX session option failed: {e}"))?
            .commit_from_file(model_path)
            .map_err(|e| {
                format!(
                    "Could not load noise suppression model {}: {e}",
                    model_path.display()
                )
            })?;

        let sample_rate = parse_meta_int(&session, "sample_rate")?;
        let win_len = parse_meta_int(&session, "window_length")?;
        let hop = parse_meta_int(&session, "hop_length")?;
        let state_size = parse_meta_int(&session, "state_size")?;
        let erb_size = parse_meta_int(&session, "erb_norm_state_size")?;
        let spec_size = parse_meta_int(&session, "spec_norm_state_size")?;
        let erb_init = parse_meta_csv(&session, "erb_norm_init")?;
        let spec_init = parse_meta_csv(&session, "spec_norm_init")?;

        if sample_rate == 0 || win_len == 0 || hop == 0 || hop > win_len {
            return Err("Invalid DPDFNet model metadata.".to_string());
        }

        let mut init_state = vec![0.0f32; state_size];
        let erb_copy = erb_size.min(erb_init.len()).min(state_size);
        init_state[..erb_copy].copy_from_slice(&erb_init[..erb_copy]);
        let spec_start = erb_size.min(state_size);
        let spec_copy = spec_size
            .min(spec_init.len())
            .min(state_size.saturating_sub(spec_start));
        init_state[spec_start..spec_start + spec_copy].copy_from_slice(&spec_init[..spec_copy]);

        let inputs = session.inputs();
        let outputs = session.outputs();
        if inputs.len() < 2 || outputs.len() < 2 {
            return Err("Unexpected DPDFNet ONNX signature (expected spec + state).".to_string());
        }
        let in_spec = inputs[0].name().to_string();
        let in_state = inputs[1].name().to_string();
        let out_spec = outputs[0].name().to_string();
        let out_state = outputs[1].name().to_string();

        let window = vorbis_window(win_len);
        let mut planner = FftPlanner::<f32>::new();
        let fft_fwd = planner.plan_fft_forward(win_len);
        let fft_inv = planner.plan_fft_inverse(win_len);

        let mut denoiser = Self {
            session,
            in_spec,
            in_state,
            out_spec,
            out_state,
            sample_rate,
            win_len,
            hop,
            state: init_state.clone(),
            init_state,
            window,
            in_buf: Vec::new(),
            out_buf: vec![0.0; win_len],
            fft_fwd,
            fft_inv,
        };
        denoiser.reset();
        Ok(denoiser)
    }

    pub fn reset(&mut self) {
        self.state = self.init_state.clone();
        self.in_buf.clear();
        self.out_buf.fill(0.0);
    }

    pub fn process(&mut self, chunk: &[f32]) -> Result<Vec<f32>, String> {
        if chunk.is_empty() {
            return Ok(Vec::new());
        }
        self.in_buf.extend_from_slice(chunk);
        let mut outputs: Vec<f32> = Vec::new();
        let freq_bins = self.win_len / 2 + 1;

        while self.in_buf.len() >= self.win_len {
            let mut spectrum = vec![Complex32::new(0.0, 0.0); self.win_len];
            for i in 0..self.win_len {
                spectrum[i].re = self.in_buf[i] * self.window[i];
            }
            self.fft_fwd.process(&mut spectrum);

            let mut spec_t = Vec::with_capacity(freq_bins * 2);
            for bin in spectrum.iter().take(freq_bins) {
                spec_t.push(bin.re);
                spec_t.push(bin.im);
            }
            let spec_input =
                Tensor::from_array(([1usize, 1, freq_bins, 2], spec_t))
                    .map_err(|e| format!("DPDFNet spec tensor failed: {e}"))?;
            let state_input = Tensor::from_array(([self.state.len()], self.state.clone()))
                .map_err(|e| format!("DPDFNet state tensor failed: {e}"))?;

            let (enhanced_spec, new_state) = {
                let outputs = self
                    .session
                    .run(ort::inputs![
                        self.in_spec.as_str() => spec_input,
                        self.in_state.as_str() => state_input
                    ])
                    .map_err(|e| format!("DPDFNet inference failed: {e}"))?;
                let (_, spec_data) = outputs[self.out_spec.as_str()]
                    .try_extract_tensor::<f32>()
                    .map_err(|e| format!("Could not read DPDFNet output: {e}"))?;
                let (_, state_data) = outputs[self.out_state.as_str()]
                    .try_extract_tensor::<f32>()
                    .map_err(|e| format!("Could not read DPDFNet state: {e}"))?;
                (spec_data.to_vec(), state_data.to_vec())
            };
            if new_state.len() == self.state.len() {
                self.state = new_state;
            }

            let mut inv = vec![Complex32::new(0.0, 0.0); self.win_len];
            for k in 0..freq_bins {
                let re = enhanced_spec.get(k * 2).copied().unwrap_or(0.0);
                let im = enhanced_spec.get(k * 2 + 1).copied().unwrap_or(0.0);
                inv[k] = Complex32::new(re, im);
            }
            let half = self.win_len / 2;
            if half < self.win_len {
                inv[half] = Complex32::new(inv[half].re, 0.0);
            }
            for k in 1..half {
                inv[self.win_len - k] = inv[k].conj();
            }
            self.fft_inv.process(&mut inv);
            let scale = 1.0 / self.win_len as f32;
            for i in 0..self.win_len {
                let frame = inv[i].re * scale * self.window[i];
                self.out_buf[i] += frame;
            }

            outputs.extend_from_slice(&self.out_buf[..self.hop]);
            let remaining = self.win_len - self.hop;
            self.out_buf.copy_within(self.hop.., 0);
            self.out_buf[remaining..].fill(0.0);
            self.in_buf.drain(..self.hop);
        }
        Ok(outputs)
    }
}
