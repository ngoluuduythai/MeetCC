//! Native desktop interface for `MeetCC`.
mod model;
mod server;
mod theme;
mod worker;

use std::path::PathBuf;

use eframe::egui::{self, RichText};
use meetcc_actions::{ActionsFile, DEFAULT_ACTIONS_TOML};

use crate::model::{
    apply_caption, committed_transcript, consent_prompt, format_timestamp, output_dir_exists,
    status_after_dismiss, status_after_start, status_after_stop, validate_custom_app,
    validate_output_dir, ActionRow, ActionRunStatus, AutoRun, AutoScroll, CaptionKind, CaptionLine,
    ChatGptStatus, DetectorStatus, ModelStatus, ServerStatus, LANGUAGES, PROVIDERS,
};
use crate::worker::{
    AsrBackend, GuiPaths, ProbeSource, SettingsPatch, Worker, WorkerCommand, WorkerEvent,
    WorkerOptions,
};

struct App {
    worker: Option<Worker>,
    status: DetectorStatus,
    pending_prompt: Option<String>,
    lines: Vec<CaptionLine>,
    partial: Option<CaptionLine>,
    language: String,
    auto_scroll: AutoScroll,
    auto_run: AutoRun,
    actions: Vec<ActionRow>,
    preview: String,
    server: ServerStatus,
    models: ModelStatus,
    chatgpt: ChatGptStatus,
    settings_open: SettingsPane,
    provider: String,
    llm_model: String,
    openai_url: String,
    openai_key: String,
    anthropic_key: String,
    asr_model: String,
    device: String,
    devices: Vec<String>,
    custom_apps: Vec<String>,
    custom_app_draft: String,
    notes_dir: PathBuf,
    notice: Option<String>,
    error: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SettingsPane {
    Open,
    Closed,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::apply(&cc.egui_ctx);
        let paths = GuiPaths::discover().unwrap_or_else(|_| GuiPaths {
            config_file: PathBuf::from("config.toml"),
            actions_file: PathBuf::from("actions.toml"),
            models_dir: PathBuf::from("models"),
            recordings_dir: PathBuf::from("recordings"),
            notes_dir: PathBuf::from("notes"),
            credentials_dir: PathBuf::from("credentials"),
            custom_apps_file: PathBuf::from("custom_apps.txt"),
        });
        let _ = paths.ensure();
        let config = paths.load_config().unwrap_or_default();
        let actions = load_action_rows(&paths);
        let custom_apps = paths.load_custom_apps();
        let asr = if config.asr.mock {
            AsrBackend::Mock
        } else {
            AsrBackend::TinyAsr
        };
        let worker = Worker::start(WorkerOptions {
            paths: paths.clone(),
            config: config.clone(),
            asr,
            probe: ProbeSource::Platform,
            port: config.server.port,
            custom_apps: custom_apps.clone(),
            auto_run: AutoRun::On,
            openai_key: None,
            anthropic_key: None,
        })
        .ok();
        Self {
            worker,
            status: DetectorStatus::Idle,
            pending_prompt: None,
            lines: Vec::new(),
            partial: None,
            language: if config.asr.auto_language {
                "auto".into()
            } else {
                config.asr.language.clone().unwrap_or_else(|| "en".into())
            },
            auto_scroll: AutoScroll::On,
            auto_run: AutoRun::On,
            actions,
            preview: String::new(),
            server: ServerStatus::Starting,
            models: ModelStatus::Missing,
            chatgpt: ChatGptStatus::SignedOut,
            settings_open: SettingsPane::Closed,
            provider: config.llm.provider,
            llm_model: config.llm.model,
            openai_url: config
                .llm
                .openai_compat_base_url
                .unwrap_or_else(|| "http://127.0.0.1:11434/v1".into()),
            openai_key: String::new(),
            anthropic_key: String::new(),
            asr_model: config.asr.model,
            device: config.audio.device.unwrap_or_default(),
            devices: Vec::new(),
            custom_apps,
            custom_app_draft: String::new(),
            notes_dir: paths.notes_dir,
            notice: None,
            error: None,
        }
    }

