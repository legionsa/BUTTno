use crate::model::{Codec, EncoderConfig};
use anyhow::{Context, Result, anyhow, bail};
use flacenc::component::{BitRepr, Stream};
use flacenc::error::{Verified, Verify};
use flacenc::source::{Fill, FrameBuf};
use mp3lame_encoder::{Bitrate, Builder, DualPcm, FlushNoGap, MonoPcm, Quality, VbrMode};
use oxideav_aac::encoder::{EncoderConfig as AacEncoderConfig, StreamEncoder as AacStreamEncoder};
use std::io::{self, Write};
use std::num::{NonZeroU8, NonZeroU32};
use std::path::Path;
use std::sync::{Arc, Mutex};
use vorbis_rs::{VorbisBitrateManagementStrategy, VorbisEncoder, VorbisEncoderBuilder};

const AAC_HOP: usize = 1024;
const OPUS_RATE: u32 = 48_000;
const OPUS_FRAME_SAMPLES: usize = 960;
const FLAC_BLOCK_SIZE: usize = 1024;

pub struct OpusRtpEncoder {
    encoder: opus::Encoder,
    resampler: StereoResampler,
    channels: u16,
    pending: Vec<i16>,
}

impl OpusRtpEncoder {
    pub fn new(config: &EncoderConfig, input_rate: u32) -> Result<Self> {
        let channels: u16 = if config.channels <= 1 { 1 } else { 2 };
        let opus_channels = if channels == 1 {
            opus::Channels::Mono
        } else {
            opus::Channels::Stereo
        };
        let mut encoder = opus::Encoder::new(OPUS_RATE, opus_channels, opus::Application::Audio)
            .map_err(|error| anyhow!("initialize Opus encoder: {error}"))?;
        let bitrate = config.bitrate_kbps.clamp(16, 510);
        encoder
            .set_bitrate(opus::Bitrate::Bits((bitrate * 1000) as i32))
            .map_err(|error| anyhow!("set Opus bitrate: {error}"))?;
        encoder
            .set_vbr(!config.encoding_mode.eq_ignore_ascii_case("CBR"))
            .map_err(|error| anyhow!("set Opus VBR: {error}"))?;
        let _ = encoder.set_complexity(10);
        Ok(Self {
            encoder,
            resampler: StereoResampler::new(input_rate, OPUS_RATE),
            channels,
            pending: Vec::new(),
        })
    }

    pub fn encode(&mut self, pcm: &[i16]) -> Result<Vec<Vec<u8>>> {
        let stereo = self.resampler.process(pcm);
        let samples = to_i16(&stereo, self.channels);
        self.pending.extend_from_slice(&samples);
        let hop = OPUS_FRAME_SAMPLES * self.channels as usize;
        let mut packets = Vec::new();
        while self.pending.len() >= hop {
            let chunk: Vec<i16> = self.pending.drain(..hop).collect();
            let packet = self
                .encoder
                .encode_vec(&chunk, 4000)
                .map_err(|error| anyhow!("Opus encode failed: {error}"))?;
            packets.push(packet);
        }
        Ok(packets)
    }

    pub fn flush(&mut self) -> Result<Vec<Vec<u8>>> {
        let hop = OPUS_FRAME_SAMPLES * self.channels as usize;
        if self.pending.is_empty() {
            return Ok(Vec::new());
        }
        let mut chunk = std::mem::take(&mut self.pending);
        chunk.resize(hop, 0);
        let packet = self
            .encoder
            .encode_vec(&chunk, 4000)
            .map_err(|error| anyhow!("Opus encode failed: {error}"))?;
        Ok(vec![packet])
    }
}

#[derive(Clone, Default)]
struct SharedSink(Arc<Mutex<Vec<u8>>>);

impl SharedSink {
    fn take(&self) -> Vec<u8> {
        let mut guard = self.0.lock().unwrap_or_else(|poison| poison.into_inner());
        std::mem::take(&mut *guard)
    }
}

impl Write for SharedSink {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut guard = self.0.lock().unwrap_or_else(|poison| poison.into_inner());
        guard.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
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

