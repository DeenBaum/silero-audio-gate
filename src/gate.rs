use crossbeam_queue::ArrayQueue;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::config::{BLOCK_MS, DEFAULT_NEG_OFFSET, VAD_FRAME_MS, VAD_WINDOW};
use crate::denoise::DpdfNetDenoiser;
use crate::resample::StreamResampler;
use crate::vad::SileroVad;

pub struct SharedStatus {
    prob: AtomicU32,
    rms: AtomicU32,
    speech_active: AtomicBool,
    gate_open: AtomicBool,
    gate_enabled: AtomicBool,
    running: AtomicBool,
    last_flush_blocks: AtomicU32,
    in_dropped: AtomicU64,
    in_overflows: AtomicU64,
    out_status: AtomicU64,
    error: Mutex<Option<String>>,
}

impl SharedStatus {
    pub fn new() -> Self {
        Self {
            prob: AtomicU32::new(0),
            rms: AtomicU32::new(0),
            speech_active: AtomicBool::new(false),
            gate_open: AtomicBool::new(false),
            gate_enabled: AtomicBool::new(true),
            running: AtomicBool::new(false),
            last_flush_blocks: AtomicU32::new(0),
            in_dropped: AtomicU64::new(0),
            in_overflows: AtomicU64::new(0),
            out_status: AtomicU64::new(0),
            error: Mutex::new(None),
        }
    }

    pub fn prob(&self) -> f32 {
        f32::from_bits(self.prob.load(Ordering::Relaxed))
    }
    pub fn set_prob(&self, value: f32) {
        self.prob.store(value.to_bits(), Ordering::Relaxed);
    }
    pub fn rms(&self) -> f32 {
        f32::from_bits(self.rms.load(Ordering::Relaxed))
    }
    pub fn set_rms(&self, value: f32) {
        self.rms.store(value.to_bits(), Ordering::Relaxed);
    }
    pub fn speech_active(&self) -> bool {
        self.speech_active.load(Ordering::Relaxed)
    }
    pub fn set_speech_active(&self, value: bool) {
        self.speech_active.store(value, Ordering::Relaxed);
    }
    pub fn gate_open(&self) -> bool {
        self.gate_open.load(Ordering::Relaxed)
    }
    pub fn set_gate_open(&self, value: bool) {
        self.gate_open.store(value, Ordering::Relaxed);
    }
    pub fn gate_enabled(&self) -> bool {
        self.gate_enabled.load(Ordering::Relaxed)
    }
    pub fn set_gate_enabled(&self, value: bool) {
        self.gate_enabled.store(value, Ordering::Relaxed);
    }
    pub fn running(&self) -> bool {
        self.running.load(Ordering::Relaxed)
    }
    pub fn set_running(&self, value: bool) {
        self.running.store(value, Ordering::Relaxed);
    }
    pub fn last_flush_blocks(&self) -> u32 {
        self.last_flush_blocks.load(Ordering::Relaxed)
    }
    pub fn set_last_flush_blocks(&self, value: u32) {
        self.last_flush_blocks.store(value, Ordering::Relaxed);
    }
    pub fn inc_in_dropped(&self) {
        self.in_dropped.fetch_add(1, Ordering::Relaxed);
    }
    pub fn inc_in_overflows(&self) {
        self.in_overflows.fetch_add(1, Ordering::Relaxed);
    }
    pub fn inc_out_status(&self) {
        self.out_status.fetch_add(1, Ordering::Relaxed);
    }
    pub fn take_error(&self) -> Option<String> {
        self.error.lock().ok().and_then(|mut guard| guard.take())
    }
    pub fn error(&self) -> Option<String> {
        self.error.lock().ok().and_then(|guard| guard.clone())
    }
    pub fn set_error(&self, message: impl Into<String>) {
        if let Ok(mut guard) = self.error.lock()
            && guard.is_none()
        {
            *guard = Some(message.into());
        }
    }
}

