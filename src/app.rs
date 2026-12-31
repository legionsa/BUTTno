use crate::audio::{self, AudioEngine, EngineConfig};
use crate::control::{self, CliOptions, ControlRequest, ControlServer};
use crate::engine::{self, EngineEvent, RecordingHandle, StationHandle, StreamParams};
use crate::midi::{self, MidiEvent, MidiListener};
use crate::model::{
    Config, MIXER_INPUT_1, MIXER_INPUT_2, MIXER_PLAYER, MIXER_RECORDING, MIXER_STREAMING,
    MidiCcMode, MidiCommand, MidiMessageType, ScheduleAction, ScheduledEvent, SettingsPage,
    Station, ThemePreference, WindowState, save_window_state,
};
use crate::widgets::*;
use chrono::{Datelike, Local, Timelike};
use egui::{
    Align, Align2, Color32, ComboBox, CornerRadius, DragValue, Frame, Layout, Margin, Rect,
    RichText, Sense, Slider, Stroke, TextEdit, Ui, Vec2,
};
use rodio::{ChannelCount, Decoder, MixerDeviceSink, Player, SampleRate, Source};
use std::collections::{HashMap, VecDeque};
use std::num::NonZero;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant, SystemTime};
use tokio::runtime::Handle;
use tokio::sync::mpsc;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ConnectionState {
    Disconnected,
    Connecting,
    Connected,
    Error,
}

#[derive(Clone, Debug)]
pub(crate) struct StationRuntime {
    pub(crate) state: ConnectionState,
    pub(crate) message: String,
    pub(crate) connected_at: Option<Instant>,
    pub(crate) listeners: u32,
}

impl Default for StationRuntime {
    fn default() -> Self {
        Self {
            state: ConnectionState::Disconnected,
            message: "Disconnected".into(),
            connected_at: None,
            listeners: 0,
        }
    }
}

#[derive(Clone, Debug)]
struct Toast {
    message: String,
    error: bool,
    created: Instant,
}

#[derive(Clone, Debug)]
pub(crate) struct Track {
    pub(crate) path: PathBuf,
    pub(crate) title: String,
    pub(crate) artist: String,
    pub(crate) duration: f64,
}

pub(crate) struct PlayerDeck {
    pub(crate) player: Option<Player>,
    pub(crate) path: Option<PathBuf>,
    pub(crate) title: String,
    pub(crate) artist: String,
    pub(crate) duration: f64,
    pub(crate) position: f64,
    pub(crate) last_tick: Instant,
    pub(crate) repeat: bool,
    pub(crate) waveform_seed: u64,
}

impl Default for PlayerDeck {
    fn default() -> Self {
        Self {
            player: None,
            path: None,
            title: "No track loaded".into(),
            artist: String::new(),
            duration: 0.0,
            position: 0.0,
            last_tick: Instant::now(),
            repeat: false,
            waveform_seed: 1,
        }
    }
}

struct TapSource<S> {
    inner: S,
    pending_left: Option<f32>,
    queue: Arc<std::sync::Mutex<VecDeque<(f32, f32)>>>,
}

impl<S: Source> Iterator for TapSource<S> {
    type Item = S::Item;

    fn next(&mut self) -> Option<Self::Item> {
        let sample = self.inner.next()?;
        let value: f32 = sample;
        if let Some(left) = self.pending_left.take() {
            if let Ok(mut queue) = self.queue.lock()
                && queue.len() < 192_000
            {
                queue.push_back((left, value));
            }
        } else {
            self.pending_left = Some(value);
        }
        Some(sample)
    }
}

impl<S: Source> Source for TapSource<S> {
    fn current_span_len(&self) -> Option<usize> {
        self.inner.current_span_len()
    }

    fn channels(&self) -> ChannelCount {
        self.inner.channels()
    }

    fn sample_rate(&self) -> SampleRate {
        self.inner.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }
}

pub struct ButtApp {
    pub(crate) config: Config,
    pub(crate) cli: CliOptions,
    pub(crate) palette: Palette,
    pub(crate) runtime: Handle,
    pub(crate) audio: AudioEngine,
    pub(crate) events: mpsc::UnboundedReceiver<EngineEvent>,
    pub(crate) event_tx: mpsc::UnboundedSender<EngineEvent>,
    pub(crate) station_runtime: HashMap<u64, StationRuntime>,
    pub(crate) station_handles: HashMap<u64, StationHandle>,
    recording_handle: Option<RecordingHandle>,
    pub(crate) recording_started: Option<Instant>,
    pub(crate) recording_path: Option<PathBuf>,
    pub(crate) recording_error: Option<String>,
    pub(crate) show_settings: bool,
    pub(crate) show_player: bool,
    pub(crate) show_scheduler: bool,
    pub(crate) show_stations: bool,
    pub(crate) show_servers: bool,
    pub(crate) show_encoders: bool,
    pub(crate) show_effects: bool,
    pub(crate) show_mixer: bool,
    pub(crate) settings_page: SettingsPage,
    pub(crate) selected_station: u64,
    pub(crate) selected_server: u64,
    pub(crate) selected_encoder: u64,
    pub(crate) config_backup: Option<Config>,
    pub(crate) status_message: String,
    pub(crate) status_error: bool,
    pub(crate) status_at: Instant,
    pub(crate) player_output: Option<MixerDeviceSink>,
    pub(crate) decks: [PlayerDeck; 2],
    pub(crate) active_deck: usize,
    pub(crate) library: Vec<Track>,
    pub(crate) show_list: Vec<PathBuf>,
    pub(crate) show_index: usize,
    pub(crate) show_running: bool,
    pub(crate) show_started: Option<Instant>,
    pub(crate) soundboard: [Option<PathBuf>; 4],
    pub(crate) soundboard_players: [Option<Player>; 4],
    pub(crate) crossfader: f32,
    pub(crate) server_test_message: String,
    pub(crate) selected_schedule: u64,
    screenshot_path: Option<PathBuf>,
    screenshot_sent: bool,
    screenshot_not_before: Instant,
    pub(crate) now_playing: Arc<RwLock<String>>,
    control_rx: mpsc::UnboundedReceiver<ControlRequest>,
    control_tx: mpsc::UnboundedSender<ControlRequest>,
    control_server: Option<ControlServer>,
    control_signature: String,
    pub(crate) certificate_prompt: Option<(u64, String)>,
    pub(crate) midi_listener: Option<MidiListener>,
    pub(crate) midi_devices: Vec<String>,
    midi_signature: String,
    pub(crate) midi_activity: Option<Instant>,
    pub(crate) midi_learn_command: Option<MidiCommand>,
    pub(crate) selected_midi_command: MidiCommand,
    midi_takeover: HashMap<MidiCommand, bool>,
    pub(crate) audio_devices: Vec<audio::DeviceOption>,
    pub(crate) output_devices: Vec<String>,
    auto_start_checked: bool,
    record_launch_checked: bool,
    was_any_connected: bool,
    was_any_connecting: bool,
    signal_above_since: Option<Instant>,
    signal_below_since: Option<Instant>,
    last_song_poll: Instant,
    last_song_file_mtime: Option<SystemTime>,
    pending_song_updates: Vec<(Instant, String)>,
    song_fetch_inflight: bool,
    listener_poll_at: Instant,
    listener_inflight: bool,
    pub(crate) display_cycle: usize,
    display_cycle_at: Instant,
    pub(crate) gain_editing: bool,
    pub(crate) show_confirm_stop: bool,
    pub(crate) show_confirm_disconnect: bool,
    pub(crate) show_confirm_quit: bool,
    pub(crate) quit_requested: bool,
    pub(crate) locked: bool,
    pub(crate) password_input: String,
    pub(crate) password_error: bool,
    pub(crate) gain_value_input: String,
    applied_scale: u32,
    applied_always_on_top: Option<bool>,
    applied_start_minimized: bool,
    pub(crate) help_visible: bool,
    pub(crate) vu_tab: u8,
    pub(crate) log: VecDeque<String>,
    pub(crate) show_log: bool,
    toasts: Vec<Toast>,
    last_window_save: Instant,
    last_window_state: Option<[f32; 4]>,
    pub(crate) update_manifest: Option<crate::update::UpdateManifest>,
    pub(crate) update_status: String,
    pub(crate) update_error: bool,
    pub(crate) update_checking: bool,
    pub(crate) update_downloading: bool,
    pub(crate) update_downloaded: Option<PathBuf>,
    update_auto_checked: bool,
    pub(crate) update_check_manual: bool,
    last_audio_warning: Option<String>,
    pub(crate) show_microphone_prompt: bool,
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    mic_permission_checked: bool,
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    pub(crate) windows_mic_status: String,
}

impl ButtApp {
    pub fn new(cc: &eframe::CreationContext<'_>, runtime: Handle, cli: CliOptions) -> Self {
        crate::widgets::install_fonts(&cc.egui_ctx);
        egui_extras::install_image_loaders(&cc.egui_ctx);
        let mut config = Config::load();
        if let Ok(theme) = std::env::var("BUTTNO_THEME") {
            config.misc.theme = match theme.to_ascii_lowercase().as_str() {
                "light" => ThemePreference::Light,
                "dark" => ThemePreference::Dark,
                _ => ThemePreference::System,
            };
        }
        let startup_window = std::env::var("BUTTNO_WINDOW").unwrap_or_default();
        let screenshot_path = std::env::var_os("BUTTNO_SCREENSHOT").map(PathBuf::from);
        let screenshot_delay_ms = std::env::var("BUTTNO_SCREENSHOT_DELAY_MS")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(0);
        let crossfader = 50.0;
        let audio = AudioEngine::start(EngineConfig::from_config(&config, crossfader));
        audio
            .delay
            .configure(config.stream.delay_enabled, config.stream.delay_s);
        let (event_tx, events) = mpsc::unbounded_channel();
        let (control_tx, control_rx) = mpsc::unbounded_channel();
        let player_output = rodio::DeviceSinkBuilder::open_default_sink().ok();
        let mut status_message = audio.warning().unwrap_or_else(|| "Ready".into());
        let mut status_error = audio.warning().is_some();
        if player_output.is_none() {
            status_message = "Audio output unavailable".into();
            status_error = true;
        }
        let station_runtime = config
            .stations
            .iter()
            .map(|station| (station.id, StationRuntime::default()))
            .collect();
        let now_playing = Arc::new(RwLock::new(config.current_song.clone()));
        let locked = config.security.require_password && !config.security.password.is_empty();
        let show_log = !config.misc.hide_log_on_start;
        let mut app = Self {
            selected_station: config
                .stations
                .first()
                .map(|station| station.id)
                .unwrap_or(0),
            selected_server: config.servers.first().map(|server| server.id).unwrap_or(0),
            selected_encoder: config
                .encoders
                .first()
                .map(|encoder| encoder.id)
                .unwrap_or(0),
            config,
            cli,
            palette: Palette::dark(),
            runtime,
            audio,
            events,
            event_tx,
            station_runtime,
            station_handles: HashMap::new(),
            recording_handle: None,
            recording_started: None,
            recording_path: None,
            recording_error: None,
            show_settings: startup_window == "settings",
            show_player: startup_window == "player",
            show_scheduler: startup_window == "scheduler",
            show_stations: startup_window == "stations",
            show_servers: startup_window == "servers",
            show_encoders: startup_window == "encoders",
            show_effects: startup_window == "effects",
            show_mixer: startup_window == "mixer",
            settings_page: if startup_window == "settings" {
                std::env::var("BUTTNO_SETTINGS_PAGE")
                    .ok()
                    .and_then(|name| {
                        SettingsPage::ALL
                            .iter()
                            .copied()
                            .find(|page| page.label().eq_ignore_ascii_case(name.trim()))
                    })
                    .unwrap_or(SettingsPage::Misc)
            } else {
                SettingsPage::Audio
            },
            config_backup: None,
            status_message,
            status_error,
            status_at: Instant::now(),
            player_output,
            decks: std::array::from_fn(|_| PlayerDeck::default()),
            active_deck: 0,
            library: Vec::new(),
            show_list: Vec::new(),
            show_index: 0,
            show_running: false,
            show_started: None,
            soundboard: std::array::from_fn(|_| None),
            soundboard_players: std::array::from_fn(|_| None),
            crossfader,
            server_test_message: String::new(),
            selected_schedule: 0,
            screenshot_path,
            screenshot_sent: false,
            screenshot_not_before: Instant::now() + Duration::from_millis(screenshot_delay_ms),
            now_playing,
            control_rx,
            control_tx,
            control_server: None,
            control_signature: String::new(),
            certificate_prompt: None,
            midi_listener: None,
            midi_devices: midi::list_midi_devices(),
            midi_signature: String::new(),
            midi_activity: None,
            midi_learn_command: None,
            selected_midi_command: MidiCommand::StartStopBroadcast,
            midi_takeover: HashMap::new(),
            audio_devices: audio::input_device_options(),
            output_devices: audio::output_device_names(),
            auto_start_checked: false,
            record_launch_checked: false,
            was_any_connected: false,
            was_any_connecting: false,
            signal_above_since: None,
            signal_below_since: None,
            last_song_poll: Instant::now(),
            last_song_file_mtime: None,
            pending_song_updates: Vec::new(),
            song_fetch_inflight: false,
            listener_poll_at: Instant::now(),
            listener_inflight: false,
            display_cycle: 0,
            display_cycle_at: Instant::now(),
            gain_editing: false,
            show_confirm_stop: false,
            show_confirm_disconnect: false,
            show_confirm_quit: false,
            quit_requested: false,
            locked,
            password_input: String::new(),
            password_error: false,
            gain_value_input: String::new(),
            applied_scale: 100,
            applied_always_on_top: None,
            applied_start_minimized: false,
            help_visible: false,
            vu_tab: 0,
            log: VecDeque::new(),
            show_log,
            toasts: Vec::new(),
            last_window_save: Instant::now(),
            last_window_state: None,
            update_manifest: None,
            update_status: String::new(),
            update_error: false,
            update_checking: false,
            update_downloading: false,
            update_downloaded: None,
            update_auto_checked: false,
            update_check_manual: false,
            last_audio_warning: None,
            show_microphone_prompt: false,
            mic_permission_checked: false,
            windows_mic_status: String::new(),
        };
        app.audio
            .delay
            .configure(app.config.stream.delay_enabled, app.config.stream.delay_s);
        app.ensure_control_server();
        app.sync_midi();
        app
    }