    fn process(&mut self, pcm: &[i16]) -> Vec<f32> {
        if self.in_rate == self.out_rate {
            let mut out = Vec::with_capacity(pcm.len());
            for pair in pcm.as_chunks::<2>().0 {
                out.push(pair[0] as f32 / 32768.0);
                out.push(pair[1] as f32 / 32768.0);
            }
            return out;
        }
        for pair in pcm.as_chunks::<2>().0 {
            self.buf
                .push((pair[0] as f32 / 32768.0, pair[1] as f32 / 32768.0));
        }
        let mut out = Vec::new();
        while self.pos + 1.0 < self.buf.len() as f64 {
            let index = self.pos.floor() as usize;
            let frac = (self.pos - index as f64) as f32;
            let a = self.buf[index];
            let b = self.buf[index + 1];
            out.push(a.0 + (b.0 - a.0) * frac);
            out.push(a.1 + (b.1 - a.1) * frac);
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

struct OggOpusMuxer {
    serial: u32,
    seq: u32,
    granule: u64,
    packets: Vec<Vec<u8>>,
    pending_samples: u64,
}

impl OggOpusMuxer {
    fn new(channels: u8, pre_skip: u16) -> (Self, Vec<u8>) {
        let serial = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos() as u32)
            .unwrap_or(0x4255_5454);
        let mut header = Vec::new();
        let mut head = Vec::with_capacity(19);
        head.extend_from_slice(b"OpusHead");
        head.push(1);
        head.push(channels);
        head.extend_from_slice(&pre_skip.to_le_bytes());
        head.extend_from_slice(&48_000_u32.to_le_bytes());
        head.extend_from_slice(&0_i16.to_le_bytes());
        head.push(0);
        write_ogg_page(&mut header, 0x02, 0, serial, 0, &[head]);
        let mut tags = Vec::new();
        tags.extend_from_slice(b"OpusTags");
        let vendor = b"BUTTno";
        tags.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
        tags.extend_from_slice(vendor);
        tags.extend_from_slice(&0_u32.to_le_bytes());
        write_ogg_page(&mut header, 0x00, 0, serial, 1, &[tags]);
        (
            Self {
                serial,
                seq: 2,
                granule: 0,
                packets: Vec::new(),
                pending_samples: 0,
            },
            header,
        )
    }

    fn push(&mut self, packet: Vec<u8>, samples: u64, output: &mut Vec<u8>) {
        self.packets.push(packet);
        self.pending_samples += samples;
        if self.pending_samples >= 4_800 {
            self.flush(output, false);
        }
    }

    fn flush(&mut self, output: &mut Vec<u8>, eos: bool) {
        if self.packets.is_empty() && !eos {
            return;
        }
        self.granule += self.pending_samples;
        let packets = std::mem::take(&mut self.packets);
        let flags = if eos { 0x04 } else { 0x00 };
        write_ogg_page(output, flags, self.granule, self.serial, self.seq, &packets);
        self.seq += 1;
        self.pending_samples = 0;
    }
}

fn write_ogg_page(
    out: &mut Vec<u8>,
    flags: u8,
    granule: u64,
    serial: u32,
    seq: u32,
    packets: &[Vec<u8>],
) {
    let mut lacing = Vec::new();
    let mut payload = Vec::new();
    for packet in packets {
        let mut remaining = packet.len();
        while remaining >= 255 {
            lacing.push(255);
            remaining -= 255;
        }
        lacing.push(remaining as u8);
        payload.extend_from_slice(packet);
    }
    let mut page = Vec::with_capacity(27 + lacing.len() + payload.len());
    page.extend_from_slice(b"OggS");
    page.push(0);
    page.push(flags);
    page.extend_from_slice(&(granule as i64).to_le_bytes());
    page.extend_from_slice(&serial.to_le_bytes());
    page.extend_from_slice(&seq.to_le_bytes());
    page.extend_from_slice(&0_u32.to_le_bytes());
    page.push(lacing.len() as u8);
    page.extend_from_slice(&lacing);
    page.extend_from_slice(&payload);
    let crc = ogg_crc32(&page);
    let crc_offset = 22;
    page[crc_offset..crc_offset + 4].copy_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&page);
}

fn ogg_crc32(data: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let mut table = [0_u32; 256];
        for (index, entry) in table.iter_mut().enumerate() {
            let mut value = (index as u32) << 24;
            for _ in 0..8 {
                value = if value & 0x8000_0000 != 0 {
                    (value << 1) ^ 0x04c1_1db7
                } else {
                    value << 1
                };
            }
            *entry = value;
        }
        table
    });
    let mut crc = 0_u32;
    for byte in data {
        crc = (crc << 8) ^ table[((crc >> 24) as u8 ^ byte) as usize];
    }
    crc
}

