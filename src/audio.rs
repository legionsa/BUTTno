use crate::model::Config;
use anyhow::{Context, Result, anyhow};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample, Stream, StreamConfig};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread;
use std::time::{Duration, Instant};
use tokio::sync::broadcast;

#[derive(Clone, Debug)]
pub struct AudioFrame {
    pub pcm: Vec<i16>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceOption {
    pub value: String,
    pub label: String,
}

fn host_backend_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "Core Audio"
    } else if cfg!(target_os = "windows") {
        "Windows WASAPI"
    } else {
        "Audio"
    }
}

fn parse_device_value(value: &str) -> (Option<bool>, &str) {
    if let Some(rest) = value.strip_prefix("loopback:") {
        (Some(true), rest)
    } else if let Some(rest) = value.strip_prefix("input:") {
        (Some(false), rest)
    } else {
        (None, value)
    }
}

pub fn input_device_options() -> Vec<DeviceOption> {
    let host = cpal::default_host();
    let mut options = vec![DeviceOption {
        value: "Default input".into(),
        label: "0: Default PCM device (default)".into(),
    }];
    let mut input_names = Vec::new();
    let mut index = 1;
    if let Ok(devices) = host.input_devices() {
        for device in devices {
            let name = device.to_string();
            input_names.push(name.to_ascii_lowercase());
            options.push(DeviceOption {
                value: format!("input:{name}"),
                label: format!("{index}: {name} [{}]", host_backend_label()),
            });
            index += 1;
        }
    }
    for name in winmm_input_device_options() {
        options.push(DeviceOption {
            value: format!("winmm:{name}"),
            label: format!("{index}: {name} [Windows WMME]"),
        });
        index += 1;
    }
    if let Ok(devices) = host.output_devices() {
        for device in devices {
            let name = device.to_string();
            if input_names
                .iter()
                .any(|input| input.eq_ignore_ascii_case(&name))
            {
                continue;
            }
            options.push(DeviceOption {
                value: format!("loopback:{name}"),
                label: format!("{index}: {name} [Loopback] [{}]", host_backend_label()),
            });
            index += 1;
        }
    }
    options
}

fn winmm_input_device_options() -> Vec<String> {
    #[cfg(target_os = "windows")]
    {
        winmm::input_devices()
            .into_iter()
            .map(|(_, name)| name)
            .collect()
    }
    #[cfg(not(target_os = "windows"))]
    {
        Vec::new()
    }
}

pub fn device_display_label(value: &str, options: &[DeviceOption]) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("default input")
        || trimmed.eq_ignore_ascii_case("default pcm device (default)")
        || trimmed.eq_ignore_ascii_case("0: default pcm device (default)")
    {
        return "0: Default PCM device (default)".into();
    }
    if let Some(option) = options.iter().find(|option| option.value == value) {
        return option.label.clone();
    }
    let (_, raw_name) = parse_device_value(trimmed);
    if let Some(option) = options.iter().find(|option| {
        let (_, option_name) = parse_device_value(&option.value);
        option_name.eq_ignore_ascii_case(raw_name)
    }) {
        return option.label.clone();
    }
    format!("Unavailable: {trimmed}")
}

fn device_id_for_value(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("default input")
        || trimmed.eq_ignore_ascii_case("disabled")
        || trimmed.eq_ignore_ascii_case("default pcm device (default)")
        || trimmed.eq_ignore_ascii_case("0: default pcm device (default)")
    {
        return String::new();
    }
    if trimmed.starts_with("winmm:") {
        return String::new();
    }
    let host = cpal::default_host();
    let (kind, raw_name) = parse_device_value(trimmed);
    let lookup = |devices: Vec<cpal::Device>| -> String {
        for device in &devices {
            if device.to_string().eq_ignore_ascii_case(raw_name) {
                return device.id().map(|id| id.to_string()).unwrap_or_default();
            }
        }
        String::new()
    };
    match kind {
        Some(true) => host
            .output_devices()
            .map(|devices| lookup(devices.collect()))
            .unwrap_or_default(),
        Some(false) => host
            .input_devices()
            .map(|devices| lookup(devices.collect()))
            .unwrap_or_default(),
        None => {
            let input_id = host
                .input_devices()
                .map(|devices| lookup(devices.collect()))
                .unwrap_or_default();
            if !input_id.is_empty() {
                input_id
            } else {
                host.output_devices()
                    .map(|devices| lookup(devices.collect()))
                    .unwrap_or_default()
            }
        }
    }
}

pub fn input_device_id(value: &str) -> String {
    device_id_for_value(value)
}

pub fn output_device_names() -> Vec<String> {
    let host = cpal::default_host();
    let mut names = Vec::new();
    if let Ok(devices) = host.output_devices() {
        for device in devices {
            names.push(device.to_string());
        }
    }
    names
}

pub fn list_audio_devices() -> String {
    let mut output = String::new();
    output.push_str("Input and loopback capture devices:\n");
    let options = input_device_options();
    for option in options {
        output.push_str(&format!("  {}\n", option.label));
    }
    output.push_str("Output devices:\n");
    let outputs = output_device_names();
    if outputs.is_empty() {
        output.push_str("  (none)\n");
    }
    for name in outputs {
        output.push_str(&format!("  {name}\n"));
    }
    output
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DelayStatus {
    Live,
    Delaying,
    Refilling,
    Muted,
}

impl DelayStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Live => "Live (no delay)",
            Self::Delaying => "Delayed",
            Self::Refilling => "Cut - silence refill",
            Self::Muted => "Broadcast muted",
        }
    }
}

pub struct DelayControl {
    enabled: AtomicBool,
    delay_ms: AtomicU32,
    muted: AtomicBool,
    bypass: AtomicBool,
    cut_seq: AtomicU64,
    buffered_ms: AtomicU32,
    state: AtomicU8,
}

impl Default for DelayControl {
    fn default() -> Self {
        Self {
            enabled: AtomicBool::new(false),
            delay_ms: AtomicU32::new(10_000),
            muted: AtomicBool::new(false),
            bypass: AtomicBool::new(false),
            cut_seq: AtomicU64::new(0),
            buffered_ms: AtomicU32::new(0),
            state: AtomicU8::new(0),
        }
    }
}

impl DelayControl {
    pub fn configure(&self, enabled: bool, delay_s: f32) {
        let new_ms = (delay_s * 1000.0).clamp(0.0, 600_000.0) as u32;
        let was_enabled = self.enabled.swap(enabled, Ordering::Relaxed);
        let old_ms = self.delay_ms.swap(new_ms, Ordering::Relaxed);
        if !enabled {
            self.bypass.store(false, Ordering::Relaxed);
        } else if !was_enabled || old_ms != new_ms {
            self.bypass.store(false, Ordering::Relaxed);
            self.cut_seq.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    pub fn delay_ms(&self) -> u32 {
        self.delay_ms.load(Ordering::Relaxed)
    }

    pub fn buffered_ms(&self) -> u32 {
        self.buffered_ms.load(Ordering::Relaxed)
    }

    pub fn is_muted(&self) -> bool {
        self.muted.load(Ordering::Relaxed)
    }

    pub fn status(&self) -> DelayStatus {
        match self.state.load(Ordering::Relaxed) {
            2 => DelayStatus::Refilling,
            3 => DelayStatus::Muted,
            1 => DelayStatus::Delaying,
            _ => DelayStatus::Live,
        }
    }

    /// Discard buffered audio and keep the configured delay armed. Listeners
    /// hear silence while the delay buffer refills with post-cut audio.
    pub fn cut(&self) {
        self.bypass.store(false, Ordering::Relaxed);
        self.cut_seq.fetch_add(1, Ordering::Relaxed);
    }

    /// Drop the delay immediately and continue live.
    pub fn go_live(&self) {
        self.bypass.store(true, Ordering::Relaxed);
        self.cut_seq.fetch_add(1, Ordering::Relaxed);
    }

    /// Re-arm the delay from live mode. Audio that plays while the buffer fills is
    /// not delayed, so re-arming starts a fresh delayed window after the refill.
    pub fn rearm(&self) {
        self.bypass.store(false, Ordering::Relaxed);
        self.cut_seq.fetch_add(1, Ordering::Relaxed);
    }

    pub fn toggle_muted(&self) {
        self.muted
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |value| Some(!value))
            .ok();
    }
}

struct DelayBuffer {
    queue: VecDeque<Vec<i16>>,
    last_cut: u64,
}

impl DelayBuffer {
    fn new() -> Self {
        Self {
            queue: VecDeque::new(),
            last_cut: 0,
        }
    }