impl Default for SharedStatus {
    fn default() -> Self {
        Self::new()
    }
}

/// Pure probability -> speech decision state machine with hysteresis, adaptive
/// candidate tracking and hangover.
#[derive(Debug, Clone)]
pub struct GateLogic {
    pub threshold: f32,
    pub neg_threshold: f32,
    pub candidate_threshold: f32,
    pub hangover_ms: f32,
    pub speech_active: bool,
    pub gate_open: bool,
    pub silence_ms: f32,
    pub candidate_frames: u32,
    pub pending_flush_blocks: u32,
    pub last_flush_blocks: u32,
}

impl GateLogic {
    pub fn new(threshold: f32, neg_threshold: Option<f32>, hangover_ms: u32) -> Self {
        let threshold = threshold.clamp(0.01, 0.99);
        let neg_threshold = neg_threshold.unwrap_or((threshold - DEFAULT_NEG_OFFSET).max(0.01));
        let neg_threshold = neg_threshold.clamp(0.0, threshold);
        let candidate_threshold = (threshold * 0.4).max(0.08).min(threshold);
        Self {
            threshold,
            neg_threshold,
            candidate_threshold,
            hangover_ms: hangover_ms as f32,
            speech_active: false,
            gate_open: false,
            silence_ms: 0.0,
            candidate_frames: 0,
            pending_flush_blocks: 0,
            last_flush_blocks: 0,
        }
    }

    pub fn reset_runtime(&mut self) {
        self.speech_active = false;
        self.gate_open = false;
        self.silence_ms = 0.0;
        self.candidate_frames = 0;
        self.pending_flush_blocks = 0;
        self.last_flush_blocks = 0;
    }

    pub fn update(&mut self, prob: f32) {
        let prob = prob.clamp(0.0, 1.0);
        if !self.speech_active {
            if prob >= self.threshold {
                let total_frames = self.candidate_frames + 1;
                let needed_ms = (total_frames as f32 + 1.0) * VAD_FRAME_MS + BLOCK_MS;
                self.pending_flush_blocks = (needed_ms / BLOCK_MS).ceil() as u32;
                self.candidate_frames = 0;
                self.speech_active = true;
                self.silence_ms = 0.0;
            } else if prob >= self.candidate_threshold {
                self.candidate_frames = self.candidate_frames.saturating_add(1);
            } else {
                self.candidate_frames = 0;
            }
        } else if prob < self.neg_threshold {
            self.silence_ms += VAD_FRAME_MS;
            if self.silence_ms >= self.hangover_ms {
                self.speech_active = false;
                self.silence_ms = 0.0;
                self.candidate_frames = 0;
            }
        } else {
            self.silence_ms = 0.0;
        }
    }
}

pub struct ProcessorConfig {
    pub model_path: PathBuf,
    pub sr_in: u32,
    pub sr_out: u32,
    pub in_ch: usize,
    pub out_ch: usize,
    pub threshold: f32,
    pub pre_roll_ms: u32,
    pub hangover_ms: u32,
    pub denoise_model_path: Option<PathBuf>,
    pub in_blocksize: usize,
    pub out_blocksize: usize,
}

pub struct GateProcessor {
    status: Arc<SharedStatus>,
    out_queue: Arc<ArrayQueue<Vec<f32>>>,
    in_ch: usize,
    out_ch: usize,
    in_blocksize: usize,
    out_blocksize: usize,
    vad: SileroVad,
    denoiser: Option<DpdfNetDenoiser>,
    vad_resampler: Option<StreamResampler>,
    den_in_resampler: Option<StreamResampler>,
    den_out_resampler: Option<StreamResampler>,
    out_resampler: Option<StreamResampler>,
    vad_buf: Vec<f32>,
    den_out_buf: Vec<f32>,
    out_accum: Vec<f32>,
    history: VecDeque<Vec<f32>>,
    pre_roll_blocks: usize,
    logic: GateLogic,
}