enum EncoderKind {
    Mp3 {
        encoder: mp3lame_encoder::Encoder,
        out_channels: u16,
    },
    Aac {
        encoder: AacStreamEncoder,
        out_channels: u16,
        pending: Vec<i16>,
    },
    Opus {
        encoder: opus::Encoder,
        muxer: OggOpusMuxer,
        out_channels: u16,
        pending: Vec<i16>,
    },
    Vorbis {
        encoder: Option<VorbisEncoder<SharedSink>>,
        sink: SharedSink,
        out_channels: u16,
    },
    Flac {
        config: Verified<flacenc::config::Encoder>,
        stream: Stream,
        frame_number: usize,
        block_size: usize,
        out_channels: u16,
        pending: Vec<i16>,
    },
    Wav {
        out_channels: u16,
        header_sent: bool,
    },
}

pub struct PcmEncoder {
    kind: EncoderKind,
    resampler: StereoResampler,
    out_rate: u32,
    initial_bytes: Vec<u8>,
    initial_sent: bool,
    finished: bool,
}

// The Vorbis backend holds raw pointers to its encoder state. A PcmEncoder is
// exclusive to one task and is never accessed from two threads at once, so moving
// it between threads is safe.
unsafe impl Send for PcmEncoder {}

impl PcmEncoder {
    pub fn new(config: &EncoderConfig, input_rate: u32) -> Result<Self> {
        let out_channels: u16 = if config.channels <= 1 { 1 } else { 2 };
        let bitrate = config.bitrate_kbps.clamp(8, 512);
        let requested_rate = config.sample_rate.max(8_000);
        let (kind, out_rate, initial_bytes) = match config.codec {
            Codec::Mp3 => {
                let out_rate = mp3_rate(requested_rate);
                let mut builder = Builder::new()
                    .context("create MP3 encoder")?
                    .with_num_channels(out_channels as u8)
                    .context("set MP3 channels")?
                    .with_sample_rate(out_rate)
                    .context("set MP3 sample rate")?;
                let mode = config.encoding_mode.to_ascii_uppercase();
                if mode == "VBR" {
                    builder = builder
                        .with_vbr_mode(VbrMode::Mtrh)
                        .context("set MP3 VBR mode")?
                        .with_vbr_quality(Quality::NearBest)
                        .context("set MP3 VBR quality")?;
                } else if mode == "ABR" {
                    builder = builder
                        .with_vbr_mode(VbrMode::Abr)
                        .context("set MP3 ABR mode")?;
                } else {
                    builder = builder
                        .with_vbr_mode(VbrMode::Off)
                        .context("set MP3 mode")?;
                }
                builder = builder
                    .with_brate(mp3_bitrate(bitrate))
                    .context("set MP3 bitrate")?
                    .with_quality(Quality::Best)
                    .context("set MP3 quality")?
                    .with_to_write_vbr_tag(false)
                    .context("disable MP3 VBR tag")?;
                let encoder = builder.build().context("initialize MP3 encoder")?;
                (
                    EncoderKind::Mp3 {
                        encoder,
                        out_channels,
                    },
                    out_rate,
                    Vec::new(),
                )
            }
            Codec::Aac => {
                let out_rate = aac_rate(requested_rate);
                let encoder = AacStreamEncoder::new(AacEncoderConfig::new(
                    out_rate,
                    out_channels as u8,
                    bitrate * 1000,
                ))
                .map_err(|error| anyhow!("initialize AAC encoder: {error}"))?;
                (
                    EncoderKind::Aac {
                        encoder,
                        out_channels,
                        pending: Vec::new(),
                    },
                    out_rate,
                    Vec::new(),
                )
            }
            Codec::Opus => {
                let channels = if out_channels == 1 {
                    opus::Channels::Mono
                } else {
                    opus::Channels::Stereo
                };
                let mut encoder = opus::Encoder::new(OPUS_RATE, channels, opus::Application::Audio)
                    .map_err(|error| anyhow!("initialize Opus encoder: {error}"))?;
                encoder
                    .set_bitrate(opus::Bitrate::Bits((bitrate * 1000).min(510_000) as i32))
                    .map_err(|error| anyhow!("set Opus bitrate: {error}"))?;
                let mode = config.encoding_mode.to_ascii_uppercase();
                encoder
                    .set_vbr(mode != "CBR")
                    .map_err(|error| anyhow!("set Opus VBR: {error}"))?;
                let _ = encoder.set_complexity(10);
                let lookahead = encoder.get_lookahead().unwrap_or(312).max(0) as u16;
                let (muxer, header) = OggOpusMuxer::new(out_channels as u8, lookahead);
                (
                    EncoderKind::Opus {
                        encoder,
                        muxer,
                        out_channels,
                        pending: Vec::new(),
                    },
                    OPUS_RATE,
                    header,
                )
            }
            Codec::Vorbis => {
                let out_rate = requested_rate.clamp(8_000, 192_000);
                let sink = SharedSink::default();
                let mut builder = VorbisEncoderBuilder::new(
                    NonZeroU32::new(out_rate).context("invalid Vorbis sample rate")?,
                    NonZeroU8::new(out_channels as u8).context("invalid Vorbis channels")?,
                    sink.clone(),
                )
                .context("create Vorbis encoder builder")?;
                let target = NonZeroU32::new(bitrate * 1000).unwrap_or(NonZeroU32::MIN);
                let mode = config.encoding_mode.to_ascii_uppercase();
                let strategy = if mode == "CBR" || mode == "ABR" {
                    VorbisBitrateManagementStrategy::ConstrainedAbr {
                        maximum_bitrate: target,
                    }
                } else {
                    VorbisBitrateManagementStrategy::Vbr {
                        target_bitrate: target,
                    }
                };
                builder.bitrate_management_strategy(strategy);
                let encoder = builder.build().context("initialize Vorbis encoder")?;
                let header = sink.take();
                (
                    EncoderKind::Vorbis {
                        encoder: Some(encoder),
                        sink,
                        out_channels,
                    },
                    out_rate,
                    header,
                )
            }
            Codec::Flac => {
                let out_rate = requested_rate.clamp(8_000, 192_000);
                let mut config = flacenc::config::Encoder::default();
                config.block_size = FLAC_BLOCK_SIZE;
                config.multithread = false;
                let config = config
                    .into_verified()
                    .map_err(|(_, error)| anyhow!("invalid FLAC config: {error:?}"))?;
                let mut stream = Stream::new(out_rate as usize, out_channels as usize, 16)
                    .map_err(|error| anyhow!("initialize FLAC stream: {error:?}"))?;
                stream
                    .stream_info_mut()
                    .set_block_sizes(FLAC_BLOCK_SIZE, FLAC_BLOCK_SIZE)
                    .map_err(|error| anyhow!("set FLAC block size: {error:?}"))?;
                let mut sink = flacenc::bitsink::ByteSink::new();
                stream
                    .write(&mut sink)
                    .map_err(|error| anyhow!("write FLAC header: {error:?}"))?;
                let header = sink.as_slice().to_vec();
                (
                    EncoderKind::Flac {
                        config,
                        stream,
                        frame_number: 0,
                        block_size: FLAC_BLOCK_SIZE,
                        out_channels,
                        pending: Vec::new(),
                    },
                    out_rate,
                    header,
                )
            }
            Codec::Wav => {
                let out_rate = requested_rate.clamp(8_000, 192_000);
                (
                    EncoderKind::Wav {
                        out_channels,
                        header_sent: false,
                    },
                    out_rate,
                    Vec::new(),
                )
            }
        };
        Ok(Self {
            kind,
            resampler: StereoResampler::new(input_rate, out_rate),
            out_rate,
            initial_bytes,
            initial_sent: false,
            finished: false,
        })
    }

