use crate::audio::{AudioEngine, AudioFrame};
use crate::model::{Codec, EncoderConfig, RecordingSettings, ServerConfig, ServerType, Station};
use anyhow::{Context, Result};
use bytes::Bytes;
use chrono::Local;
use futures_util::stream;
use hound::{SampleFormat, WavSpec, WavWriter};
use reqwest::{Client, Method, StatusCode};
use std::io;
use std::path::PathBuf;
use std::time::Duration;
use tokio::sync::broadcast;
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tokio::{net::TcpStream, runtime::Handle};
use tokio_util::sync::CancellationToken;

#[derive(Debug)]
pub enum EngineEvent {
    StationConnected {
        id: u64,
        message: String,
    },
    StationDisconnected {
        id: u64,
    },
    StationError {
        id: u64,
        message: String,
    },
    RecordingStarted {
        path: PathBuf,
    },
    RecordingStopped {
        path: PathBuf,
        error: Option<String>,
    },
    MetadataUpdated {
        station_id: u64,
        message: String,
    },
    Status {
        message: String,
        error: bool,
    },
}

pub struct StationHandle {
    pub token: CancellationToken,
    pub _task: JoinHandle<()>,
}

pub fn spawn_stream(
    runtime: Handle,
    station: Station,
    server: ServerConfig,
    encoder: EncoderConfig,
    audio: broadcast::Sender<AudioFrame>,
    events: tokio::sync::mpsc::UnboundedSender<EngineEvent>,
) -> StationHandle {
    let token = CancellationToken::new();
    let task_token = token.clone();
    let task = runtime.spawn(async move {
        if let Err(error) = stream_station(
            station.id,
            &server,
            &encoder,
            audio,
            events.clone(),
            task_token,
        )
        .await
        {
            let _ = events.send(EngineEvent::StationError {
                id: station.id,
                message: error.to_string(),
            });
        }
    });
    StationHandle { token, _task: task }
}

async fn stream_station(
    station_id: u64,
    server: &ServerConfig,
    encoder: &EncoderConfig,
    audio: broadcast::Sender<AudioFrame>,
    events: tokio::sync::mpsc::UnboundedSender<EngineEvent>,
    token: CancellationToken,
) -> Result<()> {
    if matches!(server.server_type, ServerType::Rtmp | ServerType::ButtLink) {
        anyhow::bail!(
            "{} streaming is not available in this Rust build",
            server.server_type.label()
        );
    }
    let receiver = audio.subscribe();
    let use_wav = encoder.codec == Codec::Wav;
    if !matches!(encoder.codec, Codec::Mp3 | Codec::Wav) {
        let _ = events.send(EngineEvent::Status {
            message: format!(
                "{} is not available yet, using MP3 output",
                encoder.codec.label()
            ),
            error: false,
        });
    }
    let body = if use_wav {
        wav_body(receiver)
    } else {
        mp3_body(receiver)
    };
    let client = Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .build()
        .context("create HTTP client")?;
    let method = if server.server_type == ServerType::Shoutcast && server.legacy_icecast {
        Method::from_bytes(b"SOURCE").context("create Shoutcast source method")?
    } else {
        Method::PUT
    };
    let content_type = if use_wav {
        Codec::Wav.content_type()
    } else {
        Codec::Mp3.content_type()
    };
    let mut request = client
        .request(method, server.source_url())
        .basic_auth(&server.username, Some(&server.password))
        .header("Content-Type", content_type)
        .header("Expect", "100-continue")
        .header("Ice-Name", &server.station_name)
        .header("Ice-Genre", &server.genre)
        .header("Ice-Description", &server.description)
        .header("Ice-Public", if server.public { "1" } else { "0" })
        .header(
            "Icy-MetaData",
            if server.inline_metadata { "1" } else { "0" },
        )
        .body(body);
    if !server.url.is_empty() {
        request = request.header("Ice-URL", &server.url);
    }
    let response = request
        .send()
        .await
        .context("connect to streaming server")?;
    let status = response.status();
    if !status.is_success() && status != StatusCode::PARTIAL_CONTENT {
        let body = response.text().await.unwrap_or_default();
        anyhow::bail!("server returned {status}: {body}");
    }
    let _ = events.send(EngineEvent::StationConnected {
        id: station_id,
        message: format!("Connected to {}", server.name),
    });
    tokio::select! {
        _ = token.cancelled() => {}
        _ = std::future::pending::<()>() => {}
    }
    let _ = events.send(EngineEvent::StationDisconnected { id: station_id });
    Ok(())
}

fn mp3_body(receiver: broadcast::Receiver<AudioFrame>) -> reqwest::Body {
    let body = stream::unfold(receiver, |mut receiver| async move {
        match receiver.recv().await {
            Ok(frame) => Some((Ok::<Bytes, io::Error>(Bytes::from(frame.mp3)), receiver)),
            Err(_) => None,
        }
    });
    reqwest::Body::wrap_stream(body)
}

