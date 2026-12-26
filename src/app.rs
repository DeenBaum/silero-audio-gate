use eframe::egui;
use egui::{
    Align2, Color32, CornerRadius, Frame, Margin, RichText, Sense, Stroke, TextStyle, Vec2, pos2, vec2,
};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use crate::audio::{
    AudioEngine, DeviceInfo, EngineParams, enumerate_devices, preferred_input_index,
    preferred_output_index,
};
use crate::autostart;
use crate::config::{Settings, config_path, load_config, save_config};
use crate::model::{
    DENOISE_MODELS, DownloadEvent, DownloadPhase, denoise_model_info, ensure_dpdfnet_model,
    ensure_model, find_dpdfnet_model,
};
use crate::tray::{self, TrayCommand, TrayHandle};
use crate::virtual_mic::{self, VirtualMicHandle};

const BG: Color32 = Color32::from_rgb(15, 17, 21);
const CARD: Color32 = Color32::from_rgb(24, 27, 33);
const CARD_BORDER: Color32 = Color32::from_rgb(45, 50, 60);
const TEXT: Color32 = Color32::from_rgb(232, 235, 240);
const MUTED: Color32 = Color32::from_rgb(145, 152, 164);
const GREEN: Color32 = Color32::from_rgb(52, 199, 123);
const BLUE: Color32 = Color32::from_rgb(74, 144, 247);

pub struct GateApp {
    settings: Settings,
    inputs: Vec<DeviceInfo>,
    outputs: Vec<DeviceInfo>,
    selected_input: Option<usize>,
    selected_output: Option<usize>,
    model_path: Option<PathBuf>,
    active_download: Option<ActiveDownload>,
    engine: Option<AudioEngine>,
    status_message: String,
    error_message: Option<String>,
    show_error: bool,
    autostart_mode: bool,
    autostart_attempts: u32,
    next_autostart_try: Instant,
    autostart_enabled: bool,
    tray: Option<TrayHandle>,
    virtual_mic: Option<VirtualMicHandle>,
    virtual_mic_status: Option<String>,
    window_was_minimized: bool,
    level_smooth: f32,
    out_level_smooth: f32,
    prob_display: f32,
}

enum DenoiseDownloadAction {
    StartGate { silent: bool },
    EnableRunning,
}

enum DownloadTarget {
    SileroModel,
    DenoiseModel { action: DenoiseDownloadAction },
}

enum DownloadMessage {
    Progress(DownloadEvent),
    Finished(Result<PathBuf, String>),
}

struct ActiveDownload {
    target: DownloadTarget,
    rx: Receiver<DownloadMessage>,
    progress: Option<DownloadEvent>,
}

