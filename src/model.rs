use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;

static CONFIG_PATH: OnceLock<PathBuf> = OnceLock::new();

pub fn set_config_path(path: PathBuf) {
    let _ = CONFIG_PATH.set(path);
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum ServerType {
    Icecast,
    Shoutcast,
    WebRtc,
    Rtmp,
    ButtLink,
}

impl ServerType {
    pub fn label(self) -> &'static str {
        match self {
            Self::Icecast => "Icecast",
            Self::Shoutcast => "Shoutcast",
            Self::WebRtc => "WebRTC (WHIP)",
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
    pub const ALL: [Self; 6] = [
        Self::Mp3,
        Self::Aac,
        Self::Opus,
        Self::Vorbis,
        Self::Flac,
        Self::Wav,
    ];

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
            Self::Aac => "audio/aacp",
            Self::Opus => "audio/ogg",
            Self::Vorbis => "audio/ogg",
            Self::Flac => "audio/flac",
            Self::Wav => "audio/wav",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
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
    pub trusted_certificate: bool,
    pub expand_variables: bool,
    pub whip_url: String,
    pub ice_server: String,
    pub bearer_token: String,
}

fn prefill(env_value: Option<&'static str>, fallback: &str) -> String {
    env_value.unwrap_or(fallback).to_string()
}

fn prefill_port() -> u16 {
    option_env!("BUTTNO_PREFILL_PORT")
        .and_then(|value| value.parse().ok())
        .unwrap_or(8000)
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            id: 1,
            name: prefill(option_env!("BUTTNO_PREFILL_NAME"), "icecast"),
            server_type: ServerType::Icecast,
            address: prefill(option_env!("BUTTNO_PREFILL_HOST"), "localhost"),
            port: prefill_port(),
            username: prefill(option_env!("BUTTNO_PREFILL_USER"), "source"),
            password: prefill(option_env!("BUTTNO_PREFILL_PASS"), ""),
            mountpoint: prefill(option_env!("BUTTNO_PREFILL_MOUNTPOINT"), "stream"),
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
            trusted_certificate: false,
            expand_variables: false,
            whip_url: String::new(),
            ice_server: String::new(),
            bearer_token: String::new(),
        }
    }
}