    pub fn encode(&mut self, pcm: &[i16]) -> Result<Vec<u8>> {
        if self.finished {
            bail!("encoder is finished");
        }
        let stereo = self.resampler.process(pcm);
        let mut output = Vec::new();
        if !self.initial_sent && !self.initial_bytes.is_empty() {
            output.extend_from_slice(&self.initial_bytes);
            self.initial_sent = true;
        }
        match &mut self.kind {
            EncoderKind::Mp3 {
                encoder,
                out_channels,
            } => {
                let samples = to_i16(&stereo, *out_channels);
                let frames = samples.len() / *out_channels as usize;
                let mut bytes =
                    Vec::with_capacity(mp3lame_encoder::max_required_buffer_size(frames));
                if *out_channels == 1 {
                    encoder
                        .encode_to_vec(MonoPcm(&samples), &mut bytes)
                        .map_err(|error| anyhow!("MP3 encode failed: {error:?}"))?;
                } else {
                    let (left, right): (Vec<i16>, Vec<i16>) = samples
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|pair| (pair[0], pair[1]))
                        .unzip();
                    encoder
                        .encode_to_vec(
                            DualPcm {
                                left: &left,
                                right: &right,
                            },
                            &mut bytes,
                        )
                        .map_err(|error| anyhow!("MP3 encode failed: {error:?}"))?;
                }
                output.extend_from_slice(&bytes);
            }
            EncoderKind::Aac {
                encoder,
                out_channels,
                pending,
            } => {
                let samples = to_i16(&stereo, *out_channels);
                pending.extend_from_slice(&samples);
                let hop = AAC_HOP * *out_channels as usize;
                while pending.len() >= hop {
                    let chunk: Vec<i16> = pending.drain(..hop).collect();
                    let frame = encoder
                        .encode_frame(&chunk)
                        .map_err(|error| anyhow!("AAC encode failed: {error}"))?;
                    output.extend_from_slice(&frame);
                }
            }
            EncoderKind::Opus {
                encoder,
                muxer,
                out_channels,
                pending,
            } => {
                let samples = to_i16(&stereo, *out_channels);
                pending.extend_from_slice(&samples);
                let hop = OPUS_FRAME_SAMPLES * *out_channels as usize;
                while pending.len() >= hop {
                    let chunk: Vec<i16> = pending.drain(..hop).collect();
                    let packet = encoder
                        .encode_vec(&chunk, 4000)
                        .map_err(|error| anyhow!("Opus encode failed: {error}"))?;
                    muxer.push(packet, OPUS_FRAME_SAMPLES as u64, &mut output);
                }
            }
            EncoderKind::Vorbis {
                encoder,
                sink,
                out_channels,
            } => {
                if let Some(encoder) = encoder {
                    let block = to_planar(&stereo, *out_channels);
                    if !block.is_empty() && !block[0].is_empty() {
                        encoder
                            .encode_audio_block(block)
                            .map_err(|error| anyhow!("Vorbis encode failed: {error}"))?;
                    }
                    output.extend_from_slice(&sink.take());
                }
            }
            EncoderKind::Flac {
                config,
                stream,
                frame_number,
                block_size,
                out_channels,
                pending,
            } => {
                let samples = to_i16(&stereo, *out_channels);
                pending.extend_from_slice(&samples);
                let hop = *block_size * *out_channels as usize;
                while pending.len() >= hop {
                    let chunk: Vec<i16> = pending.drain(..hop).collect();
                    let bytes =
                        encode_flac_frame(config, stream, frame_number, *out_channels, &chunk)?;
                    output.extend_from_slice(&bytes);
                }
            }
            EncoderKind::Wav {
                out_channels,
                header_sent,
            } => {
                if !*header_sent {
                    output.extend_from_slice(&wav_header(self.out_rate, *out_channels, u32::MAX));
                    *header_sent = true;
                }
                let samples = to_i16(&stereo, *out_channels);
                for sample in samples {
                    output.extend_from_slice(&sample.to_le_bytes());
                }
            }
        }
        Ok(output)
    }

    pub fn finish(&mut self) -> Result<Vec<u8>> {
        if self.finished {
            return Ok(Vec::new());
        }
        self.finished = true;
        let mut output = Vec::new();
        if !self.initial_sent && !self.initial_bytes.is_empty() {
            output.extend_from_slice(&self.initial_bytes);
            self.initial_sent = true;
        }
        match &mut self.kind {
            EncoderKind::Mp3 { encoder, .. } => {
                let mut bytes = Vec::with_capacity(8192);
                encoder
                    .flush_to_vec::<FlushNoGap>(&mut bytes)
                    .map_err(|error| anyhow!("MP3 flush failed: {error:?}"))?;
                output.extend_from_slice(&bytes);
            }
            EncoderKind::Aac {
                encoder,
                out_channels,
                pending,
            } => {
                let hop = AAC_HOP * *out_channels as usize;
                if !pending.is_empty() {
                    let mut chunk = std::mem::take(pending);
                    chunk.resize(hop, 0);
                    let frame = encoder
                        .encode_frame(&chunk)
                        .map_err(|error| anyhow!("AAC encode failed: {error}"))?;
                    output.extend_from_slice(&frame);
                }
                let frame = encoder
                    .finish()
                    .map_err(|error| anyhow!("AAC flush failed: {error}"))?;
                output.extend_from_slice(&frame);
            }
            EncoderKind::Opus {
                encoder,
                muxer,
                out_channels,
                pending,
            } => {
                let hop = OPUS_FRAME_SAMPLES * *out_channels as usize;
                if !pending.is_empty() {
                    let mut chunk = std::mem::take(pending);
                    chunk.resize(hop, 0);
                    let packet = encoder
                        .encode_vec(&chunk, 4000)
                        .map_err(|error| anyhow!("Opus encode failed: {error}"))?;
                    muxer.push(packet, OPUS_FRAME_SAMPLES as u64, &mut output);
                }
                muxer.flush(&mut output, true);
            }
            EncoderKind::Vorbis { encoder, sink, .. } => {
                if let Some(encoder) = encoder.take() {
                    encoder
                        .finish()
                        .map_err(|error| anyhow!("Vorbis flush failed: {error}"))?;
                    output.extend_from_slice(&sink.take());
                }
            }
            EncoderKind::Flac {
                config,
                stream,
                frame_number,
                block_size,
                out_channels,
                pending,
            } => {
                if !pending.is_empty() {
                    let mut chunk = std::mem::take(pending);
                    chunk.resize(*block_size * *out_channels as usize, 0);
                    let bytes =
                        encode_flac_frame(config, stream, frame_number, *out_channels, &chunk)?;
                    output.extend_from_slice(&bytes);
                }
            }
            EncoderKind::Wav {
                out_channels,
                header_sent,
            } => {
                if !*header_sent {
                    output.extend_from_slice(&wav_header(self.out_rate, *out_channels, u32::MAX));
                    *header_sent = true;
                }
            }
        }
        Ok(output)
    }
}