impl GateApp {
    pub fn new(cc: &eframe::CreationContext<'_>, autostart_mode: bool) -> Self {
        configure_style(&cc.egui_ctx);

        let mut settings = load_config();
        if autostart_mode {
            settings.gate_disabled = false;
        }
        let mut status_message = "Loading Silero VAD model ...".to_string();
        let (virtual_mic, virtual_mic_status) = match virtual_mic::ensure_loaded() {
            Ok(Some(handle)) => (
                Some(handle),
                Some("Linux virtual microphone active: VADGate -> VAD-Gate Mikrofon".to_string()),
            ),
            Ok(None) => (None, None),
            Err(err) => (
                None,
                Some(format!("Linux virtual microphone unavailable: {err}")),
            ),
        };
        let devices = enumerate_selected(&settings.input_device, &settings.output_device)
            .unwrap_or_default();

        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut on_progress = |event| {
                let _ = tx.send(DownloadMessage::Progress(event));
            };
            let result = ensure_model(None, &mut on_progress);
            let _ = tx.send(DownloadMessage::Finished(result));
        });
        let active_download = Some(ActiveDownload {
            target: DownloadTarget::SileroModel,
            rx,
            progress: None,
        });

        let tray = match tray::create_tray(settings.gate_disabled) {
            Ok(handle) => Some(handle),
            Err(err) => {
                status_message = format!("System tray unavailable: {err}");
                None
            }
        };
        if autostart_mode && tray.is_none() {
            cc.egui_ctx
                .send_viewport_cmd(egui::ViewportCommand::Visible(true));
        }

        let autostart_enabled = autostart::is_autostart_enabled();
        Self {
            selected_input: devices.selected_input,
            selected_output: devices.selected_output,
            settings,
            inputs: devices.inputs,
            outputs: devices.outputs,
            model_path: None,
            active_download,
            engine: None,
            status_message,
            error_message: None,
            show_error: false,
            autostart_mode,
            autostart_attempts: 0,
            next_autostart_try: Instant::now() + Duration::from_millis(100),
            autostart_enabled,
            tray,
            virtual_mic,
            virtual_mic_status,
            window_was_minimized: false,
            level_smooth: 0.0,
            out_level_smooth: 0.0,
            prob_display: 0.0,
        }
    }

    fn reload_devices(&mut self, use_saved: bool, initial: bool) {
        let wanted_in = if use_saved || initial {
            self.settings.input_device.clone()
        } else {
            self.selected_input
                .and_then(|idx| self.inputs.get(idx))
                .map(|d| d.name.clone())
                .unwrap_or_else(|| self.settings.input_device.clone())
        };
        let wanted_out = if use_saved || initial {
            self.settings.output_device.clone()
        } else {
            self.selected_output
                .and_then(|idx| self.outputs.get(idx))
                .map(|d| d.name.clone())
                .unwrap_or_else(|| self.settings.output_device.clone())
        };
        match enumerate_selected(&wanted_in, &wanted_out) {
            Ok(devices) => {
                self.inputs = devices.inputs;
                self.outputs = devices.outputs;
                self.selected_input = devices.selected_input;
                self.selected_output = devices.selected_output;
                if self.inputs.is_empty() || self.outputs.is_empty() {
                    self.status_message = "No matching audio devices found.".to_string();
                } else {
                    self.status_message = "Devices refreshed.".to_string();
                }
                if !(initial || use_saved) {
                    self.persist_settings();
                }
            }
            Err(err) => {
                self.inputs.clear();
                self.outputs.clear();
                self.selected_input = None;
                self.selected_output = None;
                self.show_error_dialog("Audio devices could not be queried.", err);
            }
        }
    }

    fn persist_settings(&mut self) {
        if let Some(idx) = self.selected_input
            && let Some(dev) = self.inputs.get(idx)
        {
            self.settings.input_device = dev.name.clone();
        }
        if let Some(idx) = self.selected_output
            && let Some(dev) = self.outputs.get(idx)
        {
            self.settings.output_device = dev.name.clone();
        }
        save_config(&self.settings);
    }

    fn toggle_gate(&mut self) {
        self.settings.gate_disabled = !self.settings.gate_disabled;
        if let Some(engine) = &self.engine {
            engine.set_gate_enabled(!self.settings.gate_disabled);
        }
        if let Some(tray) = &self.tray {
            tray.set_gate_disabled(self.settings.gate_disabled);
        }
        self.persist_settings();
    }

    fn toggle_noise_suppression(&mut self) {
        if self
            .active_download
            .as_ref()
            .is_some_and(|download| matches!(download.target, DownloadTarget::DenoiseModel { .. }))
        {
            return;
        }
        let enable = !self.settings.denoise_enabled;
        if !enable {
            self.settings.denoise_enabled = false;
            if let Some(engine) = &self.engine {
                engine.set_denoise_enabled(false);
            }
            self.persist_settings();
            return;
        }
        if self.engine.is_none() {
            self.settings.denoise_enabled = true;
            self.persist_settings();
            return;
        }
        let model_id = self.settings.denoise_model.clone();
        if denoise_model_info(&model_id).is_none() {
            self.report_problem(
                "Noise suppression model",
                format!("Unknown DPDFNet model: {model_id}"),
                false,
            );
            return;
        }
        self.settings.denoise_enabled = true;
        self.persist_settings();
        if let Some(path) = find_dpdfnet_model(&model_id) {
            if let Some(engine) = &self.engine {
                engine.set_denoise_model_path(Some(path));
                engine.set_denoise_enabled(true);
            }
        } else {
            self.spawn_denoise_download(&model_id, DenoiseDownloadAction::EnableRunning);
        }
    }

    fn show_error_dialog(&mut self, status_message: impl Into<String>, message: String) {
        self.status_message = status_message.into();
        self.error_message = Some(message);
        self.show_error = true;
    }

    fn report_problem(&mut self, title: &str, message: String, silent: bool) {
        if silent {
            self.status_message = format!("{title}: {}", message.replace('\n', " "));
        } else {
            self.show_error_dialog(title, message);
        }
    }

    fn reset_meters(&mut self) {
        self.level_smooth = 0.0;
        self.out_level_smooth = 0.0;
        self.prob_display = 0.0;
    }

    fn start_gate(&mut self, silent: bool) -> bool {
        self.start_gate_with_denoise(silent, None)
    }

    fn spawn_denoise_download(&mut self, model_id: &str, action: DenoiseDownloadAction) {
        let label = denoise_model_info(model_id)
            .map(|info| info.label.to_string())
            .unwrap_or_else(|| model_id.to_string());
        self.status_message = format!("Preparing noise suppression model {label} ...");
        let model_id_owned = model_id.to_string();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut on_progress = |event| {
                let _ = tx.send(DownloadMessage::Progress(event));
            };
            let result = ensure_dpdfnet_model(&model_id_owned, &mut on_progress);
            let _ = tx.send(DownloadMessage::Finished(result));
        });
        self.active_download = Some(ActiveDownload {
            target: DownloadTarget::DenoiseModel { action },
            rx,
            progress: None,
        });
    }

    fn start_gate_with_denoise(&mut self, silent: bool, preloaded_denoise: Option<PathBuf>) -> bool {
        if self.engine.is_some() {
            return true;
        }
        if self
            .active_download
            .as_ref()
            .is_some_and(|download| matches!(download.target, DownloadTarget::DenoiseModel { .. }))
        {
            return false;
        }
        let Some(model_path) = self.model_path.clone() else {
            self.report_problem(
                "Model missing",
                "The Silero VAD model is not available.".to_string(),
                silent,
            );
            return false;
        };
        if self.inputs.is_empty() || self.outputs.is_empty() {
            self.report_problem(
                "No audio devices",
                "No matching input/output audio devices were found.".to_string(),
                silent,
            );
            return false;
        }
        let selected_devices = self
            .selected_input
            .and_then(|idx| self.inputs.get(idx))
            .zip(self.selected_output.and_then(|idx| self.outputs.get(idx)))
            .map(|(input, output)| (input.clone(), output.clone()));
        let Some((in_dev, out_dev)) = selected_devices else {
            self.report_problem(
                "Selection missing",
                "Please select an input and an output.".to_string(),
                silent,
            );
            return false;
        };

        let denoise_path = if self.settings.denoise_enabled {
            let model_id = self.settings.denoise_model.clone();
            if let Some(info) = denoise_model_info(&model_id) {
                self.status_message = format!(
                    "Preparing noise suppression model {} ...",
                    info.label
                );
            } else {
                self.report_problem(
                    "Noise suppression model",
                    format!("Unknown DPDFNet model: {model_id}"),
                    silent,
                );
                return false;
            }
            if let Some(path) = preloaded_denoise {
                Some(path)
            } else if let Some(path) = find_dpdfnet_model(&model_id) {
                Some(path)
            } else {
                self.spawn_denoise_download(
                    &model_id,
                    DenoiseDownloadAction::StartGate { silent },
                );
                return false;
            }
        } else {
            // Preload the model if it is already available so runtime toggling is instant.
            find_dpdfnet_model(&self.settings.denoise_model)
        };

        self.status_message = "Starting audio processing ...".to_string();
        let params = EngineParams {
            model_path,
            input_device: in_dev.device.clone(),
            output_device: out_dev.device.clone(),
            threshold: self.settings.threshold,
            pre_roll_ms: self.settings.pre_roll_ms,
            hangover_ms: self.settings.hangover_ms,
            gate_enabled: !self.settings.gate_disabled,
            denoise_enabled: self.settings.denoise_enabled,
            denoise_model_path: denoise_path,
        };
        match AudioEngine::start(params) {
            Ok(engine) => {
                let mut route = if engine.sr_in == engine.sr_out {
                    format!(
                        "{} Hz, {} -> {} channels",
                        engine.sr_in, engine.in_ch, engine.out_ch
                    )
                } else {
                    format!(
                        "{} Hz, {} channels -> {} Hz, {} channels (resampling)",
                        engine.sr_in, engine.in_ch, engine.sr_out, engine.out_ch
                    )
                };
                if self.settings.denoise_enabled
                    && let Some(info) = denoise_model_info(&self.settings.denoise_model)
                {
                    route.push_str(&format!(", noise suppression: {}", info.label));
                }
                self.status_message =
                    format!("Running: {}  ->  {}  ({})", in_dev.name, out_dev.name, route);
                self.engine = Some(engine);
                self.reset_meters();
                self.persist_settings();
                true
            }
            Err(err) => {
                self.report_problem("Failed to start", err, silent);
                false
            }
        }
    }

    fn stop_gate(&mut self, show_error: bool, error_message: Option<String>) {
        self.engine.take();
        self.reset_meters();
        if show_error {
            self.show_error_dialog(
                "Stopped due to an audio error.",
                error_message.unwrap_or_else(|| "Unknown error".to_string()),
            );
        } else {
            self.status_message = "Stopped.".to_string();
        }
    }

    fn saved_devices_available(&self) -> bool {
        matches_saved_device(
            self.selected_input,
            &self.inputs,
            &self.settings.input_device,
        ) && matches_saved_device(
            self.selected_output,
            &self.outputs,
            &self.settings.output_device,
        )
    }

    fn poll_engine(&mut self) {
        let Some(status) = self.engine.as_ref().map(|e| e.status.clone()) else {
            self.reset_meters();
            return;
        };
        let prob = status.prob().clamp(0.0, 1.0);
        self.prob_display = prob;
        let rms = status.rms();
        let level_db = if rms > 1e-9 {
            20.0 * rms.log10()
        } else {
            -90.0
        };
        let level_norm = ((level_db + 60.0) / 60.0).clamp(0.0, 1.0);
        self.level_smooth = level_norm.max(self.level_smooth * 0.80);
        let out_rms = status.out_rms();
        let out_level_db = if out_rms > 1e-9 {
            20.0 * out_rms.log10()
        } else {
            -90.0
        };
        let out_level_norm = ((out_level_db + 60.0) / 60.0).clamp(0.0, 1.0);
        self.out_level_smooth = out_level_norm.max(self.out_level_smooth * 0.80);
        if let Some(err) = status.take_error() {
            self.stop_gate(true, Some(err));
        }
    }

    fn poll_downloads(&mut self) {
        let finished = {
            let Some(download) = self.active_download.as_mut() else {
                return;
            };
            let mut finished = None;
            loop {
                match download.rx.try_recv() {
                    Ok(DownloadMessage::Progress(event)) => {
                        download.progress = Some(event);
                    }
                    Ok(DownloadMessage::Finished(result)) => {
                        finished = Some(result);
                        break;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        finished = Some(Err(
                            "The download thread terminated unexpectedly.".to_string()
                        ));
                        break;
                    }
                }
            }
            finished
        };
        let Some(result) = finished else {
            return;
        };
        let Some(active) = self.active_download.take() else {
            return;
        };
        match active.target {
            DownloadTarget::SileroModel => match result {
                Ok(path) => {
                    self.model_path = Some(path);
                    if !self.autostart_mode {
                        self.status_message = "Ready.".to_string();
                    }
                }
                Err(err) => {
                    self.model_path = None;
                    self.show_error_dialog("Silero VAD model is not available.", err);
                }
            },
            DownloadTarget::DenoiseModel { action } => match result {
                Ok(path) => match action {
                    DenoiseDownloadAction::StartGate { silent } => {
                        self.start_gate_with_denoise(silent, Some(path));
                    }
                    DenoiseDownloadAction::EnableRunning => {
                        if let Some(engine) = &self.engine {
                            engine.set_denoise_model_path(Some(path));
                            engine.set_denoise_enabled(true);
                        }
                    }
                },
                Err(err) => match action {
                    DenoiseDownloadAction::StartGate { silent } => {
                        self.report_problem("Noise suppression model", err, silent);
                    }
                    DenoiseDownloadAction::EnableRunning => {
                        self.settings.denoise_enabled = false;
                        self.persist_settings();
                        self.report_problem("Noise suppression model", err, false);
                    }
                },
            },
        }
    }

    fn poll_tray(&mut self, ctx: &egui::Context) {
        for command in tray::poll_tray_commands() {
            match command {
                TrayCommand::Show => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                TrayCommand::ToggleGate => self.toggle_gate(),
                TrayCommand::Quit => {
                    self.persist_settings();
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
    }

    fn handle_minimize_to_tray(&mut self, ctx: &egui::Context) {
        let minimized = ctx.input(|input| input.viewport().minimized.unwrap_or(false));
        if minimized
            && !self.window_was_minimized
            && self.tray.is_some()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }
        self.window_was_minimized = minimized;
    }

    fn schedule_autostart_retry(&mut self, ctx: &egui::Context) {
        self.autostart_attempts += 1;
        self.next_autostart_try = Instant::now() + Duration::from_secs(2);
        if self.autostart_attempts >= 5 && self.tray.is_none() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        }
    }

    fn poll_autostart(&mut self, ctx: &egui::Context) {
        if !self.autostart_mode
            || self.engine.is_some()
            || self.autostart_attempts >= 5
            || self.active_download.is_some()
        {
            return;
        }
        if self.model_path.is_none() || Instant::now() < self.next_autostart_try {
            return;
        }
        self.settings.gate_disabled = false;
        if !self.saved_devices_available() {
            self.status_message = "Autostart: waiting for the saved audio devices ...".to_string();
            self.schedule_autostart_retry(ctx);
            if self.autostart_attempts >= 5 {
                self.status_message =
                    "Autostart: saved input or output device was not found.".to_string();
            }
            return;
        }
        if self.start_gate(true) {
            self.autostart_attempts = 0;
        } else {
            self.schedule_autostart_retry(ctx);
        }
    }

    fn draw_audio_devices_card(
        &mut self,
        ui: &mut egui::Ui,
        running: bool,
        actions: &mut UiActions,
    ) {
        card(ui, "Audio devices", |ui| {
            ui.add_enabled_ui(!running, |ui| {
                egui::Grid::new("devices_grid")
                    .num_columns(3)
                    .spacing([12.0, 20.0])
                    .show(ui, |ui| {
                        ui.label(RichText::new("Input (recording source)").color(TEXT));
                        if device_combo(
                            ui,
                            "input_device",
                            &self.inputs,
                            &mut self.selected_input,
                            "No input device",
                        ) {
                            actions.changed = true;
                        }
                        if ui.button("Refresh").clicked() {
                            actions.refresh_requested = true;
                        }
                        ui.end_row();

                        ui.label(RichText::new("Output (for other programs)").color(TEXT));
                        if device_combo(
                            ui,
                            "output_device",
                            &self.outputs,
                            &mut self.selected_output,
                            "No output device",
                        ) {
                            actions.changed = true;
                        }
                        ui.label("");
                        ui.end_row();
                    });
            });
            if let Some(idx) = self.selected_output
                && let Some(dev) = self.outputs.get(idx)
            {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(output_hint(&dev.name))
                        .size(12.5)
                        .color(MUTED),
                );
            }
            if let Some(status) = &self.virtual_mic_status {
                ui.add_space(4.0);
                ui.label(RichText::new(status).size(12.0).color(MUTED));
            }
        });
    }

    fn apply_autostart_setting(&mut self, requested: bool, autostart_enabled: &mut bool) {
        match autostart::set_autostart_enabled(requested) {
            Ok(()) => {
                self.status_message = if requested {
                    "Autostart enabled: on next login the program starts in the notification area and activates the gate automatically.".to_string()
                } else {
                    "Autostart disabled.".to_string()
                };
            }
            Err(err) => {
                *autostart_enabled = autostart::is_autostart_enabled();
                self.show_error_dialog("Autostart could not be changed.", err);
            }
        }
    }

    fn draw_vad_settings_card(
        &mut self,
        ui: &mut egui::Ui,
        running: bool,
        actions: &mut UiActions,
    ) {
        let mut threshold = self.settings.threshold;
        let mut pre_roll = self.settings.pre_roll_ms;
        let mut hangover = self.settings.hangover_ms;
        let mut denoise_model = self.settings.denoise_model.clone();
        let mut settings_changed = false;

        collapsible_card(ui, "VAD settings", "vad_settings_card", false, |ui| {
            ui.add_enabled_ui(!running, |ui| {
                draw_vad_grid(
                    ui,
                    &mut threshold,
                    &mut pre_roll,
                    &mut hangover,
                    &mut settings_changed,
                );
                ui.add_space(6.0);
                draw_denoise_model_row(ui, &mut denoise_model, &mut settings_changed);
            });

            if settings_changed {
                self.settings.threshold = threshold.clamp(0.01, 0.99);
                self.settings.pre_roll_ms = pre_roll.min(2000);
                self.settings.hangover_ms = hangover.min(2000);
                self.settings.denoise_model = denoise_model;
                actions.changed = true;
            }
        });
    }

    fn draw_live_monitor_card(&mut self, ui: &mut egui::Ui) {
        let mut threshold = self.settings.threshold;
        let mut threshold_changed = false;
        card(ui, "Live monitor", |ui| {
            let speech_active = self
                .engine
                .as_ref()
                .is_some_and(|engine| engine.status.speech_active());
            ui.label(
                RichText::new(format!(
                    "Speech probability  (threshold {:.2})",
                    threshold
                ))
                .size(13.0)
                .color(MUTED),
            );
            if threshold_meter(
                ui,
                self.prob_display,
                if speech_active { GREEN } else { BLUE },
                &mut threshold,
            ) {
                threshold_changed = true;
            }
            ui.add_space(10.0);
            ui.label(RichText::new("Input level").size(13.0).color(MUTED));
            meter(ui, self.level_smooth, BLUE);
            ui.add_space(10.0);
            ui.label(RichText::new("Output level").size(13.0).color(MUTED));
            meter(ui, self.out_level_smooth, GREEN);
        });
        if threshold_changed {
            self.settings.threshold = threshold.clamp(0.01, 0.99);
            if let Some(engine) = &self.engine {
                engine.set_threshold(self.settings.threshold);
            }
            self.persist_settings();
        }
    }

    fn draw_top_toggles(&mut self, ui: &mut egui::Ui, running: bool, actions: &mut UiActions) {
        ui.horizontal(|ui| {
            let start_text = if running { "Stop" } else { "Start" };
            let start_fill = if running {
                Color32::from_rgb(120, 44, 44)
            } else {
                Color32::from_rgb(38, 112, 78)
            };
            if ui
                .add_sized(
                    [120.0, 38.0],
                    egui::Button::new(RichText::new(start_text).size(16.0).strong())
                        .fill(start_fill),
                )
                .clicked()
            {
                actions.start_stop_requested = true;
            }
            let voice_on = !self.settings.gate_disabled;
            let voice_text = format!("Voice Detection: {}", if voice_on { "ON" } else { "OFF" });
            if ui
                .add_sized(
                    [190.0, 38.0],
                    egui::Button::new(RichText::new(voice_text).size(14.0).strong())
                        .selected(voice_on),
                )
                .clicked()
            {
                actions.toggle_gate_requested = true;
            }
            let noise_on = self.settings.denoise_enabled;
            let noise_text = format!(
                "Noise Suppression: {}",
                if noise_on { "ON" } else { "OFF" }
            );
            if ui
                .add_sized(
                    [210.0, 38.0],
                    egui::Button::new(RichText::new(noise_text).size(14.0).strong())
                        .selected(noise_on),
                )
                .clicked()
            {
                actions.toggle_noise_requested = true;
            }
            let mut autostart_enabled = self.autostart_enabled;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let response = ui
                    .checkbox(&mut autostart_enabled, "Autostart")
                    .on_hover_text(
                        "Start automatically when the PC starts (in the notification area; the gate is activated automatically)",
                    );
                if response.changed() {
                    self.apply_autostart_setting(autostart_enabled, &mut autostart_enabled);
                }
            });
            self.autostart_enabled = autostart_enabled;
        });
    }

    fn draw_ui(&mut self, ui: &mut egui::Ui) {
        let running = self.engine.is_some();
        let mut actions = UiActions::default();

        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(BG)
                    .inner_margin(Margin::symmetric(22, 18)),
            )
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .content_margin(egui::Margin {
                        left: 0,
                        right: 16,
                        top: 0,
                        bottom: 0,
                    })
                    .show(ui, |ui| {
                    self.draw_top_toggles(ui, running, &mut actions);
                    ui.add_space(12.0);

                    self.draw_audio_devices_card(ui, running, &mut actions);
                    self.draw_live_monitor_card(ui);
                    self.draw_vad_settings_card(ui, running, &mut actions);

                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(&self.status_message)
                            .size(13.0)
                            .color(MUTED),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!("Settings: {}", config_path().display()))
                            .size(11.5)
                            .color(Color32::from_rgb(105, 112, 124)),
                    );
                });
            });

        if actions.refresh_requested {
            self.reload_devices(false, false);
        }
        if actions.changed {
            self.persist_settings();
        }
        if actions.toggle_gate_requested {
            self.toggle_gate();
        }
        if actions.toggle_noise_requested {
            self.toggle_noise_suppression();
        }
        if actions.start_stop_requested {
            if self.engine.is_some() {
                self.stop_gate(false, None);
            } else {
                self.start_gate(false);
            }
        }
    }

    fn draw_download_dialog(&self, ctx: &egui::Context) {
        let Some(event) = self
            .active_download
            .as_ref()
            .and_then(|download| download.progress.as_ref())
        else {
            return;
        };
        egui::Window::new("Downloading model")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.set_min_width(460.0);
                ui.label(RichText::new(&event.label).size(15.0).strong().color(TEXT));
                ui.add_space(8.0);
                let phase_text = match event.phase {
                    DownloadPhase::Connecting => "Connecting to server ...".to_string(),
                    DownloadPhase::Downloading => "Downloading ...".to_string(),
                    DownloadPhase::Verifying => "Verifying file ...".to_string(),
                    DownloadPhase::Retrying => "Download failed, retrying ...".to_string(),
                };
                ui.label(RichText::new(phase_text).size(13.0).color(MUTED));
                ui.add_space(6.0);
                let fraction = match event.total {
                    Some(total) if total > 0 => {
                        (event.downloaded as f32 / total as f32).clamp(0.0, 1.0)
                    }
                    _ => 0.0,
                };
                let text = match event.total {
                    Some(total) => format!(
                        "{} / {}",
                        format_bytes(event.downloaded),
                        format_bytes(total)
                    ),
                    None => format!("{} downloaded", format_bytes(event.downloaded)),
                };
                ui.add(
                    egui::ProgressBar::new(fraction)
                        .desired_width(440.0)
                        .fill(BLUE)
                        .text(text)
                        .animate(event.total.is_none() || fraction < 1.0),
                );
                if event.max_attempts > 1 {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(format!(
                            "Attempt {} of {}",
                            event.attempt, event.max_attempts
                        ))
                        .size(12.0)
                        .color(MUTED),
                    );
                }
                if let Some(detail) = &event.detail {
                    ui.add_space(4.0);
                    ui.label(RichText::new(detail).size(12.0).color(MUTED));
                }
            });
    }

    fn draw_error_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_error {
            return;
        }
        let mut close = false;
        let message = self
            .error_message
            .clone()
            .unwrap_or_else(|| "Unknown error".to_string());
        egui::Window::new("Error")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.set_min_width(480.0);
                ui.label(RichText::new(message).color(TEXT));
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button("Close").clicked() {
                        close = true;
                    }
                });
            });
        if close {
            self.show_error = false;
            self.error_message = None;
        }
    }
}