    fn send(&self, command: WorkerCommand) {
        if let Some(worker) = &self.worker {
            worker.send(command);
        }
    }

    fn poll(&mut self) {
        let events = self.worker.as_ref().map(Worker::poll).unwrap_or_default();
        for event in events {
            self.apply_event(event);
        }
    }

    fn apply_event(&mut self, event: WorkerEvent) {
        match event {
            WorkerEvent::Status(status) => {
                if matches!(status, DetectorStatus::Watching | DetectorStatus::Idle) {
                    self.pending_prompt = None;
                }
                self.status = status;
            }
            WorkerEvent::Prompt { app } => {
                self.pending_prompt = Some(app.clone());
                self.status = DetectorStatus::MeetingDetected { app };
            }
            WorkerEvent::Caption(caption) => {
                apply_caption(&mut self.lines, &mut self.partial, &caption);
            }
            WorkerEvent::SessionReset => {
                self.lines.clear();
                self.partial = None;
            }
            WorkerEvent::Action {
                id,
                status,
                preview,
            } => {
                if let Some(row) = self.actions.iter_mut().find(|row| row.id == id) {
                    row.status = status;
                }
                if let Some(text) = preview {
                    self.preview = text;
                }
            }
            WorkerEvent::Server(status) => self.server = status,
            WorkerEvent::Models(status) => self.models = status,
            WorkerEvent::ChatGpt(status) => self.chatgpt = status,
            WorkerEvent::Devices(devices) => self.devices = devices,
            WorkerEvent::Notice(text) => self.notice = Some(text),
            WorkerEvent::Error(text) => self.error = Some(text),
        }
    }