fn mp3_rate(rate: u32) -> u32 {
    match rate {
        8_000 | 11_025 | 12_000 | 16_000 | 22_050 | 24_000 | 32_000 | 44_100 | 48_000 => rate,
        _ if rate < 16_000 => 16_000,
        _ if rate < 32_000 => 24_000,
        _ if rate < 44_100 => 32_000,
        _ => 48_000,
    }
}

fn mp3_bitrate(kbps: u32) -> Bitrate {
    match kbps {
        0..=8 => Bitrate::Kbps8,
        9..=16 => Bitrate::Kbps16,
        17..=24 => Bitrate::Kbps24,
        25..=32 => Bitrate::Kbps32,
        33..=40 => Bitrate::Kbps40,
        41..=48 => Bitrate::Kbps48,
        49..=64 => Bitrate::Kbps64,
        65..=80 => Bitrate::Kbps80,
        81..=96 => Bitrate::Kbps96,
        97..=112 => Bitrate::Kbps112,
        113..=128 => Bitrate::Kbps128,
        129..=160 => Bitrate::Kbps160,
        161..=192 => Bitrate::Kbps192,
        193..=224 => Bitrate::Kbps224,
        225..=256 => Bitrate::Kbps256,
        _ => Bitrate::Kbps320,
    }
}