impl eframe::App for GateApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_downloads();
        self.poll_tray(ctx);
        self.handle_minimize_to_tray(ctx);
        self.poll_engine();
        self.poll_autostart(ctx);
        ctx.request_repaint_after(Duration::from_millis(50));
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw_ui(ui);
        let ctx = ui.ctx().clone();
        self.draw_download_dialog(&ctx);
        self.draw_error_dialog(&ctx);
    }
}

impl Drop for GateApp {
    fn drop(&mut self) {
        self.persist_settings();
        self.engine.take();
        self.virtual_mic.take();
        self.tray.take();
    }
}

fn configure_style(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = CARD;
    visuals.extreme_bg_color = Color32::from_rgb(17, 19, 24);
    visuals.faint_bg_color = Color32::from_rgb(30, 34, 41);
    visuals.widgets.noninteractive.bg_fill = CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, CARD_BORDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(38, 43, 52);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(55, 61, 73));
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(50, 57, 69);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(84, 94, 112));
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.active.bg_fill = Color32::from_rgb(60, 68, 82);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, BLUE);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.selection.bg_fill = Color32::from_rgb(42, 92, 74);
    visuals.selection.stroke = Stroke::new(1.0, TEXT);
    visuals.window_corner_radius = CornerRadius::same(10);
    ctx.set_visuals(visuals);
    ctx.global_style_mut(|style| {
        style.spacing.item_spacing = vec2(10.0, 8.0);
        style.spacing.button_padding = vec2(14.0, 8.0);
        style.text_styles.insert(
            TextStyle::Heading,
            egui::FontId::proportional(22.0),
        );
    });
}