    pub(crate) fn configure_style(&mut self, ctx: &egui::Context) {
        let theme = match self.config.misc.theme {
            ThemePreference::System => ctx.system_theme().unwrap_or(egui::Theme::Dark),
            ThemePreference::Light => egui::Theme::Light,
            ThemePreference::Dark => egui::Theme::Dark,
        };
        let palette = Palette::for_theme(theme);
        self.palette = palette;
        let mut visuals = match theme {
            egui::Theme::Dark => egui::Visuals::dark(),
            egui::Theme::Light => egui::Visuals::light(),
        };
        visuals.panel_fill = palette.bg;
        visuals.window_fill = palette.panel;
        visuals.window_stroke = Stroke::new(1.0_f32, palette.border);
        visuals.window_corner_radius = egui::CornerRadius::same(10);
        visuals.menu_corner_radius = egui::CornerRadius::same(8);
        visuals.window_shadow = egui::epaint::Shadow {
            offset: [0, 5],
            blur: 16,
            spread: 0,
            color: Color32::from_black_alpha(70),
        };
        visuals.popup_shadow = egui::epaint::Shadow {
            offset: [0, 3],
            blur: 10,
            spread: 0,
            color: Color32::from_black_alpha(55),
        };
        visuals.extreme_bg_color = palette.input;
        visuals.faint_bg_color = palette.panel_alt;
        visuals.widgets.noninteractive.bg_fill = palette.panel;
        visuals.widgets.noninteractive.weak_bg_fill = palette.panel;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, palette.separator);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, palette.text);
        visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::same(5);
        visuals.widgets.inactive.bg_fill = palette.control;
        visuals.widgets.inactive.weak_bg_fill = palette.control;
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, palette.border);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, palette.text);
        visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(4);
        visuals.widgets.hovered.bg_fill = palette.control_hover;
        visuals.widgets.hovered.weak_bg_fill = palette.control_hover;
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, palette.accent);
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, palette.text);
        visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(4);
        visuals.widgets.active.bg_fill = palette.accent_soft;
        visuals.widgets.active.weak_bg_fill = palette.accent_soft;
        visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, palette.accent);
        visuals.widgets.active.fg_stroke = Stroke::new(1.5_f32, palette.text);
        visuals.widgets.active.corner_radius = egui::CornerRadius::same(4);
        visuals.widgets.open.bg_fill = palette.panel_alt;
        visuals.widgets.open.weak_bg_fill = palette.panel_alt;
        visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, palette.border);
        visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, palette.text);
        visuals.widgets.open.corner_radius = egui::CornerRadius::same(4);
        visuals.selection.bg_fill = palette.accent_soft;
        visuals.selection.stroke = Stroke::new(1.0_f32, palette.accent);
        visuals.hyperlink_color = palette.accent;
        visuals.code_bg_color = palette.panel_alt;
        visuals.text_cursor.stroke = Stroke::new(1.5_f32, palette.accent);
        ctx.set_visuals(visuals);
        let mut style = (*ctx.style()).clone();
        style.spacing.item_spacing = Vec2::new(8.0, 6.0);
        style.spacing.button_padding = Vec2::new(9.0, 4.0);
        style.spacing.window_margin = Margin::same(12);
        style.spacing.menu_margin = Margin::same(6);
        style.spacing.interact_size = Vec2::new(36.0, 26.0);
        style.spacing.slider_width = 140.0;
        style
            .text_styles
            .insert(egui::TextStyle::Body, egui::FontId::proportional(13.0));
        style
            .text_styles
            .insert(egui::TextStyle::Small, egui::FontId::proportional(11.0));
        style
            .text_styles
            .insert(egui::TextStyle::Button, egui::FontId::proportional(13.0));
        style
            .text_styles
            .insert(egui::TextStyle::Heading, egui::FontId::proportional(15.0));
        style
            .text_styles
            .insert(egui::TextStyle::Monospace, egui::FontId::monospace(12.0));
        ctx.set_style(style);
    }

    pub(crate) fn begin_edit(&mut self) {
        if self.config_backup.is_none() {
            self.config_backup = Some(self.config.clone());
        }
    }

    pub(crate) fn commit_edit(&mut self) {
        self.config.audio.input_1_id = audio::input_device_id(&self.config.audio.input_1);
        self.config.audio.input_2_id = audio::input_device_id(&self.config.audio.input_2);
        self.config_backup = None;
        let disabled_ids: Vec<u64> = self
            .config
            .stations
            .iter()
            .filter(|station| !station.enabled)
            .filter(|station| {
                self.station_handles.contains_key(&station.id)
                    || self
                        .station_runtime
                        .get(&station.id)
                        .is_some_and(|runtime| {
                            matches!(
                                runtime.state,
                                ConnectionState::Connected | ConnectionState::Connecting
                            )
                        })
            })
            .map(|station| station.id)
            .collect();
        for id in disabled_ids {
            self.disconnect_station_core(id);
        }
        if let Err(error) = self.config.save() {
            let message = format!("Could not save settings: {error}");
            self.set_status(message.clone(), true);
            self.show_toast(message, true);
        } else {
            self.set_status("Settings saved", false);
            self.show_toast("Settings saved", false);
        }
        self.sync_station_runtime();
        self.sync_audio();
        self.ensure_control_server();
        self.sync_midi();
    }

    pub(crate) fn cancel_edit(&mut self) {
        if let Some(config) = self.config_backup.take() {
            self.config = config;
        }
        self.show_settings = false;
        self.show_stations = false;
        self.show_servers = false;
        self.show_encoders = false;
        self.show_effects = false;
        self.show_mixer = false;
        self.show_scheduler = false;
        self.sync_station_runtime();
        self.sync_audio();
        self.ensure_control_server();
        self.sync_midi();
        self.show_toast("Changes discarded", false);
    }

    fn check_audio_warning(&mut self) {
        let warning = self.audio.warning();
        if warning == self.last_audio_warning {
            return;
        }
        if let Some(warning) = &warning {
            let message = format!("Audio input: {warning}");
            self.set_status(message.clone(), true);
            self.show_toast(message, true);
            #[cfg(target_os = "windows")]
            if warning.contains("config failed")
                || warning.contains("unavailable")
                || warning.contains("stream failed")
                || warning.contains("not found")
                || warning.contains("build input stream")
                || warning.contains("WMME")
                || warning.contains("MMRESULT")
                || warning.contains("blocked")
            {
                self.show_microphone_prompt = true;
            }
        } else if self.last_audio_warning.is_some() {
            self.set_status("Audio input is active", false);
            self.show_toast("Audio input is active", false);
        }
        self.last_audio_warning = warning;
    }

    pub(crate) fn open_microphone_settings(&mut self) {
        #[cfg(target_os = "macos")]
        let result = std::process::Command::new("open")
            .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone")
            .spawn();
        #[cfg(target_os = "windows")]
        let result = std::process::Command::new("explorer.exe")
            .arg("ms-settings:privacy-microphone")
            .spawn();
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let result: std::io::Result<()> = Err(std::io::Error::other(
            "opening microphone settings is not supported on this platform",
        ));
        match result {
            Ok(_) => self.set_status("Opened microphone privacy settings", false),
            Err(error) => {
                self.set_status(format!("Could not open microphone settings: {error}"), true)
            }
        }
    }

    #[cfg(target_os = "windows")]
    fn check_windows_microphone_permission(&mut self) {
        if self.mic_permission_checked {
            return;
        }
        let status = windows_microphone_status();
        self.windows_mic_status = status.summary();
        self.mic_permission_checked = true;
        let should_prompt = status.blocked || !self.config.misc.windows_microphone_prompted;
        if should_prompt {
            self.show_microphone_prompt = true;
            self.config.misc.windows_microphone_prompted = true;
            if status.blocked {
                self.set_status(
                    format!(
                        "Microphone blocked: {}",
                        status
                            .blocked_reason
                            .unwrap_or_else(|| "Windows privacy settings".into())
                    ),
                    true,
                );
            }
        }
    }

    pub(crate) fn refresh_windows_microphone_status(&mut self) {
        #[cfg(target_os = "windows")]
        {
            self.audio.probe_windows_microphone();
            let status = windows_microphone_status();
            self.windows_mic_status = status.summary();
            if status.blocked {
                self.show_toast(
                    format!(
                        "Microphone blocked: {}",
                        status
                            .blocked_reason
                            .unwrap_or_else(|| "Windows privacy settings".into())
                    ),
                    true,
                );
            } else {
                self.show_toast("Microphone permission is allowed in Windows", false);
            }
        }
    }

    pub(crate) fn sync_audio(&mut self) {
        self.audio
            .configure(EngineConfig::from_config(&self.config, self.crossfader));
        self.audio
            .delay
            .configure(self.config.stream.delay_enabled, self.config.stream.delay_s);
        if let Ok(mut guard) = self.now_playing.write()
            && guard.as_str() != self.config.current_song
        {
            *guard = self.config.current_song.clone();
        }
    }

    pub(crate) fn sync_midi(&mut self) {
        let signature = format!("{}|{}", self.config.midi.enabled, self.config.midi.device);
        if signature == self.midi_signature {
            return;
        }
        self.midi_signature = signature;
        self.midi_listener = None;
        if !self.config.midi.enabled {
            return;
        }
        match midi::open(&self.config.midi.device) {
            Ok(listener) => {
                if self.config.midi.device.trim().is_empty() {
                    self.config.midi.device = listener.device.clone();
                }
                self.set_status(format!("MIDI connected: {}", listener.device), false);
                self.midi_listener = Some(listener);
            }
            Err(error) => self.set_status(format!("MIDI unavailable: {error}"), true),
        }
    }

    pub(crate) fn sync_station_runtime(&mut self) {
        self.station_runtime
            .retain(|id, _| self.config.stations.iter().any(|station| station.id == *id));
        for station in &self.config.stations {
            self.station_runtime.entry(station.id).or_default();
        }
        self.station_handles
            .retain(|id, _| self.config.stations.iter().any(|station| station.id == *id));
        if !self
            .config
            .stations
            .iter()
            .any(|station| station.id == self.selected_station)
        {
            self.selected_station = self
                .config
                .stations
                .first()
                .map(|station| station.id)
                .unwrap_or(0);
        }
        if !self
            .config
            .servers
            .iter()
            .any(|server| server.id == self.selected_server)
        {
            self.selected_server = self
                .config
                .servers
                .first()
                .map(|server| server.id)
                .unwrap_or(0);
        }
        if !self
            .config
            .encoders
            .iter()
            .any(|encoder| encoder.id == self.selected_encoder)
        {
            self.selected_encoder = self
                .config
                .encoders
                .first()
                .map(|encoder| encoder.id)
                .unwrap_or(0);
        }
    }

    pub(crate) fn set_status(&mut self, message: impl Into<String>, error: bool) {
        let message = message.into();
        self.status_message = message.clone();
        self.status_error = error;
        self.status_at = Instant::now();
        let line = format!(
            "{} {}{}",
            Local::now().format("%H:%M:%S"),
            if error { "ERROR: " } else { "" },
            message
        );
        self.log.push_back(line);
        while self.log.len() > 500 {
            self.log.pop_front();
        }
    }

    pub(crate) fn show_toast(&mut self, message: impl Into<String>, error: bool) {
        let message = message.into();
        if let Some(existing) = self
            .toasts
            .iter_mut()
            .find(|toast| toast.message == message)
        {
            existing.created = Instant::now();
            existing.error = error;
            return;
        }
        self.toasts.push(Toast {
            message,
            error,
            created: Instant::now(),
        });
        while self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    fn draw_toasts(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        self.toasts.retain(|toast| {
            now.duration_since(toast.created)
                < if toast.error {
                    Duration::from_secs(7)
                } else {
                    Duration::from_secs(4)
                }
        });
        if self.toasts.is_empty() {
            return;
        }
        let palette = self.palette;
        egui::Area::new(egui::Id::new("buttno-toasts"))
            .order(egui::Order::Foreground)
            .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-16.0, -38.0))
            .show(ctx, |ui| {
                ui.set_max_width(380.0);
                ui.vertical(|ui| {
                    for toast in &self.toasts {
                        let border = if toast.error {
                            palette.danger
                        } else {
                            palette.success
                        };
                        let text_color = if toast.error {
                            palette.danger
                        } else {
                            palette.text
                        };
                        egui::Frame::new()
                            .fill(palette.panel)
                            .stroke(Stroke::new(1.0_f32, border))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(12, 9))
                            .show(ui, |ui| {
                                ui.set_max_width(360.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&toast.message).size(12.0).color(text_color),
                                    )
                                    .wrap(),
                                );
                            });
                    }
                });
            });
    }

    fn notify(&self, title: &str, message: &str, allowed: bool) {
        if !allowed {
            return;
        }
        if self.config.notifications.sound {
            let _ = std::process::Command::new("afplay")
                .arg("/System/Library/Sounds/Glass.aiff")
                .spawn();
        }
        if cfg!(target_os = "macos") {
            let script = format!(
                "display notification \"{}\" with title \"{}\"",
                message.replace('"', "'"),
                title.replace('"', "'")
            );
            let _ = std::process::Command::new("osascript")
                .arg("-e")
                .arg(script)
                .spawn();
        }
    }

    pub(crate) fn any_connected(&self) -> bool {
        self.station_runtime
            .values()
            .any(|runtime| runtime.state == ConnectionState::Connected)
    }

    pub(crate) fn controls_locked(&self) -> bool {
        self.locked || (self.config.security.lock_while_streaming && self.any_connected())
    }

    pub(crate) fn any_connecting(&self) -> bool {
        self.station_runtime
            .values()
            .any(|runtime| runtime.state == ConnectionState::Connecting)
    }

    pub(crate) fn is_recording(&self) -> bool {
        self.recording_handle.is_some()
    }

    pub(crate) fn process_events(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                EngineEvent::StationConnected { id, message } => {
                    let runtime = self.station_runtime.entry(id).or_default();
                    runtime.state = ConnectionState::Connected;
                    runtime.message = message.clone();
                    runtime.connected_at = Some(Instant::now());
                    self.set_status(message.clone(), false);
                    self.show_toast(message.clone(), false);
                    let notify = self.config.notifications.connect;
                    self.notify("BUTTno", &message, notify);
                    self.send_station_metadata(id);
                }
                EngineEvent::StationDisconnected { id } => {
                    let runtime = self.station_runtime.entry(id).or_default();
                    runtime.state = ConnectionState::Disconnected;
                    runtime.message = "Disconnected".into();
                    runtime.connected_at = None;
                    runtime.listeners = 0;
                    self.show_toast("Disconnected from server", true);
                    let notify = self.config.notifications.disconnect;
                    self.notify("BUTTno", "Disconnected from server", notify);
                }
                EngineEvent::StationError { id, message } => {
                    let runtime = self.station_runtime.entry(id).or_default();
                    runtime.state = ConnectionState::Error;
                    runtime.message = message.clone();
                    runtime.connected_at = None;
                    self.set_status(message.clone(), true);
                    self.show_toast(message.clone(), true);
                    let notify = self.config.notifications.errors;
                    self.notify("BUTTno connection error", &message, notify);
                }
                EngineEvent::CertificateError { server_id, message } => {
                    self.certificate_prompt = Some((server_id, message));
                    self.show_toast("TLS certificate requires trust confirmation", true);
                }
                EngineEvent::RecordingStarted { path } => {
                    self.recording_path = Some(path.clone());
                    self.recording_error = None;
                    if self.recording_started.is_none() {
                        self.recording_started = Some(Instant::now());
                    }
                    self.set_status(format!("Recording to {}", path.display()), false);
                    self.show_toast("Recording started", false);
                    let notify = self.config.notifications.recording;
                    self.notify("BUTTno", "Recording started", notify);
                }
                EngineEvent::RecordingSplit { path } => {
                    self.recording_path = Some(path.clone());
                    self.set_status(format!("Recording split to {}", path.display()), false);
                    let name = path
                        .file_name()
                        .and_then(|value| value.to_str())
                        .unwrap_or("recording");
                    self.show_toast(format!("Recording split: {name}"), false);
                }
                EngineEvent::RecordingStopped { path, error } => {
                    self.recording_error = error.clone();
                    self.recording_started = None;
                    self.recording_handle = None;
                    if let Some(error) = error {
                        self.set_status(format!("Recording failed: {error}"), true);
                        self.show_toast(format!("Recording failed: {error}"), true);
                    } else {
                        let target = if path.as_os_str().is_empty() {
                            self.recording_path.clone().unwrap_or_default()
                        } else {
                            path
                        };
                        self.set_status(format!("Saved recording to {}", target.display()), false);
                        let name = target
                            .file_name()
                            .and_then(|value| value.to_str())
                            .unwrap_or("recording");
                        self.show_toast(format!("Recording saved: {name}"), false);
                        let notify = self.config.notifications.recording;
                        self.notify("BUTTno", "Recording saved", notify);
                    }
                }
                EngineEvent::MetadataUpdated {
                    station_id,
                    message,
                } => {
                    self.set_status(format!("Station #{station_id}: {message}"), false);
                }
                EngineEvent::ListenersUpdated {
                    station_id,
                    listeners,
                } => {
                    if station_id == 0 {
                        self.listener_inflight = false;
                    } else if let Some(runtime) = self.station_runtime.get_mut(&station_id) {
                        runtime.listeners = listeners;
                    }
                }
                EngineEvent::AutoSong { source, song } => {
                    self.song_fetch_inflight = false;
                    if song.trim().is_empty() {
                        continue;
                    }
                    let from_status = format!("Song updated from {source}");
                    self.schedule_auto_song(song);
                    self.set_status(from_status, false);
                }
                EngineEvent::Status { message, error } => {
                    self.set_status(message.clone(), error);
                    if error {
                        self.show_toast(message, true);
                    } else if message.starts_with("Connection") {
                        self.show_toast(message, false);
                    }
                }
                EngineEvent::UpdateChecked { manifest, error } => {
                    self.update_checking = false;
                    if let Some(error) = error {
                        self.update_status = format!("Update check failed: {error}");
                        self.update_error = true;
                        if self.update_check_manual {
                            self.set_status(self.update_status.clone(), true);
                            self.show_toast(self.update_status.clone(), true);
                        }
                    } else if let Some(manifest) = manifest {
                        let newer = crate::update::is_newer(
                            &manifest.version,
                            crate::update::current_version(),
                        );
                        if newer {
                            let has_asset =
                                manifest.asset_for(crate::update::platform_key()).is_some();
                            self.update_status = if has_asset {
                                format!("Version {} is available.", manifest.version)
                            } else {
                                format!(
                                    "Version {} is available, but this platform has no download in the manifest.",
                                    manifest.version
                                )
                            };
                            self.update_error = false;
                            self.set_status(
                                format!("Update available: version {}", manifest.version),
                                false,
                            );
                            self.show_toast(
                                format!("Update available: version {}", manifest.version),
                                false,
                            );
                        } else {
                            self.update_status = format!(
                                "You are running the latest version ({}).",
                                crate::update::current_version()
                            );
                            self.update_error = false;
                            if self.update_check_manual {
                                self.set_status(self.update_status.clone(), false);
                                self.show_toast(self.update_status.clone(), false);
                            }
                        }
                        self.update_manifest = Some(manifest);
                    }
                    self.update_check_manual = false;
                }
                EngineEvent::UpdateDownloaded { path, error } => {
                    self.update_downloading = false;
                    if let Some(error) = error {
                        self.update_status = format!("Update download failed: {error}");
                        self.update_error = true;
                        self.set_status(self.update_status.clone(), true);
                        self.show_toast(self.update_status.clone(), true);
                    } else if let Some(path) = path {
                        self.update_status =
                            format!("Update downloaded and SHA-256 verified: {}", path.display());
                        self.update_error = false;
                        self.update_downloaded = Some(path.clone());
                        self.set_status(format!("Update downloaded to {}", path.display()), false);
                        self.show_toast("Update downloaded and SHA-256 verified", false);
                    }
                }
            }
        }
    }

    pub(crate) fn check_for_updates(&mut self) {
        if self.update_checking || self.update_downloading {
            return;
        }
        let url = crate::update::DEFAULT_MANIFEST_URL.to_string();
        self.update_checking = true;
        self.update_error = false;
        self.update_status = "Checking for updates...".into();
        let runtime = self.runtime.clone();
        let events = self.event_tx.clone();
        runtime.spawn(async move {
            match crate::update::fetch_manifest(&url).await {
                Ok(manifest) => {
                    let _ = events.send(EngineEvent::UpdateChecked {
                        manifest: Some(manifest),
                        error: None,
                    });
                }
                Err(error) => {
                    let _ = events.send(EngineEvent::UpdateChecked {
                        manifest: None,
                        error: Some(format!("{error:#}")),
                    });
                }
            }
        });
    }

    pub(crate) fn download_update(&mut self) {
        if self.update_downloading {
            return;
        }
        let Some(manifest) = self.update_manifest.clone() else {
            self.update_status = "Check for updates first.".into();
            self.update_error = true;
            return;
        };
        if !crate::update::is_newer(&manifest.version, crate::update::current_version()) {
            self.update_status = "No newer version is available.".into();
            self.update_error = false;
            return;
        }
        let Some(asset) = manifest.asset_for(crate::update::platform_key()) else {
            self.update_status =
                "No download is published for this platform in the manifest.".into();
            self.update_error = true;
            return;
        };
        if asset.sha256.trim().is_empty() {
            self.update_status =
                "The manifest entry has no SHA-256 checksum, so the download was refused.".into();
            self.update_error = true;
            return;
        }
        self.update_downloading = true;
        self.update_error = false;
        self.update_downloaded = None;
        self.update_status = "Downloading update and verifying SHA-256...".into();
        let runtime = self.runtime.clone();
        let events = self.event_tx.clone();
        let version = manifest.version.clone();
        runtime.spawn(async move {
            match crate::update::download_asset(&asset, &version).await {
                Ok(path) => {
                    let _ = events.send(EngineEvent::UpdateDownloaded {
                        path: Some(path),
                        error: None,
                    });
                }
                Err(error) => {
                    let _ = events.send(EngineEvent::UpdateDownloaded {
                        path: None,
                        error: Some(format!("{error:#}")),
                    });
                }
            }
        });
    }

    pub(crate) fn open_update_download(&mut self) {
        let Some(path) = self.update_downloaded.clone() else {
            return;
        };
        match crate::update::open_downloaded(&path) {
            Ok(()) => self.set_status(format!("Opened update at {}", path.display()), false),
            Err(error) => self.set_status(format!("Could not open update: {error:#}"), true),
        }
    }

    fn tick_updates(&mut self) {
        if !self.update_auto_checked {
            self.update_auto_checked = true;
            if self.config.misc.check_updates {
                self.check_for_updates();
            }
        }
    }

    pub(crate) fn connect_station(&mut self, id: u64) {
        if self.locked {
            let message = "Unlock BUTTno before connecting".to_string();
            self.set_status(message.clone(), true);
            self.show_toast(message, true);
            return;
        }
        if self.station_runtime.get(&id).is_some_and(|current| {
            matches!(
                current.state,
                ConnectionState::Connected | ConnectionState::Connecting
            )
        }) {
            return;
        }
        let Some(station) = self
            .config
            .stations
            .iter()
            .find(|station| station.id == id)
            .cloned()
        else {
            return;
        };
        if !station.enabled {
            let message = format!("Station {} is disabled", station.name);
            self.set_status(message.clone(), true);
            self.show_toast(message, true);
            return;
        }
        let Some(server) = self.config.server(station.server_id).cloned() else {
            let message = format!("Station {} has no server configuration", station.name);
            self.set_status(message.clone(), true);
            self.show_toast(message, true);
            return;
        };
        let Some(mut encoder) = self.config.encoder(station.encoder_id).cloned() else {
            let message = format!("Station {} has no encoder configuration", station.name);
            self.set_status(message.clone(), true);
            self.show_toast(message, true);
            return;
        };
        encoder.channels = if self
            .config
            .audio
            .stream_channels
            .eq_ignore_ascii_case("Mono")
        {
            1
        } else {
            2
        };
        if let Some(old) = self.station_handles.remove(&id) {
            old.token.cancel();
        }
        let runtime = self.station_runtime.entry(id).or_default();
        runtime.state = ConnectionState::Connecting;
        runtime.message = "Connecting".into();
        let params = StreamParams {
            station,
            server,
            encoder,
            settings: self.config.stream.clone(),
            engine_rate: self.config.audio.sample_rate,
            tls_ca_path: self.config.tls.ca_path.clone(),
            now_playing: self.now_playing.clone(),
        };
        let handle = engine::spawn_stream(
            self.runtime.clone(),
            params,
            self.audio.stream_tx.clone(),
            self.event_tx.clone(),
        );
        self.station_handles.insert(id, handle);
    }

    fn station_name(&self, id: u64) -> String {
        self.config
            .stations
            .iter()
            .find(|station| station.id == id)
            .map(|station| station.name.clone())
            .unwrap_or_else(|| format!("Station #{id}"))
    }

    fn disconnect_station_core(&mut self, id: u64) -> bool {
        let mut was_active = false;
        if let Some(handle) = self.station_handles.remove(&id) {
            handle.token.cancel();
            was_active = true;
        }
        let runtime = self.station_runtime.entry(id).or_default();
        if matches!(
            runtime.state,
            ConnectionState::Connected | ConnectionState::Connecting
        ) {
            was_active = true;
        }
        runtime.state = ConnectionState::Disconnected;
        runtime.message = "Disconnected".into();
        runtime.connected_at = None;
        runtime.listeners = 0;
        was_active
    }

    pub(crate) fn disconnect_station(&mut self, id: u64) {
        let name = self.station_name(id);
        if self.disconnect_station_core(id) {
            self.show_toast(format!("Disconnected {name}"), false);
        }
    }

    pub(crate) fn connect_all(&mut self) {
        let ids: Vec<u64> = self
            .config
            .stations
            .iter()
            .filter(|station| station.enabled)
            .map(|station| station.id)
            .collect();
        if ids.is_empty() {
            self.show_toast("No enabled stations to connect", true);
            return;
        }
        for id in ids {
            self.connect_station(id);
        }
    }

    pub(crate) fn disconnect_all(&mut self) {
        let ids: Vec<u64> = self
            .config
            .stations
            .iter()
            .filter(|station| station.enabled)
            .map(|station| station.id)
            .collect();
        let mut any = false;
        for id in ids {
            any |= self.disconnect_station_core(id);
        }
        if any {
            self.show_toast("Disconnected all enabled stations", false);
        }
    }

    fn selected_server_name(&self) -> String {
        self.config
            .stations
            .iter()
            .find(|station| station.id == self.selected_station)
            .and_then(|station| self.config.server(station.server_id))
            .map(|server| server.name.clone())
            .or_else(|| {
                self.config
                    .servers
                    .first()
                    .map(|server| server.name.clone())
            })
            .unwrap_or_default()
    }

    pub(crate) fn start_recording(&mut self) {
        if self.recording_handle.is_some() || self.recording_started.is_some() {
            return;
        }
        if self.locked {
            self.set_status("Unlock BUTTno before recording", true);
            self.show_toast("Unlock BUTTno before recording", true);
            return;
        }
        let mut encoder = self
            .config
            .encoder(self.config.recording.encoder_id)
            .cloned();
        if let Some(encoder) = &mut encoder {
            encoder.channels = if self
                .config
                .audio
                .record_channels
                .eq_ignore_ascii_case("Mono")
            {
                1
            } else {
                2
            };
        }
        let handle = engine::spawn_recording(
            self.runtime.clone(),
            self.config.recording.clone(),
            encoder,
            self.selected_server_name(),
            self.audio.record_tx.clone(),
            self.config.audio.sample_rate,
            self.event_tx.clone(),
        );
        self.recording_handle = Some(handle);
        self.recording_started = Some(Instant::now());
        self.recording_path = None;
        self.recording_error = None;
        self.set_status("Starting recording", false);
    }

    pub(crate) fn stop_recording(&mut self) {
        if let Some(handle) = self.recording_handle.take() {
            handle.token.cancel();
            self.set_status("Finalizing recording", false);
        }
    }

    pub(crate) fn split_recording(&mut self) {
        if let Some(handle) = &self.recording_handle {
            handle.split.notify_one();
            self.set_status("Splitting recording", false);
            self.show_toast("Splitting recording", false);
        } else {
            self.show_toast("Not recording", true);
        }
    }

    pub(crate) fn request_disconnect_all(&mut self) {
        let active = self.config.stations.iter().any(|station| {
            station.enabled
                && self
                    .station_runtime
                    .get(&station.id)
                    .is_some_and(|runtime| {
                        matches!(
                            runtime.state,
                            ConnectionState::Connected | ConnectionState::Connecting
                        )
                    })
        });
        if !active {
            self.show_toast("No enabled stations are connected", true);
            return;
        }
        if self.config.stream.confirm_disconnect {
            self.show_confirm_disconnect = true;
        } else {
            self.disconnect_all();
        }
    }

    pub(crate) fn request_stop_recording(&mut self) {
        if !self.is_recording() {
            self.show_toast("Not recording", true);
            return;
        }
        if self.config.recording.confirm_stop_shortcut {
            self.show_confirm_stop = true;
        } else {
            self.stop_recording();
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if self.locked || ctx.wants_keyboard_input() {
            return;
        }
        let (connect_all, disconnect_all, start_recording, stop_recording) = ctx.input(|input| {
            let base = input.modifiers.command && input.modifiers.shift;
            (
                base && input.key_pressed(egui::Key::C),
                base && input.key_pressed(egui::Key::D),
                base && input.key_pressed(egui::Key::R),
                base && input.key_pressed(egui::Key::S),
            )
        });
        if connect_all {
            self.connect_all();
        }
        if disconnect_all {
            self.request_disconnect_all();
        }
        if start_recording {
            if self.is_recording() {
                self.show_toast("Recording is already running", true);
            } else {
                self.start_recording();
            }
        }
        if stop_recording {
            self.request_stop_recording();
        }
    }

    pub(crate) fn update_song(&mut self) {
        let song = self.config.current_song.trim().to_string();
        if song.is_empty() {
            self.set_status("Enter a song title before updating metadata", true);
            self.show_toast("Enter a song title first", true);
            return;
        }
        let connected = self.any_connected();
        self.apply_song_now(song.clone());
        if connected {
            self.set_status(format!("Updating song to: {song}"), false);
            self.show_toast("Song title updated", false);
        } else {
            self.set_status("Song name updated (not connected to a station)", false);
            self.show_toast("Song title updated locally", false);
        }
    }

    fn send_station_metadata(&mut self, station_id: u64) {
        let song = self.config.current_song.trim().to_string();
        if song.is_empty() {
            return;
        }
        let Some(station) = self
            .config
            .stations
            .iter()
            .find(|station| station.id == station_id)
        else {
            return;
        };
        let Some(server) = self.config.server(station.server_id).cloned() else {
            return;
        };
        let ca_path = self.config.tls.ca_path.clone();
        let runtime = self.runtime.clone();
        let events = self.event_tx.clone();
        runtime.spawn(async move {
            match engine::update_metadata(&server, &song, &ca_path).await {
                Ok(()) => {
                    let _ = events.send(EngineEvent::MetadataUpdated {
                        station_id,
                        message: "Metadata updated".into(),
                    });
                }
                Err(error) => {
                    let _ = events.send(EngineEvent::Status {
                        message: format!("Metadata update failed: {error:#}"),
                        error: true,
                    });
                }
            }
        });
    }

    fn send_song_metadata(&mut self, song: &str) {
        let mut targets = Vec::new();
        for (id, runtime) in &self.station_runtime {
            if runtime.state != ConnectionState::Connected {
                continue;
            }
            let Some(station) = self
                .config
                .stations
                .iter()
                .find(|station| station.id == *id)
            else {
                continue;
            };
            let Some(server) = self.config.server(station.server_id).cloned() else {
                continue;
            };
            targets.push((*id, server));
        }
        if targets.is_empty() {
            return;
        }
        let tls_ca_path = self.config.tls.ca_path.clone();
        for (station_id, server) in targets {
            let runtime = self.runtime.clone();
            let events = self.event_tx.clone();
            let song = song.to_string();
            let ca_path = tls_ca_path.clone();
            runtime.spawn(async move {
                match engine::update_metadata(&server, &song, &ca_path).await {
                    Ok(()) => {
                        let _ = events.send(EngineEvent::MetadataUpdated {
                            station_id,
                            message: "Metadata updated".into(),
                        });
                    }
                    Err(error) => {
                        let _ = events.send(EngineEvent::Status {
                            message: format!("Metadata update failed: {error:#}"),
                            error: true,
                        });
                    }
                }
            });
        }
    }

    fn apply_song_now(&mut self, song: String) {
        self.config.current_song = song.clone();
        if let Ok(mut guard) = self.now_playing.write() {
            *guard = song.clone();
        }
        self.send_song_metadata(&song);
    }

    fn transform_auto_song(&self, raw: &str) -> Option<String> {
        let mut song = raw.trim().to_string();
        if song.is_empty() {
            return None;
        }
        if self.config.song.remove_parentheses {
            while let Some(start) = song.find('(') {
                if let Some(relative_end) = song[start..].find(')') {
                    song.replace_range(start..start + relative_end + 1, "");
                } else {
                    break;
                }
            }
        }
        let mut artist = String::new();
        let mut title = song.clone();
        if let Some((left, right)) = song.split_once(" - ") {
            artist = left.trim().to_string();
            title = right.trim().to_string();
        }
        if self.config.song.uppercase {
            artist = artist.to_uppercase();
            title = title.to_uppercase();
        }
        let fallback_artist = self.config.song.fallback_artist.trim();
        let fallback_title = self.config.song.fallback_title.trim();
        if artist.is_empty() && !fallback_artist.is_empty() {
            artist = fallback_artist.to_string();
        }
        if title.is_empty() && !fallback_title.is_empty() {
            title = fallback_title.to_string();
        }
        let combined = if artist.is_empty() {
            title
        } else if title.is_empty() {
            artist
        } else {
            format!("{artist} - {title}")
        };
        let combined = format!(
            "{}{}{}",
            self.config.song.prefix, combined, self.config.song.suffix
        );
        Some(combined.trim().to_string()).filter(|value| !value.is_empty())
    }

    fn schedule_auto_song(&mut self, raw: String) {
        let Some(song) = self.transform_auto_song(&raw) else {
            return;
        };
        let delay = self.config.song.delay_s;
        if delay > 0 {
            self.pending_song_updates
                .push((Instant::now() + Duration::from_secs(u64::from(delay)), song));
        } else {
            self.apply_song_if_changed(song);
        }
    }

    fn apply_song_if_changed(&mut self, song: String) {
        if self.config.song.update_on_change && self.config.current_song == song {
            return;
        }
        self.apply_song_now(song);
    }

    pub(crate) fn open_recording_folder(&mut self) {
        if let Err(error) = std::fs::create_dir_all(&self.config.recording.folder) {
            self.set_status(format!("Could not open recordings folder: {error}"), true);
            return;
        }
        let result = std::process::Command::new("open")
            .arg(&self.config.recording.folder)
            .spawn();
        if let Err(error) = result {
            self.set_status(format!("Could not open recordings folder: {error}"), true);
        }
    }

    pub(crate) fn play_next_show_track(&mut self) {
        if self.show_list.is_empty() {
            self.show_running = false;
            self.show_started = None;
            return;
        }
        let index = self.show_index % self.show_list.len();
        let path = self.show_list[index].clone();
        self.show_index = (self.show_index + 1) % self.show_list.len();
        self.load_track(self.active_deck, path, false);
    }

    pub(crate) fn tick_player(&mut self) {
        let mut ended = false;
        let mut repeats = Vec::new();
        for (index, deck) in self.decks.iter_mut().enumerate() {
            let now = Instant::now();
            let elapsed = now.duration_since(deck.last_tick).as_secs_f64();
            deck.last_tick = now;
            if deck
                .player
                .as_ref()
                .is_some_and(|player| !player.is_paused())
            {
                deck.position += elapsed;
            }
            if deck.player.as_ref().is_some_and(|player| player.empty()) && deck.position > 0.0 {
                if deck.repeat {
                    if let Some(path) = deck.path.clone() {
                        repeats.push((index, path));
                    }
                } else {
                    deck.player = None;
                    deck.position = deck.duration;
                    ended = true;
                }
            }
        }
        for (index, path) in repeats {
            self.load_track(index, path, false);
        }
        if ended && self.show_running {
            self.play_next_show_track();
        }
        let left = ((100.0 - self.crossfader) / 100.0).sqrt();
        let right = (self.crossfader / 100.0).sqrt();
        let gain = engine::db_to_gain(
            self.config
                .mixer
                .get(MIXER_PLAYER)
                .map(|channel| channel.gain_db)
                .unwrap_or(0.0),
        );
        if let Some(player) = &self.decks[0].player {
            player.set_volume(gain * left);
        }
        if let Some(player) = &self.decks[1].player {
            player.set_volume(gain * right);
        }
    }

    pub(crate) fn load_track(&mut self, deck_index: usize, path: PathBuf, add_to_library: bool) {
        let Some(output) = &self.player_output else {
            self.set_status("Audio output is unavailable", true);
            return;
        };
        let file = match std::fs::File::open(&path) {
            Ok(file) => file,
            Err(error) => {
                self.set_status(format!("Could not open audio file: {error}"), true);
                return;
            }
        };
        let decoder = match Decoder::new(file) {
            Ok(decoder) => decoder,
            Err(error) => {
                self.set_status(format!("Could not decode audio file: {error}"), true);
                return;
            }
        };
        let duration = decoder
            .total_duration()
            .map(|duration| duration.as_secs_f64())
            .unwrap_or(0.0);
        let filename = path
            .file_stem()
            .and_then(|name| name.to_str())
            .unwrap_or("Track")
            .to_string();
        let (title, artist) = filename.split_once(" - ").map_or_else(
            || (filename.clone(), String::new()),
            |(artist, title)| (title.to_string(), artist.to_string()),
        );
        let player = Player::connect_new(output.mixer());
        player.set_volume(engine::db_to_gain(
            self.config
                .mixer
                .get(MIXER_PLAYER)
                .map(|channel| channel.gain_db)
                .unwrap_or(0.0),
        ));
        let rate = NonZero::new(self.config.audio.sample_rate.max(8_000))
            .unwrap_or(NonZero::new(48_000).unwrap());
        let uniform = rodio::source::UniformSourceIterator::new(
            decoder,
            NonZero::new(2_u16).unwrap_or(NonZero::new(1).unwrap()),
            rate,
        );
        let tapped = TapSource {
            inner: uniform,
            pending_left: None,
            queue: self.audio.player_queue.clone(),
        };
        player.append(tapped);
        player.play();
        let seed = std::fs::read(&path)
            .map(|bytes| {
                bytes.iter().fold(1_u64, |acc, byte| {
                    acc.wrapping_mul(31).wrapping_add(*byte as u64)
                })
            })
            .unwrap_or(1);
        let deck = &mut self.decks[deck_index];
        deck.player = Some(player);
        deck.path = Some(path.clone());
        deck.title = title.clone();
        deck.artist = artist.clone();
        deck.duration = duration;
        deck.position = 0.0;
        deck.last_tick = Instant::now();
        deck.waveform_seed = seed;
        self.active_deck = deck_index;
        if add_to_library && !self.library.iter().any(|track| track.path == path) {
            self.library.push(Track {
                path,
                title,
                artist,
                duration,
            });
        }
        self.set_status("Track loaded", false);
    }

    pub(crate) fn choose_track(&mut self, deck_index: usize) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter(
                "Audio",
                &["mp3", "m4a", "aac", "wav", "flac", "ogg", "opus", "aiff"],
            )
            .pick_file()
        {
            self.load_track(deck_index, path, true);
        }
    }

    pub(crate) fn play_soundboard(&mut self, index: usize) {
        let Some(output) = &self.player_output else {
            return;
        };
        let Some(path) = self.soundboard[index].clone() else {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Audio", &["mp3", "wav", "flac", "ogg", "m4a"])
                .pick_file()
            {
                self.soundboard[index] = Some(path);
            }
            return;
        };
        let Ok(file) = std::fs::File::open(path) else {
            return;
        };
        let Ok(decoder) = Decoder::new(file) else {
            return;
        };
        let player = Player::connect_new(output.mixer());
        let rate = NonZero::new(self.config.audio.sample_rate.max(8_000))
            .unwrap_or(NonZero::new(48_000).unwrap());
        let uniform = rodio::source::UniformSourceIterator::new(
            decoder,
            NonZero::new(2_u16).unwrap_or(NonZero::new(1).unwrap()),
            rate,
        );
        let tapped = TapSource {
            inner: uniform,
            pending_left: None,
            queue: self.audio.player_queue.clone(),
        };
        player.append(tapped);
        player.play();
        self.soundboard_players[index] = Some(player);
    }

    pub(crate) fn tick_scheduler(&mut self) {
        let now = Local::now();
        let weekday = now.weekday().num_days_from_monday() as usize;
        let time = format!("{:02}:{:02}", now.hour(), now.minute());
        let date = now.format("%Y-%m-%d %H:%M").to_string();
        let actions: Vec<ScheduleAction> = self
            .config
            .scheduler
            .iter_mut()
            .filter_map(|event| {
                if !event.enabled
                    || !event.days[weekday]
                    || event.time != time
                    || event.last_fired.as_deref() == Some(&date)
                {
                    return None;
                }
                event.last_fired = Some(date.clone());
                Some(event.action)
            })
            .collect();
        for action in actions {
            match action {
                ScheduleAction::StartStreaming => self.connect_all(),
                ScheduleAction::StopStreaming => self.disconnect_all(),
                ScheduleAction::StartRecording => self.start_recording(),
                ScheduleAction::StopRecording => self.stop_recording(),
                ScheduleAction::StartShow => {
                    self.show_running = true;
                    self.show_started = Some(Instant::now());
                }
                ScheduleAction::StopShow => {
                    self.show_running = false;
                    self.show_started = None;
                }
            }
        }
    }

    pub(crate) fn tick_automation(&mut self) {
        if !self.auto_start_checked {
            self.auto_start_checked = true;
            if self.config.stream.auto_start {
                self.connect_all();
            }
        }
        let auto_record = self.config.recording.auto_record_enabled;
        if !self.record_launch_checked {
            self.record_launch_checked = true;
            if auto_record && self.config.recording.auto_start_launch {
                self.start_recording();
            }
        }
        let now = Instant::now();
        let any_connected = self.any_connected();
        let any_connecting = self.any_connecting();
        if auto_record
            && self.config.recording.auto_start_connecting
            && any_connecting
            && !self.was_any_connecting
            && !self.is_recording()
        {
            self.start_recording();
        }
        if auto_record
            && self.config.recording.auto_start_connected
            && any_connected
            && !self.was_any_connected
            && !self.is_recording()
        {
            self.start_recording();
        }
        if auto_record
            && self.config.recording.auto_stop_disconnected
            && self.was_any_connected
            && !any_connected
            && !any_connecting
            && self.is_recording()
        {
            self.stop_recording();
        }
        let rms = self.audio.rms_db();
        let signal_present = rms > self.config.audio.signal_threshold_db;
        let signal_absent = rms < self.config.audio.silence_threshold_db;
        if signal_present {
            self.signal_above_since.get_or_insert(now);
            self.signal_below_since = None;
        } else {
            self.signal_above_since = None;
        }
        if signal_absent {
            self.signal_below_since.get_or_insert(now);
        } else {
            self.signal_below_since = None;
        }
        if self.config.stream.start_on_signal
            && !any_connected
            && !any_connecting
            && self.config.audio.signal_threshold_db <= rms
            && self.signal_above_since.is_some_and(|since| {
                now.duration_since(since).as_secs_f32() >= self.config.stream.start_signal_s
            })
        {
            self.connect_all();
        }
        if self.config.stream.stop_on_silence
            && any_connected
            && self.config.audio.silence_threshold_db >= rms
            && self.signal_below_since.is_some_and(|since| {
                now.duration_since(since).as_secs_f32() >= self.config.stream.stop_silence_s
            })
        {
            self.disconnect_all();
        }
        if auto_record
            && self.config.recording.start_on_signal
            && !self.is_recording()
            && self.config.audio.signal_threshold_db <= rms
            && self.signal_above_since.is_some_and(|since| {
                now.duration_since(since).as_secs_f32() >= self.config.recording.start_signal_s
            })
        {
            self.start_recording();
        }
        if auto_record
            && self.config.recording.stop_on_silence
            && self.is_recording()
            && self.config.audio.silence_threshold_db >= rms
            && self.signal_below_since.is_some_and(|since| {
                now.duration_since(since).as_secs_f32() >= self.config.recording.stop_silence_s
            })
        {
            self.stop_recording();
        }
        self.was_any_connected = any_connected;
        self.was_any_connecting = any_connecting;
        self.tick_song_sources();
        self.tick_listeners();
        self.tick_display_cycle();
    }

    fn tick_display_cycle(&mut self) {
        let active = self.any_connected() || self.is_recording();
        if !active {
            self.display_cycle = 0;
            self.display_cycle_at = Instant::now();
        } else if self.config.misc.cycle_display_5s
            && self.display_cycle_at.elapsed() >= Duration::from_secs(5)
        {
            self.display_cycle = (self.display_cycle + 1) % 6;
            self.display_cycle_at = Instant::now();
        }
    }

    fn tick_song_sources(&mut self) {
        let now = Instant::now();
        if self.config.song.file_enabled && !self.config.song.file_path.as_os_str().is_empty() {
            let path = self.config.song.file_path.clone();
            if let Some(modified) = engine::file_modified(&path)
                && self.last_song_file_mtime != Some(modified)
            {
                self.last_song_file_mtime = Some(modified);
                if let Some(song) =
                    engine::fetch_song_from_file(&path, self.config.song.read_last_line)
                {
                    self.schedule_auto_song(song);
                }
            }
        } else {
            self.last_song_file_mtime = None;
        }
        let url_enabled = self.config.song.url_enabled && !self.config.song.url.trim().is_empty();
        let player_enabled = self.config.song.player_enabled;
        let interval = Duration::from_secs(self.config.song.update_interval_s.max(1) as u64);
        if (url_enabled || player_enabled)
            && !self.song_fetch_inflight
            && now.duration_since(self.last_song_poll) >= interval
        {
            self.last_song_poll = now;
            self.song_fetch_inflight = true;
            let runtime = self.runtime.clone();
            let events = self.event_tx.clone();
            let url = if url_enabled {
                Some(self.config.song.url.clone())
            } else {
                None
            };
            let player = if player_enabled {
                Some(self.config.song.player.clone())
            } else {
                None
            };
            runtime.spawn(async move {
                let mut song = String::new();
                let mut source = "song source".to_string();
                if let Some(url) = url {
                    source = "URL".into();
                    if let Ok(value) = engine::fetch_song_from_url(&url).await {
                        song = value;
                    }
                }
                if song.is_empty()
                    && let Some(player) = player
                {
                    source = format!("{player} player");
                    if let Ok(value) = engine::fetch_song_from_player(&player).await {
                        song = value;
                    }
                }
                let _ = events.send(EngineEvent::AutoSong { source, song });
            });
        }
        let due: Vec<String> = self
            .pending_song_updates
            .iter()
            .filter(|(at, _)| *at <= now)
            .map(|(_, song)| song.clone())
            .collect();
        if !due.is_empty() {
            self.pending_song_updates.retain(|(at, _)| *at > now);
            for song in due {
                self.apply_song_if_changed(song);
            }
        }
    }

    fn tick_listeners(&mut self) {
        if !self.config.stream.show_listeners {
            return;
        }
        let interval = Duration::from_secs(self.config.stream.listener_refresh_s.max(1) as u64);
        if self.listener_inflight || self.listener_poll_at.elapsed() < interval {
            return;
        }
        let mut targets = Vec::new();
        for (id, runtime) in &self.station_runtime {
            if runtime.state != ConnectionState::Connected {
                continue;
            }
            let Some(station) = self
                .config
                .stations
                .iter()
                .find(|station| station.id == *id)
            else {
                continue;
            };
            let Some(server) = self.config.server(station.server_id).cloned() else {
                continue;
            };
            targets.push((*id, server));
        }
        if targets.is_empty() {
            return;
        }
        self.listener_poll_at = Instant::now();
        self.listener_inflight = true;
        let runtime = self.runtime.clone();
        let events = self.event_tx.clone();
        let ca_path = self.config.tls.ca_path.clone();
        runtime.spawn(async move {
            for (station_id, server) in targets {
                if let Ok(listeners) = engine::fetch_listeners(&server, &ca_path).await {
                    let _ = events.send(EngineEvent::ListenersUpdated {
                        station_id,
                        listeners,
                    });
                }
            }
            let _ = events.send(EngineEvent::ListenersUpdated {
                station_id: 0,
                listeners: 0,
            });
        });
    }

    fn tick_midi(&mut self) {
        let mut events = Vec::new();
        if let Some(listener) = &self.midi_listener {
            while let Ok(event) = listener.receiver.try_recv() {
                events.push(event);
            }
        }
        for event in events {
            self.apply_midi_event(event);
        }
    }

    fn apply_midi_event(&mut self, event: MidiEvent) {
        self.midi_activity = Some(Instant::now());
        if let Some(command) = self.midi_learn_command {
            if let MidiEvent::Cc {
                channel,
                controller,
                ..
            } = event
            {
                if let Some(mapping) = self
                    .config
                    .midi
                    .mappings
                    .iter_mut()
                    .find(|mapping| mapping.command == command)
                {
                    mapping.channel = channel + 1;
                    mapping.cc = controller;
                    mapping.msg_type = MidiMessageType::Cc;
                    mapping.enabled = true;
                }
                self.config.midi.learn_mode = false;
                self.midi_learn_command = None;
                self.set_status(
                    format!("MIDI learned CC {controller} on channel {}", channel + 1),
                    false,
                );
            }
            return;
        }
        let mappings = self.config.midi.mappings.clone();
        for mapping in mappings {
            if !mapping.enabled {
                continue;
            }
            match event {
                MidiEvent::Cc {
                    channel,
                    controller,
                    value,
                } if (mapping.channel == 0 || mapping.channel == channel + 1)
                    && mapping.msg_type == MidiMessageType::Cc
                    && controller == mapping.cc =>
                {
                    self.handle_midi_cc(mapping.command, mapping.mode, value);
                }
                MidiEvent::NoteOn {
                    channel,
                    note,
                    velocity,
                } if (mapping.channel == 0 || mapping.channel == channel + 1)
                    && mapping.msg_type == MidiMessageType::NoteOn
                    && note == mapping.cc
                    && velocity > 63 =>
                {
                    self.handle_midi_note(mapping.command);
                }
                _ => {}
            }
        }
    }

    fn handle_midi_note(&mut self, command: MidiCommand) {
        match command {
            MidiCommand::StartStopBroadcast => {
                if self.any_connected() || self.any_connecting() {
                    self.disconnect_all();
                } else {
                    self.connect_all();
                }
            }
            MidiCommand::StartBroadcast => self.connect_all(),
            MidiCommand::StopBroadcast => self.disconnect_all(),
            MidiCommand::StartStopRecording => {
                if self.is_recording() {
                    self.stop_recording();
                } else {
                    self.start_recording();
                }
            }
            MidiCommand::StartRecording => self.start_recording(),
            MidiCommand::StopRecording => self.stop_recording(),
            MidiCommand::MutePrimary => self.toggle_mixer_mute(MIXER_INPUT_1),
            MidiCommand::MuteSecondary => self.toggle_mixer_mute(MIXER_INPUT_2),
            _ => {}
        }
    }

    fn toggle_mixer_mute(&mut self, index: usize) {
        if let Some(channel) = self.config.mixer.get_mut(index) {
            channel.muted = !channel.muted;
        }
    }

    fn handle_midi_cc(&mut self, command: MidiCommand, mode: MidiCcMode, value: u8) {
        match command {
            MidiCommand::StartStopBroadcast => {
                if value > 63 {
                    self.connect_all();
                } else {
                    self.disconnect_all();
                }
            }
            MidiCommand::StartBroadcast => self.connect_all(),
            MidiCommand::StopBroadcast => self.disconnect_all(),
            MidiCommand::StartStopRecording => {
                if value > 63 {
                    self.start_recording();
                } else {
                    self.stop_recording();
                }
            }
            MidiCommand::StartRecording => self.start_recording(),
            MidiCommand::StopRecording => self.stop_recording(),
            MidiCommand::MutePrimary => self.toggle_mixer_mute(MIXER_INPUT_1),
            MidiCommand::MuteSecondary => self.toggle_mixer_mute(MIXER_INPUT_2),
            MidiCommand::MasterGain => {
                let current = self.config.dsp.master_gain_db;
                if let Some(next) = midi_parameter(
                    command,
                    mode,
                    value,
                    current,
                    -24.0,
                    24.0,
                    &mut self.midi_takeover,
                ) {
                    self.config.dsp.master_gain_db = next;
                }
            }
            MidiCommand::StreamingGain => {
                let current = self.mixer_gain(MIXER_STREAMING);
                if let Some(next) = midi_parameter(
                    command,
                    mode,
                    value,
                    current,
                    -18.0,
                    18.0,
                    &mut self.midi_takeover,
                ) {
                    self.set_mixer_gain(MIXER_STREAMING, next);
                }
            }
            MidiCommand::RecordingGain => {
                let current = self.mixer_gain(MIXER_RECORDING);
                if let Some(next) = midi_parameter(
                    command,
                    mode,
                    value,
                    current,
                    -18.0,
                    18.0,
                    &mut self.midi_takeover,
                ) {
                    self.set_mixer_gain(MIXER_RECORDING, next);
                }
            }
            MidiCommand::PrimaryDeviceGain => {
                let current = self.mixer_gain(MIXER_INPUT_1);
                if let Some(next) = midi_parameter(
                    command,
                    mode,
                    value,
                    current,
                    -18.0,
                    18.0,
                    &mut self.midi_takeover,
                ) {
                    self.set_mixer_gain(MIXER_INPUT_1, next);
                }
            }
            MidiCommand::SecondaryDeviceGain => {
                let current = self.mixer_gain(MIXER_INPUT_2);
                if let Some(next) = midi_parameter(
                    command,
                    mode,
                    value,
                    current,
                    -18.0,
                    18.0,
                    &mut self.midi_takeover,
                ) {
                    self.set_mixer_gain(MIXER_INPUT_2, next);
                }
            }
            MidiCommand::Crossfader => {
                let current = self.crossfader;
                if let Some(next) = midi_parameter(
                    command,
                    mode,
                    value,
                    current,
                    0.0,
                    100.0,
                    &mut self.midi_takeover,
                ) {
                    self.crossfader = next;
                }
            }
        }
    }

    pub(crate) fn mixer_gain(&self, index: usize) -> f32 {
        self.config
            .mixer
            .get(index)
            .map(|channel| channel.gain_db)
            .unwrap_or(0.0)
    }

    pub(crate) fn set_mixer_gain(&mut self, index: usize, value: f32) {
        if let Some(channel) = self.config.mixer.get_mut(index) {
            channel.gain_db = value;
        }
    }

    pub(crate) fn ensure_control_server(&mut self) {
        let enabled = self.config.network.enabled && !self.cli.no_server;
        let port = self.cli.port.unwrap_or(self.config.network.port);
        let allow_remote = self.config.network.allow_remote || self.cli.allow_remote;
        let udp = self.cli.udp;
        let signature = format!("{enabled}|{port}|{allow_remote}|{udp}");
        if signature == self.control_signature {
            return;
        }
        self.control_signature = signature;
        if let Some(server) = self.control_server.take() {
            server.token.cancel();
        }
        if !enabled {
            return;
        }
        let bind = if allow_remote { "0.0.0.0" } else { "127.0.0.1" };
        let result = if udp {
            control::start_udp_server(&self.runtime, bind, port, self.control_tx.clone())
        } else {
            control::start_tcp_server(&self.runtime, bind, port, self.control_tx.clone())
        };
        match result {
            Ok(server) => {
                self.set_status(
                    format!("Control server listening on {}", server.local_addr),
                    false,
                );
                self.control_server = Some(server);
            }
            Err(error) => {
                let hint = if port == 1256 {
                    " (port 1256 is BUTT's default; let BUTTno use 1257 or another port in Settings > Network)"
                } else {
                    " (choose another port in Settings > Network if another app is using it)"
                };
                let message = format!("Control server: {error}{hint}");
                self.set_status(message.clone(), true);
                self.show_toast(message, true);
            }
        }
    }

    fn process_control_requests(&mut self) {
        while let Ok(request) = self.control_rx.try_recv() {
            let response = self.handle_control_command(&request.command);
            if let Some(reply) = request.reply {
                let _ = reply.send(response);
            }
        }
    }

    fn handle_control_command(&mut self, command: &str) -> String {
        let mut parts = command.splitn(2, ' ');
        let flag = parts.next().unwrap_or("").trim();
        let rest = parts.next().unwrap_or("").trim();
        match flag {
            "-s" => {
                if rest.is_empty() {
                    if self.selected_station != 0 {
                        self.connect_station(self.selected_station);
                    } else {
                        self.connect_all();
                    }
                } else {
                    let ids: Vec<u64> =
                        self.config
                            .stations
                            .iter()
                            .filter(|station| {
                                station.name.eq_ignore_ascii_case(rest)
                                    || self.config.server(station.server_id).is_some_and(|server| {
                                        server.name.eq_ignore_ascii_case(rest)
                                    })
                            })
                            .map(|station| station.id)
                            .collect();
                    if ids.is_empty() {
                        return format!("ERR server not found: {rest}");
                    }
                    for id in ids {
                        self.connect_station(id);
                    }
                }
                "OK".into()
            }
            "-d" => {
                if self.selected_station != 0 {
                    self.disconnect_station(self.selected_station);
                } else {
                    self.disconnect_all();
                }
                "OK".into()
            }
            "-r" => {
                self.start_recording();
                "OK".into()
            }
            "-t" => {
                self.stop_recording();
                "OK".into()
            }
            "-n" => {
                self.split_recording();
                "OK".into()
            }
            "-q" => {
                self.quit_requested = true;
                "OK".into()
            }
            "-u" => {
                if rest.is_empty() {
                    return "ERR missing song name".into();
                }
                let song = rest.to_string();
                self.config.current_song = song.clone();
                if let Ok(mut guard) = self.now_playing.write() {
                    *guard = song.clone();
                }
                self.send_song_metadata(&song);
                "OK".into()
            }
            "-M" | "-m" | "-O" | "-o" => {
                let Ok(value) = rest.parse::<f32>() else {
                    return format!("ERR invalid threshold: {rest}");
                };
                let value = if value <= 0.0 { 0.0 } else { value.max(0.1) };
                match flag {
                    "-M" => {
                        self.config.stream.start_signal_s = value;
                        if value == 0.0 {
                            self.config.stream.start_on_signal = false;
                        }
                    }
                    "-m" => {
                        self.config.stream.stop_silence_s = value;
                        if value == 0.0 {
                            self.config.stream.stop_on_silence = false;
                        }
                    }
                    "-O" => {
                        self.config.recording.start_signal_s = value;
                        if value == 0.0 {
                            self.config.recording.start_on_signal = false;
                        }
                    }
                    "-o" => {
                        self.config.recording.stop_silence_s = value;
                        if value == 0.0 {
                            self.config.recording.stop_on_silence = false;
                        }
                    }
                    _ => {}
                }
                "OK".into()
            }
            "-S" => self.status_report(),
            "-C" => {
                self.audio.delay.cut();
                self.set_status("Broadcast cut: buffered audio discarded", false);
                "OK".into()
            }
            "-D" => {
                let Ok(seconds) = rest.parse::<f32>() else {
                    return format!("ERR invalid delay: {rest}");
                };
                self.config.stream.delay_s = seconds.clamp(0.0, 600.0);
                self.config.stream.delay_enabled = self.config.stream.delay_s > 0.0;
                self.sync_audio();
                "OK".into()
            }
            "" => "ERR empty command".into(),
            other => format!("ERR unknown command: {other}"),
        }
    }

    fn status_report(&self) -> String {
        let connected = self.any_connected();
        let connecting = self.any_connecting();
        let recording = self.is_recording();
        let rms = self.audio.rms_db();
        let signal_present = rms > self.config.audio.signal_threshold_db;
        let signal_absent = rms < self.config.audio.silence_threshold_db;
        let stream_seconds: u64 = self
            .station_runtime
            .values()
            .filter(|runtime| runtime.state == ConnectionState::Connected)
            .filter_map(|runtime| runtime.connected_at)
            .map(|at| at.elapsed().as_secs())
            .max()
            .unwrap_or(0);
        let stream_kbytes: u64 = self
            .config
            .stations
            .iter()
            .filter(|station| {
                self.station_runtime
                    .get(&station.id)
                    .is_some_and(|runtime| runtime.state == ConnectionState::Connected)
            })
            .map(|station| {
                let bitrate = self
                    .config
                    .encoder(station.encoder_id)
                    .map(|encoder| encoder.bitrate_kbps)
                    .unwrap_or(128) as u64;
                let elapsed = self
                    .station_runtime
                    .get(&station.id)
                    .and_then(|runtime| runtime.connected_at)
                    .map(|at| at.elapsed().as_secs())
                    .unwrap_or(0);
                bitrate * 1000 / 8 * elapsed / 1024
            })
            .sum();
        let record_seconds = self
            .recording_started
            .map(|started| started.elapsed().as_secs())
            .unwrap_or(0);
        let record_kbytes = self
            .recording_path
            .as_ref()
            .and_then(|path| std::fs::metadata(path).ok())
            .map(|metadata| metadata.len() / 1024)
            .unwrap_or(0);
        let listeners: u32 = self
            .station_runtime
            .values()
            .map(|runtime| runtime.listeners)
            .sum();
        let record_path = self
            .recording_path
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_default();
        format!(
            "connected: {}\nconnecting: {}\nrecording: {}\nsignal present: {}\nsignal absent: {}\nstream seconds: {stream_seconds}\nstream kBytes: {stream_kbytes}\nrecord seconds: {record_seconds}\nrecord kBytes: {record_kbytes}\nvolume left: {:.1}\nvolume right: {:.1}\nsong: {}\nrecord path: {record_path}\nlisteners: {listeners}",
            u8::from(connected),
            u8::from(connecting),
            u8::from(recording),
            u8::from(signal_present),
            u8::from(signal_absent),
            self.audio.left_rms_db(),
            self.audio.right_rms_db(),
            self.config.current_song
        )
    }

    pub(crate) fn next_id(values: impl Iterator<Item = u64>) -> u64 {
        values.max().unwrap_or(0) + 1
    }

    pub(crate) fn add_station(&mut self) {
        let id = Self::next_id(self.config.stations.iter().map(|station| station.id));
        self.config.stations.push(Station {
            id,
            name: format!("Station #{id}"),
            server_id: self.selected_server,
            encoder_id: self.selected_encoder,
            enabled: true,
        });
        self.selected_station = id;
        self.sync_station_runtime();
    }

    pub(crate) fn copy_station(&mut self) {
        let Some(mut station) = self
            .config
            .stations
            .iter()
            .find(|station| station.id == self.selected_station)
            .cloned()
        else {
            return;
        };
        station.id = Self::next_id(self.config.stations.iter().map(|station| station.id));
        station.name = format!("{} copy", station.name);
        self.selected_station = station.id;
        self.config.stations.push(station);
        self.sync_station_runtime();
    }

    pub(crate) fn delete_station(&mut self) {
        self.disconnect_station(self.selected_station);
        self.config
            .stations
            .retain(|station| station.id != self.selected_station);
        self.sync_station_runtime();
    }

    pub(crate) fn add_server(&mut self) {
        let id = Self::next_id(self.config.servers.iter().map(|server| server.id));
        let mut server = self
            .config
            .servers
            .iter()
            .find(|server| server.id == self.selected_server)
            .cloned()
            .unwrap_or_default();
        server.id = id;
        server.name = format!("server-{id}");
        self.selected_server = id;
        self.config.servers.push(server);
    }

    pub(crate) fn copy_server(&mut self) {
        let Some(mut server) = self
            .config
            .servers
            .iter()
            .find(|server| server.id == self.selected_server)
            .cloned()
        else {
            return;
        };
        server.id = Self::next_id(self.config.servers.iter().map(|server| server.id));
        server.name = format!("{} copy", server.name);
        self.selected_server = server.id;
        self.config.servers.push(server);
    }

    pub(crate) fn delete_server(&mut self) {
        self.config
            .servers
            .retain(|server| server.id != self.selected_server);
        if !self
            .config
            .servers
            .iter()
            .any(|server| server.id == self.selected_server)
        {
            self.selected_server = self
                .config
                .servers
                .first()
                .map(|server| server.id)
                .unwrap_or(0);
        }
    }

    pub(crate) fn add_encoder(&mut self) {
        let id = Self::next_id(self.config.encoders.iter().map(|encoder| encoder.id));
        let mut encoder = self
            .config
            .encoders
            .iter()
            .find(|encoder| encoder.id == self.selected_encoder)
            .cloned()
            .unwrap_or_default();
        encoder.id = id;
        encoder.name = format!("{} copy", encoder.name);
        self.selected_encoder = id;
        self.config.encoders.push(encoder);
    }

    pub(crate) fn copy_encoder(&mut self) {
        let Some(mut encoder) = self
            .config
            .encoders
            .iter()
            .find(|encoder| encoder.id == self.selected_encoder)
            .cloned()
        else {
            return;
        };
        encoder.id = Self::next_id(self.config.encoders.iter().map(|encoder| encoder.id));
        encoder.name = format!("{} copy", encoder.name);
        self.selected_encoder = encoder.id;
        self.config.encoders.push(encoder);
    }

    pub(crate) fn delete_encoder(&mut self) {
        self.config
            .encoders
            .retain(|encoder| encoder.id != self.selected_encoder);
        if !self
            .config
            .encoders
            .iter()
            .any(|encoder| encoder.id == self.selected_encoder)
        {
            self.selected_encoder = self
                .config
                .encoders
                .first()
                .map(|encoder| encoder.id)
                .unwrap_or(0);
        }
    }

    pub(crate) fn add_schedule(&mut self) {
        let id = Self::next_id(self.config.scheduler.iter().map(|event| event.id));
        self.config.scheduler.push(ScheduledEvent {
            id,
            name: format!("Event #{}", self.config.scheduler.len() + 1),
            action: ScheduleAction::StartStreaming,
            time: Local::now().format("%H:%M").to_string(),
            days: [true; 7],
            enabled: true,
            last_fired: None,
        });
        self.selected_schedule = id;
    }

    fn apply_viewport_settings(&mut self, ctx: &egui::Context) {
        let scale = self.config.misc.scale_percent.clamp(25, 300);
        if scale != self.applied_scale {
            ctx.set_zoom_factor(scale as f32 / 100.0);
            self.applied_scale = scale;
        }
        if self.applied_always_on_top != Some(self.config.misc.always_on_top) {
            self.applied_always_on_top = Some(self.config.misc.always_on_top);
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(
                if self.config.misc.always_on_top {
                    egui::WindowLevel::AlwaysOnTop
                } else {
                    egui::WindowLevel::Normal
                },
            ));
        }
        if !self.applied_start_minimized && self.config.misc.start_minimized {
            self.applied_start_minimized = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        if self.config.misc.remember_position
            && self.last_window_save.elapsed() >= Duration::from_secs(1)
        {
            self.last_window_save = Instant::now();
            let state = ctx.input(|input| {
                let viewport = input.viewport();
                let outer = viewport.outer_rect?;
                let inner = viewport.inner_rect?;
                if inner.width() < 100.0 || inner.height() < 100.0 {
                    return None;
                }
                Some(WindowState {
                    x: outer.min.x,
                    y: outer.min.y,
                    width: inner.width(),
                    height: inner.height(),
                })
            });
            if let Some(state) = state {
                let key = [state.x, state.y, state.width, state.height];
                if self.last_window_state != Some(key) {
                    self.last_window_state = Some(key);
                    save_window_state(state);
                }
            }
        }
    }

    pub(crate) fn trust_certificate(&mut self, server_id: u64) {
        if let Some(server) = self
            .config
            .servers
            .iter_mut()
            .find(|server| server.id == server_id)
        {
            server.trusted_certificate = true;
        }
        let _ = self.config.save();
        self.certificate_prompt = None;
        let station_ids: Vec<u64> = self
            .config
            .stations
            .iter()
            .filter(|station| station.server_id == server_id)
            .map(|station| station.id)
            .collect();
        for id in station_ids {
            if let Some(runtime) = self.station_runtime.get_mut(&id)
                && runtime.state == ConnectionState::Error
            {
                runtime.state = ConnectionState::Disconnected;
            }
            self.connect_station(id);
        }
    }
}