    fn process(
        &mut self,
        block: Vec<i16>,
        target_blocks: usize,
        cut_seq: u64,
        bypass: bool,
        muted: bool,
    ) -> (Vec<i16>, usize, DelayStatus) {
        if cut_seq != self.last_cut {
            self.queue.clear();
            self.last_cut = cut_seq;
        }
        if bypass || target_blocks == 0 {
            self.queue.clear();
            if muted {
                let silence = vec![0; block.len()];
                return (silence, 0, DelayStatus::Muted);
            }
            return (block, 0, DelayStatus::Live);
        }
        self.queue.push_back(block);
        let mut output: Option<Vec<i16>> = None;
        while self.queue.len() > target_blocks {
            let popped = self.queue.pop_front();
            if output.is_none() {
                output = popped;
            }
        }
        let buffered = self.queue.len();
        let (mut block, status) = match output {
            Some(block) if muted => (vec![0; block.len()], DelayStatus::Muted),
            Some(block) => (block, DelayStatus::Delaying),
            None => {
                let len = self
                    .queue
                    .front()
                    .or_else(|| self.queue.back())
                    .map(|block| block.len())
                    .unwrap_or(0);
                let status = if muted {
                    DelayStatus::Muted
                } else {
                    DelayStatus::Refilling
                };
                (vec![0; len], status)
            }
        };
        if muted {
            block.fill(0);
        }
        (block, buffered, status)
    }
}

#[derive(Clone, Debug)]
pub struct EngineConfig {
    pub sample_rate: u32,
    pub buffer_ms: u32,
    pub primary_device: String,
    pub secondary_device: String,
    pub primary_device_id: String,
    pub secondary_device_id: String,
    pub remember_by_id: bool,
    pub primary_channels: (u8, u8),
    pub secondary_channels: (u8, u8),
    pub primary_mono: bool,
    pub secondary_mono: bool,
    pub primary_gain_db: f32,
    pub secondary_gain_db: f32,
    pub player_gain_db: f32,
    pub stream_gain_db: f32,
    pub record_gain_db: f32,
    pub primary_muted: bool,
    pub secondary_muted: bool,
    pub player_muted: bool,
    pub stream_muted: bool,
    pub record_muted: bool,
    pub crossfader: f32,
    pub stream_mono: bool,
    pub record_mono: bool,
    pub master_gain_db: f32,
    pub dsp: crate::model::DspSettings,
    pub auto_duck: bool,
    pub duck_threshold_db: f32,
    pub duck_amount_db: f32,
    pub duck_attack_ms: u32,
    pub duck_release_ms: u32,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self::from_config(&Config::default(), 50.0)
    }
}

impl EngineConfig {
    pub fn from_config(config: &Config, crossfader: f32) -> Self {
        let gain = |index: usize| config.mixer.get(index).map(|c| c.gain_db).unwrap_or(0.0);
        let muted = |index: usize| config.mixer.get(index).map(|c| c.muted).unwrap_or(false);
        let resolve_device = |name: &str| {
            let trimmed = name.trim();
            if trimmed.is_empty()
                || trimmed.eq_ignore_ascii_case("default input")
                || trimmed.eq_ignore_ascii_case("default pcm device (default)")
                || trimmed.eq_ignore_ascii_case("0: default pcm device (default)")
            {
                String::new()
            } else {
                name.to_string()
            }
        };
        let secondary_raw = config.audio.input_2.trim();
        let secondary_device =
            if secondary_raw.is_empty() || secondary_raw.eq_ignore_ascii_case("disabled") {
                DISABLED_INPUT.to_string()
            } else {
                resolve_device(secondary_raw)
            };
        Self {
            sample_rate: config.audio.sample_rate.clamp(8_000, 192_000),
            buffer_ms: config.audio.buffer_ms.clamp(10, 200),
            primary_device: resolve_device(&config.audio.input_1),
            secondary_device,
            primary_device_id: config.audio.input_1_id.clone(),
            secondary_device_id: config.audio.input_2_id.clone(),
            remember_by_id: config.audio.remember_by.eq_ignore_ascii_case("ID"),
            primary_channels: (config.audio.input_1_left, config.audio.input_1_right),
            secondary_channels: (config.audio.input_2_left, config.audio.input_2_right),
            primary_mono: config.audio.input_1_mono,
            secondary_mono: config.audio.input_2_mono,
            primary_gain_db: gain(0),
            secondary_gain_db: gain(1),
            player_gain_db: gain(2),
            stream_gain_db: gain(4),
            record_gain_db: gain(5),
            primary_muted: muted(0),
            secondary_muted: muted(1),
            player_muted: muted(2),
            stream_muted: muted(4),
            record_muted: muted(5),
            crossfader,
            stream_mono: config.audio.stream_channels.eq_ignore_ascii_case("Mono"),
            record_mono: config.audio.record_channels.eq_ignore_ascii_case("Mono"),
            master_gain_db: config.dsp.master_gain_db,
            dsp: config.dsp.clone(),
            auto_duck: config.audio.auto_duck,
            duck_threshold_db: config.audio.duck_threshold_db,
            duck_amount_db: config.audio.duck_amount_db,
            duck_attack_ms: config.audio.duck_attack_ms,
            duck_release_ms: config.audio.duck_release_ms,
        }
    }
}

pub struct AudioEngine {
    pub stream_tx: broadcast::Sender<AudioFrame>,
    pub record_tx: broadcast::Sender<AudioFrame>,
    pub player_queue: Arc<Mutex<VecDeque<(f32, f32)>>>,
    pub rms: Arc<AtomicU32>,
    pub rms_left: Arc<AtomicU32>,
    pub rms_right: Arc<AtomicU32>,
    pub stream_peak: Arc<AtomicU32>,
    pub stream_rms: Arc<AtomicU32>,
    pub record_peak: Arc<AtomicU32>,
    pub record_rms: Arc<AtomicU32>,
    pub delay: Arc<DelayControl>,
    config: Arc<RwLock<EngineConfig>>,
    warning: Arc<Mutex<Option<String>>>,
    capture_generation: Arc<AtomicU64>,
    probe_status: Arc<Mutex<Option<String>>>,
}

impl AudioEngine {
    pub fn start(config: EngineConfig) -> Self {
        let (stream_tx, _) = broadcast::channel(64);
        let (record_tx, _) = broadcast::channel(64);
        let player_queue = Arc::new(Mutex::new(VecDeque::new()));
        let rms = Arc::new(AtomicU32::new(0));
        let rms_left = Arc::new(AtomicU32::new(0));
        let rms_right = Arc::new(AtomicU32::new(0));
        let stream_peak = Arc::new(AtomicU32::new(0));
        let stream_rms = Arc::new(AtomicU32::new(0));
        let record_peak = Arc::new(AtomicU32::new(0));
        let record_rms = Arc::new(AtomicU32::new(0));
        let delay = Arc::new(DelayControl::default());
        let shared_config = Arc::new(RwLock::new(config));
        let warning = Arc::new(Mutex::new(None));
        let capture_generation = Arc::new(AtomicU64::new(0));
        let probe_status = Arc::new(Mutex::new(None));
        spawn_mic_probe(probe_status.clone());

        let thread = MixerThread {
            config: shared_config.clone(),
            stream_tx: stream_tx.clone(),
            record_tx: record_tx.clone(),
            player_queue: player_queue.clone(),
            rms: rms.clone(),
            rms_left: rms_left.clone(),
            rms_right: rms_right.clone(),
            stream_peak: stream_peak.clone(),
            stream_rms: stream_rms.clone(),
            record_peak: record_peak.clone(),
            record_rms: record_rms.clone(),
            delay: delay.clone(),
            warning: warning.clone(),
            capture_generation: capture_generation.clone(),
        };
        thread::Builder::new()
            .name("buttno-audio".into())
            .spawn(move || thread.run())
            .expect("spawn audio thread");

        Self {
            stream_tx,
            record_tx,
            player_queue,
            rms,
            rms_left,
            rms_right,
            stream_peak,
            stream_rms,
            record_peak,
            record_rms,
            delay,
            config: shared_config,
            warning,
            capture_generation,
            probe_status,
        }
    }

    pub fn configure(&self, config: EngineConfig) {
        if let Ok(mut guard) = self.config.write() {
            *guard = config;
        }
    }

    pub fn restart_capture(&self) {
        self.capture_generation.fetch_add(1, Ordering::Relaxed);
    }

    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    pub fn probe_windows_microphone(&self) {
        if cfg!(target_os = "windows") {
            spawn_mic_probe(self.probe_status.clone());
        }
    }

    pub fn probe_status(&self) -> Option<String> {
        self.probe_status
            .lock()
            .ok()
            .and_then(|guard| guard.clone())
    }

    pub fn warning(&self) -> Option<String> {
        self.warning.lock().ok().and_then(|guard| guard.clone())
    }

    pub fn rms_db(&self) -> f32 {
        encoded_db(self.rms.load(Ordering::Relaxed))
    }

    pub fn left_rms_db(&self) -> f32 {
        encoded_db(self.rms_left.load(Ordering::Relaxed))
    }

    pub fn right_rms_db(&self) -> f32 {
        encoded_db(self.rms_right.load(Ordering::Relaxed))
    }

    pub fn stream_peak_db(&self) -> f32 {
        encoded_db(self.stream_peak.load(Ordering::Relaxed))
    }

    pub fn stream_rms_db(&self) -> f32 {
        encoded_db(self.stream_rms.load(Ordering::Relaxed))
    }

    pub fn record_peak_db(&self) -> f32 {
        encoded_db(self.record_peak.load(Ordering::Relaxed))
    }