fn card(ui: &mut egui::Ui, title: &str, add_contents: impl FnOnce(&mut egui::Ui)) {
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, CARD_BORDER))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(16, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(title)
                    .size(14.0)
                    .strong()
                    .color(Color32::from_rgb(196, 203, 214)),
            );
            ui.add_space(8.0);
            add_contents(ui);
        });
    ui.add_space(12.0);
}

fn collapsible_card(
    ui: &mut egui::Ui,
    title: &str,
    id_salt: &str,
    default_open: bool,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, CARD_BORDER))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(16, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::CollapsingHeader::new(
                RichText::new(title)
                    .size(14.0)
                    .strong()
                    .color(Color32::from_rgb(196, 203, 214)),
            )
            .id_salt(id_salt)
            .default_open(default_open)
            .show(ui, |ui| {
                ui.add_space(4.0);
                add_contents(ui);
            });
        });
    ui.add_space(12.0);
}

fn paint_meter(
    painter: &egui::Painter,
    rect: egui::Rect,
    value: f32,
    color: Color32,
) {
    painter.rect_filled(rect, CornerRadius::same(8), Color32::from_rgb(35, 39, 47));
    let value = value.clamp(0.0, 1.0);
    let fill_width = rect.width() * value;
    if fill_width > 0.5 {
        let fill_rect =
            egui::Rect::from_min_size(rect.min, Vec2::new(fill_width, rect.height()));
        painter.rect_filled(fill_rect, CornerRadius::same(8), color);
    }
}

