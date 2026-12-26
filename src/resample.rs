use rubato::{
    Resampler, SincFixedIn, SincInterpolationParameters, SincInterpolationType, WindowFunction,
};

/// Streaming resampler backed by rubato's high-quality sinc interpolator.
/// Buffers arbitrary input sizes into fixed chunks internally.
pub struct StreamResampler {
    inner: SincFixedIn<f32>,
    channels: usize,
    chunk_in: usize,
    in_buf: Vec<Vec<f32>>,
}

impl StreamResampler {
    pub fn new(
        in_rate: u32,
        out_rate: u32,
        channels: usize,
        chunk_in: usize,
    ) -> Result<Self, String> {
        if in_rate == 0 || out_rate == 0 || channels == 0 || chunk_in == 0 {
            return Err("Invalid resampler configuration.".to_string());
        }
        let ratio = out_rate as f64 / in_rate as f64;
        let params = SincInterpolationParameters {
            sinc_len: 128,
            f_cutoff: 0.95,
            interpolation: SincInterpolationType::Linear,
            oversampling_factor: 256,
            window: WindowFunction::BlackmanHarris2,
        };
        let inner = SincFixedIn::<f32>::new(ratio, 2.0, params, chunk_in, channels)
            .map_err(|e| format!("Resampler creation failed: {e}"))?;
        Ok(Self {
            inner,
            channels,
            chunk_in,
            in_buf: vec![Vec::new(); channels],
        })
    }

    pub fn process_mono(&mut self, input: &[f32]) -> Result<Vec<f32>, String> {
        let result = self.process_planar(&[input.to_vec()])?;
        Ok(result.into_iter().next().unwrap_or_default())
    }

    pub fn reset(&mut self) {
        self.inner.reset();
        for buf in &mut self.in_buf {
            buf.clear();
        }
    }

    pub fn process_planar(&mut self, input: &[Vec<f32>]) -> Result<Vec<Vec<f32>>, String> {
        if input.len() != self.channels {
            return Err(format!(
                "Resampler expected {} channels, got {}",
                self.channels,
                input.len()
            ));
        }
        for (ch, samples) in input.iter().enumerate() {
            self.in_buf[ch].extend_from_slice(samples);
        }
        let mut out = vec![Vec::new(); self.channels];
        while self.in_buf[0].len() >= self.chunk_in {
            let chunk: Vec<Vec<f32>> = (0..self.channels)
                .map(|ch| self.in_buf[ch][..self.chunk_in].to_vec())
                .collect();
            for ch in 0..self.channels {
                self.in_buf[ch].drain(..self.chunk_in);
            }
            let resampled = self
                .inner
                .process(&chunk, None)
                .map_err(|e| format!("Resampling failed: {e}"))?;
            for ch in 0..self.channels {
                out[ch].extend_from_slice(&resampled[ch]);
            }
        }
        Ok(out)
    }
}