    pub fn record_rms_db(&self) -> f32 {
        encoded_db(self.record_rms.load(Ordering::Relaxed))
    }
}

struct MixerThread {
    config: Arc<RwLock<EngineConfig>>,
    stream_tx: broadcast::Sender<AudioFrame>,
    record_tx: broadcast::Sender<AudioFrame>,
    player_queue: Arc<Mutex<VecDeque<(f32, f32)>>>,
    rms: Arc<AtomicU32>,
    rms_left: Arc<AtomicU32>,
    rms_right: Arc<AtomicU32>,
    stream_peak: Arc<AtomicU32>,
    stream_rms: Arc<AtomicU32>,
    record_peak: Arc<AtomicU32>,
    record_rms: Arc<AtomicU32>,
    delay: Arc<DelayControl>,
    warning: Arc<Mutex<Option<String>>>,
    capture_generation: Arc<AtomicU64>,
}

impl MixerThread {
    fn run(self) {
        let mut inputs = InputSet::default();
        let mut signature = String::new();
        let mut dsp_stream = DspChain::default();
        let mut dsp_record = DspChain::default();
        let mut delay_buffer = DelayBuffer::new();
        let mut duck_envelope = 0.0_f32;
        let mut next_tick = Instant::now();

        loop {
            let config = self
                .config
                .read()
                .map(|guard| guard.clone())
                .unwrap_or_default();
            let rate = config.sample_rate.max(8_000);
            let buffer_ms = config.buffer_ms.clamp(10, 200);
            let block_frames = ((rate as u64 * buffer_ms as u64) / 1000).max(256) as usize;
            let block_duration = Duration::from_secs_f64(block_frames as f64 / rate as f64);
            let next_signature = format!(
                "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}{}|{}|{}",
                self.capture_generation.load(Ordering::Relaxed),
                rate,
                config.primary_device,
                config.secondary_device,
                config.primary_device_id,
                config.secondary_device_id,
                config.remember_by_id,
                config.primary_channels.0,
                config.primary_channels.1,
                config.secondary_channels.0,
                config.secondary_channels.1,
                config.primary_mono,
                config.secondary_mono,
                inputs.force_winmm_primary,
                inputs.force_winmm_secondary
            );
            if next_signature != signature {
                signature = next_signature;
                let warnings = inputs.rebuild(&config);
                if let Ok(mut guard) = self.warning.lock() {
                    *guard = if warnings.is_empty() {
                        None
                    } else {
                        Some(warnings.join("; "))
                    };
                }
            }

            let primary = inputs.primary.block(block_frames);
            let secondary = inputs.secondary.block(block_frames);
            #[cfg(target_os = "windows")]
            {
                let watchdog = Duration::from_millis(1_500);
                if !inputs.force_winmm_primary
                    && inputs.primary.fallback_allowed
                    && !inputs.primary.has_frames
                    && inputs.primary.opened_at.elapsed() >= watchdog
                {
                    inputs.force_winmm_primary = true;
                }
                if !inputs.force_winmm_secondary
                    && inputs.secondary.fallback_allowed
                    && !inputs.secondary.has_frames
                    && inputs.secondary.opened_at.elapsed() >= watchdog
                {
                    inputs.force_winmm_secondary = true;
                }
            }

            let master = db_to_gain(config.master_gain_db);
            let crossfader = (config.crossfader / 100.0).clamp(0.0, 1.0);
            let (primary_cross, secondary_cross) = if crossfader <= 0.5 {
                (1.0, crossfader * 2.0)
            } else {
                (1.0 - (crossfader - 0.5) * 2.0, 1.0)
            };
            let primary_gain = if config.primary_muted {
                0.0
            } else {
                db_to_gain(config.primary_gain_db) * primary_cross
            };
            let secondary_base_gain = if config.secondary_muted {
                0.0
            } else {
                db_to_gain(config.secondary_gain_db) * secondary_cross
            };
            let player_gain = if config.player_muted {
                0.0
            } else {
                db_to_gain(config.player_gain_db)
            };

            let primary_energy: f32 = primary
                .iter()
                .map(|(left, right)| left * left + right * right)
                .sum::<f32>()
                / (primary.len().max(1) as f32 * 2.0);
            let primary_db = to_db(primary_energy.sqrt());
            let duck_attack = time_coefficient(config.duck_attack_ms.max(1) as f32, rate);
            let duck_release = time_coefficient(config.duck_release_ms.max(1) as f32, rate);
            let ducking_desired = config.auto_duck && primary_db > config.duck_threshold_db;
            let duck_coeff = if ducking_desired {
                duck_attack
            } else {
                duck_release
            };
            let target_duck = if ducking_desired { 1.0 } else { 0.0 };
            duck_envelope += (target_duck - duck_envelope) * duck_coeff;
            let duck_linear = db_to_gain(-config.duck_amount_db.clamp(0.0, 60.0) * duck_envelope);
            let secondary_gain = secondary_base_gain * duck_linear;

            let mut player_block = Vec::with_capacity(block_frames);
            if let Ok(mut queue) = self.player_queue.lock() {
                for _ in 0..block_frames {
                    player_block.push(queue.pop_front().unwrap_or((0.0, 0.0)));
                }
            } else {
                player_block.resize(block_frames, (0.0, 0.0));
            }

            let mut mixed: Vec<(f32, f32)> = Vec::with_capacity(block_frames);
            for (index, &(al, ar)) in player_block.iter().enumerate() {
                let (pl, pr) = primary.get(index).copied().unwrap_or((0.0, 0.0));
                let (sl, sr) = secondary.get(index).copied().unwrap_or((0.0, 0.0));
                let left = (pl * primary_gain + sl * secondary_gain + al * player_gain) * master;
                let right = (pr * primary_gain + sr * secondary_gain + ar * player_gain) * master;
                mixed.push((left, right));
            }

            let mut sum_l = 0.0_f32;
            let mut sum_r = 0.0_f32;
            for (left, right) in &mixed {
                sum_l += left * left;
                sum_r += right * right;
            }
            let rms_l = (sum_l / block_frames.max(1) as f32).sqrt();
            let rms_r = (sum_r / block_frames.max(1) as f32).sqrt();
            let rms = ((rms_l * rms_l + rms_r * rms_r) / 2.0).sqrt();
            self.rms.store(encode_db(to_db(rms)), Ordering::Relaxed);
            self.rms_left
                .store(encode_db(to_db(rms_l)), Ordering::Relaxed);
            self.rms_right
                .store(encode_db(to_db(rms_r)), Ordering::Relaxed);

            let stream_gain = if config.stream_muted {
                0.0
            } else {
                db_to_gain(config.stream_gain_db)
            };
            let mut stream_block = mixed.clone();
            for sample in &mut stream_block {
                sample.0 *= stream_gain;
                sample.1 *= stream_gain;
            }
            dsp_stream.process(&mut stream_block, &config.dsp, true, rate);
            if config.stream_mono {
                for sample in &mut stream_block {
                    let mono = (sample.0 + sample.1) * 0.5;
                    sample.0 = mono;
                    sample.1 = mono;
                }
            }
            let (stream_peak_db, stream_rms_db) = block_levels(&stream_block);
            self.stream_peak
                .store(encode_db(stream_peak_db), Ordering::Relaxed);
            self.stream_rms
                .store(encode_db(stream_rms_db), Ordering::Relaxed);
            let stream_pcm: Vec<i16> = stream_block
                .iter()
                .flat_map(|(left, right)| [to_i16(*left), to_i16(*right)])
                .collect();

            let delay_enabled = self.delay.enabled();
            let delay_ms = self.delay.delay_ms();
            let target_blocks = delay_target_blocks(delay_ms, buffer_ms, delay_enabled);
            let (delayed_pcm, buffered_blocks, status) = delay_buffer.process(
                stream_pcm,
                target_blocks,
                self.delay.cut_seq.load(Ordering::Relaxed),
                self.delay.bypass.load(Ordering::Relaxed),
                self.delay.muted.load(Ordering::Relaxed),
            );
            self.delay
                .buffered_ms
                .store((buffered_blocks as u32) * buffer_ms, Ordering::Relaxed);
            self.delay.state.store(
                match status {
                    DelayStatus::Live => 0,
                    DelayStatus::Delaying => 1,
                    DelayStatus::Refilling => 2,
                    DelayStatus::Muted => 3,
                },
                Ordering::Relaxed,
            );
            let _ = self.stream_tx.send(AudioFrame { pcm: delayed_pcm });

            let record_gain = if config.record_muted {
                0.0
            } else {
                db_to_gain(config.record_gain_db)
            };
            let mut record_block = mixed;
            for sample in &mut record_block {
                sample.0 *= record_gain;
                sample.1 *= record_gain;
            }
            dsp_record.process(&mut record_block, &config.dsp, false, rate);
            if config.record_mono {
                for sample in &mut record_block {
                    let mono = (sample.0 + sample.1) * 0.5;
                    sample.0 = mono;
                    sample.1 = mono;
                }
            }
            let (record_peak_db, record_rms_db) = block_levels(&record_block);
            self.record_peak
                .store(encode_db(record_peak_db), Ordering::Relaxed);
            self.record_rms
                .store(encode_db(record_rms_db), Ordering::Relaxed);
            let record_pcm: Vec<i16> = record_block
                .iter()
                .flat_map(|(left, right)| [to_i16(*left), to_i16(*right)])
                .collect();
            let _ = self.record_tx.send(AudioFrame { pcm: record_pcm });

            next_tick += block_duration;
            let now = Instant::now();
            if next_tick > now {
                thread::sleep(next_tick - now);
            } else {
                next_tick = now;
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct ChannelMap {
    left: usize,
    right: usize,
    mono: bool,
}

struct InputBuffer {
    pairs: VecDeque<(f32, f32)>,
    max_len: usize,
}

impl InputBuffer {
    fn new(rate: u32) -> Self {
        Self {
            pairs: VecDeque::new(),
            max_len: (rate as usize).saturating_mul(2).max(4096),
        }
    }

    fn take(&mut self) -> Vec<(f32, f32)> {
        self.pairs.drain(..).collect()
    }

    fn push(&mut self, left: f32, right: f32) {
        if self.pairs.len() >= self.max_len {
            self.pairs.pop_front();
        }
        self.pairs.push_back((left, right));
    }
}

struct InputRuntime {
    _stream: Option<Stream>,
    #[cfg(target_os = "windows")]
    _winmm: Option<winmm::WinMmCapture>,
    buffer: Arc<Mutex<InputBuffer>>,
    resampler: StereoResampler,
    pending: VecDeque<(f32, f32)>,
    last: (f32, f32),
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    opened_at: Instant,
    has_frames: bool,
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    fallback_allowed: bool,
}

impl Default for InputRuntime {
    fn default() -> Self {
        Self {
            _stream: None,
            #[cfg(target_os = "windows")]
            _winmm: None,
            buffer: Arc::new(Mutex::new(InputBuffer::new(48_000))),
            resampler: StereoResampler::new(48_000, 48_000),
            pending: VecDeque::new(),
            last: (0.0, 0.0),
            opened_at: Instant::now(),
            has_frames: false,
            fallback_allowed: false,
        }
    }
}

impl InputRuntime {
    fn block(&mut self, frames: usize) -> Vec<(f32, f32)> {
        let raw = self
            .buffer
            .lock()
            .map(|mut guard| guard.take())
            .unwrap_or_default();
        if !raw.is_empty() {
            self.has_frames = true;
            let resampled = self.resampler.process(&raw);
            self.pending.extend(resampled);
            let cap = frames.saturating_mul(4).max(4096);
            while self.pending.len() > cap {
                self.pending.pop_front();
            }
        }
        let mut output = Vec::with_capacity(frames);
        for _ in 0..frames {
            if let Some(pair) = self.pending.pop_front() {
                self.last = pair;
                output.push(pair);
            } else {
                output.push(self.last);
            }
        }
        output
    }
}

fn spawn_mic_probe(status: Arc<Mutex<Option<String>>>) {
    #[cfg(not(target_os = "windows"))]
    {
        let _ = status;
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(mut guard) = status.lock() {
            *guard = Some("probing Windows default microphone...".into());
        }
        let thread_status = status.clone();
        let spawned = thread::Builder::new()
            .name("buttno-mic-probe".into())
            .spawn(move || {
                let result = probe_default_microphone();
                if let Ok(mut guard) = thread_status.lock() {
                    *guard = Some(result);
                }
            });
        if spawned.is_err()
            && let Ok(mut guard) = status.lock()
        {
            *guard = Some("probe failed: could not start probe thread".into());
        }
    }
}

#[cfg(target_os = "windows")]
fn probe_cpal_default(host: &cpal::Host) -> Result<String, String> {
    let device = host
        .default_input_device()
        .ok_or_else(|| "no default input device found".to_string())?;
    let name = device.to_string();
    let supported = device
        .default_input_config()
        .map_err(|error| format!("config failed for '{name}': {error}"))?;
    let channels = supported.channels();
    let config = StreamConfig {
        channels,
        sample_rate: supported.sample_rate(),
        buffer_size: cpal::BufferSize::Default,
    };
    let map = ChannelMap {
        left: 0,
        right: usize::from(channels > 1),
        mono: false,
    };
    let buffer = Arc::new(Mutex::new(InputBuffer::new(supported.sample_rate())));
    let stream = build_typed_stream(
        &device,
        &config,
        supported.sample_format(),
        map,
        buffer.clone(),
    )
    .map_err(|error| format!("build failed for '{name}': {error}"))?;
    stream
        .play()
        .map_err(|error| format!("start failed for '{name}': {error}"))?;
    thread::sleep(Duration::from_millis(600));
    let received = buffer
        .lock()
        .map(|guard| !guard.pairs.is_empty())
        .unwrap_or(false);
    drop(stream);
    if !received {
        return Err(format!(
            "stream started for '{name}' but delivered no audio frames"
        ));
    }
    Ok(format!(
        "probe started on default input '{name}'; Windows should now list BUTTno under Let desktop apps access your microphone"
    ))
}

#[cfg(target_os = "windows")]
fn probe_default_microphone() -> String {
    let host = cpal::default_host();
    let cpal_error = match probe_cpal_default(&host) {
        Ok(message) => return message,
        Err(error) => error,
    };
    match build_winmm_input("", (1, 2), false, 48_000) {
        Ok((runtime, note)) => {
            thread::sleep(Duration::from_millis(500));
            drop(runtime);
            format!("probe: WASAPI failed ({cpal_error}); WMME fallback started on {note}")
        }
        Err(winmm_error) => {
            format!("probe failed: WASAPI: {cpal_error}; WMME fallback: {winmm_error}")
        }
    }
}

#[derive(Default)]
struct InputSet {
    primary: InputRuntime,
    secondary: InputRuntime,
    force_winmm_primary: bool,
    force_winmm_secondary: bool,
}

impl InputSet {
    fn rebuild(&mut self, config: &EngineConfig) -> Vec<String> {
        let mut warnings = Vec::new();
        let host = cpal::default_host();
        self.primary = build_input(
            &host,
            &config.primary_device,
            &config.primary_device_id,
            config.remember_by_id,
            config.primary_channels,
            config.primary_mono,
            config.sample_rate,
            "Primary input",
            self.force_winmm_primary,
            &mut warnings,
        );
        self.secondary = build_input(
            &host,
            &config.secondary_device,
            &config.secondary_device_id,
            config.remember_by_id,
            config.secondary_channels,
            config.secondary_mono,
            config.sample_rate,
            "Secondary input",
            self.force_winmm_secondary,
            &mut warnings,
        );
        warnings
    }
}

fn default_input_endpoint(host: &cpal::Host) -> Option<cpal::Device> {
    let default_device = host.default_input_device()?;
    let default_name = default_device.to_string();
    if let Ok(devices) = host.input_devices() {
        for device in devices {
            if device.to_string() == default_name {
                return Some(device);
            }
        }
    }
    Some(default_device)
}

fn resolve_input_device(
    host: &cpal::Host,
    name: &str,
    id: &str,
    remember_by_id: bool,
) -> (Option<cpal::Device>, bool, bool) {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("default input")
        || trimmed.eq_ignore_ascii_case("default pcm device (default)")
        || trimmed.eq_ignore_ascii_case("0: default pcm device (default)")
    {
        return (default_input_endpoint(host), true, false);
    }
    let (kind, raw_name) = parse_device_value(trimmed);
    let find = |devices: Vec<cpal::Device>| -> Option<cpal::Device> {
        if remember_by_id && !id.is_empty() {
            for device in &devices {
                if device.id().map(|value| value.to_string()).as_deref() == Ok(id) {
                    return Some(device.clone());
                }
            }
        }
        for device in &devices {
            if device.to_string().eq_ignore_ascii_case(raw_name) {
                return Some(device.clone());
            }
        }
        None
    };
    let find_input = || {
        host.input_devices()
            .ok()
            .and_then(|devices| find(devices.collect()))
    };
    let find_output = || {
        host.output_devices()
            .ok()
            .and_then(|devices| find(devices.collect()))
    };
    match kind {
        Some(false) => match find_input() {
            Some(device) => (Some(device), true, false),
            None => (default_input_endpoint(host), false, false),
        },
        Some(true) => match find_output() {
            Some(device) => (Some(device), true, true),
            None => (default_input_endpoint(host), false, false),
        },
        None => {
            if let Some(device) = find_input() {
                (Some(device), true, false)
            } else if let Some(device) = find_output() {
                (Some(device), true, true)
            } else {
                (default_input_endpoint(host), false, false)
            }
        }
    }
}

const DISABLED_INPUT: &str = "__disabled__";

fn capture_permission_hint() -> &'static str {
    if cfg!(target_os = "windows") {
        "Enable Settings > Privacy & security > Microphone > Let desktop apps access your microphone, then check the selected input device."
    } else if cfg!(target_os = "macos") {
        "Check System Settings > Privacy & Security > Microphone, then check the selected input device."
    } else {
        "Check your system audio permissions and the selected input device."
    }
}

#[allow(clippy::too_many_arguments)]
fn build_input(
    host: &cpal::Host,
    name: &str,
    id: &str,
    remember_by_id: bool,
    channels_request: (u8, u8),
    mono: bool,
    engine_rate: u32,
    label: &str,
    force_winmm: bool,
    warnings: &mut Vec<String>,
) -> InputRuntime {
    if name == DISABLED_INPUT {
        return InputRuntime::default();
    }
    if let Some(winmm_name) = name.strip_prefix("winmm:") {
        #[cfg(target_os = "windows")]
        {
            match build_winmm_input(winmm_name, channels_request, mono, engine_rate) {
                Ok((runtime, note)) => {
                    eprintln!("{label}: using selected WMME input ({note})");
                    return runtime;
                }
                Err(error) => {
                    warnings.push(format!("{label} WMME device failed: {error}"));
                    return InputRuntime::default();
                }
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = winmm_name;
            warnings.push(format!("{label} WMME input is only available on Windows"));
            return InputRuntime::default();
        }
    }
    let _ = force_winmm;
    let (device, matched, is_loopback) = resolve_input_device(host, name, id, remember_by_id);
    #[cfg(target_os = "windows")]
    if force_winmm && !is_loopback {
        match build_winmm_input(name, channels_request, mono, engine_rate) {
            Ok((runtime, note)) => {
                eprintln!(
                    "{label}: using forced WMME fallback after silent WASAPI stream ({note})"
                );
                return runtime;
            }
            Err(error) => {
                warnings.push(format!("{label} WMME fallback failed: {error}"));
                return InputRuntime::default();
            }
        }
    }
    let mut errors = Vec::new();
    if !matched && !name.trim().is_empty() {
        let (_, raw_name) = parse_device_value(name);
        errors.push(format!(
            "{label} device '{raw_name}' not found, using default input. {}",
            capture_permission_hint()
        ));
    }
    if let Some(device) = device {
        let config_result = if is_loopback {
            device.default_output_config()
        } else {
            device.default_input_config()
        };
        match config_result {
            Ok(supported) => {
                let device_channels = supported.channels();
                let device_rate = supported.sample_rate();
                let sample_format = supported.sample_format();
                let stream_config = StreamConfig {
                    channels: device_channels,
                    sample_rate: device_rate,
                    buffer_size: cpal::BufferSize::Default,
                };
                let map = ChannelMap {
                    left: channels_request.0.saturating_sub(1) as usize
                        % device_channels.max(1) as usize,
                    right: channels_request.1.saturating_sub(1) as usize
                        % device_channels.max(1) as usize,
                    mono,
                };
                let buffer = Arc::new(Mutex::new(InputBuffer::new(device_rate)));
                match build_typed_stream(
                    &device,
                    &stream_config,
                    sample_format,
                    map,
                    buffer.clone(),
                ) {
                    Ok(stream) => match stream.play() {
                        Ok(()) => {
                            warnings.extend(errors);
                            return InputRuntime {
                                _stream: Some(stream),
                                #[cfg(target_os = "windows")]
                                _winmm: None,
                                buffer,
                                resampler: StereoResampler::new(device_rate, engine_rate),
                                pending: VecDeque::new(),
                                last: (0.0, 0.0),
                                opened_at: Instant::now(),
                                has_frames: false,
                                fallback_allowed: cfg!(target_os = "windows") && !is_loopback,
                            };
                        }
                        Err(error) => {
                            let hint = if is_loopback {
                                "Loopback capture requires macOS 14.6+ with Core Audio taps or Windows WASAPI shared mode."
                            } else {
                                capture_permission_hint()
                            };
                            errors.push(format!("start {label} stream failed: {error}. {hint}"));
                        }
                    },
                    Err(error) => errors.push(format!("{label}: {error:#}")),
                }
            }
            Err(error) => {
                let hint = if is_loopback {
                    "Loopback capture requires macOS 14.6+ with Core Audio taps or Windows WASAPI shared mode."
                } else {
                    capture_permission_hint()
                };
                errors.push(format!("{label} config failed: {error}. {hint}"));
            }
        }
    } else {
        errors.push(format!(
            "{label} unavailable, using silence. {}",
            capture_permission_hint()
        ));
    }
    #[cfg(target_os = "windows")]
    if !is_loopback {
        match build_winmm_input(name, channels_request, mono, engine_rate) {
            Ok((runtime, note)) => {
                eprintln!(
                    "{label}: WMME fallback active ({note}); WASAPI errors: {}",
                    errors.join("; ")
                );
                return runtime;
            }
            Err(error) => errors.push(format!("{label} WMME fallback failed: {error}")),
        }
    }
    warnings.extend(errors);
    InputRuntime::default()
}

#[cfg(target_os = "windows")]
fn build_winmm_input(
    name: &str,
    channels_request: (u8, u8),
    mono: bool,
    engine_rate: u32,
) -> Result<(InputRuntime, String), String> {
    let capture = winmm::WinMmCapture::open(name, channels_request, mono)?;
    let rate = capture.sample_rate;
    let note = capture.label.clone();
    let buffer = capture.buffer.clone();
    Ok((
        InputRuntime {
            _stream: None,
            _winmm: Some(capture),
            buffer,
            resampler: StereoResampler::new(rate, engine_rate),
            pending: VecDeque::new(),
            last: (0.0, 0.0),
            opened_at: Instant::now(),
            has_frames: false,
            fallback_allowed: false,
        },
        note,
    ))
}

fn build_typed_stream(
    device: &cpal::Device,
    config: &StreamConfig,
    format: SampleFormat,
    map: ChannelMap,
    buffer: Arc<Mutex<InputBuffer>>,
) -> Result<Stream> {
    match format {
        SampleFormat::F32 => build_stream_generic::<f32>(device, config, map, buffer),
        SampleFormat::F64 => build_stream_generic::<f64>(device, config, map, buffer),
        SampleFormat::I8 => build_stream_generic::<i8>(device, config, map, buffer),
        SampleFormat::U8 => build_stream_generic::<u8>(device, config, map, buffer),
        SampleFormat::I16 => build_stream_generic::<i16>(device, config, map, buffer),
        SampleFormat::U16 => build_stream_generic::<u16>(device, config, map, buffer),
        SampleFormat::I24 => build_stream_generic::<cpal::I24>(device, config, map, buffer),
        SampleFormat::U24 => build_stream_generic::<cpal::U24>(device, config, map, buffer),
        SampleFormat::I32 => build_stream_generic::<i32>(device, config, map, buffer),
        SampleFormat::I64 => build_stream_generic::<i64>(device, config, map, buffer),
        other => Err(anyhow!("unsupported audio sample format {other:?}")),
    }
}

fn build_stream_generic<T>(
    device: &cpal::Device,
    config: &StreamConfig,
    map: ChannelMap,
    buffer: Arc<Mutex<InputBuffer>>,
) -> Result<Stream>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = config.channels as usize;
    let err_fn = |error| eprintln!("audio input error: {error}");
    let stream = device
        .build_input_stream(
            *config,
            move |data: &[T], _| {
                let Ok(mut guard) = buffer.lock() else {
                    return;
                };
                for frame in data.chunks_exact(channels) {
                    let left = f32::from_sample(frame[map.left]);
                    let right = f32::from_sample(frame[map.right]);
                    if map.mono {
                        let mono = (left + right) * 0.5;
                        guard.push(mono, mono);
                    } else {
                        guard.push(left, right);
                    }
                }
            },
            err_fn,
            None,
        )
        .context("build input stream")?;
    Ok(stream)
}

struct StereoResampler {
    in_rate: u32,
    out_rate: u32,
    step: f64,
    pos: f64,
    buf: Vec<(f32, f32)>,
}

impl StereoResampler {
    fn new(in_rate: u32, out_rate: u32) -> Self {
        let in_rate = in_rate.max(1);
        let out_rate = out_rate.max(1);
        Self {
            in_rate,
            out_rate,
            step: in_rate as f64 / out_rate as f64,
            pos: 0.0,
            buf: Vec::new(),
        }
    }

    fn process(&mut self, input: &[(f32, f32)]) -> Vec<(f32, f32)> {
        if self.in_rate == self.out_rate {
            return input.to_vec();
        }
        self.buf.extend_from_slice(input);
        let mut out = Vec::new();
        while self.pos + 1.0 < self.buf.len() as f64 {
            let index = self.pos.floor() as usize;
            let frac = (self.pos - index as f64) as f32;
            let a = self.buf[index];
            let b = self.buf[index + 1];
            out.push((a.0 + (b.0 - a.0) * frac, a.1 + (b.1 - a.1) * frac));
            self.pos += self.step;
        }
        let drop = (self.pos.floor() as usize).min(self.buf.len().saturating_sub(1));
        if drop > 0 {
            self.buf.drain(..drop);
            self.pos -= drop as f64;
        }
        out
    }
}

#[derive(Clone, Copy, Default)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    fn set_peaking(&mut self, sample_rate: f32, frequency: f32, gain_db: f32, q: f32) {
        let a = 10.0_f32.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f32::consts::PI * frequency.min(sample_rate * 0.45) / sample_rate;
        let alpha = w0.sin() / (2.0 * q.max(0.01));
        let cos = w0.cos();
        let a0 = 1.0 + alpha / a;
        self.b0 = (1.0 + alpha * a) / a0;
        self.b1 = (-2.0 * cos) / a0;
        self.b2 = (1.0 - alpha * a) / a0;
        self.a1 = (-2.0 * cos) / a0;
        self.a2 = (1.0 - alpha / a) / a0;
    }

    fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    fn process(&mut self, input: f32) -> f32 {
        let output = self.b0 * input + self.z1;
        self.z1 = self.b1 * input - self.a1 * output + self.z2;
        self.z2 = self.b2 * input - self.a2 * output;
        output
    }
}

const EQ_FREQUENCIES: [f32; 10] = [
    31.0, 62.0, 125.0, 250.0, 500.0, 1_000.0, 2_000.0, 4_000.0, 8_000.0, 16_000.0,
];

#[derive(Default)]
struct DspChain {
    eq_left: [Biquad; 10],
    eq_right: [Biquad; 10],
    last_eq: [f32; 10],
    last_rate: u32,
    compressor_envelope: f32,
    limiter_envelope: f32,
}

impl DspChain {
    fn process(
        &mut self,
        samples: &mut [(f32, f32)],
        dsp: &crate::model::DspSettings,
        stream: bool,
        rate: u32,
    ) {
        let eq_enabled = if stream { dsp.eq_stream } else { dsp.eq_record };
        let comp_enabled = dsp.compressor_enabled
            && if stream {
                dsp.compressor_stream
            } else {
                dsp.compressor_record
            };
        let limiter_enabled = dsp.limiter_enabled
            && if stream {
                dsp.limiter_stream
            } else {
                dsp.limiter_record
            };

        if eq_enabled {
            if self.last_eq != dsp.eq || self.last_rate != rate {
                for index in 0..10 {
                    self.eq_left[index].set_peaking(
                        rate as f32,
                        EQ_FREQUENCIES[index],
                        dsp.eq[index],
                        2.0,
                    );
                    self.eq_right[index].set_peaking(
                        rate as f32,
                        EQ_FREQUENCIES[index],
                        dsp.eq[index],
                        2.0,
                    );
                    if self.last_eq[index] != dsp.eq[index] {
                        self.eq_left[index].reset();
                        self.eq_right[index].reset();
                    }
                }
                self.last_eq = dsp.eq;
                self.last_rate = rate;
            }
            for (left, right) in samples.iter_mut() {
                let mut l = *left;
                let mut r = *right;
                for band in 0..10 {
                    l = self.eq_left[band].process(l);
                    r = self.eq_right[band].process(r);
                }
                *left = l;
                *right = r;
            }
        } else {
            self.eq_left.iter_mut().for_each(Biquad::reset);
            self.eq_right.iter_mut().for_each(Biquad::reset);
            self.last_eq = [f32::NAN; 10];
        }

        if comp_enabled {
            let attack = time_coefficient(dsp.compressor_attack_ms.max(0.01), rate);
            let release = time_coefficient(dsp.compressor_release_ms.max(0.01), rate);
            let ratio = dsp.compressor_ratio.max(1.0);
            for (left, right) in samples.iter_mut() {
                let peak = left.abs().max(right.abs());
                let peak_db = to_db(peak);
                let desired = if peak_db > dsp.compressor_threshold_db {
                    (peak_db - dsp.compressor_threshold_db) * (1.0 - 1.0 / ratio)
                } else {
                    0.0
                };
                if dsp.aggressive_mode {
                    self.compressor_envelope = desired;
                } else if desired > self.compressor_envelope {
                    self.compressor_envelope += (desired - self.compressor_envelope) * attack;
                } else {
                    self.compressor_envelope += (desired - self.compressor_envelope) * release;
                }
                let gain = db_to_gain(dsp.compressor_makeup_db - self.compressor_envelope);
                *left *= gain;
                *right *= gain;
            }
        } else {
            self.compressor_envelope = 0.0;
        }

        if limiter_enabled {
            let ceiling = db_to_gain(dsp.limiter_ceiling_db);
            let attack = time_coefficient(dsp.limiter_attack_ms.max(0.05), rate);
            let release = time_coefficient(dsp.limiter_release_ms.max(0.1), rate);
            for (left, right) in samples.iter_mut() {
                let peak = left.abs().max(right.abs());
                let desired = if peak > ceiling {
                    1.0 - ceiling / peak
                } else {
                    0.0
                };
                if desired > self.limiter_envelope {
                    self.limiter_envelope += (desired - self.limiter_envelope) * attack;
                } else {
                    self.limiter_envelope += (desired - self.limiter_envelope) * release;
                }
                let gain = 1.0 - self.limiter_envelope.clamp(0.0, 0.999);
                *left = (*left * gain).clamp(-ceiling, ceiling);
                *right = (*right * gain).clamp(-ceiling, ceiling);
            }
        } else {
            self.limiter_envelope = 0.0;
        }
    }
}

fn delay_target_blocks(delay_ms: u32, buffer_ms: u32, enabled: bool) -> usize {
    if enabled && delay_ms > 0 {
        (delay_ms as u64).div_ceil(buffer_ms.max(1) as u64).max(1) as usize
    } else {
        0
    }
}

fn block_levels(samples: &[(f32, f32)]) -> (f32, f32) {
    let mut peak = 0.0_f32;
    let mut sum = 0.0_f32;
    for (left, right) in samples {
        peak = peak.max(left.abs()).max(right.abs());
        sum += left * left + right * right;
    }
    let rms = (sum / (samples.len().max(1) as f32 * 2.0)).sqrt();
    (to_db(peak), to_db(rms))
}

fn time_coefficient(ms: f32, rate: u32) -> f32 {
    let samples = (ms * 0.001 * rate as f32).max(1.0);
    1.0 - (-1.0 / samples).exp()
}

fn db_to_gain(db: f32) -> f32 {
    10.0_f32.powf(db / 20.0)
}

fn to_db(value: f32) -> f32 {
    if value <= 0.000_001 {
        -120.0
    } else {
        20.0 * value.log10()
    }
}

fn to_i16(value: f32) -> i16 {
    (value.clamp(-1.0, 1.0) * 32_767.0).round() as i16
}

fn encode_db(db: f32) -> u32 {
    ((db + 120.0).clamp(0.0, 120.0) * 1000.0) as u32
}

fn encoded_db(value: u32) -> f32 {
    value as f32 / 1000.0 - 120.0
}

#[cfg(target_os = "windows")]
mod winmm {
    use super::InputBuffer;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread::{self, JoinHandle};
    use std::time::Duration;
    use windows_sys::Win32::Media::Audio::{
        HWAVEIN, WAVE_FORMAT_PCM, WAVE_MAPPER, WAVEFORMATEX, WAVEHDR, WAVEINCAPSW, WHDR_DONE,
        WHDR_PREPARED, waveInAddBuffer, waveInClose, waveInGetDevCapsW, waveInGetErrorTextW,
        waveInGetNumDevs, waveInOpen, waveInPrepareHeader, waveInReset, waveInStart, waveInStop,
        waveInUnprepareHeader,
    };