impl GateProcessor {
    pub fn new(
        config: ProcessorConfig,
        status: Arc<SharedStatus>,
        out_queue: Arc<ArrayQueue<Vec<f32>>>,
    ) -> Result<Self, String> {
        let vad = SileroVad::new(&config.model_path)?;
        let denoiser = match config.denoise_model_path {
            Some(ref path) => Some(DpdfNetDenoiser::new(path)?),
            None => None,
        };
        let vad_resampler = if config.sr_in != crate::config::VAD_SR {
            Some(StreamResampler::new(
                config.sr_in,
                crate::config::VAD_SR,
                1,
                config.in_blocksize,
            )?)
        } else {
            None
        };
        let (den_in_resampler, den_out_resampler) = if let Some(ref den) = denoiser {
            if config.sr_in as usize != den.sample_rate {
                (
                    Some(StreamResampler::new(
                        config.sr_in,
                        den.sample_rate as u32,
                        1,
                        config.in_blocksize,
                    )?),
                    Some(StreamResampler::new(
                        den.sample_rate as u32,
                        config.sr_in,
                        1,
                        den.hop,
                    )?),
                )
            } else {
                (None, None)
            }
        } else {
            (None, None)
        };
        let out_resampler = if config.sr_in != config.sr_out {
            Some(StreamResampler::new(
                config.sr_in,
                config.sr_out,
                config.out_ch,
                config.in_blocksize,
            )?)
        } else {
            None
        };
        let pre_roll_blocks = (config.pre_roll_ms as f32 / BLOCK_MS).round().max(0.0) as usize;
        let logic = GateLogic::new(config.threshold, None, config.hangover_ms);
        Ok(Self {
            status,
            out_queue,
            in_ch: config.in_ch.max(1),
            out_ch: config.out_ch.max(1),
            in_blocksize: config.in_blocksize.max(1),
            out_blocksize: config.out_blocksize.max(1),
            vad,
            denoiser,
            vad_resampler,
            den_in_resampler,
            den_out_resampler,
            out_resampler,
            vad_buf: Vec::new(),
            den_out_buf: Vec::new(),
            out_accum: Vec::new(),
            history: VecDeque::new(),
            pre_roll_blocks,
            logic,
        })
    }

    pub fn process_input_block(&mut self, block: &[f32]) -> Result<(), String> {
        let expected = self.in_blocksize * self.in_ch;
        if block.len() != expected {
            return Err(format!(
                "Channel count mismatch: expected {expected} samples, got {}",
                block.len()
            ));
        }
        let mut mono = vec![0.0f32; self.in_blocksize];
        for frame in 0..self.in_blocksize {
            let mut sum = 0.0f32;
            for ch in 0..self.in_ch {
                sum += block[frame * self.in_ch + ch];
            }
            mono[frame] = sum / self.in_ch as f32;
        }
        let rms = if mono.is_empty() {
            0.0
        } else {
            (mono.iter().map(|s| (*s as f64) * (*s as f64)).sum::<f64>() / mono.len() as f64).sqrt()
                as f32
        };
        self.status.set_rms(rms);

        if self.denoiser.is_some() {
            self.handle_denoised_input(&mono)?;
        } else {
            let out_block = self.map_channels(block);
            self.process_gate_block(&out_block, &mono)?;
        }
        Ok(())
    }