fn meter(ui: &mut egui::Ui, value: f32, color: Color32) {
    let desired = Vec2::new(ui.available_width(), 16.0);
    let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
    paint_meter(&ui.painter_at(rect), rect, value, color);
}

fn threshold_meter(
    ui: &mut egui::Ui,
    value: f32,
    color: Color32,
    threshold: &mut f32,
) -> bool {
    let desired = Vec2::new(ui.available_width(), 16.0);
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    paint_meter(&painter, rect, value, color);

    let marker_x = rect.left() + rect.width() * threshold.clamp(0.0, 1.0);
    let near_marker = response
        .hover_pos()
        .is_some_and(|pos| (pos.x - marker_x).abs() <= 10.0);
    let active = near_marker || response.dragged();
    if active {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    painter.line_segment(
        [pos2(marker_x, rect.top()), pos2(marker_x, rect.bottom())],
        Stroke::new(if active { 2.5 } else { 1.5 }, Color32::from_rgb(225, 230, 238)),
    );

    let mut changed = false;
    if response.dragged() || (response.clicked() && near_marker) {
        if let Some(pos) = response.interact_pointer_pos() {
            let fraction = ((pos.x - rect.left()) / rect.width()).clamp(0.01, 0.99);
            let new_threshold = ((fraction * 100.0).round() / 100.0).clamp(0.01, 0.99);
            if (new_threshold - *threshold).abs() > 1e-6 {
                *threshold = new_threshold;
                changed = true;
            }
        }
    }
    if near_marker {
        let _ = response.on_hover_text("Drag to change speech threshold");
    }
    changed
}

#[derive(Default)]
struct UiActions {
    changed: bool,
    refresh_requested: bool,
    start_stop_requested: bool,
    toggle_gate_requested: bool,
    toggle_noise_requested: bool,
}

#[derive(Default)]
struct DeviceSnapshot {
    inputs: Vec<DeviceInfo>,
    outputs: Vec<DeviceInfo>,
    selected_input: Option<usize>,
    selected_output: Option<usize>,
}

fn enumerate_selected(wanted_in: &str, wanted_out: &str) -> Result<DeviceSnapshot, String> {
    let (inputs, outputs) = enumerate_devices()?;
    Ok(DeviceSnapshot {
        selected_input: select_device_index(&inputs, wanted_in, true),
        selected_output: select_device_index(&outputs, wanted_out, false),
        inputs,
        outputs,
    })
}

fn matches_saved_device(
    selected: Option<usize>,
    devices: &[DeviceInfo],
    saved_name: &str,
) -> bool {
    saved_name.is_empty()
        || selected
            .and_then(|idx| devices.get(idx))
            .is_some_and(|device| device.name == saved_name)
}

fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    let value = bytes as f64;
    if value >= MB {
        format!("{:.1} MB", value / MB)
    } else if value >= KB {
        format!("{:.0} KB", value / KB)
    } else {
        format!("{bytes} B")
    }
}

