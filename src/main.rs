#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod audio;
mod autostart;
mod config;
mod denoise;
mod gate;
mod model;
mod onnx;
mod resample;
mod tray;
mod vad;
mod virtual_mic;

use app::GateApp;
use config::APP_NAME;
use eframe::egui;
use std::sync::Arc;

fn load_window_icon() -> Option<Arc<egui::IconData>> {
    let bytes = include_bytes!("../assets/icon.png");
    let image = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (width, height) = image.dimensions();
    Some(Arc::new(egui::IconData {
        rgba: image.into_raw(),
        width,
        height,
    }))
}

fn main() -> eframe::Result {
    let autostart = std::env::args().any(|arg| arg == "--autostart");
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([940.0, 700.0])
        .with_min_inner_size([760.0, 560.0])
        .with_title(APP_NAME)
        .with_app_id("silero-audio-gate")
        .with_visible(!autostart);
    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        APP_NAME,
        options,
        Box::new(move |cc| Ok(Box::new(GateApp::new(cc, autostart)))),
    )
}
