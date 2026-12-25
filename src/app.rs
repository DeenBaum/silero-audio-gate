use eframe::egui;
use egui::{
    Align2, Color32, CornerRadius, Frame, Margin, RichText, Sense, Stroke, TextStyle, Vec2, pos2, vec2,
};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use crate::audio::{
    AudioEngine, DeviceInfo, EngineParams, enumerate_devices, preferred_input_index,
    preferred_output_index,
};
use crate::autostart;
use crate::config::{APP_NAME, Settings, config_path, load_config, save_config};
use crate::model::{
    DENOISE_MODELS, denoise_model_info, ensure_dpdfnet_model, ensure_model,
};
use crate::tray::{self, TrayCommand, TrayHandle};

const BG: Color32 = Color32::from_rgb(15, 17, 21);
const CARD: Color32 = Color32::from_rgb(24, 27, 33);
const CARD_BORDER: Color32 = Color32::from_rgb(45, 50, 60);
const TEXT: Color32 = Color32::from_rgb(232, 235, 240);
const MUTED: Color32 = Color32::from_rgb(145, 152, 164);
const GREEN: Color32 = Color32::from_rgb(52, 199, 123);
const BLUE: Color32 = Color32::from_rgb(74, 144, 247);
const GRAY: Color32 = Color32::from_rgb(118, 125, 136);
const RED: Color32 = Color32::from_rgb(224, 82, 82);

pub struct GateApp {
    settings: Settings,
    inputs: Vec<DeviceInfo>,
    outputs: Vec<DeviceInfo>,
    selected_input: Option<usize>,
    selected_output: Option<usize>,
    model_path: Option<PathBuf>,
    model_rx: Option<Receiver<Result<PathBuf, String>>>,
    engine: Option<AudioEngine>,
    status_message: String,
    error_message: Option<String>,
    show_error: bool,
    autostart_mode: bool,
    autostart_attempts: u32,
    next_autostart_try: Instant,
    autostart_enabled: bool,
    tray: Option<TrayHandle>,
    level_smooth: f32,
    prob_display: f32,
}