fn midi_parameter(
    command: MidiCommand,
    mode: MidiCcMode,
    value: u8,
    current: f32,
    min: f32,
    max: f32,
    takeover: &mut HashMap<MidiCommand, bool>,
) -> Option<f32> {
    let range = max - min;
    let normalized = value as f32 / 127.0;
    match mode {
        MidiCcMode::Absolute => Some(min + range * normalized),
        MidiCcMode::SoftTakeover => {
            let active = takeover.get(&command).copied().unwrap_or(false);
            if active {
                return Some(min + range * normalized);
            }
            let current_normalized = ((current - min) / range).clamp(0.0, 1.0) * 127.0;
            if (value as f32 - current_normalized).abs() <= 6.0 {
                takeover.insert(command, true);
                Some(min + range * normalized)
            } else {
                None
            }
        }
        MidiCcMode::RelativeTwosComplement => {
            let delta = if value == 0 || value == 64 {
                0.0
            } else if value < 64 {
                value as f32
            } else {
                -((128 - value) as f32)
            };
            Some((current + delta * range / 64.0).clamp(min, max))
        }
        MidiCcMode::RelativeBinaryOffset => {
            let delta = value as f32 - 64.0;
            Some((current + delta * range / 64.0).clamp(min, max))
        }
    }
}