fn aac_rate(rate: u32) -> u32 {
    const RATES: [u32; 12] = [
        96_000, 88_200, 64_000, 48_000, 44_100, 32_000, 24_000, 22_050, 16_000, 12_000, 11_025,
        8_000,
    ];
    if RATES.contains(&rate) {
        return rate;
    }
    RATES
        .iter()
        .min_by_key(|candidate| candidate.abs_diff(rate))
        .copied()
        .unwrap_or(48_000)
}

fn to_i16(stereo: &[f32], channels: u16) -> Vec<i16> {
    let mut out = Vec::with_capacity(stereo.len());
    if channels == 1 {
        for pair in stereo.as_chunks::<2>().0 {
            let mono = ((pair[0] + pair[1]) * 0.5 * 32767.0)
                .round()
                .clamp(-32768.0, 32767.0);
            out.push(mono as i16);
        }
    } else {
        for sample in stereo {
            let value = (sample * 32767.0).round().clamp(-32768.0, 32767.0);
            out.push(value as i16);
        }
    }
    out
}

fn to_planar(stereo: &[f32], channels: u16) -> Vec<Vec<f32>> {
    let frames = stereo.len() / 2;
    if channels == 1 {
        let mut mono = Vec::with_capacity(frames);
        for pair in stereo.as_chunks::<2>().0 {
            mono.push((pair[0] + pair[1]) * 0.5);
        }
        vec![mono]
    } else {
        let mut left = Vec::with_capacity(frames);
        let mut right = Vec::with_capacity(frames);
        for pair in stereo.as_chunks::<2>().0 {
            left.push(pair[0]);
            right.push(pair[1]);
        }
        vec![left, right]
    }
}