    struct SendHandle(HWAVEIN);
    unsafe impl Send for SendHandle {}

    struct SendHeaders(Vec<Box<WAVEHDR>>);
    unsafe impl Send for SendHeaders {}

    #[derive(Clone, Copy)]
    struct Map {
        channels: usize,
        left: usize,
        right: usize,
        mono: bool,
    }

    pub(super) struct WinMmCapture {
        stop: Arc<AtomicBool>,
        thread: Option<JoinHandle<()>>,
        pub(super) buffer: Arc<Mutex<InputBuffer>>,
        pub(super) sample_rate: u32,
        pub(super) label: String,
    }

    impl WinMmCapture {
        pub(super) fn open(
            name: &str,
            channels_request: (u8, u8),
            mono: bool,
        ) -> Result<Self, String> {
            let ids = candidate_device_ids(name);
            let mut errors: Vec<String> = Vec::new();
            'ids: for device_id in ids {
                for (channels, rate) in [(2_u16, 48_000_u32), (2, 44_100), (1, 48_000), (1, 44_100)]
                {
                    match Self::open_with(device_id, channels, rate, channels_request, mono) {
                        Ok(capture) => return Ok(capture),
                        Err(error) => {
                            let blocked = error.contains("MMRESULT 11");
                            if !errors.contains(&error)
                                && !(blocked
                                    && errors.iter().any(|item| item.contains("MMRESULT 11")))
                            {
                                errors.push(error);
                            }
                            if blocked {
                                continue 'ids;
                            }
                        }
                    }
                }
            }
            Err(errors.join("; "))
        }