impl eframe::App for ButtApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.configure_style(ctx);
        self.apply_viewport_settings(ctx);
        self.sync_audio();
        self.check_audio_warning();
        #[cfg(target_os = "windows")]
        self.check_windows_microphone_permission();
        if let Some(path) = self.screenshot_path.clone() {
            let shot = ctx.input(|input| {
                input.events.iter().find_map(|event| match event {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            });
            if let Some(shot) = shot {
                let rgba =
                    image::RgbaImage::from_fn(shot.width() as u32, shot.height() as u32, |x, y| {
                        let pixel = shot.pixels[y as usize * shot.width() + x as usize];
                        image::Rgba([pixel.r(), pixel.g(), pixel.b(), pixel.a()])
                    });
                let result = rgba.save(&path);
                self.screenshot_path = None;
                match result {
                    Ok(()) => {
                        self.set_status(format!("Screenshot saved to {}", path.display()), false)
                    }
                    Err(error) => self.set_status(format!("Screenshot failed: {error}"), true),
                }
            }
        }
        self.handle_shortcuts(ctx);
        self.process_events();
        self.process_control_requests();
        self.tick_player();
        self.tick_scheduler();
        self.tick_midi();
        if !self.locked {
            self.tick_automation();
        }
        self.tick_updates();
        self.draw_sidebar(ctx);
        self.draw_status_bar(ctx);
        self.draw_main(ctx);
        self.draw_windows(ctx);
        self.draw_toasts(ctx);
        if self.screenshot_path.is_some()
            && !self.screenshot_sent
            && Instant::now() >= self.screenshot_not_before
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            self.screenshot_sent = true;
        }
        let close_requested = ctx.input(|input| input.viewport().close_requested());
        if self.quit_requested {
            let _ = self.config.save();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if close_requested && self.config.misc.confirm_quit && !self.show_confirm_quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.show_confirm_quit = true;
        } else if close_requested {
            let _ = self.config.save();
        }
        ctx.request_repaint_after(Duration::from_millis(50));
    }
}