fn encode_flac_frame(
    config: &Verified<flacenc::config::Encoder>,
    stream: &mut Stream,
    frame_number: &mut usize,
    channels: u16,
    samples: &[i16],
) -> Result<Vec<u8>> {
    let mut framebuf = FrameBuf::with_size(channels as usize, samples.len() / channels as usize)
        .map_err(|error| anyhow!("create FLAC frame buffer: {error:?}"))?;
    let ints: Vec<i32> = samples.iter().map(|sample| *sample as i32).collect();
    framebuf
        .fill_interleaved(&ints)
        .map_err(|error| anyhow!("fill FLAC frame buffer: {error:?}"))?;
    let frame =
        flacenc::encode_fixed_size_frame(config, &framebuf, *frame_number, stream.stream_info())
            .map_err(|error| anyhow!("FLAC encode failed: {error:?}"))?;
    *frame_number += 1;
    let mut sink = flacenc::bitsink::ByteSink::new();
    frame
        .write(&mut sink)
        .map_err(|error| anyhow!("write FLAC frame: {error:?}"))?;
    Ok(sink.as_slice().to_vec())
}

pub fn wav_header(sample_rate: u32, channels: u16, data_len: u32) -> Vec<u8> {
    let byte_rate = sample_rate * u32::from(channels) * 2;
    let block_align = channels * 2;
    let riff_len = data_len.saturating_add(36);
    let mut header = Vec::with_capacity(44);
    header.extend_from_slice(b"RIFF");
    header.extend_from_slice(&riff_len.to_le_bytes());
    header.extend_from_slice(b"WAVE");
    header.extend_from_slice(b"fmt ");
    header.extend_from_slice(&16_u32.to_le_bytes());
    header.extend_from_slice(&1_u16.to_le_bytes());
    header.extend_from_slice(&channels.to_le_bytes());
    header.extend_from_slice(&sample_rate.to_le_bytes());
    header.extend_from_slice(&byte_rate.to_le_bytes());
    header.extend_from_slice(&block_align.to_le_bytes());
    header.extend_from_slice(&16_u16.to_le_bytes());
    header.extend_from_slice(b"data");
    header.extend_from_slice(&data_len.to_le_bytes());
    header
}

