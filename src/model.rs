use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum ServerType {
    Icecast,
    Shoutcast,
    Rtmp,
    ButtLink,
}

impl ServerType {
    pub fn label(self) -> &'static str {
        match self {
            Self::Icecast => "Icecast",
            Self::Shoutcast => "Shoutcast",
            Self::Rtmp => "RTMP",
            Self::ButtLink => "BUTTno Link",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Codec {
    Mp3,
    Aac,
    Opus,
    Vorbis,
    Flac,
    Wav,
}

impl Codec {
    pub fn label(self) -> &'static str {
        match self {
            Self::Mp3 => "MP3",
            Self::Aac => "AAC",
            Self::Opus => "Opus",
            Self::Vorbis => "Vorbis",
            Self::Flac => "FLAC",
            Self::Wav => "WAV",
        }
    }

    pub fn content_type(self) -> &'static str {
        match self {
            Self::Mp3 => "audio/mpeg",
            Self::Aac => "audio/aac",
            Self::Opus => "audio/ogg",
            Self::Vorbis => "audio/ogg",
            Self::Flac => "audio/flac",
            Self::Wav => "audio/wav",
        }
    }

    pub fn is_available(self) -> bool {
        matches!(self, Self::Mp3 | Self::Wav)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ServerConfig {
    pub id: u64,
    pub name: String,
    pub server_type: ServerType,
    pub address: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    pub mountpoint: String,
    pub legacy_icecast: bool,
    pub inline_metadata: bool,
    pub encryption: bool,
    pub listeners_url: String,
    pub listeners_mountpoint: String,
    pub station_name: String,
    pub description: String,
    pub genre: String,
    pub url: String,
    pub public: bool,
}

impl ServerConfig {
    pub fn source_url(&self) -> String {
        let scheme = if self.encryption { "https" } else { "http" };
        let mount = self.mountpoint.trim_matches('/');
        format!("{scheme}://{}:{}/{mount}", self.address, self.port)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EncoderConfig {
    pub id: u64,
    pub name: String,
    pub codec: Codec,
    pub bitrate_kbps: u32,
    pub sample_rate: u32,
    pub channels: u8,
    pub encoding_mode: String,
    pub afterburner: bool,
    pub manual_bandwidth: bool,
    pub bandwidth_hz: u32,
    pub profile: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Station {
    pub id: u64,
    pub name: String,
    pub server_id: u64,
    pub encoder_id: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AudioSettings {
    pub sample_rate: u32,
    pub buffer_ms: u32,
    pub input_1: String,
    pub input_2: String,
    pub monitor: String,
    pub input_1_left: u8,
    pub input_1_right: u8,
    pub input_2_left: u8,
    pub input_2_right: u8,
    pub monitor_left: u8,
    pub monitor_right: u8,
    pub input_1_mono: bool,
    pub input_2_mono: bool,
    pub stream_channels: String,
    pub record_channels: String,
    pub auto_duck: bool,
    pub duck_source: String,
    pub duck_threshold_db: f32,
    pub duck_amount_db: f32,
    pub duck_attack_ms: u32,
    pub duck_release_ms: u32,
    pub signal_threshold_db: f32,
    pub signal_duration_s: f32,
    pub silence_threshold_db: f32,
    pub silence_duration_s: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StreamSettings {
    pub auto_start: bool,
    pub start_on_signal: bool,
    pub stop_on_silence: bool,
    pub show_listeners: bool,
    pub listener_refresh_s: u32,
    pub reconnect_delay_s: f32,
    pub reconnect_mode: String,
    pub intro_file: PathBuf,
    pub outro_file: PathBuf,
    pub play_intro: bool,
    pub play_outro: bool,
    pub mute_other_sources: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RecordingSettings {
    pub encoder_id: u64,
    pub folder: PathBuf,
    pub filename_pattern: String,
    pub split_minutes: u32,
    pub sync_split_to_hour: bool,
    pub overwrite: bool,
    pub auto_start_launch: bool,
    pub auto_start_connecting: bool,
    pub auto_start_connected: bool,
    pub auto_stop_disconnected: bool,
    pub start_on_signal: bool,
    pub stop_on_silence: bool,
    pub confirm_stop_shortcut: bool,
    pub auto_delete: bool,
    pub delete_older_days: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SongSettings {
    pub update_interval_s: u32,
    pub update_on_change: bool,
    pub protocol: String,
    pub fallback_artist: String,
    pub fallback_title: String,
    pub remove_parentheses: bool,
    pub uppercase: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlayerSettings {
    pub auto_crossfade: bool,
    pub crossfade_s: f32,
    pub repeat_show: bool,
    pub sequential: bool,
    pub monitor_device: String,
    pub gapless: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NetworkSettings {
    pub enabled: bool,
    pub port: u16,
    pub allow_remote: bool,
    pub require_token: bool,
    pub token: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MidiSettings {
    pub enabled: bool,
    pub device: String,
    pub learn_mode: bool,
    pub mappings: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ButtLinkSettings {
    pub enabled: bool,
    pub host: String,
    pub port: u16,
    pub room: String,
    pub username: String,
    pub password: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NotificationSettings {
    pub connect: bool,
    pub disconnect: bool,
    pub recording: bool,
    pub errors: bool,
    pub sound: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SecuritySettings {
    pub lock_while_streaming: bool,
    pub require_password: bool,
    pub password: String,
    pub hide_passwords: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemePreference {
    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MiscSettings {
    #[serde(default)]
    pub theme: ThemePreference,
    pub start_minimized: bool,
    pub confirm_quit: bool,
    pub check_updates: bool,
    pub language: String,
    pub log_level: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DspSettings {
    pub master_gain_db: f32,
    pub eq: [f32; 10],
    pub compressor_enabled: bool,
    pub compressor_threshold_db: f32,
    pub compressor_ratio: f32,
    pub compressor_attack_ms: f32,
    pub compressor_release_ms: f32,
    pub compressor_makeup_db: f32,
    pub limiter_enabled: bool,
    pub limiter_ceiling_db: f32,
    pub limiter_attack_ms: f32,
    pub limiter_release_ms: f32,
}

impl Default for DspSettings {
    fn default() -> Self {
        Self {
            master_gain_db: 0.0,
            eq: [3.5, 6.5, 5.0, 0.0, 2.5, 3.5, 6.0, 4.5, 4.0, 0.0],
            compressor_enabled: true,
            compressor_threshold_db: -3.3,
            compressor_ratio: 4.0,
            compressor_attack_ms: 1.0,
            compressor_release_ms: 50.0,
            compressor_makeup_db: 0.0,
            limiter_enabled: true,
            limiter_ceiling_db: -0.5,
            limiter_attack_ms: 0.1,
            limiter_release_ms: 10.0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MixerChannel {
    pub name: String,
    pub gain_db: f32,
    pub muted: bool,
    pub monitor: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum ScheduleAction {
    StartStreaming,
    StopStreaming,
    StartRecording,
    StopRecording,
    StartShow,
    StopShow,
}

impl ScheduleAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::StartStreaming => "Start streaming",
            Self::StopStreaming => "Stop streaming",
            Self::StartRecording => "Start recording",
            Self::StopRecording => "Stop recording",
            Self::StartShow => "Start show",
            Self::StopShow => "Stop show",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ScheduledEvent {
    pub id: u64,
    pub name: String,
    pub action: ScheduleAction,
    pub time: String,
    pub days: [bool; 7],
    pub enabled: bool,
    pub last_fired: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub servers: Vec<ServerConfig>,
    pub encoders: Vec<EncoderConfig>,
    pub stations: Vec<Station>,
    pub current_song: String,
    pub audio: AudioSettings,
    pub stream: StreamSettings,
    pub recording: RecordingSettings,
    pub song: SongSettings,
    pub player: PlayerSettings,
    pub network: NetworkSettings,
    pub midi: MidiSettings,
    pub butt_link: ButtLinkSettings,
    pub notifications: NotificationSettings,
    pub security: SecuritySettings,
    pub misc: MiscSettings,
    pub dsp: DspSettings,
    pub mixer: Vec<MixerChannel>,
    pub scheduler: Vec<ScheduledEvent>,
}

impl Default for Config {
    fn default() -> Self {
        let folder = dirs::audio_dir()
            .unwrap_or_else(|| dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")))
            .join("BUTTno recordings");
        Self {
            servers: vec![
                ServerConfig {
                    id: 1,
                    name: "icecast".into(),
                    server_type: ServerType::Icecast,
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
                },
                ServerConfig {
                    id: 2,
                    name: "shoutcast".into(),
                    server_type: ServerType::Shoutcast,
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
                },
            ],
            encoders: vec![
                EncoderConfig {
                    id: 1,
                    name: "MP3 Encoder (default)".into(),
                    codec: Codec::Mp3,
                    bitrate_kbps: 128,
                    sample_rate: 44_100,
                    channels: 2,
                    encoding_mode: "CBR".into(),
                    afterburner: true,
                    manual_bandwidth: false,
                    bandwidth_hz: 20_000,
                    profile: "Auto".into(),
                },
                EncoderConfig {
                    id: 2,
                    name: "AAC Encoder (default)".into(),
                    codec: Codec::Aac,
                    bitrate_kbps: 128,
                    sample_rate: 48_000,
                    channels: 2,
                    encoding_mode: "CBR".into(),
                    afterburner: true,
                    manual_bandwidth: false,
                    bandwidth_hz: 20_000,
                    profile: "Auto".into(),
                },
                EncoderConfig {
                    id: 3,
                    name: "Opus Encoder (default)".into(),
                    codec: Codec::Opus,
                    bitrate_kbps: 128,
                    sample_rate: 48_000,
                    channels: 2,
                    encoding_mode: "CBR".into(),
                    afterburner: true,
                    manual_bandwidth: false,
                    bandwidth_hz: 20_000,
                    profile: "Auto".into(),
                },
                EncoderConfig {
                    id: 4,
                    name: "Vorbis Encoder (default)".into(),
                    codec: Codec::Vorbis,
                    bitrate_kbps: 128,
                    sample_rate: 48_000,
                    channels: 2,
                    encoding_mode: "CBR".into(),
                    afterburner: true,
                    manual_bandwidth: false,
                    bandwidth_hz: 20_000,
                    profile: "Auto".into(),
                },
                EncoderConfig {
                    id: 5,
                    name: "FLAC Encoder (default)".into(),
                    codec: Codec::Flac,
                    bitrate_kbps: 0,
                    sample_rate: 48_000,
                    channels: 2,
                    encoding_mode: "Lossless".into(),
                    afterburner: false,
                    manual_bandwidth: false,
                    bandwidth_hz: 20_000,
                    profile: "Auto".into(),
                },
                EncoderConfig {
                    id: 6,
                    name: "WAV Encoder (default)".into(),
                    codec: Codec::Wav,
                    bitrate_kbps: 0,
                    sample_rate: 48_000,
                    channels: 2,
                    encoding_mode: "PCM".into(),
                    afterburner: false,
                    manual_bandwidth: false,
                    bandwidth_hz: 20_000,
                    profile: "Auto".into(),
                },
            ],
            stations: vec![
                Station {
                    id: 1,
                    name: "Station #1".into(),
                    server_id: 1,
                    encoder_id: 2,
                },
                Station {
                    id: 2,
                    name: "Station #2".into(),
                    server_id: 2,
                    encoder_id: 1,
                },
            ],
            current_song: "Sia - Unstoppable".into(),
            audio: AudioSettings {
                sample_rate: 48_000,
                buffer_ms: 50,
                input_1: "Default input".into(),
                input_2: "Default input".into(),
                monitor: "Default output".into(),
                input_1_left: 1,
                input_1_right: 1,
                input_2_left: 1,
                input_2_right: 1,
                monitor_left: 1,
                monitor_right: 2,
                input_1_mono: false,
                input_2_mono: false,
                stream_channels: "Stereo".into(),
                record_channels: "Stereo".into(),
                auto_duck: false,
                duck_source: "Audio Player".into(),
                duck_threshold_db: -24.0,
                duck_amount_db: 18.0,
                duck_attack_ms: 5,
                duck_release_ms: 100,
                signal_threshold_db: -50.0,
                signal_duration_s: 0.1,
                silence_threshold_db: -50.0,
                silence_duration_s: 5.0,
            },
            stream: StreamSettings {
                auto_start: false,
                start_on_signal: false,
                stop_on_silence: false,
                show_listeners: true,
                listener_refresh_s: 10,
                reconnect_delay_s: 1.0,
                reconnect_mode: "Normal".into(),
                intro_file: PathBuf::new(),
                outro_file: PathBuf::new(),
                play_intro: false,
                play_outro: false,
                mute_other_sources: false,
            },
            recording: RecordingSettings {
                encoder_id: 6,
                folder,
                filename_pattern: "rec_%Y%m%d_%H_%M_%S.wav".into(),
                split_minutes: 60,
                sync_split_to_hour: false,
                overwrite: false,
                auto_start_launch: false,
                auto_start_connecting: false,
                auto_start_connected: true,
                auto_stop_disconnected: true,
                start_on_signal: false,
                stop_on_silence: false,
                confirm_stop_shortcut: true,
                auto_delete: false,
                delete_older_days: 30,
            },
            song: SongSettings {
                update_interval_s: 10,
                update_on_change: true,
                protocol: "ICY".into(),
                fallback_artist: String::new(),
                fallback_title: String::new(),
                remove_parentheses: false,
                uppercase: false,
            },
            player: PlayerSettings {
                auto_crossfade: false,
                crossfade_s: 10.0,
                repeat_show: false,
                sequential: true,
                monitor_device: "Default output".into(),
                gapless: true,
            },
            network: NetworkSettings {
                enabled: false,
                port: 1256,
                allow_remote: false,
                require_token: true,
                token: "change-me".into(),
            },
            midi: MidiSettings {
                enabled: false,
                device: String::new(),
                learn_mode: false,
                mappings: Vec::new(),
            },
            butt_link: ButtLinkSettings {
                enabled: false,
                host: "localhost".into(),
                port: 5999,
                room: String::new(),
                username: String::new(),
                password: String::new(),
            },
            notifications: NotificationSettings {
                connect: true,
                disconnect: true,
                recording: true,
                errors: true,
                sound: false,
            },
            security: SecuritySettings {
                lock_while_streaming: false,
                require_password: false,
                password: String::new(),
                hide_passwords: true,
            },
            misc: MiscSettings {
                theme: ThemePreference::System,
                start_minimized: false,
                confirm_quit: true,
                check_updates: true,
                language: "English".into(),
                log_level: "Info".into(),
            },
            dsp: DspSettings::default(),
            mixer: vec![
                MixerChannel {
                    name: "Input 1".into(),
                    gain_db: 0.0,
                    muted: true,
                    monitor: true,
                },
                MixerChannel {
                    name: "Input 2".into(),
                    gain_db: -11.7,
                    muted: true,
                    monitor: true,
                },
                MixerChannel {
                    name: "Audio Player".into(),
                    gain_db: -5.7,
                    muted: true,
                    monitor: false,
                },
                MixerChannel {
                    name: "BUTTno Link".into(),
                    gain_db: 0.0,
                    muted: false,
                    monitor: true,
                },
                MixerChannel {
                    name: "Streaming".into(),
                    gain_db: 8.1,
                    muted: true,
                    monitor: true,
                },
                MixerChannel {
                    name: "Recording".into(),
                    gain_db: 0.0,
                    muted: true,
                    monitor: false,
                },
                MixerChannel {
                    name: "Monitor".into(),
                    gain_db: -1.0,
                    muted: true,
                    monitor: false,
                },
                MixerChannel {
                    name: "Master Gain".into(),
                    gain_db: 0.0,
                    muted: false,
                    monitor: false,
                },
            ],
            scheduler: Vec::new(),
        }
    }
}

impl Config {
    pub fn path() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("BUTTno")
            .join("config.json")
    }

    pub fn load() -> Self {
        let path = Self::path();
        let text = fs::read_to_string(&path).or_else(|_| {
            fs::read_to_string(
                dirs::config_dir()
                    .unwrap_or_else(|| PathBuf::from("."))
                    .join("BUTTM Rust")
                    .join("config.json"),
            )
        });
        match text {
            Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).context("create config directory")?;
        }
        let text = serde_json::to_string_pretty(self).context("serialize config")?;
        fs::write(path, text).context("write config")?;
        Ok(())
    }

    pub fn server(&self, id: u64) -> Option<&ServerConfig> {
        self.servers.iter().find(|server| server.id == id)
    }

    pub fn encoder(&self, id: u64) -> Option<&EncoderConfig> {
        self.encoders.iter().find(|encoder| encoder.id == id)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SettingsPage {
    Audio,
    Stream,
    Record,
    SongUpdate,
    SongProtocol,
    AudioPlayer,
    NetworkControl,
    MidiControl,
    ButtLink,
    Notifications,
    Security,
    Misc,
}

impl SettingsPage {
    pub fn label(self) -> &'static str {
        match self {
            Self::Audio => "Audio",
            Self::Stream => "Stream",
            Self::Record => "Record",
            Self::SongUpdate => "Song update",
            Self::SongProtocol => "Song protocol",
            Self::AudioPlayer => "Audio Player",
            Self::NetworkControl => "Network Control",
            Self::MidiControl => "MIDI Control",
            Self::ButtLink => "BUTTno Link",
            Self::Notifications => "Notifications",
            Self::Security => "Security",
            Self::Misc => "Misc",
        }
    }

    pub const ALL: [Self; 9] = [
        Self::Audio,
        Self::Stream,
        Self::Record,
        Self::SongUpdate,
        Self::SongProtocol,
        Self::AudioPlayer,
        Self::Notifications,
        Self::Security,
        Self::Misc,
    ];
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_defaults_to_system() {
        assert_eq!(ThemePreference::default(), ThemePreference::System);
    }

    #[test]
    fn config_round_trip_preserves_theme() {
        let mut config = Config::default();
        config.misc.theme = ThemePreference::Light;
        let json = serde_json::to_string(&config).expect("serialize config");
        let restored: Config = serde_json::from_str(&json).expect("deserialize config");
        assert_eq!(restored.misc.theme, ThemePreference::Light);
    }
}