impl ButtApp {
    pub(crate) fn draw_sidebar(&mut self, ctx: &egui::Context) {
        let palette = self.palette;
        egui::SidePanel::left("sidebar")
            .resizable(false)
            .exact_width(208.0)
            .frame(
                Frame::new()
                    .fill(palette.toolbar)
                    .inner_margin(Margin::symmetric(10, 12)),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 3.0);
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(28.0, 28.0), Sense::hover());
                    ui.painter()
                        .rect_filled(rect, CornerRadius::same(7), palette.accent_soft);
                    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(18.0));
                    ui.scope_builder(egui::UiBuilder::new().max_rect(icon_rect), |ui| {
                        ui.add(icon_image(AppIcon::Radio, 18.0, palette.accent));
                    });
                    ui.add_space(2.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(
                            RichText::new("BUTTno")
                                .size(14.0)
                                .strong()
                                .color(palette.text),
                        );
                        ui.label(
                            RichText::new(format!("Version {}", crate::update::current_version()))
                                .size(10.5)
                                .color(palette.muted),
                        );
                    });
                });
                ui.add_space(12.0);
                let items = [
                    (AppIcon::Stations, "Stations", self.show_stations, 0u8),
                    (AppIcon::Servers, "Servers", self.show_servers, 1),
                    (AppIcon::Encoders, "Encoders", self.show_encoders, 2),
                    (AppIcon::Player, "Player", self.show_player, 3),
                    (AppIcon::Scheduler, "Scheduler", self.show_scheduler, 4),
                    (AppIcon::Effects, "Effects", self.show_effects, 5),
                    (AppIcon::Mixer, "Mixer", self.show_mixer, 6),
                    (AppIcon::Settings, "Settings", self.show_settings, 7),
                ];
                let mut action: Option<u8> = None;
                for (icon_kind, label, selected, id) in items {
                    if sidebar_item(ui, icon_kind, label, selected, palette).clicked() {
                        action = Some(id);
                    }
                    ui.add_space(1.0);
                }
                if let Some(id) = action {
                    if id != 3 && self.controls_locked() {
                        self.set_status(
                            "Controls are locked while streaming. Disconnect to edit settings.",
                            true,
                        );
                    } else {
                        match id {
                            0 => {
                                self.begin_edit();
                                self.show_stations = true;
                            }
                            1 => {
                                self.begin_edit();
                                self.show_servers = true;
                            }
                            2 => {
                                self.begin_edit();
                                self.show_encoders = true;
                            }
                            3 => self.show_player = true,
                            4 => {
                                self.begin_edit();
                                self.show_scheduler = true;
                            }
                            5 => {
                                self.begin_edit();
                                self.show_effects = true;
                            }
                            6 => {
                                self.begin_edit();
                                self.show_mixer = true;
                            }
                            7 => {
                                self.begin_edit();
                                self.show_settings = true;
                            }
                            _ => {}
                        }
                    }
                }
            });
    }

    pub(crate) fn draw_status_bar(&mut self, ctx: &egui::Context) {
        let palette = self.palette;
        egui::TopBottomPanel::bottom("status")
            .exact_height(26.0)
            .frame(
                Frame::new()
                    .fill(palette.toolbar)
                    .inner_margin(Margin::symmetric(12, 3)),
            )
            .show(ctx, |ui| {
                let color = if self.status_error {
                    palette.danger
                } else {
                    palette.muted
                };
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&self.status_message).size(11.0).color(color));
                    if let Some(warning) = self.audio.warning() {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(warning).size(11.0).color(palette.warning));
                        });
                    }
                });
            });
    }

    fn display_text(&self) -> (String, String) {
        let connected = self.any_connected();
        let recording = self.recording_started.is_some();
        let stream_seconds = self
            .station_runtime
            .values()
            .filter(|runtime| runtime.state == ConnectionState::Connected)
            .filter_map(|runtime| runtime.connected_at)
            .map(|at| at.elapsed().as_secs_f64())
            .fold(0.0_f64, f64::max);
        let stream_bytes: u64 = self
            .config
            .stations
            .iter()
            .filter(|station| {
                self.station_runtime
                    .get(&station.id)
                    .is_some_and(|runtime| runtime.state == ConnectionState::Connected)
            })
            .map(|station| {
                let bitrate = self
                    .config
                    .encoder(station.encoder_id)
                    .map(|encoder| encoder.bitrate_kbps)
                    .unwrap_or(128) as u64;
                let elapsed = self
                    .station_runtime
                    .get(&station.id)
                    .and_then(|runtime| runtime.connected_at)
                    .map(|at| at.elapsed().as_secs())
                    .unwrap_or(0);
                bitrate * 1000 / 8 * elapsed
            })
            .sum();
        let record_seconds = self
            .recording_started
            .map(|started| started.elapsed().as_secs_f64())
            .unwrap_or(0.0);
        let record_bytes = self
            .recording_path
            .as_ref()
            .and_then(|path| std::fs::metadata(path).ok())
            .map(|metadata| metadata.len())
            .unwrap_or(0);
        let state = if recording {
            "RECORDING"
        } else if connected {
            "STREAMING"
        } else {
            "IDLE"
        };
        match self.display_cycle % 6 {
            0 => (state.to_string(), "status".into()),
            1 => (format_time(stream_seconds), "online duration".into()),
            2 => (format_bytes(stream_bytes), "data sent".into()),
            3 => (format_time(record_seconds), "recording duration".into()),
            4 => (format_bytes(record_bytes), "data recorded".into()),
            _ => (
                if connected {
                    "ON AIR".into()
                } else {
                    "OFF AIR".into()
                },
                "broadcast state".into(),
            ),
        }
    }

    pub(crate) fn draw_main(&mut self, ctx: &egui::Context) {
        let palette = self.palette;
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(palette.bg)
                    .inner_margin(Margin::symmetric(16, 10)),
            )
            .show(ctx, |ui| {
                self.draw_command_bar(ui);
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(8.0);
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        self.draw_main_contents(ui);
                    });
            });
    }

    fn draw_command_bar(&mut self, ui: &mut Ui) {
        let palette = self.palette;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Station").size(11.0).color(palette.muted));
            let selected = self
                .config
                .stations
                .iter()
                .find(|station| station.id == self.selected_station)
                .map(|station| station.name.clone())
                .unwrap_or_else(|| "No station".into());
            ComboBox::from_id_salt("main-station")
                .selected_text(selected)
                .width(150.0)
                .show_ui(ui, |ui| {
                    for station in self.config.stations.clone() {
                        let name = station.name.clone();
                        ui.selectable_value(&mut self.selected_station, station.id, name);
                    }
                });
            let runtime = self
                .station_runtime
                .get(&self.selected_station)
                .cloned()
                .unwrap_or_default();
            let selected_enabled = self
                .config
                .stations
                .iter()
                .find(|station| station.id == self.selected_station)
                .is_none_or(|station| station.enabled);
            let active = matches!(
                runtime.state,
                ConnectionState::Connected | ConnectionState::Connecting
            );
            if active {
                if button_with_icon(
                    ui,
                    Some(AppIcon::Stop),
                    "Disconnect",
                    ButtonKind::Secondary,
                    palette,
                )
                .clicked()
                {
                    if self.selected_station != 0 {
                        self.disconnect_station(self.selected_station);
                    } else {
                        self.disconnect_all();
                    }
                }
            } else {
                let clicked = ui
                    .add_enabled_ui(!self.locked && selected_enabled, |ui| {
                        button_with_icon(
                            ui,
                            Some(AppIcon::Play),
                            "Connect",
                            ButtonKind::Primary,
                            palette,
                        )
                    })
                    .inner
                    .on_disabled_hover_text("Enable this station to connect")
                    .clicked();
                if clicked {
                    if self.selected_station != 0 {
                        self.connect_station(self.selected_station);
                    } else {
                        self.connect_all();
                    }
                }
            }
            if self.is_recording() {
                if button_with_icon(
                    ui,
                    Some(AppIcon::Stop),
                    "Stop recording",
                    ButtonKind::Destructive,
                    palette,
                )
                .clicked()
                {
                    self.stop_recording();
                }
                if button_with_icon(ui, None, "Split", ButtonKind::Secondary, palette).clicked() {
                    self.split_recording();
                }
            } else {
                let clicked = ui
                    .add_enabled_ui(!self.locked, |ui| {
                        button_with_icon(
                            ui,
                            Some(AppIcon::Record),
                            "Record",
                            ButtonKind::Secondary,
                            palette,
                        )
                    })
                    .inner
                    .clicked();
                if clicked {
                    self.start_recording();
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_button(
                    ui,
                    AppIcon::Log,
                    "Toggle log window",
                    self.show_log,
                    palette,
                )
                .clicked()
                {
                    self.show_log = !self.show_log;
                }
                if icon_button(ui, AppIcon::Help, "Help", self.help_visible, palette).clicked() {
                    self.help_visible = !self.help_visible;
                }
                if button_with_icon(
                    ui,
                    Some(AppIcon::Folder),
                    "Folder",
                    ButtonKind::Quiet,
                    palette,
                )
                .clicked()
                {
                    self.open_recording_folder();
                }
            });
        });
    }

    fn draw_main_contents(&mut self, ui: &mut Ui) {
        let total_width = ui.available_width();
        let right_width = 226.0_f32.min((total_width * 0.34).max(190.0));
        let left_width = (total_width - right_width - 30.0).max(360.0);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(left_width);
                ui.horizontal_top(|ui| {
                    let display_width = (left_width - 196.0).max(220.0);
                    self.draw_display(ui, display_width);
                    ui.add_space(10.0);
                    self.draw_meter(ui, 176.0);
                });
                ui.add_space(8.0);
                self.draw_now_playing(ui);
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);
                self.draw_delay(ui);
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);
                self.draw_stations(ui);
            });
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.set_width(right_width);
                self.draw_song_sources(ui);
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);
                self.draw_recording_info(ui);
            });
        });
    }

    fn draw_display(&mut self, ui: &mut Ui, width: f32) {
        let palette = self.palette;
        let (big, caption) = self.display_text();
        let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 104.0), Sense::click());
        let painter = ui.painter();
        let display_color = readable_color(
            parse_hex_color(&self.config.misc.display_color).unwrap_or(palette.accent),
            palette.input,
            4.5,
        );
        painter.rect_filled(rect, CornerRadius::same(8), palette.input);
        painter.rect_stroke(
            rect,
            CornerRadius::same(8),
            Stroke::new(1.0_f32, palette.separator),
            egui::StrokeKind::Inside,
        );
        painter.text(
            rect.center() + Vec2::new(0.0, -9.0),
            Align2::CENTER_CENTER,
            &big,
            egui::FontId::monospace(28.0),
            display_color,
        );
        painter.text(
            rect.center() + Vec2::new(0.0, 25.0),
            Align2::CENTER_CENTER,
            &caption,
            egui::FontId::proportional(11.0),
            palette.muted,
        );
        if self.config.stream.show_listeners && self.any_connected() {
            let listeners: u32 = self
                .station_runtime
                .values()
                .map(|runtime| runtime.listeners)
                .sum();
            painter.text(
                rect.right_bottom() + Vec2::new(-10.0, -7.0),
                Align2::RIGHT_BOTTOM,
                format!("{listeners} listeners"),
                egui::FontId::proportional(10.5),
                palette.muted,
            );
        }
        let active = self.any_connected() || self.is_recording();
        if active && response.clicked() {
            self.display_cycle = (self.display_cycle + 1) % 6;
            self.display_cycle_at = Instant::now();
        }
        if active {
            response.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
    }

    fn draw_meter(&mut self, ui: &mut Ui, width: f32) {
        let palette = self.palette;
        ui.vertical(|ui| {
            ui.set_width(width);
            let meter_rect = Rect::from_min_size(ui.cursor().min, Vec2::new(width, 82.0));
            let hovered = ui.rect_contains_pointer(meter_rect);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Meter")
                        .size(12.0)
                        .strong()
                        .color(palette.text),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if self.config.misc.always_show_vu_tabs || hovered {
                        if tab_button(ui, "Record", self.vu_tab == 1, palette).clicked() {
                            self.vu_tab = 1;
                        }
                        if tab_button(ui, "Stream", self.vu_tab == 0, palette).clicked() {
                            self.vu_tab = 0;
                        }
                    }
                });
            });
            let (peak, rms) = if self.vu_tab == 1 {
                (self.audio.record_peak_db(), self.audio.record_rms_db())
            } else {
                (self.audio.stream_peak_db(), self.audio.stream_rms_db())
            };
            ui.horizontal(|ui| {
                icon(ui, AppIcon::Volume, 14.0, palette.muted);
                ui.label(
                    RichText::new(format!("{rms:.1} dB"))
                        .font(egui::FontId::monospace(13.0))
                        .color(palette.text),
                );
            });
            vu_meter(
                ui,
                peak,
                rms,
                width,
                palette,
                self.config.misc.vu_style.eq_ignore_ascii_case("Solid"),
            );
            ui.label(
                RichText::new("Peak and RMS")
                    .size(10.0)
                    .color(palette.muted),
            );
        });
    }

    fn draw_now_playing(&mut self, ui: &mut Ui) {
        let palette = self.palette;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Now Playing")
                    .size(13.0)
                    .strong()
                    .color(palette.text),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if button_with_icon(ui, None, "Update", ButtonKind::Secondary, palette).clicked() {
                    self.update_song();
                }
            });
        });
        let response = ui.add(
            TextEdit::singleline(&mut self.config.current_song)
                .hint_text("Artist - Title")
                .desired_width(ui.available_width()),
        );
        if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
            self.update_song();
        }
        let gain_enabled = !self.config.misc.disable_gain_control;
        if self.show_log {
            ui.horizontal(|ui| {
                icon(ui, AppIcon::Volume, 14.0, palette.muted);
                ui.label(RichText::new("Gain").size(11.0).color(palette.muted));
                let slider = ui.add_enabled(
                    gain_enabled,
                    Slider::new(&mut self.config.dsp.master_gain_db, -24.0..=24.0)
                        .show_value(false),
                );
                if slider.double_clicked() {
                    self.config.dsp.master_gain_db = 0.0;
                }
                if slider.secondary_clicked() {
                    self.gain_editing = !self.gain_editing;
                    self.gain_value_input = format!("{:.1}", self.config.dsp.master_gain_db);
                }
                ui.label(
                    RichText::new(format!("{:+.1} dB", self.config.dsp.master_gain_db))
                        .font(egui::FontId::monospace(12.0))
                        .color(palette.text),
                );
                if self.gain_editing {
                    let edit = ui
                        .add(TextEdit::singleline(&mut self.gain_value_input).desired_width(48.0));
                    if edit.lost_focus() || ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                        if let Ok(value) = self.gain_value_input.parse::<f32>() {
                            self.config.dsp.master_gain_db = value.clamp(-24.0, 24.0);
                        }
                        self.gain_editing = false;
                    }
                }
            });
        }
        if let Some(path) = &self.recording_path {
            ui.add(
                egui::Label::new(
                    RichText::new(format!("Recording: {}", path.display()))
                        .size(11.0)
                        .color(palette.muted),
                )
                .truncate(),
            );
        }
    }

    fn draw_delay(&mut self, ui: &mut Ui) {
        let palette = self.palette;
        let status = self.audio.delay.status();
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Broadcast Delay")
                    .size(13.0)
                    .strong()
                    .color(palette.text),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let color = match status {
                    crate::audio::DelayStatus::Refilling | crate::audio::DelayStatus::Muted => {
                        palette.danger
                    }
                    crate::audio::DelayStatus::Delaying => palette.success,
                    crate::audio::DelayStatus::Live => palette.muted,
                };
                ui.label(RichText::new(status.label()).size(11.5).color(color));
            });
        });
        let minutes = self
            .config
            .stream
            .delay_unit
            .eq_ignore_ascii_case("Minutes");
        let mut value = if minutes {
            self.config.stream.delay_s / 60.0
        } else {
            self.config.stream.delay_s
        };
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.config.stream.delay_enabled, "Enable");
            let range = if minutes { 0.0..=10.0 } else { 0.0..=600.0 };
            let speed = if minutes { 0.05 } else { 0.5 };
            if ui
                .add(DragValue::new(&mut value).range(range).speed(speed))
                .changed()
            {
                self.config.stream.delay_s = if minutes { value * 60.0 } else { value };
            }
            ComboBox::from_id_salt("delay-unit")
                .selected_text(if minutes { "Minutes" } else { "Seconds" })
                .width(88.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.config.stream.delay_unit,
                        "Seconds".to_string(),
                        "Seconds",
                    );
                    ui.selectable_value(
                        &mut self.config.stream.delay_unit,
                        "Minutes".to_string(),
                        "Minutes",
                    );
                });
            let unit = if minutes { "min" } else { "s" };
            let buffered = self.audio.delay.buffered_ms() as f32 / 1000.0;
            let configured = if self.config.stream.delay_enabled {
                self.config.stream.delay_s
            } else {
                0.0
            };
            let (buffered, configured) = if minutes {
                (buffered / 60.0, configured / 60.0)
            } else {
                (buffered, configured)
            };
            ui.label(
                RichText::new(format!("Buffer {buffered:.1} / {configured:.1} {unit}"))
                    .size(11.0)
                    .color(palette.muted),
            );
        });
        let armed = self.config.stream.delay_enabled && self.config.stream.delay_s > 0.0;
        ui.horizontal(|ui| {
            let cut = ui
                .add_enabled_ui(armed, |ui| {
                    button_with_icon(
                        ui,
                        Some(AppIcon::Scissors),
                        "Cut",
                        ButtonKind::Destructive,
                        palette,
                    )
                })
                .inner
                .clicked();
            if cut {
                self.audio.delay.cut();
                self.set_status(
                    "Broadcast cut: buffered audio discarded, refilling silence",
                    false,
                );
                self.show_toast("Broadcast cut: buffered audio discarded", false);
            }
            let live = ui
                .add_enabled_ui(armed, |ui| {
                    button_with_icon(
                        ui,
                        Some(AppIcon::Live),
                        "Go live",
                        ButtonKind::Secondary,
                        palette,
                    )
                })
                .inner
                .clicked();
            if live {
                self.audio.delay.go_live();
                self.set_status("Broadcast live: delay bypassed", false);
                self.show_toast("Broadcast live: delay bypassed", false);
            }
            let rearm = ui
                .add_enabled_ui(armed, |ui| {
                    button_with_icon(
                        ui,
                        Some(AppIcon::Refresh),
                        "Re-arm",
                        ButtonKind::Secondary,
                        palette,
                    )
                })
                .inner
                .clicked();
            if rearm {
                self.audio.delay.rearm();
                self.set_status("Delay re-armed: refilling buffer", false);
                self.show_toast("Delay re-armed: refilling buffer", false);
            }
            let (mute_icon, mute_label) = if self.audio.delay.is_muted() {
                (AppIcon::Volume, "Unmute")
            } else {
                (AppIcon::Mute, "Mute")
            };
            if button_with_icon(
                ui,
                Some(mute_icon),
                mute_label,
                ButtonKind::Secondary,
                palette,
            )
            .clicked()
            {
                self.audio.delay.toggle_muted();
                let muted = self.audio.delay.is_muted();
                self.set_status(
                    if muted {
                        "Broadcast muted"
                    } else {
                        "Broadcast unmuted"
                    },
                    false,
                );
                self.show_toast(
                    if muted {
                        "Broadcast muted"
                    } else {
                        "Broadcast unmuted"
                    },
                    false,
                );
            }
        });
        ui.add(
            egui::Label::new(
                RichText::new(
                    "Cut flushes the buffered audio so an accident never reaches listeners. Go live skips the delay, Re-arm refills a clean buffer, and Mute silences the stream.",
                )
                .size(11.0)
                .color(palette.muted),
            )
            .wrap(),
        );
    }

    fn draw_stations(&mut self, ui: &mut Ui) {
        let palette = self.palette;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Stations")
                    .size(13.0)
                    .strong()
                    .color(palette.text),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if button_with_icon(ui, None, "Add", ButtonKind::Quiet, palette).clicked() {
                    self.begin_edit();
                    self.add_station();
                    self.show_stations = true;
                }
                if button_with_icon(ui, None, "Stop all", ButtonKind::Quiet, palette)
                    .on_hover_text("Disconnect all enabled stations")
                    .clicked()
                {
                    self.request_disconnect_all();
                }
                if button_with_icon(ui, None, "All", ButtonKind::Quiet, palette)
                    .on_hover_text("Connect all enabled stations")
                    .clicked()
                {
                    self.connect_all();
                }
            });
        });
        let stations = self.config.stations.clone();
        if stations.is_empty() {
            ui.label(
                RichText::new(
                    "No stations configured yet. Add a station to connect a server and encoder.",
                )
                .size(11.5)
                .color(palette.muted),
            );
            return;
        }
        for (index, station) in stations.iter().enumerate() {
            if index > 0 {
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);
            }
            let runtime = self
                .station_runtime
                .get(&station.id)
                .cloned()
                .unwrap_or_default();
            ui.horizontal(|ui| {
                let mut enabled = station.enabled;
                if ui
                    .add(egui::Checkbox::without_text(&mut enabled))
                    .on_hover_text("Enabled (used by Connect All)")
                    .changed()
                {
                    if let Some(config_station) = self
                        .config
                        .stations
                        .iter_mut()
                        .find(|item| item.id == station.id)
                    {
                        config_station.enabled = enabled;
                    }
                    if enabled {
                        self.show_toast(format!("{} enabled", station.name), false);
                    } else {
                        let was_active = self.disconnect_station_core(station.id);
                        if was_active {
                            self.show_toast(
                                format!("{} disabled and disconnected", station.name),
                                false,
                            );
                        } else {
                            self.show_toast(format!("{} disabled", station.name), false);
                        }
                    }
                }
                status_dot(ui, runtime.state == ConnectionState::Connected, palette);
                let (detail, color) = match runtime.state {
                    ConnectionState::Error => (runtime.message.clone(), palette.danger),
                    ConnectionState::Connecting => ("Connecting".to_string(), palette.warning),
                    ConnectionState::Connected => (
                        if self.config.stream.show_listeners {
                            format!("Connected, {} listeners", runtime.listeners)
                        } else {
                            "Connected".to_string()
                        },
                        palette.muted,
                    ),
                    ConnectionState::Disconnected => ("Disconnected".to_string(), palette.muted),
                };
                let available = ui.available_width();
                let text_width = (available - 108.0).max(80.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(text_width, 34.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_max_width(text_width);
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.add(
                            egui::Label::new(
                                RichText::new(&station.name).size(12.5).strong().color(
                                    if station.enabled {
                                        palette.text
                                    } else {
                                        palette.muted
                                    },
                                ),
                            )
                            .truncate(),
                        );
                        let detail_response = ui.add(
                            egui::Label::new(RichText::new(&detail).size(11.0).color(color))
                                .truncate(),
                        );
                        if !detail.is_empty() {
                            detail_response.on_hover_text(detail);
                        }
                    },
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if matches!(
                        runtime.state,
                        ConnectionState::Connected | ConnectionState::Connecting
                    ) {
                        if button_with_icon(
                            ui,
                            Some(AppIcon::Stop),
                            "Stop",
                            ButtonKind::Quiet,
                            palette,
                        )
                        .clicked()
                        {
                            self.disconnect_station(station.id);
                        }
                    } else {
                        let clicked = ui
                            .add_enabled_ui(station.enabled, |ui| {
                                button_with_icon(
                                    ui,
                                    Some(AppIcon::Play),
                                    "Go",
                                    ButtonKind::Quiet,
                                    palette,
                                )
                            })
                            .inner
                            .on_disabled_hover_text("Enable this station to connect")
                            .clicked();
                        if clicked {
                            self.connect_station(station.id);
                        }
                    }
                    if button_with_icon(ui, None, "Edit", ButtonKind::Quiet, palette).clicked() {
                        self.begin_edit();
                        self.selected_station = station.id;
                        self.show_stations = true;
                    }
                });
            });
        }
    }

    fn draw_song_sources(&mut self, ui: &mut Ui) {
        let palette = self.palette;
        ui.label(
            RichText::new("Song Sources")
                .size(13.0)
                .strong()
                .color(palette.text),
        );
        let mut any = false;
        if self.config.song.file_enabled && !self.config.song.file_path.as_os_str().is_empty() {
            any = true;
            ui.label(
                RichText::new(format!("File: {}", self.config.song.file_path.display()))
                    .size(11.5)
                    .color(palette.muted),
            );
        }
        if self.config.song.url_enabled && !self.config.song.url.trim().is_empty() {
            any = true;
            ui.add(
                egui::Label::new(
                    RichText::new(format!("URL: {}", self.config.song.url))
                        .size(11.5)
                        .color(palette.muted),
                )
                .truncate(),
            );
        }
        if self.config.song.player_enabled {
            any = true;
            ui.label(
                RichText::new(format!("Player: {}", self.config.song.player))
                    .size(11.5)
                    .color(palette.muted),
            );
        }
        if !any {
            ui.label(
                RichText::new("Manual song updates only.")
                    .size(11.5)
                    .color(palette.muted),
            );
        }
        if self.config.song.delay_s > 0 {
            ui.label(
                RichText::new(format!("Automatic delay: {} s", self.config.song.delay_s))
                    .size(11.0)
                    .color(palette.muted),
            );
        }
        if button_with_icon(ui, None, "Configure sources", ButtonKind::Quiet, palette).clicked() {
            self.begin_edit();
            self.settings_page = SettingsPage::SongUpdate;
            self.show_settings = true;
        }
    }

    fn draw_recording_info(&mut self, ui: &mut Ui) {
        let palette = self.palette;
        ui.label(
            RichText::new("Recording")
                .size(13.0)
                .strong()
                .color(palette.text),
        );
        let elapsed = self
            .recording_started
            .map(|started| started.elapsed().as_secs_f64())
            .unwrap_or(0.0);
        let recording = self.is_recording();
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
            ui.painter().circle_filled(
                rect.center(),
                3.5,
                if recording {
                    palette.danger
                } else {
                    palette.muted
                },
            );
            ui.label(
                RichText::new(if recording { "Recording" } else { "Idle" })
                    .size(12.0)
                    .color(if recording {
                        palette.text
                    } else {
                        palette.muted
                    }),
            );
        });
        ui.label(
            RichText::new(format_time(elapsed))
                .font(egui::FontId::monospace(22.0))
                .color(if recording {
                    palette.text
                } else {
                    palette.muted
                }),
        );
        let target = self
            .recording_path
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| self.config.recording.folder.display().to_string());
        ui.add(egui::Label::new(RichText::new(target).size(11.0).color(palette.muted)).truncate());
        if let Some(error) = &self.recording_error {
            ui.label(RichText::new(error).size(11.0).color(palette.danger));
        }
        ui.checkbox(
            &mut self.config.recording.auto_record_enabled,
            "Auto recording",
        );
        if self.config.recording.auto_record_enabled && self.config.recording.auto_start_connected {
            ui.label(
                RichText::new("Starts automatically when connected")
                    .size(11.0)
                    .color(palette.muted),
            );
        }
    }
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1_048_576 {
        format!("{:.1} MB", bytes as f64 / 1_048_576.0)
    } else if bytes >= 1024 {
        format!("{:.1} kB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(target_os = "windows")]
struct WindowsMicStatus {
    build: Option<u32>,
    user_consent: Option<String>,
    desktop_consent: Option<String>,
    app_consent: Option<String>,
    policy_user: Option<u32>,
    policy_deny_unsigned: Option<u32>,
    blocked: bool,
    blocked_reason: Option<String>,
}

#[cfg(target_os = "windows")]
impl WindowsMicStatus {
    fn summary(&self) -> String {
        let mut parts = Vec::new();
        if let Some(build) = self.build {
            parts.push(format!("Windows build {build}"));
        }
        if let Some(reason) = &self.blocked_reason {
            parts.push(format!("blocked: {reason}"));
        } else {
            parts.push("not blocked".into());
        }
        if let Some(value) = &self.user_consent {
            parts.push(format!("Microphone={value}"));
        }
        if let Some(value) = &self.desktop_consent {
            parts.push(format!("Desktop apps={value}"));
        }
        if let Some(value) = &self.app_consent {
            parts.push(format!("BUTTno={value}"));
        }
        if let Some(value) = self.policy_user {
            parts.push(format!("Policy={value}"));
        }
        if let Some(value) = self.policy_deny_unsigned {
            parts.push(format!("DenyUnsigned={value}"));
        }
        parts.join(", ")
    }
}

#[cfg(target_os = "windows")]
fn windows_reg_string(
    root: windows_sys::Win32::System::Registry::HKEY,
    subkey: &str,
    value: &str,
) -> Option<String> {
    use windows_sys::Win32::System::Registry::{RRF_RT_REG_SZ, RegGetValueW};
    let subkey: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
    let value: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
    let mut size = 0_u32;
    let status = unsafe {
        RegGetValueW(
            root,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut size,
        )
    };
    if status != 0 || size == 0 {
        return None;
    }
    let mut buffer = vec![0_u16; (size as usize / 2) + 1];
    let status = unsafe {
        RegGetValueW(
            root,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if status != 0 {
        return None;
    }
    let length = (size as usize / 2).saturating_sub(1).min(buffer.len());
    Some(String::from_utf16_lossy(&buffer[..length]))
}

#[cfg(target_os = "windows")]
fn windows_reg_dword(
    root: windows_sys::Win32::System::Registry::HKEY,
    subkey: &str,
    value: &str,
) -> Option<u32> {
    use windows_sys::Win32::System::Registry::{RRF_RT_REG_DWORD, RegGetValueW};
    let subkey: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
    let value: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
    let mut data = 0_u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            root,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut data as *mut u32).cast(),
            &mut size,
        )
    };
    if status == 0 { Some(data) } else { None }
}

#[cfg(target_os = "windows")]
fn windows_microphone_status() -> WindowsMicStatus {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    let build = windows_reg_string(
        HKEY_LOCAL_MACHINE,
        "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion",
        "CurrentBuildNumber",
    )
    .and_then(|value| value.trim().parse::<u32>().ok());
    let base = "Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\microphone";
    let user_consent = windows_reg_string(HKEY_CURRENT_USER, base, "Value");
    let desktop_consent =
        windows_reg_string(HKEY_CURRENT_USER, &format!("{base}\\NonPackaged"), "Value");
    let encoded_exe = std::env::current_exe()
        .ok()
        .map(|path| path.to_string_lossy().replace('\\', "#"))
        .unwrap_or_default();
    let app_consent = if encoded_exe.is_empty() {
        None
    } else {
        windows_reg_string(
            HKEY_CURRENT_USER,
            &format!("{base}\\NonPackaged\\{encoded_exe}"),
            "Value",
        )
    };
    let policy_path = "SOFTWARE\\Policies\\Microsoft\\Windows\\AppPrivacy";
    let policy_user = windows_reg_dword(HKEY_LOCAL_MACHINE, policy_path, "LetAppsAccessMicrophone")
        .or_else(|| windows_reg_dword(HKEY_CURRENT_USER, policy_path, "LetAppsAccessMicrophone"));
    let policy_deny_unsigned = windows_reg_dword(
        HKEY_LOCAL_MACHINE,
        policy_path,
        "LetAppsAccessMicrophone_ForceDenyUnsigned",
    )
    .or_else(|| {
        windows_reg_dword(
            HKEY_CURRENT_USER,
            policy_path,
            "LetAppsAccessMicrophone_ForceDenyUnsigned",
        )
    });
    let mut blocked_reason = None;
    if policy_user == Some(2) {
        blocked_reason = Some("group policy LetAppsAccessMicrophone is set to deny".into());
    } else if policy_deny_unsigned == Some(1) {
        blocked_reason = Some("group policy denies microphone access to unsigned apps".into());
    } else if app_consent
        .as_deref()
        .is_some_and(|value| value.eq_ignore_ascii_case("Deny"))
    {
        blocked_reason = Some("BUTTno is denied in Windows microphone settings".into());
    } else if desktop_consent
        .as_deref()
        .is_some_and(|value| value.eq_ignore_ascii_case("Deny"))
    {
        blocked_reason = Some("Let desktop apps access your microphone is off".into());
    } else if user_consent
        .as_deref()
        .is_some_and(|value| value.eq_ignore_ascii_case("Deny"))
        && !desktop_consent
            .as_deref()
            .is_some_and(|value| value.eq_ignore_ascii_case("Allow"))
    {
        blocked_reason = Some("Microphone access is off in Windows privacy settings".into());
    }
    WindowsMicStatus {
        build,
        user_consent,
        desktop_consent,
        app_consent,
        policy_user,
        policy_deny_unsigned,
        blocked: blocked_reason.is_some(),
        blocked_reason,
    }
}