pub fn patch_wav_file(path: &Path) -> Result<()> {
    let len = std::fs::metadata(path)?.len();
    let data_len = len.saturating_sub(44).min(u32::MAX as u64) as u32;
    let riff_len = data_len.saturating_add(36);
    let mut file = std::fs::OpenOptions::new().write(true).open(path)?;
    use std::io::{Seek, SeekFrom};
    file.seek(SeekFrom::Start(4))?;
    file.write_all(&riff_len.to_le_bytes())?;
    file.seek(SeekFrom::Start(40))?;
    file.write_all(&data_len.to_le_bytes())?;
    file.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_tone(frames: usize) -> Vec<i16> {
        let mut pcm = Vec::with_capacity(frames * 2);
        for index in 0..frames {
            let phase = index as f32 * 2.0 * std::f32::consts::PI * 440.0 / 48_000.0;
            let sample = (phase.sin() * 8000.0) as i16;
            pcm.push(sample);
            pcm.push(sample);
        }
        pcm
    }

    fn encode_all(codec: Codec) -> Vec<u8> {
        let config = EncoderConfig {
            codec,
            bitrate_kbps: 128,
            sample_rate: 48_000,
            channels: 2,
            encoding_mode: "CBR".into(),
            ..EncoderConfig::default()
        };
        let mut encoder = PcmEncoder::new(&config, 48_000).expect("create encoder");
        let tone = test_tone(24_000);
        let mut bytes = Vec::new();
        for chunk in tone.chunks(960 * 2) {
            bytes.extend_from_slice(&encoder.encode(chunk).expect("encode"));
        }
        bytes.extend_from_slice(&encoder.finish().expect("finish"));
        bytes
    }

    #[test]
    fn encodes_all_codecs() {
        for codec in Codec::ALL {
            let bytes = encode_all(codec);
            assert!(!bytes.is_empty(), "{codec:?} produced no bytes");
        }
    }

    #[test]
    fn clamps_extreme_bitrate_without_overflow() {
        for codec in Codec::ALL {
            let config = EncoderConfig {
                codec,
                bitrate_kbps: u32::MAX,
                sample_rate: 48_000,
                channels: 2,
                ..EncoderConfig::default()
            };
            let mut encoder = PcmEncoder::new(&config, 48_000).expect("create encoder");
            let tone = test_tone(4800);
            let _ = encoder.encode(&tone).expect("encode");
            let _ = encoder.finish().expect("finish");
        }
    }

    #[test]
    fn containers_have_magic() {
        let flac = encode_all(Codec::Flac);
        assert_eq!(&flac[..4], b"fLaC");
        let opus = encode_all(Codec::Opus);
        assert_eq!(&opus[..4], b"OggS");
        let vorbis = encode_all(Codec::Vorbis);
        assert_eq!(&vorbis[..4], b"OggS");
        let aac = encode_all(Codec::Aac);
        assert_eq!(aac[0], 0xFF);
        assert_eq!(aac[1] & 0xF0, 0xF0);
        let wav = encode_all(Codec::Wav);
        assert_eq!(&wav[..4], b"RIFF");
    }

    #[test]
    fn opus_rtp_encoder_emits_packets() {
        let config = EncoderConfig {
            codec: Codec::Opus,
            bitrate_kbps: 96,
            channels: 2,
            ..EncoderConfig::default()
        };
        let mut encoder = OpusRtpEncoder::new(&config, 48_000).expect("create opus rtp encoder");
        let tone = test_tone(1920);
        let packets = encoder.encode(&tone).expect("encode");
        assert_eq!(packets.len(), 2);
        for packet in packets {
            assert!(!packet.is_empty());
        }
    }

    #[test]
    fn resampler_changes_length() {
        let mut resampler = StereoResampler::new(48_000, 44_100);
        let input = test_tone(48_000);
        let mut out = Vec::new();
        for chunk in input.chunks(1920) {
            out.extend_from_slice(&resampler.process(chunk));
        }
        let frames = out.len() / 2;
        assert!((frames as i64 - 44_100).abs() < 200, "frames={frames}");
    }
}