        fn open_with(
            device_id: u32,
            channels: u16,
            rate: u32,
            channels_request: (u8, u8),
            mono: bool,
        ) -> Result<Self, String> {
            let format = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_PCM as u16,
                nChannels: channels,
                nSamplesPerSec: rate,
                nAvgBytesPerSec: rate * channels as u32 * 2,
                nBlockAlign: channels * 2,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            let mut handle: HWAVEIN = std::ptr::null_mut();
            let rc = unsafe { waveInOpen(&mut handle, device_id, &format, 0, 0, 0) };
            if rc != 0 {
                return Err(format!(
                    "waveInOpen({device_id}, {channels}ch {rate}Hz): {}",
                    describe_error(rc)
                ));
            }
            let frames = (rate / 20).max(256) as usize;
            let bytes_len = frames * channels as usize * 2;
            let mut headers: Vec<Box<WAVEHDR>> = Vec::with_capacity(4);
            let mut buffers: Vec<Box<[u8]>> = Vec::with_capacity(4);
            for _ in 0..4 {
                let mut data = vec![0_u8; bytes_len].into_boxed_slice();
                let mut header = Box::new(WAVEHDR {
                    lpData: std::ptr::null_mut(),
                    dwBufferLength: bytes_len as u32,
                    dwBytesRecorded: 0,
                    dwUser: 0,
                    dwFlags: 0,
                    dwLoops: 0,
                    lpNext: std::ptr::null_mut(),
                    reserved: 0,
                });
                header.lpData = data.as_mut_ptr() as _;
                let rc = unsafe {
                    waveInPrepareHeader(
                        handle,
                        &mut *header as *mut WAVEHDR,
                        size_of::<WAVEHDR>() as u32,
                    )
                };
                if rc != 0 {
                    cleanup_handle(handle, &mut headers);
                    return Err(format!(
                        "waveInPrepareHeader({device_id}): {}",
                        describe_error(rc)
                    ));
                }
                let rc = unsafe {
                    waveInAddBuffer(
                        handle,
                        &mut *header as *mut WAVEHDR,
                        size_of::<WAVEHDR>() as u32,
                    )
                };
                if rc != 0 {
                    unsafe {
                        waveInUnprepareHeader(
                            handle,
                            &mut *header as *mut WAVEHDR,
                            size_of::<WAVEHDR>() as u32,
                        );
                    }
                    cleanup_handle(handle, &mut headers);
                    return Err(format!(
                        "waveInAddBuffer({device_id}): {}",
                        describe_error(rc)
                    ));
                }
                headers.push(header);
                buffers.push(data);
            }
            let rc = unsafe { waveInStart(handle) };
            if rc != 0 {
                cleanup_handle(handle, &mut headers);
                return Err(format!("waveInStart({device_id}): {}", describe_error(rc)));
            }
            let map = Map {
                channels: channels as usize,
                left: channels_request.0.saturating_sub(1) as usize % usize::from(channels.max(1)),
                right: channels_request.1.saturating_sub(1) as usize % usize::from(channels.max(1)),
                mono,
            };
            let buffer = Arc::new(Mutex::new(InputBuffer::new(rate)));
            let stop = Arc::new(AtomicBool::new(false));
            let thread_stop = stop.clone();
            let thread_buffer = buffer.clone();
            let label = device_label(device_id, channels, rate);
            let send_handle = SendHandle(handle);
            let send_headers = SendHeaders(headers);
            let thread = thread::Builder::new()
                .name("buttno-winmm".into())
                .spawn(move || {
                    run_capture(
                        send_handle,
                        send_headers,
                        buffers,
                        thread_buffer,
                        map,
                        thread_stop,
                    );
                })
                .map_err(|error| format!("start WMME thread: {error}"))?;
            Ok(Self {
                stop,
                thread: Some(thread),
                buffer,
                sample_rate: rate,
                label,
            })
        }
    }

