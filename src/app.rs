use crate::audio::AudioEngine;
use crate::engine::{EngineEvent, StationHandle};
use crate::model::{
    Config, EncoderConfig, ScheduleAction, ScheduledEvent, ServerConfig, SettingsPage, Station,
    ThemePreference,
};
use crate::widgets::*;
use crate::{engine, model};
use chrono::{Datelike, Local, Timelike};
use egui::{Align2, Color32, ComboBox, Frame, Margin, Rect, RichText, Sense, Stroke, TextEdit, Ui, Vec2};
use rodio::{Decoder, MixerDeviceSink, Player, Source};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};
use tokio::runtime::Handle;
use tokio::sync::mpsc;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ConnectionState {
    Disconnected,
    Connecting,
    Connected,
    Error,
}

#[derive(Clone, Debug)]
struct StationRuntime {
    state: ConnectionState,
    message: String,
    connected_at: Option<Instant>,
    listeners: u32,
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

pub struct ButtApp {
    pub(crate) config: Config,
    pub(crate) palette: Palette,
    pub(crate) runtime: Handle,
    pub(crate) audio: AudioEngine,
    pub(crate) events: mpsc::UnboundedReceiver<EngineEvent>,
    pub(crate) event_tx: mpsc::UnboundedSender<EngineEvent>,
    station_runtime: HashMap<u64, StationRuntime>,
    pub(crate) station_handles: HashMap<u64, StationHandle>,
    pub(crate) recording_token: Option<tokio_util::sync::CancellationToken>,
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
    pub(crate) effects_tab: usize,
    pub(crate) effect_order: usize,
    pub(crate) effect_routing: usize,
    pub(crate) crossfader: f32,
    pub(crate) server_test_message: String,
    pub(crate) selected_schedule: u64,
    screenshot_path: Option<PathBuf>,
    screenshot_sent: bool,
}

impl ButtApp {
    pub fn new(_cc: &eframe::CreationContext<'_>, runtime: Handle) -> Self {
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
        let dsp = Arc::new(RwLock::new(config.dsp.clone()));
        let audio = AudioEngine::start(dsp);
        let (event_tx, events) = mpsc::unbounded_channel();
        let player_output = rodio::DeviceSinkBuilder::open_default_sink().ok();
        let mut status_message = if let Some(warning) = &audio.warning {
            warning.clone()
        } else {
            "Ready".into()
        };
        let mut status_error = audio.warning.is_some();
        if player_output.is_none() {
            status_message = "Audio output unavailable".into();
            status_error = true;
        }
        let station_runtime = config
            .stations
            .iter()
            .map(|station| (station.id, StationRuntime::default()))
            .collect();
        Self {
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
            palette: Palette::dark(),
            runtime,
            audio,
            events,
            event_tx,
            station_runtime,
            station_handles: HashMap::new(),
            recording_token: None,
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
                SettingsPage::Misc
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
            effects_tab: 0,
            effect_order: 0,
            effect_routing: 0,
            crossfader: 50.0,
            server_test_message: String::new(),
            selected_schedule: 0,
            screenshot_path,
            screenshot_sent: false,
        }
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
        visuals.extreme_bg_color = palette.input;
        visuals.faint_bg_color = palette.panel_alt;
        visuals.widgets.noninteractive.bg_fill = palette.panel;
        visuals.widgets.noninteractive.bg_stroke.color = palette.border;
        visuals.widgets.noninteractive.fg_stroke.color = palette.text;
        visuals.widgets.inactive.bg_fill = palette.panel_alt;
        visuals.widgets.inactive.weak_bg_fill = palette.panel_alt;
        visuals.widgets.inactive.bg_stroke.color = palette.border;
        visuals.widgets.inactive.fg_stroke.color = palette.text;
        visuals.widgets.hovered.bg_fill = palette.accent_soft;
        visuals.widgets.hovered.bg_stroke.color = palette.accent;
        visuals.widgets.hovered.fg_stroke.color = palette.text;
        visuals.widgets.active.bg_fill = palette.accent_hover;
        visuals.widgets.active.bg_stroke.color = palette.accent;
        visuals.widgets.active.fg_stroke.color = Color32::WHITE;
        visuals.widgets.open.bg_fill = palette.panel_alt;
        visuals.widgets.open.bg_stroke.color = palette.accent;
        visuals.widgets.open.fg_stroke.color = palette.text;
        visuals.selection.bg_fill = palette.accent_soft;
        visuals.selection.stroke.color = palette.accent;
        visuals.hyperlink_color = palette.accent;
        visuals.window_corner_radius = egui::CornerRadius::same(18);
        visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(12);
        visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(12);
        visuals.widgets.active.corner_radius = egui::CornerRadius::same(12);
        ctx.set_visuals(visuals);
        let mut style = (*ctx.style()).clone();
        style.spacing.item_spacing = Vec2::new(12.0, 12.0);
        style.spacing.button_padding = Vec2::new(12.0, 8.0);
        style.spacing.window_margin = Margin::same(16);
        style.spacing.interact_size = Vec2::new(40.0, 36.0);
        style
            .text_styles
            .insert(egui::TextStyle::Body, egui::FontId::proportional(15.0));
        style
            .text_styles
            .insert(egui::TextStyle::Small, egui::FontId::proportional(13.0));
        style
            .text_styles
            .insert(egui::TextStyle::Button, egui::FontId::proportional(14.0));
        style
            .text_styles
            .insert(egui::TextStyle::Heading, egui::FontId::proportional(22.0));
        ctx.set_style(style);
    }