    fn map_channels(&self, block: &[f32]) -> Vec<f32> {
        if self.in_ch == self.out_ch {
            return block.to_vec();
        }
        let mut out = Vec::with_capacity(self.in_blocksize * self.out_ch);
        if self.in_ch == 1 {
            for frame in 0..self.in_blocksize {
                let sample = block[frame];
                for _ in 0..self.out_ch {
                    out.push(sample);
                }
            }
        } else if self.out_ch == 1 {
            for frame in 0..self.in_blocksize {
                let mut sum = 0.0f32;
                for ch in 0..self.in_ch {
                    sum += block[frame * self.in_ch + ch];
                }
                out.push(sum / self.in_ch as f32);
            }
        } else if self.in_ch > self.out_ch {
            for frame in 0..self.in_blocksize {
                for ch in 0..self.out_ch {
                    out.push(block[frame * self.in_ch + ch]);
                }
            }
        } else {
            let reps = self.out_ch.div_ceil(self.in_ch);
            for frame in 0..self.in_blocksize {
                for _ in 0..reps {
                    for ch in 0..self.in_ch {
                        if out.len() < self.in_blocksize * self.out_ch {
                            out.push(block[frame * self.in_ch + ch]);
                        }
                    }
                }
            }
        }
        out
    }

    fn handle_denoised_input(&mut self, mono: &[f32]) -> Result<(), String> {
        let mut x = if let Some(resampler) = self.den_in_resampler.as_mut() {
            resampler.process_mono(mono)?
        } else {
            mono.to_vec()
        };
        if x.is_empty() {
            return Ok(());
        }
        let y = match self.denoiser.as_mut() {
            Some(den) => den.process(&x)?,
            None => return Ok(()),
        };
        x.clear();
        let _ = x;
        if !y.is_empty() {
            let y = if let Some(resampler) = self.den_out_resampler.as_mut() {
                resampler.process_mono(&y)?
            } else {
                y
            };
            self.den_out_buf.extend_from_slice(&y);
        }
        let block_samples = self.in_blocksize;
        while self.den_out_buf.len() >= block_samples {
            let denoised: Vec<f32> = self.den_out_buf.drain(..block_samples).collect();
            let mut out_block = Vec::with_capacity(block_samples * self.out_ch);
            for sample in &denoised {
                for _ in 0..self.out_ch {
                    out_block.push(*sample);
                }
            }
            self.process_gate_block(&out_block, &denoised)?;
        }
        Ok(())
    }

    fn process_gate_block(&mut self, out_block: &[f32], vad_mono: &[f32]) -> Result<(), String> {
        let mut vad_samples = if let Some(resampler) = self.vad_resampler.as_mut() {
            resampler.process_mono(vad_mono)?
        } else {
            vad_mono.to_vec()
        };
        if !vad_samples.is_empty() {
            self.vad_buf.append(&mut vad_samples);
            while self.vad_buf.len() >= VAD_WINDOW {
                let frame: Vec<f32> = self.vad_buf.drain(..VAD_WINDOW).collect();
                let prob = self.vad.probability(&frame)?;
                self.status.set_prob(prob);
                self.logic.update(prob);
            }
        }

        let gate_enabled = self.status.gate_enabled();
        if !gate_enabled {
            self.logic.gate_open = true;
            self.history.clear();
            self.push_gated(out_block)?;
        } else if self.logic.speech_active {
            if !self.logic.gate_open {
                self.logic.gate_open = true;
                let flush_count = self
                    .history
                    .len()
                    .min(self.logic.pending_flush_blocks as usize);
                if flush_count > 0 {
                    let start = self.history.len() - flush_count;
                    let blocks: Vec<Vec<f32>> =
                        self.history.iter().skip(start).cloned().collect();
                    for old_block in blocks {
                        self.push_gated(&old_block)?;
                    }
                }
                self.logic.last_flush_blocks = flush_count as u32;
                self.history.clear();
                self.logic.pending_flush_blocks = 0;
            }
            self.push_gated(out_block)?;
        } else {
            if self.logic.gate_open {
                self.logic.gate_open = false;
                self.history.clear();
            }
            if self.pre_roll_blocks > 0 {
                if self.history.len() == self.pre_roll_blocks {
                    self.history.pop_front();
                }
                self.history.push_back(out_block.to_vec());
            }
        }

        self.status.set_speech_active(self.logic.speech_active);
        self.status.set_gate_open(self.logic.gate_open);
        self.status
            .set_last_flush_blocks(self.logic.last_flush_blocks);
        Ok(())
    }