    impl Drop for WinMmCapture {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Release);
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    fn run_capture(
        handle: SendHandle,
        headers: SendHeaders,
        _buffers: Vec<Box<[u8]>>,
        buffer: Arc<Mutex<InputBuffer>>,
        map: Map,
        stop: Arc<AtomicBool>,
    ) {
        let handle = handle.0;
        let mut headers = headers.0;
        let header_size = size_of::<WAVEHDR>() as u32;
        while !stop.load(Ordering::Acquire) {
            let mut processed = false;
            for header in headers.iter_mut() {
                if (header.dwFlags & WHDR_DONE) == 0 {
                    continue;
                }
                let len = header.dwBytesRecorded as usize;
                if len > 0 && !header.lpData.is_null() {
                    let stride = map.channels.max(1) * 2;
                    let left_index = map.left * 2;
                    let right_index = map.right * 2;
                    let mut pairs = Vec::new();
                    if left_index + 1 < stride && right_index + 1 < stride {
                        let bytes =
                            unsafe { std::slice::from_raw_parts(header.lpData as *const u8, len) };
                        for chunk in bytes.chunks_exact(stride) {
                            let left =
                                i16::from_le_bytes([chunk[left_index], chunk[left_index + 1]])
                                    as f32
                                    / 32_768.0;
                            let right =
                                i16::from_le_bytes([chunk[right_index], chunk[right_index + 1]])
                                    as f32
                                    / 32_768.0;
                            if map.mono {
                                let mono = (left + right) * 0.5;
                                pairs.push((mono, mono));
                            } else {
                                pairs.push((left, right));
                            }
                        }
                    }
                    if !pairs.is_empty()
                        && let Ok(mut guard) = buffer.lock()
                    {
                        for (left, right) in pairs {
                            guard.push(left, right);
                        }
                    }
                }
                header.dwBytesRecorded = 0;
                header.dwFlags &= !WHDR_DONE;
                unsafe {
                    waveInAddBuffer(handle, &mut **header as *mut WAVEHDR, header_size);
                }
                processed = true;
            }
            if !processed {
                thread::sleep(Duration::from_millis(5));
            }
        }
        unsafe {
            waveInStop(handle);
            waveInReset(handle);
            for header in headers.iter_mut() {
                if (header.dwFlags & WHDR_PREPARED) != 0 {
                    waveInUnprepareHeader(handle, &mut **header as *mut WAVEHDR, header_size);
                }
            }
            waveInClose(handle);
        }
    }