    fn ui(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(
                egui::Frame::default()
                    .fill(theme::CANVAS_BG)
                    .inner_margin(16.0),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    self.banner(ui);
                    ui.add_space(8.0);
                    self.captions(ui, ctx);
                    ui.add_space(8.0);
                    self.actions_panel(ui);
                    ui.add_space(8.0);
                    self.settings(ui);
                });
            });
    }

    fn banner(&mut self, ui: &mut egui::Ui) {
        theme::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading("MeetCC");
                ui.label(
                    RichText::new(self.status.label())
                        .color(status_color(&self.status))
                        .strong(),
                );
            });
            ui.label(
                RichText::new(server_label(&self.server))
                    .small()
                    .color(theme::TEXT_DIM),
            );
            if let Some(app) = self.pending_prompt.clone() {
                ui.add_space(6.0);
                ui.label(RichText::new(consent_prompt(&app)).color(theme::TEXT));
                ui.horizontal(|ui| {
                    if theme::primary_button(ui, "Start").clicked() {
                        self.send(WorkerCommand::AcceptPrompt);
                        self.pending_prompt = None;
                        self.status = status_after_start(&app);
                    }
                    if ui.button("Dismiss").clicked() {
                        self.send(WorkerCommand::DismissPrompt);
                        self.pending_prompt = None;
                        self.status = status_after_dismiss();
                    }
                });
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let recording = matches!(self.status, DetectorStatus::RecordingLiveCc { .. });
                if recording {
                    if ui.button("Stop Recording").clicked() {
                        self.send(WorkerCommand::StopRecording);
                        self.status = status_after_stop();
                    }
                } else if theme::primary_button(ui, "Start Recording").clicked() {
                    self.send(WorkerCommand::StartRecording);
                    self.status = status_after_start("Manual");
                }
            });
            if let Some(error) = &self.error {
                ui.label(RichText::new(error).color(theme::DANGER));
            }
            if let Some(notice) = &self.notice {
                ui.label(RichText::new(notice).small().color(theme::TEXT_DIM));
            }
        });
    }

    fn captions(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        theme::section(ui, "LIVE CLOSED CAPTIONS");
        theme::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Language");
                egui::ComboBox::from_id_salt("cc-language")
                    .selected_text(language_label(&self.language))
                    .show_ui(ui, |ui| {
                        for (code, name) in LANGUAGES {
                            ui.selectable_value(&mut self.language, (*code).into(), *name);
                        }
                    });
                let mut auto = self.auto_scroll == AutoScroll::On;
                if ui.checkbox(&mut auto, "Auto-scroll").changed() {
                    self.auto_scroll = if auto {
                        AutoScroll::On
                    } else {
                        AutoScroll::Off
                    };
                }
                if ui.button("Copy").clicked() {
                    ctx.copy_text(self.transcript_text());
                    self.notice = Some("Transcript copied".into());
                }
                if ui.button("Export").clicked() {
                    self.export_transcript();
                }
            });
            ui.add_space(6.0);
            let mut area = egui::ScrollArea::vertical()
                .id_salt("cc-scroll")
                .max_height(260.0)
                .auto_shrink([false, false]);
            if self.auto_scroll == AutoScroll::On {
                area = area.stick_to_bottom(true);
            }
            area.show(ui, |ui| {
                egui::Frame::default()
                    .fill(theme::FIELD_BG)
                    .stroke(egui::Stroke::new(1.0_f32, theme::FIELD_BORDER))
                    .corner_radius(4.0)
                    .inner_margin(10.0)
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        if self.lines.is_empty() && self.partial.is_none() {
                            ui.label(
                                RichText::new("Captions appear here once recording starts.")
                                    .color(theme::TEXT_DIM),
                            );
                        }
                        for line in &self.lines {
                            caption_row(ui, line);
                        }
                        if let Some(partial) = &self.partial {
                            caption_row(ui, partial);
                        }
                    });
            });
        });
    }

    fn actions_panel(&mut self, ui: &mut egui::Ui) {
        theme::section(ui, "POST-CC ACTIONS");
        theme::card(ui, |ui| {
            let mut auto = self.auto_run == AutoRun::On;
            if ui.checkbox(&mut auto, "Auto-run on meeting end").changed() {
                self.auto_run = if auto { AutoRun::On } else { AutoRun::Off };
                self.persist_settings();
            }
            for index in 0..self.actions.len() {
                let id = self.actions[index].id.clone();
                let trigger = self.actions[index].trigger.clone();
                let status = action_status_label(&self.actions[index].status);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&id).strong());
                    ui.label(RichText::new(trigger).small().color(theme::TEXT_DIM));
                    ui.label(RichText::new(status).small().color(theme::TEXT_DIM));
                    if ui.button("Run").clicked() {
                        self.send(WorkerCommand::RunAction { id: id.clone() });
                    }
                });
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("Open notes folder").clicked() {
                    if output_dir_exists(&self.notes_dir) {
                        open_folder(&self.notes_dir);
                    } else {
                        self.error = Some("Choose an output folder first.".into());
                    }
                }
                if ui.button("Choose output folder").clicked() {
                    if let Some(path) = rfd::FileDialog::new().pick_folder() {
                        match validate_output_dir(&path.display().to_string()) {
                            Ok(dir) => {
                                self.notes_dir = dir;
                                self.persist_settings();
                            }
                            Err(err) => self.error = Some(err.into()),
                        }
                    }
                }
            });
            ui.label(
                RichText::new(self.notes_dir.display().to_string())
                    .small()
                    .color(theme::TEXT_DIM),
            );
            if !self.preview.is_empty() {
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Markdown preview")
                        .small()
                        .color(theme::TEXT_DIM),
                );
                egui::ScrollArea::vertical()
                    .id_salt("preview")
                    .max_height(160.0)
                    .show(ui, |ui| {
                        ui.label(RichText::new(&self.preview).monospace());
                    });
            }
        });
    }

    fn settings(&mut self, ui: &mut egui::Ui) {
        let mut open = self.settings_open == SettingsPane::Open;
        if ui.checkbox(&mut open, "Settings / Providers").changed() {
            self.settings_open = if open {
                SettingsPane::Open
            } else {
                SettingsPane::Closed
            };
        }
        if self.settings_open != SettingsPane::Open {
            return;
        }
        theme::card(ui, |ui| {
            ui.label("Provider");
            egui::ComboBox::from_id_salt("provider")
                .selected_text(provider_label(&self.provider))
                .show_ui(ui, |ui| {
                    for (id, name) in PROVIDERS {
                        ui.selectable_value(&mut self.provider, (*id).into(), *name);
                    }
                });
            ui.label("Model");
            ui.text_edit_singleline(&mut self.llm_model);
            match self.provider.as_str() {
                "chatgpt" => self.chatgpt_settings(ui),
                "claude" => {
                    ui.label("Anthropic API key");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.anthropic_key)
                            .password(true)
                            .desired_width(f32::INFINITY),
                    );
                }
                "openai" => {
                    ui.label("OpenAI API key");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.openai_key)
                            .password(true)
                            .desired_width(f32::INFINITY),
                    );
                }
                "openai_compat" => {
                    ui.label("OpenAI-compatible base URL");
                    ui.text_edit_singleline(&mut self.openai_url);
                }
                _ => {}
            }
            ui.add_space(6.0);
            ui.label(format!("TinyASR model: {}", model_label(&self.models)));
            ui.horizontal(|ui| {
                ui.label("Family");
                ui.selectable_value(&mut self.asr_model, "en-ru-uk".into(), "en-ru-uk");
                ui.selectable_value(&mut self.asr_model, "vi".into(), "vi");
                if ui.button("Download models").clicked() {
                    self.send(WorkerCommand::DownloadModels);
                }
            });
            ui.label("Audio device");
            egui::ComboBox::from_id_salt("device")
                .selected_text(if self.device.is_empty() {
                    "Default"
                } else {
                    self.device.as_str()
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.device, String::new(), "Default");
                    for device in &self.devices {
                        ui.selectable_value(&mut self.device, device.clone(), device);
                    }
                });
            ui.label("Custom meeting apps");
            ui.horizontal(|ui| {
                ui.text_edit_singleline(&mut self.custom_app_draft);
                if ui.button("Add").clicked() {
                    match validate_custom_app(&self.custom_app_draft) {
                        Ok(name) => {
                            if !self.custom_apps.iter().any(|app| app == &name) {
                                self.custom_apps.push(name);
                            }
                            self.custom_app_draft.clear();
                        }
                        Err(err) => self.error = Some(err.into()),
                    }
                }
            });
            for app in &self.custom_apps {
                ui.label(RichText::new(app).small().color(theme::TEXT_DIM));
            }
            if theme::primary_button(ui, "Save settings").clicked() {
                self.persist_settings();
            }
        });
    }

    fn chatgpt_settings(&mut self, ui: &mut egui::Ui) {
        match &self.chatgpt {
            ChatGptStatus::SignedOut => {
                if theme::primary_button(ui, "Sign in with ChatGPT").clicked() {
                    self.send(WorkerCommand::SignInChatGpt);
                }
            }
            ChatGptStatus::SigningIn => {
                ui.label(RichText::new("Waiting for browser sign-in…").color(theme::TEXT_DIM));
            }
            ChatGptStatus::SignedIn { label } => {
                ui.label(RichText::new(format!("Signed in as {label}")).color(theme::SUCCESS));
                if ui.button("Sign out").clicked() {
                    self.send(WorkerCommand::SignOutChatGpt);
                }
            }
        }
    }

    fn persist_settings(&mut self) {
        self.send(WorkerCommand::ApplySettings(Box::new(SettingsPatch {
            provider: self.provider.clone(),
            model: self.llm_model.clone(),
            openai_compat_base_url: Some(self.openai_url.clone()),
            language: self.language.clone(),
            asr_model: self.asr_model.clone(),
            device: if self.device.trim().is_empty() {
                None
            } else {
                Some(self.device.clone())
            },
            notes_dir: self.notes_dir.clone(),
            custom_apps: self.custom_apps.clone(),
            auto_run: self.auto_run,
            openai_key: if self.openai_key.trim().is_empty() {
                None
            } else {
                Some(self.openai_key.clone())
            },
            anthropic_key: if self.anthropic_key.trim().is_empty() {
                None
            } else {
                Some(self.anthropic_key.clone())
            },
        })));
    }

    fn transcript_text(&self) -> String {
        let mut text = committed_transcript(&self.lines);
        if let Some(partial) = &self.partial {
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(&partial.text);
        }
        text
    }

    fn export_transcript(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .set_file_name("meetcc-transcript.txt")
            .save_file()
        {
            match std::fs::write(&path, self.transcript_text()) {
                Ok(()) => self.notice = Some(format!("Wrote {}", path.display())),
                Err(err) => self.error = Some(err.to_string()),
            }
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll();
        ctx.request_repaint_after(std::time::Duration::from_millis(120));
        self.ui(ctx);
    }
}