    fn push_gated(&mut self, block: &[f32]) -> Result<(), String> {
        let interleaved: Vec<f32> = if let Some(resampler) = self.out_resampler.as_mut() {
            let frames = block.len() / self.out_ch;
            let planar: Vec<Vec<f32>> = (0..self.out_ch)
                .map(|ch| (0..frames).map(|i| block[i * self.out_ch + ch]).collect())
                .collect();
            let out_planar = resampler.process_planar(&planar)?;
            let out_frames = out_planar.first().map(Vec::len).unwrap_or(0);
            let mut interleaved = vec![0.0f32; out_frames * self.out_ch];
            for ch in 0..self.out_ch {
                for i in 0..out_frames {
                    interleaved[i * self.out_ch + ch] = out_planar[ch][i];
                }
            }
            interleaved
        } else {
            block.to_vec()
        };
        if interleaved.is_empty() {
            return Ok(());
        }
        self.out_accum.extend_from_slice(&interleaved);
        let out_block_len = self.out_blocksize * self.out_ch;
        while self.out_accum.len() >= out_block_len {
            let chunk: Vec<f32> = self.out_accum.drain(..out_block_len).collect();
            self.put_out(chunk);
        }
        Ok(())
    }

    fn put_out(&self, block: Vec<f32>) {
        if let Err(block) = self.out_queue.push(block) {
            let _ = self.out_queue.pop();
            let _ = self.out_queue.push(block);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gate_logic_opens_with_adaptive_preroll_and_hangover() {
        let mut logic = GateLogic::new(0.50, None, 300);
        assert!((logic.candidate_threshold - 0.20).abs() < 1e-6);
        assert!((logic.neg_threshold - 0.35).abs() < 1e-6);

        // Weak candidate hints accumulate before the real trigger.
        logic.update(0.25);
        logic.update(0.25);
        assert_eq!(logic.candidate_frames, 2);
        assert!(!logic.speech_active);
        assert_eq!(logic.pending_flush_blocks, 0);

        // Trigger frame: candidate_frames + trigger frame + model latency.
        logic.update(0.80);
        assert!(logic.speech_active);
        assert_eq!(logic.candidate_frames, 0);
        // (2 candidates + 1 trigger + 1 reserve) * 32 ms + 10 ms = 138 ms -> 14 blocks
        assert_eq!(logic.pending_flush_blocks, 14);

        // Below negative threshold: hangover counts VAD frames until 300 ms.
        for _ in 0..9 {
            logic.update(0.20);
        }
        assert!(logic.speech_active);
        assert!((logic.silence_ms - 288.0).abs() < 1e-3);
        logic.update(0.20);
        assert!(!logic.speech_active);
        assert_eq!(logic.silence_ms, 0.0);

        // Above negative threshold keeps the gate open and resets silence.
        logic.update(0.60);
        assert!(logic.speech_active);
        for _ in 0..5 {
            logic.update(0.20);
        }
        logic.update(0.40);
        assert!(logic.speech_active);
        assert_eq!(logic.silence_ms, 0.0);
    }

    #[test]
    fn gate_logic_threshold_and_candidate_clamping() {
        let logic = GateLogic::new(0.20, Some(0.9), 100);
        assert!((logic.neg_threshold - 0.20).abs() < 1e-6);
        assert!((logic.candidate_threshold - 0.08).abs() < 1e-6);
        let mut logic = GateLogic::new(5.0, None, 100);
        assert!((logic.threshold - 0.99).abs() < 1e-6);
        // Below the candidate threshold (0.4 * 0.99 clamped to 0.08): no candidate.
        logic.update(0.05);
        assert!(!logic.speech_active);
        assert_eq!(logic.candidate_frames, 0);
        logic.update(0.99);
        assert!(logic.speech_active);
        // No candidates -> (0+1+1)*32 + 10 = 74 ms -> 8 blocks.
        assert_eq!(logic.pending_flush_blocks, 8);
    }
}