fn wav_body(receiver: broadcast::Receiver<AudioFrame>) -> reqwest::Body {
    let state = (receiver, false);
    let body = stream::unfold(state, |(mut receiver, header_sent)| async move {
        match receiver.recv().await {
            Ok(frame) => {
                let mut bytes = Vec::new();
                if !header_sent {
                    bytes.extend_from_slice(&wav_header(frame.sample_rate, frame.channels));
                }
                for sample in frame.pcm {
                    bytes.extend_from_slice(&sample.to_le_bytes());
                }
                Some((Ok::<Bytes, io::Error>(Bytes::from(bytes)), (receiver, true)))
            }
            Err(_) => None,
        }
    });
    reqwest::Body::wrap_stream(body)
}

fn wav_header(sample_rate: u32, channels: u16) -> Vec<u8> {
    let byte_rate = sample_rate * u32::from(channels) * 2;
    let block_align = channels * 2;
    let mut header = Vec::with_capacity(44);
    header.extend_from_slice(b"RIFF");
    header.extend_from_slice(&u32::MAX.to_le_bytes());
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
    header.extend_from_slice(&u32::MAX.to_le_bytes());
    header
}

pub fn spawn_recording(
    runtime: Handle,
    settings: RecordingSettings,
    audio: &AudioEngine,
    events: tokio::sync::mpsc::UnboundedSender<EngineEvent>,
) -> CancellationToken {
    let token = CancellationToken::new();
    let task_token = token.clone();
    let sender = audio.sender.clone();
    runtime.spawn(async move {
        let result = record(settings, sender, task_token, events.clone()).await;
        if let Err(error) = result {
            let _ = events.send(EngineEvent::Status {
                message: format!("Recording failed: {error}"),
                error: true,
            });
        }
    });
    token
}

async fn record(
    settings: RecordingSettings,
    audio: broadcast::Sender<AudioFrame>,
    token: CancellationToken,
    events: tokio::sync::mpsc::UnboundedSender<EngineEvent>,
) -> Result<()> {
    std::fs::create_dir_all(&settings.folder).context("create recordings folder")?;
    let filename = Local::now().format(&settings.filename_pattern).to_string();
    let path = settings.folder.join(filename);
    let mut receiver = audio.subscribe();
    let first = timeout(Duration::from_secs(5), receiver.recv())
        .await
        .context("wait for audio frames")?
        .context("audio engine stopped")?;
    let spec = WavSpec {
        channels: first.channels,
        sample_rate: first.sample_rate,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    let mut writer = WavWriter::create(&path, spec).context("create WAV recording")?;
    write_pcm(&mut writer, &first.pcm).context("write WAV samples")?;
    let _ = events.send(EngineEvent::RecordingStarted { path: path.clone() });
    loop {
        tokio::select! {
            _ = token.cancelled() => break,
            frame = receiver.recv() => {
                let frame = frame.context("audio engine stopped")?;
                write_pcm(&mut writer, &frame.pcm).context("write WAV samples")?;
            }
        }
    }
    let finalize = writer.finalize();
    let error = finalize.as_ref().err().map(ToString::to_string);
    let _ = events.send(EngineEvent::RecordingStopped { path, error });
    finalize.context("finalize WAV recording")?;
    Ok(())
}

fn write_pcm<W: std::io::Write + std::io::Seek>(
    writer: &mut WavWriter<W>,
    samples: &[i16],
) -> Result<()> {
    for sample in samples {
        writer.write_sample(*sample).context("write WAV sample")?;
    }
    Ok(())
}

pub async fn update_metadata(server: &ServerConfig, song: &str) -> Result<()> {
    let scheme = if server.encryption { "https" } else { "http" };
    let endpoint = if server.server_type == ServerType::Shoutcast {
        "admin.cgi"
    } else {
        "admin/metadata"
    };
    let mut url = reqwest::Url::parse(&format!(
        "{scheme}://{}:{}/{endpoint}",
        server.address, server.port
    ))
    .context("parse metadata URL")?;
    url.query_pairs_mut()
        .append_pair("mode", "updinfo")
        .append_pair("song", song);
    let client = Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .context("create metadata client")?;
    let response = client
        .get(url)
        .basic_auth(&server.username, Some(&server.password))
        .send()
        .await
        .context("update stream metadata")?;
    if !response.status().is_success() {
        anyhow::bail!("metadata update returned {}", response.status());
    }
    Ok(())
}

pub async fn test_connection(server: &ServerConfig) -> Result<()> {
    let address = format!("{}:{}", server.address, server.port);
    let _ = timeout(Duration::from_secs(5), TcpStream::connect(address))
        .await
        .context("connection timed out")?
        .context("connect to server")?;
    Ok(())
}

pub fn db_to_gain(db: f32) -> f32 {
    10.0_f32.powf(db / 20.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_header_has_pcm_layout() {
        let header = wav_header(48_000, 2);
        assert_eq!(&header[0..4], b"RIFF");
        assert_eq!(&header[8..12], b"WAVE");
        assert_eq!(&header[22..24], &2_u16.to_le_bytes());
        assert_eq!(&header[24..28], &48_000_u32.to_le_bytes());
        assert_eq!(header.len(), 44);
    }
}
