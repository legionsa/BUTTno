use crate::model::DspSettings;
use anyhow::{Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, Stream, StreamConfig};
use mp3lame_encoder::{Bitrate, Builder, Encoder, InterleavedPcm, Quality, VbrMode};
use std::mem::MaybeUninit;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, RwLock, mpsc};
use std::thread;
use std::time::Duration;
use tokio::sync::broadcast;

#[derive(Clone, Debug)]
pub struct AudioFrame {
    pub pcm: Vec<i16>,
    pub mp3: Vec<u8>,
    pub sample_rate: u32,
    pub channels: u16,
}

pub struct AudioEngine {
    pub sender: broadcast::Sender<AudioFrame>,
    pub peak: Arc<AtomicU32>,
    pub rms: Arc<AtomicU32>,
    pub dsp: Arc<RwLock<DspSettings>>,
    pub warning: Option<String>,
    _stream: Option<Stream>,
}

impl AudioEngine {
    pub fn start(dsp: Arc<RwLock<DspSettings>>) -> Self {
        let (sender, _) = broadcast::channel(128);
        let peak = Arc::new(AtomicU32::new(0));
        let rms = Arc::new(AtomicU32::new(0));
        let host = cpal::default_host();
        let device = host.default_input_device();
        let mut warning = None;
        let stream = match device {
            Some(device) => match device.default_input_config() {
                Ok(config) => {
                    let sample_rate = config.sample_rate();
                    let channels = config.channels();
                    let stream_config = StreamConfig {
                        channels,
                        sample_rate,
                        buffer_size: cpal::BufferSize::Default,
                    };
                    match config.sample_format() {
                        SampleFormat::F32 => {
                            match build_f32_stream(
                                &device,
                                &stream_config,
                                sender.clone(),
                                peak.clone(),
                                rms.clone(),
                                dsp.clone(),
                            ) {
                                Ok(stream) => Some(stream),
                                Err(error) => {
                                    warning = Some(format!("Audio input unavailable: {error}"));
                                    None
                                }
                            }
                        }
                        _ => {
                            warning = Some("Audio input uses an unsupported sample format".into());
                            None
                        }
                    }
                }
                Err(error) => {
                    warning = Some(format!("Audio input configuration failed: {error}"));
                    None
                }
            },
            None => {
                warning = Some("No audio input device found".into());
                None
            }
        };

        if stream.is_none() {
            spawn_silence(sender.clone());
        }

        Self {
            sender,
            peak,
            rms,
            dsp,
            warning,
            _stream: stream,
        }
    }

    pub fn peak_db(&self) -> f32 {
        encoded_db(self.peak.load(Ordering::Relaxed))
    }

    pub fn rms_db(&self) -> f32 {
        encoded_db(self.rms.load(Ordering::Relaxed))
    }
}

fn build_f32_stream(
    device: &cpal::Device,
    config: &StreamConfig,
    sender: broadcast::Sender<AudioFrame>,
    peak: Arc<AtomicU32>,
    rms: Arc<AtomicU32>,
    dsp: Arc<RwLock<DspSettings>>,
) -> Result<Stream> {
    let (raw_tx, raw_rx) = mpsc::channel::<Vec<f32>>();
    let channels = config.channels;
    let sample_rate = config.sample_rate;
    let err_fn = |error| eprintln!("audio input error: {error}");
    let stream = device
        .build_input_stream(
            *config,
            move |data: &[f32], _| {
                let _ = raw_tx.send(data.to_vec());
            },
            err_fn,
            None,
        )
        .context("build audio input stream")?;
    stream.play().context("start audio input stream")?;

    thread::spawn(move || {
        let encoder = match build_encoder(sample_rate) {
            Ok(encoder) => encoder,
            Err(error) => {
                eprintln!("MP3 encoder initialization failed: {error}");
                return;
            }
        };
        let mut encoder = encoder;
        let mut envelope = 1.0_f32;
        while let Ok(raw) = raw_rx.recv() {
            let stereo = stereo_samples(&raw, channels);
            let settings = dsp
                .read()
                .map(|settings| settings.clone())
                .unwrap_or_default();
            let (pcm, frame_peak, frame_rms) = process_samples(&stereo, &settings, &mut envelope);
            peak.store(encode_db(frame_peak), Ordering::Relaxed);
            rms.store(encode_db(frame_rms), Ordering::Relaxed);
            let mp3 = encode_mp3(&mut encoder, &pcm);
            if mp3.is_empty() {
                continue;
            }
            let frame = AudioFrame {
                pcm,
                mp3,
                sample_rate,
                channels: 2,
            };
            let _ = sender.send(frame);
        }
    });

    Ok(stream)
}

