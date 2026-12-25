use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;
use ort::value::Tensor;
use std::path::Path;

use crate::config::{VAD_CONTEXT, VAD_SR, VAD_WINDOW};
use crate::onnx;

/// Streaming wrapper for the Silero VAD ONNX model (v5/v6, 8/16 kHz).
/// State (state + 64 samples of context) is carried over between calls.
pub struct SileroVad {
    session: Session,
    state: Vec<f32>,
    context: Vec<f32>,
}

impl SileroVad {
    pub fn new(model_path: &Path) -> Result<Self, String> {
        let env = onnx::environment()?;
        let session = Session::builder(&env)
            .map_err(|e| format!("ONNX session builder failed: {e}"))?
            .with_intra_threads(1)
            .map_err(|e| format!("ONNX session option failed: {e}"))?
            .with_inter_threads(1)
            .map_err(|e| format!("ONNX session option failed: {e}"))?
            .with_optimization_level(GraphOptimizationLevel::Level3)
            .map_err(|e| format!("ONNX session option failed: {e}"))?
            .commit_from_file(model_path)
            .map_err(|e| format!("Could not load Silero VAD model {}: {e}", model_path.display()))?;
        let mut vad = Self {
            session,
            state: vec![0.0; 2 * 128],
            context: vec![0.0; VAD_CONTEXT],
        };
        vad.reset();
        Ok(vad)
    }

    pub fn reset(&mut self) {
        self.state.fill(0.0);
        self.context.fill(0.0);
    }

    pub fn probability(&mut self, samples_512: &[f32]) -> Result<f32, String> {
        if samples_512.len() < VAD_WINDOW {
            return Err(format!(
                "Silero VAD requires {VAD_WINDOW} samples, got {}",
                samples_512.len()
            ));
        }
        let mut input_data = Vec::with_capacity(VAD_CONTEXT + VAD_WINDOW);
        input_data.extend_from_slice(&self.context);
        input_data.extend_from_slice(&samples_512[..VAD_WINDOW]);
        let new_context = input_data[input_data.len() - VAD_CONTEXT..].to_vec();

        let input = Tensor::from_array(([1usize, VAD_CONTEXT + VAD_WINDOW], input_data))
            .map_err(|e| format!("VAD input tensor failed: {e}"))?;
        let state = Tensor::from_array(([2usize, 1usize, 128usize], self.state.clone()))
            .map_err(|e| format!("VAD state tensor failed: {e}"))?;
        let sr = Tensor::from_array(((), vec![VAD_SR as i64]))
            .map_err(|e| format!("VAD sample rate tensor failed: {e}"))?;

        let (prob, new_state) = {
            let outputs = self
                .session
                .run(ort::inputs![
                    "input" => input,
                    "state" => state,
                    "sr" => sr
                ])
                .map_err(|e| format!("Silero VAD inference failed: {e}"))?;
            let (_, prob_data) = outputs[0]
                .try_extract_tensor::<f32>()
                .map_err(|e| format!("Could not read VAD probability: {e}"))?;
            let prob = prob_data.first().copied().unwrap_or(0.0);
            let (_, state_data) = outputs[1]
                .try_extract_tensor::<f32>()
                .map_err(|e| format!("Could not read VAD state: {e}"))?;
            (prob, state_data.to_vec())
        };

        if new_state.len() == self.state.len() {
            self.state = new_state;
        }
        self.context = new_context;
        Ok(prob)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn silero_vad_smoke_if_model_present() {
        let Some(path) = [
            PathBuf::from("models/silero_vad.onnx"),
            PathBuf::from("../../models/silero_vad.onnx"),
        ]
        .into_iter()
        .find(|p| p.is_file())
        else {
            return;
        };
        let mut vad = SileroVad::new(&path).expect("load model");
        let silence = vec![0.0f32; VAD_WINDOW];
        let p0 = vad.probability(&silence).expect("inference");
        assert!((0.0..=1.0).contains(&p0));
        let p1 = vad.probability(&silence).expect("inference");
        assert!((0.0..=1.0).contains(&p1));
    }
}