fn caption_row(ui: &mut egui::Ui, line: &CaptionLine) {
    let stamp = line.at.map_or_else(|| "--:--".into(), format_timestamp);
    let color = match line.kind {
        CaptionKind::Commit => theme::TEXT,
        CaptionKind::Partial => theme::TEXT_DIM,
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(stamp)
                .small()
                .color(theme::TEXT_DIM)
                .monospace(),
        );
        ui.label(RichText::new(&line.text).color(color));
    });
}

fn status_color(status: &DetectorStatus) -> eframe::egui::Color32 {
    match status {
        DetectorStatus::RecordingLiveCc { .. } => theme::SUCCESS,
        DetectorStatus::MeetingDetected { .. } => theme::ACCENT_HOVER,
        DetectorStatus::Watching | DetectorStatus::Idle => theme::TEXT_DIM,
    }
}

fn server_label(status: &ServerStatus) -> String {
    match status {
        ServerStatus::Starting => "Local API starting…".into(),
        ServerStatus::Listening { url } => format!("Browser extension: {url}"),
        ServerStatus::Failed(err) => format!("Local API unavailable: {err}"),
    }
}

fn language_label(code: &str) -> &str {
    LANGUAGES
        .iter()
        .find(|(id, _)| *id == code)
        .map_or(code, |(_, name)| *name)
}