impl GateApp {
    pub fn new(cc: &eframe::CreationContext<'_>, autostart_mode: bool) -> Self {
        configure_style(&cc.egui_ctx);

        let mut settings = load_config();
        if autostart_mode {
            settings.gate_disabled = false;
        }
        let mut inputs = Vec::new();
        let mut outputs = Vec::new();
        let mut status_message = "Loading Silero VAD model ...".to_string();
        let (selected_input, selected_output) = reload_device_lists(
            &mut inputs,
            &mut outputs,
            &settings,
            true,
        );
        if let Err(err) = &selected_input {
            let _ = err;
        }

        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let result = ensure_model(None);
            let _ = tx.send(result);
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
            selected_input: selected_input.ok().flatten(),
            selected_output: selected_output.ok().flatten(),
            settings,
            inputs,
            outputs,
            model_path: None,
            model_rx: Some(rx),
            engine: None,
            status_message,
            error_message: None,
            show_error: false,
            autostart_mode,
            autostart_attempts: 0,
            next_autostart_try: Instant::now() + Duration::from_millis(100),
            autostart_enabled,
            tray,
            level_smooth: 0.0,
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
        let mut inputs = Vec::new();
        let mut outputs = Vec::new();
        match enumerate_devices() {
            Ok((new_inputs, new_outputs)) => {
                inputs = new_inputs;
                outputs = new_outputs;
                self.selected_input = select_device_index(&inputs, &wanted_in, true);
                self.selected_output = select_device_index(&outputs, &wanted_out, false);
                self.inputs = inputs;
                self.outputs = outputs;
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
                self.status_message = "Audio devices could not be queried.".to_string();
                self.error_message = Some(err);
                self.show_error = true;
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

    fn report_problem(&mut self, title: &str, message: String, silent: bool) {
        if silent {
            self.status_message = format!("{title}: {}", message.replace('\n', " "));
        } else {
            self.status_message = title.to_string();
            self.error_message = Some(message);
            self.show_error = true;
        }
    }

    fn start_gate(&mut self, silent: bool) -> bool {
        if self.engine.is_some() {
            return true;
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
        let Some(in_idx) = self.selected_input else {
            self.report_problem(
                "Selection missing",
                "Please select an input and an output.".to_string(),
                silent,
            );
            return false;
        };
        let Some(out_idx) = self.selected_output else {
            self.report_problem(
                "Selection missing",
                "Please select an input and an output.".to_string(),
                silent,
            );
            return false;
        };
        let Some(in_dev) = self.inputs.get(in_idx).cloned() else {
            self.report_problem(
                "Selection missing",
                "Please select an input and an output.".to_string(),
                silent,
            );
            return false;
        };
        let Some(out_dev) = self.outputs.get(out_idx).cloned() else {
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
            }
            match ensure_dpdfnet_model::<fn(&str)>(&model_id, None) {
                Ok(path) => Some(path),
                Err(err) => {
                    self.report_problem("Noise suppression model", err, silent);
                    return false;
                }
            }
        } else {
            None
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
            denoise_model_path: denoise_path,
        };
        match AudioEngine::start(params) {
            Ok(engine) => {
                let route = if engine.sr_in == engine.sr_out {
                    format!(
                        "{} Hz, {} → {} channels",
                        engine.sr_in, engine.in_ch, engine.out_ch
                    )
                } else {
                    format!(
                        "{} Hz, {} channels → {} Hz, {} channels (resampling)",
                        engine.sr_in, engine.in_ch, engine.sr_out, engine.out_ch
                    )
                };
                let mut route = route;
                if self.settings.denoise_enabled {
                    if let Some(info) = denoise_model_info(&self.settings.denoise_model) {
                        route.push_str(&format!(", noise suppression: {}", info.label));
                    }
                }
                self.status_message =
                    format!("Running: {}  →  {}  ({})", in_dev.name, out_dev.name, route);
                self.engine = Some(engine);
                self.level_smooth = 0.0;
                self.prob_display = 0.0;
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
        self.level_smooth = 0.0;
        self.prob_display = 0.0;
        if show_error {
            self.status_message = "Stopped due to an audio error.".to_string();
            self.error_message = Some(error_message.unwrap_or_else(|| "Unknown error".to_string()));
            self.show_error = true;
        } else {
            self.status_message = "Stopped.".to_string();
        }
    }

    fn saved_devices_available(&self) -> bool {
        if !self.settings.input_device.is_empty() {
            let selected_name = self
                .selected_input
                .and_then(|idx| self.inputs.get(idx))
                .map(|d| d.name.as_str());
            if selected_name != Some(self.settings.input_device.as_str()) {
                return false;
            }
        }
        if !self.settings.output_device.is_empty() {
            let selected_name = self
                .selected_output
                .and_then(|idx| self.outputs.get(idx))
                .map(|d| d.name.as_str());
            if selected_name != Some(self.settings.output_device.as_str()) {
                return false;
            }
        }
        true
    }

    fn poll_engine(&mut self) {
        let Some(status) = self.engine.as_ref().map(|e| e.status.clone()) else {
            self.prob_display = 0.0;
            self.level_smooth = 0.0;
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
        if let Some(err) = status.take_error() {
            self.stop_gate(true, Some(err));
        }
    }

    fn poll_model(&mut self) {
        let result = self
            .model_rx
            .as_ref()
            .and_then(|rx| rx.try_recv().ok());
        if let Some(result) = result {
            self.model_rx = None;
            match result {
                Ok(path) => {
                    self.model_path = Some(path);
                    if !self.autostart_mode {
                        self.status_message = "Ready.".to_string();
                    }
                }
                Err(err) => {
                    self.model_path = None;
                    self.status_message = "Silero VAD model is not available.".to_string();
                    self.error_message = Some(err);
                    self.show_error = true;
                }
            }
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

    fn poll_autostart(&mut self, ctx: &egui::Context) {
        if !self.autostart_mode || self.engine.is_some() || self.autostart_attempts >= 5 {
            return;
        }
        if self.model_path.is_none() || Instant::now() < self.next_autostart_try {
            return;
        }
        self.settings.gate_disabled = false;
        if !self.saved_devices_available() {
            self.status_message = "Autostart: waiting for the saved audio devices ...".to_string();
            self.autostart_attempts += 1;
            self.next_autostart_try = Instant::now() + Duration::from_secs(2);
            if self.autostart_attempts >= 5 {
                self.status_message =
                    "Autostart: saved input or output device was not found.".to_string();
                if self.tray.is_none() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                }
            }
            return;
        }
        if self.start_gate(true) {
            self.autostart_attempts = 0;
        } else {
            self.autostart_attempts += 1;
            self.next_autostart_try = Instant::now() + Duration::from_secs(2);
            if self.autostart_attempts >= 5 && self.tray.is_none() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            }
        }
    }

    fn draw_ui(&mut self, ui: &mut egui::Ui) {
        let running = self.engine.is_some();
        let mut changed = false;
        let mut refresh_requested = false;
        let mut start_stop_requested = false;
        let mut toggle_gate_requested = false;

        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(BG)
                    .inner_margin(Margin::symmetric(22, 18)),
            )
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(APP_NAME)
                                    .size(25.0)
                                    .strong()
                                    .color(TEXT),
                            );
                            ui.label(
                                RichText::new(
                                    "Forwards audio only while Silero VAD detects speech. During silence, digital silence is output.",
                                )
                                .size(13.0)
                                .color(MUTED),
                            );
                        });
                    });
                    ui.add_space(14.0);

                    card(ui, "Audio devices", |ui| {
                        ui.add_enabled_ui(!running, |ui| {
                            egui::Grid::new("devices_grid")
                                .num_columns(3)
                                .spacing([12.0, 10.0])
                                .show(ui, |ui| {
                                    ui.label(RichText::new("Input (recording source)").color(TEXT));
                                    let selected_label = self
                                        .selected_input
                                        .and_then(|idx| self.inputs.get(idx))
                                        .map(|d| d.label.clone())
                                        .unwrap_or_else(|| "No input device".to_string());
                                    let inputs = &self.inputs;
                                    let selected = &mut self.selected_input;
                                    egui::ComboBox::from_id_salt("input_device")
                                        .width(ui.available_width() - 150.0)
                                        .selected_text(selected_label)
                                        .show_ui(ui, |ui| {
                                            for (idx, dev) in inputs.iter().enumerate() {
                                                if ui
                                                    .selectable_value(
                                                        selected,
                                                        Some(idx),
                                                        &dev.label,
                                                    )
                                                    .changed()
                                                {
                                                    changed = true;
                                                }
                                            }
                                        });
                                    if ui.button("Refresh").clicked() {
                                        refresh_requested = true;
                                    }
                                    ui.end_row();

                                    ui.label(RichText::new("Output (for other programs)").color(TEXT));
                                    let selected_label = self
                                        .selected_output
                                        .and_then(|idx| self.outputs.get(idx))
                                        .map(|d| d.label.clone())
                                        .unwrap_or_else(|| "No output device".to_string());
                                    let outputs = &self.outputs;
                                    let selected = &mut self.selected_output;
                                    egui::ComboBox::from_id_salt("output_device")
                                        .width(ui.available_width() - 150.0)
                                        .selected_text(selected_label)
                                        .show_ui(ui, |ui| {
                                            for (idx, dev) in outputs.iter().enumerate() {
                                                if ui
                                                    .selectable_value(
                                                        selected,
                                                        Some(idx),
                                                        &dev.label,
                                                    )
                                                    .changed()
                                                {
                                                    changed = true;
                                                }
                                            }
                                        });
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
                    });

                    card(ui, "VAD settings", |ui| {
                        let mut threshold = self.settings.threshold;
                        let mut pre_roll = self.settings.pre_roll_ms;
                        let mut hangover = self.settings.hangover_ms;
                        let mut denoise_enabled = self.settings.denoise_enabled;
                        let mut denoise_model = self.settings.denoise_model.clone();
                        let mut autostart_enabled = self.autostart_enabled;
                        let mut settings_changed = false;

                        ui.add_enabled_ui(!running, |ui| {
                            egui::Grid::new("vad_grid")
                                .num_columns(3)
                                .spacing([14.0, 10.0])
                                .show(ui, |ui| {
                                    ui.label("Speech threshold");
                                    let slider = egui::Slider::new(&mut threshold, 0.01..=0.99)
                                        .fixed_decimals(2);
                                    if ui.add(slider).changed() {
                                        settings_changed = true;
                                    }
                                    ui.label(format!("{threshold:.2}"));
                                    ui.end_row();

                                    ui.label("Pre-roll max. (ms)");
                                    if ui
                                        .add(
                                            egui::Slider::new(&mut pre_roll, 0..=2000)
                                                .step_by(10.0)
                                                .suffix(" ms"),
                                        )
                                        .changed()
                                    {
                                        settings_changed = true;
                                    }
                                    ui.label("");
                                    ui.end_row();

                                    ui.label("Hangover (ms)");
                                    if ui
                                        .add(
                                            egui::Slider::new(&mut hangover, 0..=2000)
                                                .step_by(10.0)
                                                .suffix(" ms"),
                                        )
                                        .changed()
                                    {
                                        settings_changed = true;
                                    }
                                    ui.label("");
                                    ui.end_row();
                                });
                            ui.add_space(6.0);
                            if ui
                                .checkbox(
                                    &mut denoise_enabled,
                                    "Noise suppression (DPDFNet, before VAD)",
                                )
                                .changed()
                            {
                                settings_changed = true;
                            }
                            if denoise_enabled {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Model").color(MUTED));
                                    let selected_label = denoise_model_info(&denoise_model)
                                        .map(|m| m.label.to_string())
                                        .unwrap_or_else(|| denoise_model.clone());
                                    egui::ComboBox::from_id_salt("denoise_model")
                                        .width(280.0)
                                        .selected_text(selected_label)
                                        .show_ui(ui, |ui| {
                                            for info in DENOISE_MODELS {
                                                if ui
                                                    .selectable_value(
                                                        &mut denoise_model,
                                                        info.id.to_string(),
                                                        info.label,
                                                    )
                                                    .changed()
                                                {
                                                    settings_changed = true;
                                                }
                                            }
                                        });
                                    ui.label(
                                        RichText::new("(model is downloaded on first start)")
                                            .size(12.0)
                                            .color(MUTED),
                                    );
                                });
                            }
                        });

                        ui.add_space(6.0);
                        if ui
                            .checkbox(
                                &mut autostart_enabled,
                                "Start automatically when the PC starts (in the notification area; the gate is activated automatically)",
                            )
                            .changed()
                        {
                            match autostart::set_autostart_enabled(autostart_enabled) {
                                Ok(()) => {
                                    self.status_message = if autostart_enabled {
                                        "Autostart enabled: on next login the program starts in the notification area and activates the gate automatically.".to_string()
                                    } else {
                                        "Autostart disabled.".to_string()
                                    };
                                }
                                Err(err) => {
                                    autostart_enabled = autostart::is_autostart_enabled();
                                    self.status_message = "Autostart could not be changed.".to_string();
                                    self.error_message = Some(err);
                                    self.show_error = true;
                                }
                            }
                        }

                        if settings_changed {
                            self.settings.threshold = threshold.clamp(0.01, 0.99);
                            self.settings.pre_roll_ms = pre_roll.min(2000);
                            self.settings.hangover_ms = hangover.min(2000);
                            self.settings.denoise_enabled = denoise_enabled;
                            self.settings.denoise_model = denoise_model;
                            changed = true;
                        }
                        self.autostart_enabled = autostart_enabled;
                    });

                    card(ui, "Live monitor", |ui| {
                        let (gate_enabled, speech_active, error) = match &self.engine {
                            Some(engine) => (
                                engine.status.gate_enabled(),
                                engine.status.speech_active(),
                                None,
                            ),
                            None => (!self.settings.gate_disabled, false, None::<String>),
                        };
                        let _ = error;
                        let (label, color) = if self.engine.is_none() {
                            ("OFF", GRAY)
                        } else if !gate_enabled {
                            ("PASSTHROUGH", BLUE)
                        } else if speech_active {
                            ("SPEECH", GREEN)
                        } else {
                            ("SILENCE", GRAY)
                        };
                        ui.horizontal(|ui| {
                            let (dot_rect, _) =
                                ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                            ui.painter()
                                .circle_filled(dot_rect.center(), 7.5, color);
                            ui.label(RichText::new(label).size(16.0).strong().color(color));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new(format!("{:.2}", self.prob_display))
                                            .size(16.0)
                                            .strong()
                                            .color(TEXT),
                                    );
                                },
                            );
                        });
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(format!(
                                "Speech probability  (threshold {:.2})",
                                self.settings.threshold
                            ))
                            .size(13.0)
                            .color(MUTED),
                        );
                        meter(
                            ui,
                            self.prob_display,
                            if speech_active { GREEN } else { BLUE },
                            Some(self.settings.threshold),
                        );
                        ui.add_space(10.0);
                        ui.label(RichText::new("Input level").size(13.0).color(MUTED));
                        meter(ui, self.level_smooth, BLUE, None);
                    });

                    ui.horizontal(|ui| {
                        let start_text = if running { "Stop" } else { "Start" };
                        let start_fill = if running {
                            Color32::from_rgb(120, 44, 44)
                        } else {
                            Color32::from_rgb(38, 112, 78)
                        };
                        if ui
                            .add_sized(
                                [140.0, 42.0],
                                egui::Button::new(RichText::new(start_text).size(16.0).strong())
                                    .fill(start_fill),
                            )
                            .clicked()
                        {
                            start_stop_requested = true;
                        }
                        let gate_text = if self.settings.gate_disabled {
                            "Enable gate"
                        } else {
                            "Disable gate"
                        };
                        if ui
                            .add_sized(
                                [140.0, 42.0],
                                egui::Button::new(RichText::new(gate_text).size(14.0)),
                            )
                            .clicked()
                        {
                            toggle_gate_requested = true;
                        }
                    });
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

        if refresh_requested {
            self.reload_devices(false, false);
        }
        if changed {
            self.persist_settings();
        }
        if toggle_gate_requested {
            self.toggle_gate();
        }
        if start_stop_requested {
            if self.engine.is_some() {
                self.stop_gate(false, None);
            } else {
                self.start_gate(false);
            }
        }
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
        self.poll_model();
        self.poll_tray(ctx);
        self.poll_engine();
        self.poll_autostart(ctx);
        ctx.request_repaint_after(Duration::from_millis(50));
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw_ui(ui);
        let ctx = ui.ctx().clone();
        self.draw_error_dialog(&ctx);
    }
}