impl ServerConfig {
    pub fn source_url(&self) -> String {
        let scheme = if self.encryption { "https" } else { "http" };
        let mount = self.mountpoint.trim_matches('/');
        format!("{scheme}://{}:{}/{mount}", self.address, self.port)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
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

impl Default for EncoderConfig {
    fn default() -> Self {
        Self {
            id: 1,
            name: "MP3 Encoder".into(),
            codec: Codec::Mp3,
            bitrate_kbps: 128,
            sample_rate: 44_100,
            channels: 2,
            encoding_mode: "CBR".into(),
            afterburner: true,
            manual_bandwidth: false,
            bandwidth_hz: 20_000,
            profile: "Auto".into(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Station {
    pub id: u64,
    pub name: String,
    pub server_id: u64,
    pub encoder_id: u64,
    pub enabled: bool,
}

impl Default for Station {
    fn default() -> Self {
        Self {
            id: 1,
            name: "Station #1".into(),
            server_id: 1,
            encoder_id: 1,
            enabled: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioSettings {
    pub sample_rate: u32,
    pub buffer_ms: u32,
    pub input_1: String,
    pub input_2: String,
    pub input_1_id: String,
    pub input_2_id: String,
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
    pub remember_by: String,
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

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            sample_rate: 48_000,
            buffer_ms: 50,
            input_1: "Default input".into(),
            input_2: "Disabled".into(),
            input_1_id: String::new(),
            input_2_id: String::new(),
            monitor: "Default output".into(),
            input_1_left: 1,
            input_1_right: 2,
            input_2_left: 1,
            input_2_right: 2,
            monitor_left: 1,
            monitor_right: 2,
            input_1_mono: false,
            input_2_mono: false,
            stream_channels: "Stereo".into(),
            record_channels: "Stereo".into(),
            remember_by: "Name".into(),
            auto_duck: false,
            duck_source: "Primary input".into(),
            duck_threshold_db: -24.0,
            duck_amount_db: 18.0,
            duck_attack_ms: 5,
            duck_release_ms: 100,
            signal_threshold_db: -50.0,
            signal_duration_s: 0.1,
            silence_threshold_db: -50.0,
            silence_duration_s: 5.0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct StreamSettings {
    pub auto_start: bool,
    pub start_on_signal: bool,
    pub stop_on_silence: bool,
    pub start_signal_s: f32,
    pub stop_silence_s: f32,
    pub confirm_disconnect: bool,
    pub show_listeners: bool,
    pub listener_refresh_s: u32,
    pub reconnect_delay_s: f32,
    pub reconnect_mode: String,
    pub intro_file: PathBuf,
    pub outro_file: PathBuf,
    pub play_intro: bool,
    pub play_outro: bool,
    pub mute_other_sources: bool,
    pub delay_enabled: bool,
    pub delay_s: f32,
    pub delay_unit: String,
}

impl Default for StreamSettings {
    fn default() -> Self {
        Self {
            auto_start: false,
            start_on_signal: false,
            stop_on_silence: false,
            start_signal_s: 2.0,
            stop_silence_s: 5.0,
            confirm_disconnect: true,
            show_listeners: true,
            listener_refresh_s: 3,
            reconnect_delay_s: 1.0,
            reconnect_mode: "Normal".into(),
            intro_file: PathBuf::new(),
            outro_file: PathBuf::new(),
            play_intro: false,
            play_outro: false,
            mute_other_sources: false,
            delay_enabled: false,
            delay_s: 10.0,
            delay_unit: "Seconds".into(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct RecordingSettings {
    pub encoder_id: u64,
    pub folder: PathBuf,
    pub filename_pattern: String,
    pub split_minutes: u32,
    pub sync_split_to_hour: bool,
    pub overwrite: bool,
    pub auto_record_enabled: bool,
    pub auto_start_launch: bool,
    pub auto_start_connecting: bool,
    pub auto_start_connected: bool,
    pub auto_stop_disconnected: bool,
    pub start_on_signal: bool,
    pub stop_on_silence: bool,
    pub start_signal_s: f32,
    pub stop_silence_s: f32,
    pub confirm_stop_shortcut: bool,
    pub auto_delete: bool,
    pub delete_older_days: u32,
}

impl Default for RecordingSettings {
    fn default() -> Self {
        let folder = dirs::audio_dir()
            .unwrap_or_else(|| dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")))
            .join("BUTTno recordings");
        Self {
            encoder_id: 6,
            folder,
            filename_pattern: "rec_%Y%m%d_%H%M%S.wav".into(),
            split_minutes: 0,
            sync_split_to_hour: false,
            overwrite: false,
            auto_record_enabled: false,
            auto_start_launch: false,
            auto_start_connecting: false,
            auto_start_connected: false,
            auto_stop_disconnected: false,
            start_on_signal: false,
            stop_on_silence: false,
            start_signal_s: 2.0,
            stop_silence_s: 5.0,
            confirm_stop_shortcut: true,
            auto_delete: false,
            delete_older_days: 30,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SongSettings {
    pub update_interval_s: u32,
    pub update_on_change: bool,
    pub protocol: String,
    pub fallback_artist: String,
    pub fallback_title: String,
    pub remove_parentheses: bool,
    pub uppercase: bool,
    pub read_last_line: bool,
    pub file_enabled: bool,
    pub file_path: PathBuf,
    pub url_enabled: bool,
    pub url: String,
    pub player_enabled: bool,
    pub player: String,
    pub delay_s: u32,
    pub prefix: String,
    pub suffix: String,
}

impl Default for SongSettings {
    fn default() -> Self {
        Self {
            update_interval_s: 10,
            update_on_change: true,
            protocol: "ICY".into(),
            fallback_artist: String::new(),
            fallback_title: String::new(),
            remove_parentheses: false,
            uppercase: false,
            read_last_line: false,
            file_enabled: false,
            file_path: PathBuf::new(),
            url_enabled: false,
            url: String::new(),
            player_enabled: false,
            player: "Music".into(),
            delay_s: 0,
            prefix: String::new(),
            suffix: String::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct PlayerSettings {
    pub auto_crossfade: bool,
    pub crossfade_s: f32,
    pub repeat_show: bool,
    pub sequential: bool,
    pub monitor_device: String,
    pub gapless: bool,
}

impl Default for PlayerSettings {
    fn default() -> Self {
        Self {
            auto_crossfade: false,
            crossfade_s: 10.0,
            repeat_show: false,
            sequential: true,
            monitor_device: "Default output".into(),
            gapless: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct NetworkSettings {
    pub enabled: bool,
    pub port: u16,
    pub allow_remote: bool,
    pub require_token: bool,
    pub token: String,
}

impl Default for NetworkSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            port: 1257,
            allow_remote: false,
            require_token: false,
            token: "change-me".into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub enum MidiCommand {
    #[default]
    StartStopBroadcast,
    StartBroadcast,
    StopBroadcast,
    StartStopRecording,
    StartRecording,
    StopRecording,
    MasterGain,
    StreamingGain,
    RecordingGain,
    PrimaryDeviceGain,
    SecondaryDeviceGain,
    Crossfader,
    MutePrimary,
    MuteSecondary,
}

impl MidiCommand {
    pub const ALL: [Self; 14] = [
        Self::StartStopBroadcast,
        Self::StartBroadcast,
        Self::StopBroadcast,
        Self::StartStopRecording,
        Self::StartRecording,
        Self::StopRecording,
        Self::MasterGain,
        Self::StreamingGain,
        Self::RecordingGain,
        Self::PrimaryDeviceGain,
        Self::SecondaryDeviceGain,
        Self::Crossfader,
        Self::MutePrimary,
        Self::MuteSecondary,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::StartStopBroadcast => "Start/Stop broadcasting",
            Self::StartBroadcast => "Start broadcasting",
            Self::StopBroadcast => "Stop broadcasting",
            Self::StartStopRecording => "Start/Stop recording",
            Self::StartRecording => "Start recording",
            Self::StopRecording => "Stop recording",
            Self::MasterGain => "Master Gain",
            Self::StreamingGain => "Streaming Gain",
            Self::RecordingGain => "Recording Gain",
            Self::PrimaryDeviceGain => "Primary Device Gain",
            Self::SecondaryDeviceGain => "Secondary Device Gain",
            Self::Crossfader => "Cross fader",
            Self::MutePrimary => "Mute/Unmute Primary Device",
            Self::MuteSecondary => "Mute/Unmute Secondary Device",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum MidiCcMode {
    #[default]
    Absolute,
    SoftTakeover,
    RelativeTwosComplement,
    RelativeBinaryOffset,
}

impl MidiCcMode {
    pub const ALL: [Self; 4] = [
        Self::Absolute,
        Self::SoftTakeover,
        Self::RelativeTwosComplement,
        Self::RelativeBinaryOffset,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Absolute => "Absolute",
            Self::SoftTakeover => "Absolute (soft takeover)",
            Self::RelativeTwosComplement => "Relative (two's complement)",
            Self::RelativeBinaryOffset => "Relative (binary offset)",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum MidiMessageType {
    #[default]
    Cc,
    NoteOn,
}

impl MidiMessageType {
    pub const ALL: [Self; 2] = [Self::Cc, Self::NoteOn];

    pub fn label(self) -> &'static str {
        match self {
            Self::Cc => "CC",
            Self::NoteOn => "Note On",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct MidiMapping {
    pub command: MidiCommand,
    pub enabled: bool,
    pub channel: u8,
    pub cc: u8,
    pub msg_type: MidiMessageType,
    pub mode: MidiCcMode,
}

impl Default for MidiMapping {
    fn default() -> Self {
        Self {
            command: MidiCommand::StartStopBroadcast,
            enabled: false,
            channel: 0,
            cc: 0,
            msg_type: MidiMessageType::Cc,
            mode: MidiCcMode::Absolute,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct MidiSettings {
    pub enabled: bool,
    pub device: String,
    pub learn_mode: bool,
    pub mappings: Vec<MidiMapping>,
}

impl Default for MidiSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            device: String::new(),
            learn_mode: false,
            mappings: MidiCommand::ALL
                .iter()
                .map(|command| MidiMapping {
                    command: *command,
                    ..MidiMapping::default()
                })
                .collect(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ButtLinkSettings {
    pub enabled: bool,
    pub host: String,
    pub port: u16,
    pub room: String,
    pub username: String,
    pub password: String,
}

impl Default for ButtLinkSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            host: "localhost".into(),
            port: 5999,
            room: String::new(),
            username: String::new(),
            password: String::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct NotificationSettings {
    pub connect: bool,
    pub disconnect: bool,
    pub recording: bool,
    pub errors: bool,
    pub sound: bool,
}

impl Default for NotificationSettings {
    fn default() -> Self {
        Self {
            connect: true,
            disconnect: true,
            recording: true,
            errors: true,
            sound: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SecuritySettings {
    pub lock_while_streaming: bool,
    pub require_password: bool,
    pub password: String,
    pub hide_passwords: bool,
}

impl Default for SecuritySettings {
    fn default() -> Self {
        Self {
            lock_while_streaming: false,
            require_password: false,
            password: String::new(),
            hide_passwords: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
#[derive(Default)]
pub struct TlsSettings {
    pub ca_path: String,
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
#[serde(default)]
pub struct MiscSettings {
    pub theme: ThemePreference,
    pub start_minimized: bool,
    pub confirm_quit: bool,
    pub check_updates: bool,
    pub language: String,
    pub log_level: String,
    pub display_color: String,
    pub vu_style: String,
    pub scale_percent: u32,
    pub attach_settings: bool,
    pub always_on_top: bool,
    pub remember_position: bool,
    pub hide_log_on_start: bool,
    pub cycle_display_5s: bool,
    pub disable_gain_control: bool,
    pub always_show_vu_tabs: bool,
    pub windows_microphone_prompted: bool,
}

impl Default for MiscSettings {
    fn default() -> Self {
        Self {
            theme: ThemePreference::System,
            start_minimized: false,
            confirm_quit: true,
            check_updates: true,
            language: "English".into(),
            log_level: "Info".into(),
            display_color: "#0a84ff".into(),
            vu_style: "Solid".into(),
            scale_percent: 100,
            attach_settings: false,
            always_on_top: false,
            remember_position: false,
            hide_log_on_start: false,
            cycle_display_5s: false,
            disable_gain_control: false,
            always_show_vu_tabs: true,
            windows_microphone_prompted: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct DspSettings {
    pub master_gain_db: f32,
    pub eq: [f32; 10],
    pub eq_stream: bool,
    pub eq_record: bool,
    pub compressor_enabled: bool,
    pub compressor_stream: bool,
    pub compressor_record: bool,
    pub compressor_threshold_db: f32,
    pub compressor_ratio: f32,
    pub compressor_attack_ms: f32,
    pub compressor_release_ms: f32,
    pub compressor_makeup_db: f32,
    pub aggressive_mode: bool,
    pub limiter_enabled: bool,
    pub limiter_stream: bool,
    pub limiter_record: bool,
    pub limiter_ceiling_db: f32,
    pub limiter_attack_ms: f32,
    pub limiter_release_ms: f32,
}

impl Default for DspSettings {
    fn default() -> Self {
        Self {
            master_gain_db: 0.0,
            eq: [0.0; 10],
            eq_stream: true,
            eq_record: true,
            compressor_enabled: true,
            compressor_stream: true,
            compressor_record: true,
            compressor_threshold_db: -3.3,
            compressor_ratio: 4.0,
            compressor_attack_ms: 1.0,
            compressor_release_ms: 50.0,
            compressor_makeup_db: 0.0,
            aggressive_mode: false,
            limiter_enabled: true,
            limiter_stream: true,
            limiter_record: true,
            limiter_ceiling_db: -0.5,
            limiter_attack_ms: 0.1,
            limiter_release_ms: 10.0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct MixerChannel {
    pub name: String,
    pub gain_db: f32,
    pub muted: bool,
    pub monitor: bool,
}

impl Default for MixerChannel {
    fn default() -> Self {
        Self {
            name: "Channel".into(),
            gain_db: 0.0,
            muted: false,
            monitor: false,
        }
    }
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
#[serde(default)]
pub struct ScheduledEvent {
    pub id: u64,
    pub name: String,
    pub action: ScheduleAction,
    pub time: String,
    pub days: [bool; 7],
    pub enabled: bool,
    pub last_fired: Option<String>,
}

impl Default for ScheduledEvent {
    fn default() -> Self {
        Self {
            id: 1,
            name: "Event #1".into(),
            action: ScheduleAction::StartStreaming,
            time: "00:00".into(),
            days: [true; 7],
            enabled: true,
            last_fired: None,
        }
    }
}

pub const MIXER_INPUT_1: usize = 0;
pub const MIXER_INPUT_2: usize = 1;
pub const MIXER_PLAYER: usize = 2;
pub const MIXER_STREAMING: usize = 4;
pub const MIXER_RECORDING: usize = 5;
pub const MIXER_MASTER: usize = 7;

pub fn default_mixer() -> Vec<MixerChannel> {
    vec![
        MixerChannel {
            name: "Input 1".into(),
            gain_db: 0.0,
            muted: false,
            monitor: true,
        },
        MixerChannel {
            name: "Input 2".into(),
            gain_db: 0.0,
            muted: false,
            monitor: true,
        },
        MixerChannel {
            name: "Audio Player".into(),
            gain_db: 0.0,
            muted: false,
            monitor: false,
        },
        MixerChannel {
            name: "BUTTno Link".into(),
            gain_db: 0.0,
            muted: true,
            monitor: true,
        },
        MixerChannel {
            name: "Streaming".into(),
            gain_db: 0.0,
            muted: false,
            monitor: true,
        },
        MixerChannel {
            name: "Recording".into(),
            gain_db: 0.0,
            muted: false,
            monitor: false,
        },
        MixerChannel {
            name: "Monitor".into(),
            gain_db: 0.0,
            muted: false,
            monitor: false,
        },
        MixerChannel {
            name: "Master Gain".into(),
            gain_db: 0.0,
            muted: false,
            monitor: false,
        },
    ]
}

fn legacy_version() -> u32 {
    0
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    #[serde(default = "legacy_version")]
    pub config_version: u32,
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
    pub tls: TlsSettings,
    pub misc: MiscSettings,
    pub dsp: DspSettings,
    pub mixer: Vec<MixerChannel>,
    pub scheduler: Vec<ScheduledEvent>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            config_version: 4,
            servers: vec![
                ServerConfig {
                    id: 1,
                    server_type: ServerType::Icecast,
                    ..ServerConfig::default()
                },
                ServerConfig {
                    id: 2,
                    name: "shoutcast".into(),
                    server_type: ServerType::Shoutcast,
                    address: "localhost".into(),
                    port: 8000,
                    username: "source".into(),
                    password: String::new(),
                    ..ServerConfig::default()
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
                    profile: "Auto".into(),
                    ..EncoderConfig::default()
                },
                EncoderConfig {
                    id: 2,
                    name: "AAC Encoder (default)".into(),
                    codec: Codec::Aac,
                    bitrate_kbps: 128,
                    sample_rate: 48_000,
                    channels: 2,
                    encoding_mode: "CBR".into(),
                    profile: "LC".into(),
                    ..EncoderConfig::default()
                },
                EncoderConfig {
                    id: 3,
                    name: "Opus Encoder (default)".into(),
                    codec: Codec::Opus,
                    bitrate_kbps: 128,
                    sample_rate: 48_000,
                    channels: 2,
                    encoding_mode: "CBR".into(),
                    profile: "Auto".into(),
                    ..EncoderConfig::default()
                },
                EncoderConfig {
                    id: 4,
                    name: "Vorbis Encoder (default)".into(),
                    codec: Codec::Vorbis,
                    bitrate_kbps: 128,
                    sample_rate: 48_000,
                    channels: 2,
                    encoding_mode: "VBR".into(),
                    profile: "Auto".into(),
                    ..EncoderConfig::default()
                },
                EncoderConfig {
                    id: 5,
                    name: "FLAC Encoder (default)".into(),
                    codec: Codec::Flac,
                    bitrate_kbps: 0,
                    sample_rate: 48_000,
                    channels: 2,
                    encoding_mode: "Lossless".into(),
                    profile: "Auto".into(),
                    ..EncoderConfig::default()
                },
                EncoderConfig {
                    id: 6,
                    name: "WAV Encoder (default)".into(),
                    codec: Codec::Wav,
                    bitrate_kbps: 0,
                    sample_rate: 48_000,
                    channels: 2,
                    encoding_mode: "PCM".into(),
                    profile: "Auto".into(),
                    ..EncoderConfig::default()
                },
            ],
            stations: vec![
                Station {
                    id: 1,
                    name: "Station #1".into(),
                    server_id: 1,
                    encoder_id: 2,
                    enabled: true,
                },
                Station {
                    id: 2,
                    name: "Station #2".into(),
                    server_id: 2,
                    encoder_id: 1,
                    enabled: true,
                },
            ],
            current_song: String::new(),
            audio: AudioSettings::default(),
            stream: StreamSettings::default(),
            recording: RecordingSettings::default(),
            song: SongSettings::default(),
            player: PlayerSettings::default(),
            network: NetworkSettings::default(),
            midi: MidiSettings::default(),
            butt_link: ButtLinkSettings::default(),
            notifications: NotificationSettings::default(),
            security: SecuritySettings::default(),
            tls: TlsSettings::default(),
            misc: MiscSettings::default(),
            dsp: DspSettings::default(),
            mixer: default_mixer(),
            scheduler: Vec::new(),
        }
    }
}

impl Config {
    pub fn path() -> PathBuf {
        if let Some(path) = CONFIG_PATH.get() {
            return path.clone();
        }
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("BUTTno")
            .join("config.json")
    }

    fn backup_path(path: &std::path::Path) -> PathBuf {
        path.with_extension("json.bak")
    }

    fn parse_file(path: &std::path::Path) -> Option<Self> {
        let text = fs::read_to_string(path).ok()?;
        match serde_json::from_str::<Self>(&text) {
            Ok(config) => Some(config),
            Err(error) => {
                eprintln!("BUTTno: could not parse config {}: {error}", path.display());
                None
            }
        }
    }

    pub fn load_from(path: &std::path::Path) -> Self {
        let mut config = Self::parse_file(path)
            .or_else(|| {
                Self::parse_file(&Self::backup_path(path)).inspect(|_| {
                    eprintln!(
                        "BUTTno: recovered settings from backup {}",
                        Self::backup_path(path).display()
                    );
                })
            })
            .unwrap_or_default();
        config.hydrate_secrets(&crate::credential::key_path_for_config(path));
        config.normalize();
        config
    }

    fn hydrate_secrets(&mut self, key_path: &std::path::Path) {
        for server in &mut self.servers {
            crate::credential::decrypt_in_place(
                &mut server.password,
                key_path,
                &format!("server {} password", server.name),
            );
            crate::credential::decrypt_in_place(
                &mut server.bearer_token,
                key_path,
                &format!("server {} bearer token", server.name),
            );
        }
        crate::credential::decrypt_in_place(&mut self.network.token, key_path, "network token");
        crate::credential::decrypt_in_place(
            &mut self.security.password,
            key_path,
            "application password",
        );
        crate::credential::decrypt_in_place(
            &mut self.butt_link.password,
            key_path,
            "BUTTno Link password",
        );
    }

    fn protect_secrets(&mut self, key_path: &std::path::Path) -> Result<()> {
        for server in &mut self.servers {
            server.password = crate::credential::encrypt_secret(&server.password, key_path)
                .with_context(|| format!("encrypt server {} password", server.name))?;
            server.bearer_token = crate::credential::encrypt_secret(&server.bearer_token, key_path)
                .with_context(|| format!("encrypt server {} bearer token", server.name))?;
        }
        self.network.token = crate::credential::encrypt_secret(&self.network.token, key_path)
            .context("encrypt network token")?;
        self.security.password =
            crate::credential::encrypt_secret(&self.security.password, key_path)
                .context("encrypt application password")?;
        self.butt_link.password =
            crate::credential::encrypt_secret(&self.butt_link.password, key_path)
                .context("encrypt BUTTno Link password")?;
        Ok(())
    }

    pub fn load() -> Self {
        let path = Self::path();
        let legacy_path = dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("BUTTM Rust")
            .join("config.json");
        let mut config = if path.exists() {
            Self::load_from(&path)
        } else {
            let mut legacy = Self::parse_file(&legacy_path).unwrap_or_default();
            legacy.hydrate_secrets(&crate::credential::key_path_for_config(&legacy_path));
            legacy
        };
        config.normalize();
        config
    }

    pub fn normalize(&mut self) {
        if self.config_version == 0 {
            self.config_version = 1;
            for index in [0, 1, 2, 4, 5] {
                if let Some(channel) = self.mixer.get_mut(index) {
                    channel.muted = false;
                }
            }
            if self.audio.input_2.eq_ignore_ascii_case("Default input") {
                self.audio.input_2 = "Disabled".into();
            }
        }
        if self.config_version < 2 {
            self.config_version = 2;
            self.recording.auto_record_enabled = false;
            self.recording.auto_start_launch = false;
            self.recording.auto_start_connecting = false;
            self.recording.auto_start_connected = false;
            self.recording.auto_stop_disconnected = false;
            self.recording.start_on_signal = false;
            self.recording.stop_on_silence = false;
        }
        if self.config_version < 3 {
            self.config_version = 3;
            if self.network.port == 1256 {
                self.network.port = 1257;
            }
        }
        if self.config_version < 4 {
            self.config_version = 4;
            self.misc.windows_microphone_prompted = false;
        }
        let default = Self::default();
        if self.mixer.len() < default.mixer.len() {
            self.mixer
                .resize(default.mixer.len(), MixerChannel::default());
            for (index, channel) in default.mixer.into_iter().enumerate() {
                if self.mixer[index].name.is_empty() || self.mixer[index].name == "Channel" {
                    self.mixer[index].name = channel.name;
                }
            }
        }
        if self.misc.display_color.is_empty()
            || self.misc.display_color.eq_ignore_ascii_case("#00e5ff")
            || self.misc.display_color.eq_ignore_ascii_case("#4da3ff")
        {
            self.misc.display_color = "#0a84ff".into();
        }
        if self.stream.delay_unit.is_empty() {
            self.stream.delay_unit = "Seconds".into();
        }
        if self.stream.delay_s > 600.0 {
            self.stream.delay_s = 600.0;
        }
        if self.midi.mappings.is_empty() {
            self.midi = MidiSettings::default();
        }
        for command in MidiCommand::ALL {
            if !self
                .midi
                .mappings
                .iter()
                .any(|mapping| mapping.command == command)
            {
                self.midi.mappings.push(MidiMapping {
                    command,
                    ..MidiMapping::default()
                });
            }
        }
        if self.encoders.is_empty() {
            self.encoders = default.encoders;
        }
        if self.servers.is_empty() {
            self.servers = default.servers;
        }
    }

    pub fn save_to(&self, path: &std::path::Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).context("create config directory")?;
        }
        let key_path = crate::credential::key_path_for_config(path);
        let mut sanitized = self.clone();
        sanitized
            .protect_secrets(&key_path)
            .context("protect stored credentials")?;
        let text = serde_json::to_string_pretty(&sanitized).context("serialize config")?;
        let temp_path = path.with_extension("json.tmp");
        fs::write(&temp_path, text).context("write temporary config")?;
        if path.exists() {
            let _ = fs::copy(path, Self::backup_path(path));
        }
        #[cfg(target_os = "windows")]
        if path.exists() {
            let _ = fs::remove_file(path);
        }
        if let Err(error) = fs::rename(&temp_path, path) {
            let _ = fs::remove_file(&temp_path);
            return Err(error).context("replace config");
        }
        Ok(())
    }

    pub fn save(&self) -> Result<()> {
        self.save_to(&Self::path())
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
    Tls,
    Notifications,
    Security,
    Misc,
    Updates,
    ButtLink,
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
            Self::Tls => "TLS",
            Self::Notifications => "Notifications",
            Self::Security => "Security",
            Self::Misc => "Misc",
            Self::Updates => "Updates",
            Self::ButtLink => "BUTTno Link",
        }
    }

    pub const ALL: [Self; 14] = [
        Self::Audio,
        Self::Stream,
        Self::Record,
        Self::SongUpdate,
        Self::SongProtocol,
        Self::AudioPlayer,
        Self::NetworkControl,
        Self::MidiControl,
        Self::Tls,
        Self::Notifications,
        Self::Security,
        Self::Misc,
        Self::Updates,
        Self::ButtLink,
    ];
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct WindowState {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

pub fn window_state_path() -> PathBuf {
    Config::path()
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."))
        .join("window.json")
}

pub fn load_window_state() -> Option<WindowState> {
    let text = fs::read_to_string(window_state_path()).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn save_window_state(state: WindowState) {
    if let Some(parent) = window_state_path().parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(text) = serde_json::to_string(&state) {
        let _ = fs::write(window_state_path(), text);
    }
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

    #[test]
    fn legacy_config_loads_with_defaults() {
        let json = r#"{"current_song":"Old","servers":[{"id":1,"name":"s","server_type":"Icecast","address":"a","port":8000,"username":"source","password":"","mountpoint":"/m","legacy_icecast":false,"inline_metadata":false,"encryption":false,"listeners_url":"","listeners_mountpoint":"","station_name":"n","description":"","genre":"g","url":"","public":true}],"mixer":[{"name":"Input 1","gain_db":0.0,"muted":false,"monitor":true}]}"#;
        let config: Config = serde_json::from_str(json).expect("legacy config");
        assert_eq!(config.current_song, "Old");
        assert_eq!(config.stream.reconnect_mode, "Normal");
        assert!(config.dsp.compressor_enabled);
        assert_eq!(config.midi.mappings.len(), MidiCommand::ALL.len());
    }

    #[test]
    fn migrates_old_config_mutes_and_secondary_input() {
        let mut config = Config {
            config_version: 0,
            ..Config::default()
        };
        for index in [0, 1, 2, 4, 5] {
            config.mixer[index].muted = true;
        }
        config.audio.input_2 = "Default input".into();
        config.normalize();
        assert_eq!(config.config_version, 4);
        for index in [0, 1, 2, 4, 5] {
            assert!(!config.mixer[index].muted);
        }
        assert_eq!(config.audio.input_2, "Disabled");
    }

    #[test]
    fn corrupt_config_recovers_from_atomic_backup() {
        let dir = std::env::temp_dir().join(format!("buttno-config-test-{}", std::process::id()));
        let path = dir.join("config.json");
        let _ = fs::remove_dir_all(&dir);
        let mut config = Config {
            current_song: "Safe Song".into(),
            ..Config::default()
        };
        config.save_to(&path).expect("first save");
        config.current_song = "Newest Song".into();
        config.save_to(&path).expect("second save");
        fs::write(&path, "{ broken json").expect("corrupt primary");
        let recovered = Config::load_from(&path);
        assert_eq!(recovered.current_song, "Safe Song");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn migration_disables_old_auto_recording() {
        let mut config = Config {
            config_version: 1,
            ..Config::default()
        };
        config.recording.auto_start_connected = true;
        config.recording.auto_start_launch = true;
        config.recording.auto_stop_disconnected = true;
        config.recording.start_on_signal = true;
        config.normalize();
        assert_eq!(config.config_version, 4);
        assert!(!config.recording.auto_record_enabled);
        assert!(!config.recording.auto_start_connected);
        assert!(!config.recording.auto_start_launch);
        assert!(!config.recording.auto_stop_disconnected);
        assert!(!config.recording.start_on_signal);
    }

    #[test]
    fn migrates_control_port_away_from_butt_default() {
        let mut config = Config {
            config_version: 2,
            ..Config::default()
        };
        config.network.port = 1256;
        config.normalize();
        assert_eq!(config.config_version, 4);
        assert_eq!(config.network.port, 1257);
        config.network.port = 1300;
        config.config_version = 2;
        config.normalize();
        assert_eq!(config.network.port, 1300);
    }

    #[test]
    fn credentials_are_encrypted_at_rest_and_legacy_values_migrate() {
        let dir = std::env::temp_dir().join(format!(
            "buttno-secret-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("config.json");
        let mut config = Config::default();
        config.servers[0].password = "super-secret-password".into();
        config.servers[0].bearer_token = "super-secret-token".into();
        config.security.password = "app-lock-password".into();
        config.save_to(&path).expect("save encrypted config");
        let raw = fs::read_to_string(&path).expect("read raw config");
        assert!(!raw.contains("super-secret-password"));
        assert!(!raw.contains("super-secret-token"));
        assert!(!raw.contains("app-lock-password"));
        assert!(raw.contains("enc:v1:"));
        let loaded = Config::load_from(&path);
        assert_eq!(loaded.servers[0].password, "super-secret-password");
        assert_eq!(loaded.servers[0].bearer_token, "super-secret-token");
        assert_eq!(loaded.security.password, "app-lock-password");
        assert!(dir.join("credentials.key").exists());
        // Legacy plaintext config is accepted and encrypted on next save.
        let legacy_path = dir.join("legacy.json");
        let mut legacy = Config::default();
        legacy.servers[0].password = "legacy-password".into();
        let raw_legacy = serde_json::to_string_pretty(&legacy).expect("legacy json");
        fs::write(&legacy_path, raw_legacy).expect("write legacy");
        let loaded_legacy = Config::load_from(&legacy_path);
        assert_eq!(loaded_legacy.servers[0].password, "legacy-password");
        loaded_legacy.save_to(&legacy_path).expect("migrate save");
        let raw_migrated = fs::read_to_string(&legacy_path).expect("read migrated");
        assert!(!raw_migrated.contains("legacy-password"));
        assert_eq!(
            Config::load_from(&legacy_path).servers[0].password,
            "legacy-password"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_stations_default_to_enabled() {
        let config: Config = serde_json::from_str(
            r#"{"stations":[{"id":1,"name":"Legacy","server_id":1,"encoder_id":1}]}"#,
        )
        .expect("legacy station");
        assert!(config.stations[0].enabled);
        assert!(config.stream.confirm_disconnect);
    }

    #[test]
    fn midi_has_all_commands() {
        let config = Config::default();
        assert_eq!(config.midi.mappings.len(), MidiCommand::ALL.len());
    }
}