    pub(crate) fn begin_edit(&mut self) {
        if self.config_backup.is_none() {
            self.config_backup = Some(self.config.clone());
        }
    }

    pub(crate) fn commit_edit(&mut self) {
        self.config_backup = None;
        if let Err(error) = self.config.save() {
            self.set_status(format!("Could not save settings: {error}"), true);
        } else {
            self.set_status("Settings saved", false);
        }
        self.sync_station_runtime();
        self.sync_dsp();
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
        self.sync_dsp();
    }

    pub(crate) fn sync_dsp(&self) {
        if let Ok(mut dsp) = self.audio.dsp.write() {
            *dsp = self.config.dsp.clone();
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
        self.status_message = message.into();
        self.status_error = error;
        self.status_at = Instant::now();
    }

    pub(crate) fn process_events(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                EngineEvent::StationConnected { id, message } => {
                    let runtime = self.station_runtime.entry(id).or_default();
                    runtime.state = ConnectionState::Connected;
                    runtime.message = message.clone();
                    runtime.connected_at = Some(Instant::now());
                    self.set_status(message, false);
                }
                EngineEvent::StationDisconnected { id } => {
                    let runtime = self.station_runtime.entry(id).or_default();
                    runtime.state = ConnectionState::Disconnected;
                    runtime.message = "Disconnected".into();
                    runtime.connected_at = None;
                }
                EngineEvent::StationError { id, message } => {
                    let runtime = self.station_runtime.entry(id).or_default();
                    runtime.state = ConnectionState::Error;
                    runtime.message = message.clone();
                    runtime.connected_at = None;
                    self.station_handles.remove(&id);
                    self.set_status(message, true);
                }
                EngineEvent::RecordingStarted { path } => {
                    self.recording_path = Some(path.clone());
                    self.recording_error = None;
                    self.set_status(format!("Recording to {}", path.display()), false);
                }
                EngineEvent::RecordingStopped { path, error } => {
                    self.recording_error = error.clone();
                    self.recording_started = None;
                    if let Some(error) = error {
                        self.set_status(format!("Recording failed: {error}"), true);
                    } else {
                        self.set_status(format!("Saved recording to {}", path.display()), false);
                    }
                }
                EngineEvent::MetadataUpdated {
                    station_id,
                    message,
                } => {
                    self.set_status(format!("Station #{station_id}: {message}"), false);
                }
                EngineEvent::Status { message, error } => self.set_status(message, error),
            }
        }
    }

