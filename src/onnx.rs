use ort::environment::Environment;
use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

static ENVIRONMENT: OnceLock<Environment> = OnceLock::new();
static INIT_LOCK: Mutex<()> = Mutex::new(());

pub fn environment() -> Result<Environment, String> {
    if let Some(env) = ENVIRONMENT.get() {
        return Ok(env.clone());
    }
    let _guard = INIT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(env) = ENVIRONMENT.get() {
        return Ok(env.clone());
    }
    let env = ort::init()
        .build()
        .map_err(|e| format!("ONNX Runtime could not be initialized: {e}"))?;
    let _ = ENVIRONMENT.set(env.clone());
    Ok(env)
}

pub fn build_session(
    model_path: &Path,
    optimization_level: GraphOptimizationLevel,
    load_error: &str,
) -> Result<Session, String> {
    let env = environment()?;
    Session::builder(&env)
        .map_err(|e| format!("ONNX session builder failed: {e}"))?
        .with_intra_threads(1)
        .map_err(|e| format!("ONNX session option failed: {e}"))?
        .with_inter_threads(1)
        .map_err(|e| format!("ONNX session option failed: {e}"))?
        .with_optimization_level(optimization_level)
        .map_err(|e| format!("ONNX session option failed: {e}"))?
        .commit_from_file(model_path)
        .map_err(|e| format!("{load_error} {}: {e}", model_path.display()))
}