impl Drop for GateApp {
    fn drop(&mut self) {
        self.persist_settings();
        self.engine.take();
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

fn meter(ui: &mut egui::Ui, value: f32, color: Color32, marker: Option<f32>) {
    let desired = Vec2::new(ui.available_width(), 16.0);
    let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(8), Color32::from_rgb(35, 39, 47));
    let value = value.clamp(0.0, 1.0);
    let fill_width = rect.width() * value;
    if fill_width > 0.5 {
        let fill_rect =
            egui::Rect::from_min_size(rect.min, Vec2::new(fill_width, rect.height()));
        painter.rect_filled(fill_rect, CornerRadius::same(8), color);
    }
    if let Some(marker) = marker {
        let x = rect.left() + rect.width() * marker.clamp(0.0, 1.0);
        painter.line_segment(
            [pos2(x, rect.top()), pos2(x, rect.bottom())],
            Stroke::new(1.5, Color32::from_rgb(225, 230, 238)),
        );
    }
}

fn reload_device_lists(
    inputs: &mut Vec<DeviceInfo>,
    outputs: &mut Vec<DeviceInfo>,
    settings: &Settings,
    _initial: bool,
) -> (
    Result<Option<usize>, String>,
    Result<Option<usize>, String>,
) {
    match enumerate_devices() {
        Ok((new_inputs, new_outputs)) => {
            *inputs = new_inputs;
            *outputs = new_outputs;
            (
                Ok(select_device_index(inputs, &settings.input_device, true)),
                Ok(select_device_index(outputs, &settings.output_device, false)),
            )
        }
        Err(err) => {
            inputs.clear();
            outputs.clear();
            (Err(err.clone()), Err(err))
        }
    }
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
    if lower.contains("cable input") {
        "Other programs should select 'CABLE Output (VB-Audio Virtual Cable)' as the microphone/input."
    } else if lower.contains("unitra speaker") {
        "Other programs should select 'Unitra Microphone' as the microphone/input (open-source UnitraMic driver, Microsoft-signed)."
    } else if lower.contains("voicemeeter") || lower.contains("voiceemeter") {
        "Voicemeeter must be running and must route this input to a bus. Other programs should then select 'Voicemeeter Out …' as the microphone."
    } else {
        "Note: This output is not a virtual microphone. To let other programs use the signal as an input, install a virtual audio cable (e.g. VB-CABLE) and select its 'CABLE Input' as the output."
    }
}