fn device_combo(
    ui: &mut egui::Ui,
    id_salt: &str,
    devices: &[DeviceInfo],
    selected: &mut Option<usize>,
    empty_label: &str,
) -> bool {
    let selected_label = selected
        .and_then(|idx| devices.get(idx))
        .map(|dev| dev.label.clone())
        .unwrap_or_else(|| empty_label.to_string());
    let mut changed = false;
    egui::ComboBox::from_id_salt(id_salt)
        .width(ui.available_width() - 150.0)
        .selected_text(selected_label)
        .show_ui(ui, |ui| {
            for (idx, dev) in devices.iter().enumerate() {
                if ui
                    .selectable_value(selected, Some(idx), &dev.label)
                    .changed()
                {
                    changed = true;
                }
            }
        });
    changed
}

fn draw_vad_grid(
    ui: &mut egui::Ui,
    threshold: &mut f32,
    pre_roll: &mut u32,
    hangover: &mut u32,
    settings_changed: &mut bool,
) {
    egui::Grid::new("vad_grid")
        .num_columns(3)
        .spacing([14.0, 10.0])
        .show(ui, |ui| {
            ui.label("Speech threshold");
            let slider = egui::Slider::new(threshold, 0.01..=0.99).fixed_decimals(2);
            if ui.add(slider).changed() {
                *settings_changed = true;
            }
            ui.label(format!("{:.2}", *threshold));
            ui.end_row();

            ui.label("Pre-roll max. (ms)");
            if ui
                .add(
                    egui::Slider::new(pre_roll, 0..=2000)
                        .step_by(10.0)
                        .suffix(" ms"),
                )
                .changed()
            {
                *settings_changed = true;
            }
            ui.label("");
            ui.end_row();

            ui.label("Hangover (ms)");
            if ui
                .add(
                    egui::Slider::new(hangover, 0..=2000)
                        .step_by(10.0)
                        .suffix(" ms"),
                )
                .changed()
            {
                *settings_changed = true;
            }
            ui.label("");
            ui.end_row();
        });
}