fn build_encoder(sample_rate: u32) -> Result<Encoder> {
    Builder::new()
        .context("create MP3 encoder")?
        .with_num_channels(2)
        .context("set MP3 channels")?
        .with_sample_rate(sample_rate)
        .context("set MP3 sample rate")?
        .with_brate(Bitrate::Kbps128)
        .context("set MP3 bitrate")?
        .with_quality(Quality::Best)
        .context("set MP3 quality")?
        .with_vbr_mode(VbrMode::Off)
        .context("set MP3 mode")?
        .with_to_write_vbr_tag(false)
        .context("disable MP3 VBR tag")?
        .build()
        .context("initialize MP3 encoder")
}

fn encode_mp3(encoder: &mut Encoder, pcm: &[i16]) -> Vec<u8> {
    let capacity = mp3lame_encoder::max_required_buffer_size(pcm.len());
    let mut output = Vec::with_capacity(capacity);
    output.resize(capacity, MaybeUninit::new(0));
    let written = match encoder.encode(InterleavedPcm(pcm), &mut output) {
        Ok(written) => written,
        Err(error) => {
            eprintln!("MP3 encoding failed: {error}");
            return Vec::new();
        }
    };
    unsafe {
        output.set_len(written);
        let ptr = output.as_ptr() as *const u8;
        let slice = std::slice::from_raw_parts(ptr, written);
        slice.to_vec()
    }
}

fn stereo_samples(raw: &[f32], channels: u16) -> Vec<f32> {
    let mut stereo = Vec::with_capacity(raw.len() * 2 / channels.max(1) as usize);
    if channels == 1 {
        for sample in raw {
            stereo.push(*sample);
            stereo.push(*sample);
        }
    } else {
        for frame in raw.chunks_exact(channels as usize) {
            stereo.push(frame[0]);
            stereo.push(frame[1]);
        }
    }
    stereo
}

fn process_samples(
    samples: &[f32],
    settings: &DspSettings,
    envelope: &mut f32,
) -> (Vec<i16>, f32, f32) {
    let mut peak = 0.0_f32;
    let mut sum_squares = 0.0_f32;
    for sample in samples {
        peak = peak.max(sample.abs());
        sum_squares += sample * sample;
    }
    let rms = (sum_squares / samples.len().max(1) as f32).sqrt();
    let input_db = to_db(peak);
    let mut gain_db = settings.master_gain_db + settings.compressor_makeup_db;
    if settings.compressor_enabled && input_db > settings.compressor_threshold_db {
        let reduction = (input_db - settings.compressor_threshold_db)
            * (1.0 - 1.0 / settings.compressor_ratio.max(1.0));
        let coefficient = if reduction > *envelope {
            1.0 - (-1.0 / (settings.compressor_attack_ms.max(0.1) * 0.001 * 48_000.0)).exp()
        } else {
            1.0 - (-1.0 / (settings.compressor_release_ms.max(0.1) * 0.001 * 48_000.0)).exp()
        };
        *envelope += (reduction - *envelope) * coefficient;
        gain_db -= *envelope;
    } else {
        *envelope *= 0.999;
    }
    let gain = 10.0_f32.powf(gain_db / 20.0);
    let ceiling = if settings.limiter_enabled {
        10.0_f32.powf(settings.limiter_ceiling_db / 20.0)
    } else {
        1.0
    };
    let pcm = samples
        .iter()
        .map(|sample| {
            let value = (sample * gain).clamp(-ceiling, ceiling);
            (value * 32_767.0).round() as i16
        })
        .collect();
    (pcm, to_db(peak), to_db(rms))
}

fn spawn_silence(sender: broadcast::Sender<AudioFrame>) {
    thread::spawn(move || {
        let mut encoder = match build_encoder(48_000) {
            Ok(encoder) => encoder,
            Err(_) => return,
        };
        let pcm = vec![0_i16; 1920];
        loop {
            let mp3 = encode_mp3(&mut encoder, &pcm);
            if !mp3.is_empty() {
                let _ = sender.send(AudioFrame {
                    pcm: pcm.clone(),
                    mp3,
                    sample_rate: 48_000,
                    channels: 2,
                });
            }
            thread::sleep(Duration::from_millis(20));
        }
    });
}

fn to_db(value: f32) -> f32 {
    if value <= 0.000_001 {
        -120.0
    } else {
        20.0 * value.log10()
    }
}

fn encode_db(db: f32) -> u32 {
    ((db + 120.0).clamp(0.0, 120.0) * 1000.0) as u32
}

fn encoded_db(value: u32) -> f32 {
    value as f32 / 1000.0 - 120.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stereo_duplicates_mono() {
        let samples = stereo_samples(&[0.0, 0.5, -0.5], 1);
        assert_eq!(samples, vec![0.0, 0.0, 0.5, 0.5, -0.5, -0.5]);
    }

    #[test]
    fn silence_is_negative_infinity_floor() {
        assert_eq!(to_db(0.0), -120.0);
    }
}