    pub(crate) fn connect_station(&mut self, id: u64) {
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
        let Some(server) = self.config.server(station.server_id).cloned() else {
            self.set_status("Station has no server configuration", true);
            return;
        };
        let Some(encoder) = self.config.encoder(station.encoder_id).cloned() else {
            self.set_status("Station has no encoder configuration", true);
            return;
        };
        let runtime = self.station_runtime.entry(id).or_default();
        runtime.state = ConnectionState::Connecting;
        runtime.message = "Connecting".into();
        let handle = engine::spawn_stream(
            self.runtime.clone(),
            station,
            server,
            encoder,
            self.audio.sender.clone(),
            self.event_tx.clone(),
        );
        self.station_handles.insert(id, handle);
    }

    pub(crate) fn disconnect_station(&mut self, id: u64) {
        if let Some(handle) = self.station_handles.remove(&id) {
            handle.token.cancel();
        }
        let runtime = self.station_runtime.entry(id).or_default();
        runtime.state = ConnectionState::Disconnected;
        runtime.message = "Disconnected".into();
        runtime.connected_at = None;
    }

    pub(crate) fn connect_all(&mut self) {
        let ids: Vec<u64> = self
            .config
            .stations
            .iter()
            .map(|station| station.id)
            .collect();
        for id in ids {
            self.connect_station(id);
        }
    }

    pub(crate) fn disconnect_all(&mut self) {
        let ids: Vec<u64> = self.station_handles.keys().copied().collect();
        for id in ids {
            self.disconnect_station(id);
        }
    }

    pub(crate) fn start_recording(&mut self) {
        if self.recording_started.is_some() {
            return;
        }
        let token = engine::spawn_recording(
            self.runtime.clone(),
            self.config.recording.clone(),
            &self.audio,
            self.event_tx.clone(),
        );
        self.recording_token = Some(token);
        self.recording_started = Some(Instant::now());
        self.recording_path = None;
        self.recording_error = None;
        self.set_status("Starting recording", false);
    }

    pub(crate) fn stop_recording(&mut self) {
        if let Some(token) = self.recording_token.take() {
            token.cancel();
            self.set_status("Finalizing recording", false);
        }
    }

    pub(crate) fn update_song(&mut self) {
        let song = self.config.current_song.trim().to_string();
        if song.is_empty() {
            self.set_status("Enter a song title before updating metadata", true);
            return;
        }
        let mut count = 0;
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
            let runtime = self.runtime.clone();
            let events = self.event_tx.clone();
            let station_id = *id;
            let song = song.clone();
            runtime.spawn(async move {
                match engine::update_metadata(&server, &song).await {
                    Ok(()) => {
                        let _ = events.send(EngineEvent::MetadataUpdated {
                            station_id,
                            message: "Metadata updated".into(),
                        });
                    }
                    Err(error) => {
                        let _ = events.send(EngineEvent::StationError {
                            id: station_id,
                            message: format!("Metadata update failed: {error}"),
                        });
                    }
                }
            });
            count += 1;
        }
        if count == 0 {
            self.set_status("No connected stations to update", true);
        }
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
        let gain = engine::db_to_gain(self.config.mixer[2].gain_db);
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
        player.set_volume(engine::db_to_gain(self.config.mixer[2].gain_db));
        player.append(decoder);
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
        player.append(decoder);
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
            .unwrap_or_else(|| ServerConfig {
                id,
                name: "New server".into(),
                server_type: model::ServerType::Icecast,
                address: "localhost".into(),
                port: 8000,
                username: "source".into(),
                password: String::new(),
                mountpoint: "stream".into(),
                legacy_icecast: false,
                inline_metadata: false,
                encryption: false,
                listeners_url: String::new(),
                listeners_mountpoint: String::new(),
                station_name: "My Station".into(),
                description: String::new(),
                genre: "Mixed".into(),
                url: String::new(),
                public: true,
            });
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
            .unwrap_or_else(|| EncoderConfig {
                id,
                name: "New encoder".into(),
                codec: model::Codec::Mp3,
                bitrate_kbps: 128,
                sample_rate: 44_100,
                channels: 2,
                encoding_mode: "CBR".into(),
                afterburner: true,
                manual_bandwidth: false,
                bandwidth_hz: 20_000,
                profile: "Auto".into(),
            });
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
}

