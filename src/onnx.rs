use ort::environment::Environment;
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