    fn cleanup_handle(handle: HWAVEIN, headers: &mut [Box<WAVEHDR>]) {
        unsafe {
            waveInStop(handle);
            waveInReset(handle);
            for header in headers.iter_mut() {
                if (header.dwFlags & WHDR_PREPARED) != 0 {
                    waveInUnprepareHeader(
                        handle,
                        &mut **header as *mut WAVEHDR,
                        size_of::<WAVEHDR>() as u32,
                    );
                }
            }
            waveInClose(handle);
        }
    }

    fn candidate_device_ids(name: &str) -> Vec<u32> {
        let trimmed = name.trim();
        let raw = trimmed
            .strip_prefix("winmm:")
            .or_else(|| trimmed.strip_prefix("input:"))
            .or_else(|| trimmed.strip_prefix("loopback:"))
            .unwrap_or(trimmed);
        let mut ids = Vec::new();
        if !raw.is_empty()
            && !raw.eq_ignore_ascii_case("default input")
            && !raw.eq_ignore_ascii_case("default pcm device (default)")
            && !raw.eq_ignore_ascii_case("0: default pcm device (default)")
        {
            let raw_lower = raw.to_lowercase();
            let count = unsafe { waveInGetNumDevs() };
            for id in 0..count {
                if let Some(device_name) = device_name(id) {
                    let lower = device_name.to_lowercase();
                    if lower == raw_lower
                        || raw_lower.starts_with(&lower)
                        || lower.starts_with(&raw_lower)
                    {
                        ids.push(id);
                    }
                }
            }
        }
        if !ids.contains(&WAVE_MAPPER) {
            ids.push(WAVE_MAPPER);
        }
        ids
    }

    pub(super) fn input_devices() -> Vec<(u32, String)> {
        let count = unsafe { waveInGetNumDevs() };
        (0..count)
            .filter_map(|id| device_name(id).map(|name| (id, name)))
            .collect()
    }

    fn device_name(id: u32) -> Option<String> {
        let mut caps: WAVEINCAPSW = unsafe { std::mem::zeroed() };
        let rc =
            unsafe { waveInGetDevCapsW(id as usize, &mut caps, size_of::<WAVEINCAPSW>() as u32) };
        if rc != 0 {
            return None;
        }
        let pname: [u16; 32] = unsafe { std::ptr::addr_of!(caps.szPname).read_unaligned() };
        let len = pname
            .iter()
            .position(|&value| value == 0)
            .unwrap_or(pname.len());
        Some(String::from_utf16_lossy(&pname[..len]))
    }

    fn device_label(device_id: u32, channels: u16, rate: u32) -> String {
        let name = if device_id == WAVE_MAPPER {
            "default input".to_string()
        } else {
            device_name(device_id).unwrap_or_else(|| format!("device {device_id}"))
        };
        format!("WMME '{name}' {channels}ch {rate} Hz")
    }

    fn describe_error(code: u32) -> String {
        let text = error_text(code);
        if code == 11 {
            format!(
                "{text}; blocked by Windows privacy or security-software microphone protection (not a format problem). Allow BUTTno in that app, or enable signing for unsigned apps"
            )
        } else {
            text
        }
    }