impl eframe::App for ButtApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.configure_style(ctx);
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
        self.process_events();
        self.tick_player();
        self.tick_scheduler();
        self.draw_toolbar(ctx);
        self.draw_main(ctx);
        self.draw_windows(ctx);
        egui::containers::TopBottomPanel::bottom("status")
            .exact_height(28.0)
            .frame(
                Frame::new()
                    .fill(self.palette.toolbar)
                    .stroke(Stroke::new(1.0_f32, self.palette.border))
                    .inner_margin(Margin::symmetric(16, 4)),
            )
            .show(ctx, |ui| {
                let color = if self.status_error {
                    self.palette.danger
                } else {
                    self.palette.muted
                };
                ui.label(RichText::new(&self.status_message).size(12.5).color(color));
            });
        if self.screenshot_path.is_some() && !self.screenshot_sent {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            self.screenshot_sent = true;
        }
        ctx.request_repaint_after(Duration::from_millis(50));
    }
}

impl ButtApp {
    pub(crate) fn draw_toolbar(&mut self, ctx: &egui::Context) {
        egui::containers::TopBottomPanel::top("toolbar")
            .exact_height(72.0)
            .frame(
                Frame::new()
                    .fill(self.palette.toolbar)
                    .stroke(Stroke::new(1.0_f32, self.palette.border))
                    .inner_margin(Margin::symmetric(12, 8)),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                ui.horizontal_centered(|ui| {
                    self.draw_brand(ui);
                    ui.add_space(8.0);
                    for (icon, label, selected, action) in [
                        (ToolbarIcon::Stations, "Stations", self.show_stations, 0u8),
                        (ToolbarIcon::Servers, "Servers", self.show_servers, 1),
                        (ToolbarIcon::Encoders, "Encoders", self.show_encoders, 2),
                        (ToolbarIcon::Player, "Player", self.show_player, 3),
                        (ToolbarIcon::Scheduler, "Scheduler", self.show_scheduler, 4),
                        (ToolbarIcon::Effects, "Effects", self.show_effects, 5),
                        (ToolbarIcon::Mixer, "Mixer", self.show_mixer, 6),
                        (ToolbarIcon::Settings, "Settings", self.show_settings, 7),
                    ] {
                        if toolbar_button(ui, icon, label, selected, self.palette).clicked() {
                            match action {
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
            });
    }

    fn draw_brand(&self, ui: &mut Ui) {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(148.0, 74.0), Sense::hover());
        let logo =
            Rect::from_center_size(rect.center_top() + Vec2::new(0.0, 25.0), Vec2::splat(42.0));
        ui.painter()
            .rect_filled(logo, egui::CornerRadius::same(12), self.palette.accent);
        ui.painter().text(
            logo.center(),
            Align2::CENTER_CENTER,
            "B",
            egui::FontId::proportional(24.0),
            Color32::WHITE,
        );
        ui.painter().text(
            rect.center_top() + Vec2::new(0.0, 51.0),
            Align2::CENTER_TOP,
            "BUTTno 0.1.0",
            egui::FontId::proportional(12.5),
            self.palette.text,
        );
    }

    pub(crate) fn draw_main(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(self.palette.bg)
                    .inner_margin(Margin::same(12)),
            )
            .show(ctx, |ui| {
                ui.set_max_width(520.0);
                // Server selector + connect controls
                let palette = self.palette;
                frame(palette.panel, palette.border, 10, 10).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Server").size(12.0).color(palette.muted));
                        let selected = self
                            .config
                            .stations
                            .iter()
                            .find(|s| s.id == self.selected_station)
                            .and_then(|s| self.config.server(s.server_id))
                            .map(|s| s.name.clone())
                            .unwrap_or_else(|| "No station".into());
                        ComboBox::from_id_salt("main-station")
                            .selected_text(selected)
                            .width(180.0)
                            .show_ui(ui, |ui| {
                                for station in self.config.stations.clone() {
                                    let name = station.name.clone();
                                    ui.selectable_value(&mut self.selected_station, station.id, name);
                                }
                            });
                        if ui.add(egui::Button::new(RichText::new("Connect").strong()).fill(palette.accent).min_size(Vec2::new(84.0, 30.0))).clicked() {
                            if self.selected_station != 0 {
                                self.connect_station(self.selected_station);
                            } else {
                                self.connect_all();
                            }
                        }
                        if ui.add(egui::Button::new("Disconnect").min_size(Vec2::new(92.0, 30.0))).clicked() {
                            if self.selected_station != 0 {
                                self.disconnect_station(self.selected_station);
                            } else {
                                self.disconnect_all();
                            }
                        }
                    });
                });
                ui.add_space(8.0);

                // Stream timer + VU meter row
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(260.0);
                        frame(palette.panel, palette.border, 10, 10).show(ui, |ui| {
                            let runtime = self
                                .station_runtime
                                .get(&self.selected_station)
                                .cloned()
                                .unwrap_or_default();
                            let elapsed = runtime.connected_at.map(|s| s.elapsed().as_secs_f64()).unwrap_or(0.0);
                            ui.label(RichText::new("STREAM TIME").size(11.0).color(palette.muted));
                            ui.label(RichText::new(format_time(elapsed)).size(28.0).strong().color(palette.text));
                            ui.add_space(4.0);
                            ui.label(RichText::new(&runtime.message).size(12.0).color(if runtime.state == ConnectionState::Error { palette.danger } else { palette.muted }));
                        });
                        ui.add_space(8.0);
                        // Current song
                        frame(palette.panel, palette.border, 10, 10).show(ui, |ui| {
                            ui.label(RichText::new("Now Playing").size(12.0).strong().color(palette.text));
                            ui.horizontal(|ui| {
                                let w = (ui.available_width() - 76.0).max(120.0);
                                let edit = TextEdit::singleline(&mut self.config.current_song)
                                    .hint_text("Artist - Title")
                                    .desired_width(w);
                                let resp = ui.add(edit);
                                if (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                                    || ui.add(egui::Button::new("Update").min_size(Vec2::new(68.0, 26.0))).clicked()
                                {
                                    self.update_song();
                                }
                            });
                        });
                    });
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        frame(palette.panel, palette.border, 10, 10).show(ui, |ui| {
                            ui.label(RichText::new("LEVEL").size(11.0).color(palette.muted));
                            ui.label(RichText::new(format!("{:.1} dB", self.audio.rms_db())).size(16.0).strong().color(palette.text));
                            ui.add_space(4.0);
                            vu_meter(ui, self.audio.peak_db(), self.audio.rms_db(), 150.0, palette);
                        });
                    });
                });
                ui.add_space(8.0);

                // Recording
                frame(palette.panel, palette.border, 10, 10).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(RichText::new("RECORDING").size(11.0).color(palette.muted));
                            let elapsed = self.recording_started.map(|s| s.elapsed().as_secs_f64()).unwrap_or(0.0);
                            ui.label(RichText::new(format_time(elapsed)).size(20.0).strong().color(if self.recording_started.is_some() { palette.success } else { palette.text }));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if self.recording_started.is_some() {
                                if ui.add(egui::Button::new(RichText::new("Stop").strong()).fill(palette.danger).min_size(Vec2::new(72.0, 30.0))).clicked() {
                                    self.stop_recording();
                                }
                            } else if ui.add(egui::Button::new(RichText::new("Record").strong()).fill(palette.accent).min_size(Vec2::new(72.0, 30.0))).clicked() {
                                self.start_recording();
                            }
                            if ui.add(egui::Button::new("Folder").min_size(Vec2::new(64.0, 30.0))).clicked() {
                                self.open_recording_folder();
                            }
                        });
                    });
                    let target = self.recording_path.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| self.config.recording.folder.display().to_string());
                    ui.add(egui::Label::new(RichText::new(target).size(11.0).color(palette.muted)).truncate());
                });
                ui.add_space(8.0);

                // Stations list (compact)
                frame(palette.panel, palette.border, 10, 10).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("STATIONS").size(11.0).color(palette.muted));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("+").clicked() {
                                self.begin_edit();
                                self.add_station();
                                self.show_stations = true;
                            }
                            if ui.small_button("All").clicked() { self.connect_all(); }
                        });
                    });
                    let stations = self.config.stations.clone();
                    if stations.is_empty() {
                        ui.label(RichText::new("No stations. Press + to add.").size(12.0).color(palette.muted));
                    } else {
                        for station in &stations {
                            let runtime = self.station_runtime.get(&station.id).cloned().unwrap_or_default();
                            ui.horizontal(|ui| {
                                status_dot(ui, runtime.state == ConnectionState::Connected, palette);
                                ui.label(RichText::new(&station.name).size(13.0).strong().color(palette.text));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if runtime.state == ConnectionState::Connected || runtime.state == ConnectionState::Connecting {
                                        if ui.small_button("Stop").clicked() { self.disconnect_station(station.id); }
                                    } else if ui.small_button("Go").clicked() {
                                        self.connect_station(station.id);
                                    }
                                    if ui.small_button("Edit").clicked() {
                                        self.begin_edit();
                                        self.selected_station = station.id;
                                        self.show_stations = true;
                                    }
                                });
                            });
                        }
                    }
                });
            });
    }
    pub(crate) fn draw_streaming(&mut self, ui: &mut Ui) {
        let palette = self.palette;
        ui.horizontal(|ui| {
            section_heading(ui, "Streaming", palette);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(
                        egui::Button::new("Disconnect all")
                            .fill(palette.danger_soft)
                            .min_size(Vec2::new(120.0, 36.0)),
                    )
                    .clicked()
                {
                    self.disconnect_all();
                }
                if ui
                    .add(
                        egui::Button::new(RichText::new("Connect all").strong())
                            .fill(palette.accent)
                            .min_size(Vec2::new(112.0, 36.0)),
                    )
                    .clicked()
                {
                    self.connect_all();
                }
                if ui
                    .add(egui::Button::new("Add station").min_size(Vec2::new(104.0, 36.0)))
                    .clicked()
                {
                    self.begin_edit();
                    self.add_station();
                    self.show_stations = true;
                }
            });
        });
        ui.add_space(6.0);
        let stations = self.config.stations.clone();
        if stations.is_empty() {
            frame(self.palette.panel, self.palette.border, 16, 18).show(ui, |ui| {
                ui.label(RichText::new("No stations configured.").color(self.palette.muted));
                if ui
                    .add(
                        egui::Button::new(RichText::new("Add station").strong())
                            .fill(palette.accent),
                    )
                    .clicked()
                {
                    self.begin_edit();
                    self.add_station();
                    self.show_stations = true;
                }
            });
            return;
        }
        for station in &stations {
            self.draw_station_card(ui, station);
            ui.add_space(10.0);
        }
    }

    pub(crate) fn draw_station_card(&mut self, ui: &mut Ui, station: &Station) {
        let runtime = self
            .station_runtime
            .get(&station.id)
            .cloned()
            .unwrap_or_default();
        let server_name = self
            .config
            .server(station.server_id)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| "Missing server".into());
        let encoder_name = self
            .config
            .encoder(station.encoder_id)
            .map(|e| e.codec.label())
            .unwrap_or("Missing encoder");
        let palette = self.palette;
        frame(palette.panel, palette.border, 16, 14).show(ui, |ui| {
            ui.horizontal(|ui| {
                status_dot(ui, runtime.state == ConnectionState::Connected, palette);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(&station.name)
                            .size(16.0)
                            .strong()
                            .color(palette.text),
                    );
                    ui.label(
                        RichText::new(format!("{server_name} / {encoder_name}"))
                            .size(12.5)
                            .color(palette.muted),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let connected = runtime.state == ConnectionState::Connected;
                    let connecting = runtime.state == ConnectionState::Connecting;
                    if ui
                        .add_enabled(
                            connected || connecting,
                            egui::Button::new("Disconnect").min_size(Vec2::new(100.0, 34.0)),
                        )
                        .clicked()
                    {
                        self.disconnect_station(station.id);
                    }
                    if ui
                        .add_enabled(
                            !connected && !connecting,
                            egui::Button::new(if connecting { "Connecting" } else { "Connect" })
                                .fill(palette.accent)
                                .min_size(Vec2::new(96.0, 34.0)),
                        )
                        .clicked()
                    {
                        self.connect_station(station.id);
                    }
                    if ui.button("Edit").clicked() {
                        self.begin_edit();
                        self.selected_station = station.id;
                        self.show_stations = true;
                    }
                });
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let elapsed = runtime
                    .connected_at
                    .map(|s| s.elapsed().as_secs_f64())
                    .unwrap_or(0.0);
                ui.label(
                    RichText::new(format!("Time {}", format_time(elapsed)))
                        .size(12.0)
                        .color(palette.muted),
                );
                ui.separator();
                ui.label(RichText::new(&runtime.message).size(12.0).color(
                    if runtime.state == ConnectionState::Error {
                        palette.danger
                    } else {
                        palette.muted
                    },
                ));
            });
        });
    }

    pub(crate) fn draw_current_song(&mut self, ui: &mut Ui) {
        let palette = self.palette;
        frame(palette.panel, palette.border, 16, 14).show(ui, |ui| {
            ui.label(
                RichText::new("Now Playing")
                    .size(15.0)
                    .strong()
                    .color(palette.text),
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let width = (ui.available_width() - 108.0).max(180.0);
                let edit = TextEdit::singleline(&mut self.config.current_song)
                    .hint_text("Artist - Title")
                    .desired_width(width);
                let resp = ui.add(edit);
                let submit = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui
                    .add(
                        egui::Button::new(RichText::new("Update").strong())
                            .fill(palette.accent)
                            .min_size(Vec2::new(96.0, 34.0)),
                    )
                    .clicked()
                    || submit
                {
                    self.update_song();
                }
            });
        });
    }

    pub(crate) fn draw_recording(&mut self, ui: &mut Ui) {
        let palette = self.palette;
        frame(palette.panel, palette.border, 16, 14).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Recording")
                            .size(15.0)
                            .strong()
                            .color(palette.text),
                    );
                    let elapsed = self
                        .recording_started
                        .map(|s| s.elapsed().as_secs_f64())
                        .unwrap_or(0.0);
                    ui.label(
                        RichText::new(format_time(elapsed))
                            .size(24.0)
                            .strong()
                            .color(if self.recording_started.is_some() {
                                palette.success
                            } else {
                                palette.text
                            }),
                    );
                    let target = self
                        .recording_path
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| self.config.recording.folder.display().to_string());
                    ui.add(
                        egui::Label::new(RichText::new(target).size(11.5).color(palette.muted))
                            .truncate(),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(egui::Button::new("Settings").min_size(Vec2::new(84.0, 34.0)))
                        .clicked()
                    {
                        self.begin_edit();
                        self.settings_page = SettingsPage::Record;
                        self.show_settings = true;
                    }
                    if ui
                        .add(egui::Button::new("Folder").min_size(Vec2::new(76.0, 34.0)))
                        .clicked()
                    {
                        self.open_recording_folder();
                    }
                    if self.recording_started.is_some() {
                        if ui
                            .add(
                                egui::Button::new(RichText::new("Stop").strong())
                                    .fill(palette.danger)
                                    .min_size(Vec2::new(80.0, 34.0)),
                            )
                            .clicked()
                        {
                            self.stop_recording();
                        }
                    } else if ui
                        .add(
                            egui::Button::new(RichText::new("Record").strong())
                                .fill(palette.accent)
                                .min_size(Vec2::new(80.0, 34.0)),
                        )
                        .clicked()
                    {
                        self.start_recording();
                    }
                });
            });
        });
    }
}