fn draw_denoise_model_row(
    ui: &mut egui::Ui,
    denoise_model: &mut String,
    settings_changed: &mut bool,
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Noise model").color(MUTED));
        let selected_label = denoise_model_info(denoise_model)
            .map(|m| m.label.to_string())
            .unwrap_or_else(|| denoise_model.clone());
        egui::ComboBox::from_id_salt("denoise_model")
            .width(280.0)
            .selected_text(selected_label)
            .show_ui(ui, |ui| {
                for info in DENOISE_MODELS {
                    if ui
                        .selectable_value(denoise_model, info.id.to_string(), info.label)
                        .changed()
                    {
                        *settings_changed = true;
                    }
                }
            });
        ui.label(
            RichText::new("(downloaded automatically if missing)")
                .size(12.0)
                .color(MUTED),
        );
    });
}

fn select_device_index(
    devices: &[DeviceInfo],
    wanted_name: &str,
    is_input: bool,
) -> Option<usize> {
    if !wanted_name.is_empty()
        && let Some(idx) = devices.iter().position(|d| d.name == wanted_name)
    {
        return Some(idx);
    }
    if is_input {
        preferred_input_index(devices)
    } else {
        preferred_output_index(devices)
    }
}

fn output_hint(name: &str) -> &'static str {
    let lower = name.to_lowercase();
    if lower.contains("vadgate") {
        "Other programs should select 'VAD-Gate Mikrofon' as the microphone/input."
    } else if lower.contains("cable input") {
        "Other programs should select 'CABLE Output (VB-Audio Virtual Cable)' as the microphone/input."
    } else if lower.contains("unitra speaker") {
        "Other programs should select 'Unitra Microphone' as the microphone/input (open-source UnitraMic driver, Microsoft-signed)."
    } else if lower.contains("voicemeeter") || lower.contains("voiceemeter") {
        "Voicemeeter must be running and must route this input to a bus. Other programs should then select 'Voicemeeter Out …' as the microphone."
    } else {
        "Note: This output is not a virtual microphone. To let other programs use the signal as an input, install a virtual audio cable (e.g. VB-CABLE) and select its 'CABLE Input' as the output."
    }
}