    fn error_text(code: u32) -> String {
        let mut buffer = [0_u16; 128];
        let rc = unsafe { waveInGetErrorTextW(code, buffer.as_mut_ptr(), buffer.len() as u32) };
        if rc == 0 {
            let len = buffer
                .iter()
                .position(|&value| value == 0)
                .unwrap_or(buffer.len());
            format!(
                "MMRESULT {code} ({})",
                String::from_utf16_lossy(&buffer[..len])
            )
        } else {
            format!("MMRESULT {code}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delay_cut_discards_buffered_audio() {
        let mut delay = DelayBuffer::new();
        let block = |value: i16| vec![value; 4];
        // target 2 blocks: first block is silence while filling, then delayed output.
        let (out1, _, status1) = delay.process(block(1), 2, 0, false, false);
        assert_eq!(status1, DelayStatus::Refilling);
        assert_eq!(out1, vec![0; 4]);
        let (out2, _, _) = delay.process(block(2), 2, 0, false, false);
        assert_eq!(out2, vec![0; 4]);
        let (out3, _, status3) = delay.process(block(3), 2, 0, false, false);
        assert_eq!(out3, vec![1; 4]);
        assert_eq!(status3, DelayStatus::Delaying);
        // Cut flushes the accident (2 and 3) and refills with silence.
        let (out4, _, status4) = delay.process(block(4), 2, 1, false, false);
        assert_eq!(status4, DelayStatus::Refilling);
        assert_eq!(out4, vec![0; 4]);
        let (out5, _, _) = delay.process(block(5), 2, 1, false, false);
        assert_eq!(out5, vec![0; 4]);
        let (out6, _, _) = delay.process(block(6), 2, 1, false, false);
        assert_eq!(out6, vec![4; 4]);
    }

    #[test]
    fn device_display_labels_handle_defaults_and_legacy_names() {
        let options = vec![
            DeviceOption {
                value: "Default input".into(),
                label: "0: Default PCM device (default)".into(),
            },
            DeviceOption {
                value: "input:MacBook Microphone".into(),
                label: "1: MacBook Microphone [Core Audio]".into(),
            },
            DeviceOption {
                value: "loopback:MacBook Speakers".into(),
                label: "2: MacBook Speakers [Loopback] [Core Audio]".into(),
            },
        ];
        assert_eq!(
            device_display_label("", &options),
            "0: Default PCM device (default)"
        );
        assert_eq!(
            device_display_label("Default input", &options),
            "0: Default PCM device (default)"
        );
        assert_eq!(
            device_display_label("input:MacBook Microphone", &options),
            "1: MacBook Microphone [Core Audio]"
        );
        assert_eq!(
            device_display_label("MacBook Speakers", &options),
            "2: MacBook Speakers [Loopback] [Core Audio]"
        );
        assert_eq!(
            device_display_label("loopback:MacBook Speakers", &options),
            "2: MacBook Speakers [Loopback] [Core Audio]"
        );
        assert_eq!(
            parse_device_value("loopback:Speakers"),
            (Some(true), "Speakers")
        );
        assert_eq!(parse_device_value("input:Mic"), (Some(false), "Mic"));
        assert_eq!(parse_device_value("LegacyMic"), (None, "LegacyMic"));
    }

    #[test]
    fn five_minute_delay_is_six_thousand_blocks() {
        let blocks = delay_target_blocks(300_000, 50, true);
        assert_eq!(blocks, 6_000);
        let mut delay = DelayBuffer::new();
        let mut output = Vec::new();
        for index in 1..=6_001_i16 {
            let (out, buffered, _) = delay.process(vec![index], blocks, 0, false, false);
            if index == 6_000 {
                assert_eq!(buffered, 6_000);
            }
            output.push(out[0]);
        }
        assert!(output[..6_000].iter().all(|value| *value == 0));
        assert_eq!(output[6_000], 1);
    }

    #[test]
    fn reconfiguring_delay_clears_go_live_bypass() {
        let control = DelayControl::default();
        control.configure(true, 300.0);
        assert_eq!(control.delay_ms(), 300_000);
        control.go_live();
        control.configure(true, 300.0);
        assert!(control.bypass.load(Ordering::Relaxed));
        control.configure(false, 300.0);
        control.configure(true, 300.0);
        assert!(!control.bypass.load(Ordering::Relaxed));
    }

    #[test]
    fn delay_bypass_is_live() {
        let mut delay = DelayBuffer::new();
        let (out, buffered, status) = delay.process(vec![7; 4], 5, 0, true, false);
        assert_eq!(out, vec![7; 4]);
        assert_eq!(buffered, 0);
        assert_eq!(status, DelayStatus::Live);
    }

    #[test]
    fn delay_mute_outputs_silence() {
        let mut delay = DelayBuffer::new();
        delay.process(vec![1; 4], 1, 0, false, false);
        let (out, _, status) = delay.process(vec![2; 4], 1, 0, false, true);
        assert_eq!(out, vec![0; 4]);
        assert_eq!(status, DelayStatus::Muted);
    }

    #[test]
    fn compressor_reduces_loud_signal() {
        let dsp = crate::model::DspSettings {
            compressor_threshold_db: -20.0,
            compressor_ratio: 4.0,
            limiter_enabled: false,
            ..crate::model::DspSettings::default()
        };
        let mut chain = DspChain::default();
        let mut samples = vec![(0.8_f32, 0.8_f32); 4800];
        chain.process(&mut samples, &dsp, true, 48_000);
        assert!(samples[1000].0.abs() < 0.8);
    }

    #[test]
    fn engine_delay_cut_and_refill() {
        let mut config = EngineConfig::from_config(&crate::model::Config::default(), 50.0);
        config.sample_rate = 48_000;
        config.buffer_ms = 20;
        config.primary_device = DISABLED_INPUT.into();
        config.secondary_device = DISABLED_INPUT.into();
        config.primary_muted = true;
        config.secondary_muted = true;
        config.player_muted = false;
        config.player_gain_db = 0.0;
        config.stream_muted = false;
        config.stream_gain_db = 0.0;
        config.master_gain_db = 0.0;
        config.dsp.eq_stream = false;
        config.dsp.eq_record = false;
        config.dsp.compressor_enabled = false;
        config.dsp.limiter_enabled = false;
        config.dsp.compressor_stream = false;
        config.dsp.limiter_stream = false;
        let engine = AudioEngine::start(config);
        engine.delay.configure(true, 0.1);
        {
            let mut queue = engine.player_queue.lock().unwrap();
            for _ in 0..100_000 {
                queue.push_back((0.3, 0.3));
            }
        }
        let mut receiver = engine.stream_tx.subscribe();
        let mut zero_blocks = 0;
        let mut seen_signal = false;
        let deadline = Instant::now() + Duration::from_secs(1);
        while Instant::now() < deadline {
            match receiver.try_recv() {
                Ok(frame) => {
                    let nonzero = frame.pcm.iter().any(|sample| *sample != 0);
                    if nonzero {
                        seen_signal = true;
                        break;
                    }
                    zero_blocks += 1;
                }
                Err(broadcast::error::TryRecvError::Empty) => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
        assert!(seen_signal, "delayed audio never appeared");
        assert!(
            zero_blocks >= 5,
            "expected refill silence, got {zero_blocks} blocks"
        );
        engine.delay.cut();
        while receiver.try_recv().is_ok() {}
        let mut zeros_after_cut = 0;
        let mut in_refill = false;
        let mut signal_after_cut = false;
        let deadline = Instant::now() + Duration::from_secs(1);
        while Instant::now() < deadline {
            match receiver.try_recv() {
                Ok(frame) => {
                    if frame.pcm.iter().any(|sample| *sample != 0) {
                        if in_refill {
                            signal_after_cut = true;
                            break;
                        }
                    } else {
                        in_refill = true;
                        zeros_after_cut += 1;
                    }
                }
                Err(broadcast::error::TryRecvError::Empty) => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
        assert!(signal_after_cut, "delayed audio did not resume after cut");
        assert!(
            (4..=8).contains(&zeros_after_cut),
            "expected about 5 refill blocks after cut, got {zeros_after_cut}"
        );
    }

    #[test]
    fn eq_boosts_band() {
        let mut eq = [0.0_f32; 10];
        eq[5] = 12.0;
        let dsp = crate::model::DspSettings {
            compressor_enabled: false,
            limiter_enabled: false,
            eq,
            ..crate::model::DspSettings::default()
        };
        let mut chain = DspChain::default();
        let rate = 48_000.0_f32;
        let mut samples: Vec<(f32, f32)> = (0..4800)
            .map(|index| {
                let value = (index as f32 * 2.0 * std::f32::consts::PI * 1000.0 / rate).sin() * 0.2;
                (value, value)
            })
            .collect();
        chain.process(&mut samples, &dsp, true, 48_000);
        let peak = samples[2400..]
            .iter()
            .map(|(l, _)| l.abs())
            .fold(0.0_f32, f32::max);
        assert!(peak > 0.6, "peak={peak}");
    }
}