fn provider_label(id: &str) -> &str {
    PROVIDERS
        .iter()
        .find(|(key, _)| *key == id)
        .map_or(id, |(_, name)| *name)
}

fn model_label(status: &ModelStatus) -> &'static str {
    match status {
        ModelStatus::Missing => "missing",
        ModelStatus::Downloading => "downloading",
        ModelStatus::Ready => "ready",
    }
}

fn action_status_label(status: &ActionRunStatus) -> String {
    match status {
        ActionRunStatus::Idle => "idle".into(),
        ActionRunStatus::Running => "running".into(),
        ActionRunStatus::Done => "done".into(),
        ActionRunStatus::Failed(err) => format!("failed: {err}"),
    }
}

fn load_action_rows(paths: &GuiPaths) -> Vec<ActionRow> {
    let text = std::fs::read_to_string(&paths.actions_file)
        .unwrap_or_else(|_| DEFAULT_ACTIONS_TOML.to_string());
    ActionsFile::from_toml(&text)
        .map(|file| {
            file.actions
                .into_iter()
                .map(|action| ActionRow {
                    id: action.id,
                    trigger: format!("{:?}", action.trigger),
                    status: ActionRunStatus::Idle,
                })
                .collect()
        })
        .unwrap_or_default()
}

fn open_folder(path: &std::path::Path) {
    let _ = std::fs::create_dir_all(path);
    #[cfg(target_os = "linux")]
    let program = "xdg-open";
    #[cfg(target_os = "macos")]
    let program = "open";
    #[cfg(target_os = "windows")]
    let program = "explorer";
    let _ = std::process::Command::new(program).arg(path).spawn();
}

fn main() -> eframe::Result {
    let icon =
        eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/meetcc-logo-256.png"))
            .expect("MeetCC window icon PNG");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([920.0, 780.0])
            .with_min_inner_size([640.0, 520.0])
            .with_icon(icon),
        ..Default::default()
    };
    eframe::run_native("MeetCC", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}
