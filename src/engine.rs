use crate::audio::AudioFrame;
use crate::encoder::{OpusRtpEncoder, PcmEncoder, patch_wav_file};
use crate::model::{
    Codec, EncoderConfig, RecordingSettings, ServerConfig, ServerType, Station, StreamSettings,
};
use crate::update::UpdateManifest;
use anyhow::{Context, Result, anyhow, bail};
use bytes::Bytes;
use chrono::{DateTime, Duration as ChronoDuration, Local, TimeZone, Timelike};
use futures_util::stream;
use reqwest::{Client, Method, StatusCode};
use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::{BufReader, Write};
use std::num::NonZero;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::runtime::Handle;
use tokio::sync::{Notify, broadcast, mpsc};
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};
use tokio_util::sync::CancellationToken;
use webrtc::api::APIBuilder;
use webrtc::api::interceptor_registry::register_default_interceptors;
use webrtc::api::media_engine::{MIME_TYPE_OPUS, MediaEngine};
use webrtc::ice_transport::ice_gatherer_state::RTCIceGathererState;
use webrtc::ice_transport::ice_server::RTCIceServer;
use webrtc::interceptor::registry::Registry;
use webrtc::peer_connection::configuration::RTCConfiguration;
use webrtc::peer_connection::peer_connection_state::RTCPeerConnectionState;
use webrtc::peer_connection::sdp::session_description::RTCSessionDescription;
use webrtc::rtp;
use webrtc::rtp_transceiver::rtp_codec::RTCRtpCodecCapability;
use webrtc::track::track_local::TrackLocal;
use webrtc::track::track_local::track_local_static_rtp::TrackLocalStaticRTP;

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
    CertificateError {
        server_id: u64,
        message: String,
    },
    RecordingStarted {
        path: PathBuf,
    },
    RecordingSplit {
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
    ListenersUpdated {
        station_id: u64,
        listeners: u32,
    },
    AutoSong {
        source: String,
        song: String,
    },
    UpdateChecked {
        manifest: Option<UpdateManifest>,
        error: Option<String>,
    },
    UpdateDownloaded {
        path: Option<PathBuf>,
        error: Option<String>,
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

pub struct StreamParams {
    pub station: Station,
    pub server: ServerConfig,
    pub encoder: EncoderConfig,
    pub settings: StreamSettings,
    pub engine_rate: u32,
    pub tls_ca_path: String,
    pub now_playing: Arc<RwLock<String>>,
}

pub fn spawn_stream(
    runtime: Handle,
    params: StreamParams,
    audio: broadcast::Sender<AudioFrame>,
    events: mpsc::UnboundedSender<EngineEvent>,
) -> StationHandle {
    let token = CancellationToken::new();
    let task_token = token.clone();
    let task = runtime.spawn(async move {
        let stream_params = &params;
        loop {
            if task_token.is_cancelled() {
                break;
            }
            let result = stream_once(stream_params, &audio, &events, &task_token).await;
            match result {
                Ok(()) => {
                    if task_token.is_cancelled() {
                        break;
                    }
                    let _ = events.send(EngineEvent::StationDisconnected {
                        id: stream_params.station.id,
                    });
                }
                Err(error) => {
                    if task_token.is_cancelled() {
                        break;
                    }
                    let message = format!("{error:#}");
                    if is_certificate_error(&message)
                        && !stream_params.server.trusted_certificate
                    {
                        let _ = events.send(EngineEvent::CertificateError {
                            server_id: stream_params.server.id,
                            message: message.clone(),
                        });
                        let _ = events.send(EngineEvent::StationError {
                            id: stream_params.station.id,
                            message: "TLS certificate requires trust confirmation".into(),
                        });
                        break;
                    }
                    let _ = events.send(EngineEvent::StationError {
                        id: stream_params.station.id,
                        message,
                    });
                }
            }
            if stream_params.settings.reconnect_mode == "Never" {
                break;
            }
            if task_token.is_cancelled() {
                break;
            }
            tokio::select! {
                _ = task_token.cancelled() => break,
                _ = sleep(Duration::from_secs_f32(stream_params.settings.reconnect_delay_s.max(0.2))) => {}
            }
        }
    });
    StationHandle { token, _task: task }
}

fn is_certificate_error(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    lower.contains("certificate")
        || lower.contains("unknown issuer")
        || lower.contains("invalid peer")
        || lower.contains("certnotvalid")
        || lower.contains("tls")
}

async fn stream_once(
    params: &StreamParams,
    audio: &broadcast::Sender<AudioFrame>,
    events: &mpsc::UnboundedSender<EngineEvent>,
    token: &CancellationToken,
) -> Result<()> {
    match params.server.server_type {
        ServerType::Icecast => stream_icecast(params, audio, events, token).await,
        ServerType::Shoutcast => stream_shoutcast(params, audio, events, token).await,
        ServerType::WebRtc => stream_whip(params, audio, events, token).await,
        ServerType::Rtmp => bail!("RTMP streaming is not available"),
        ServerType::ButtLink => bail!("BUTTno Link streaming is not available"),
    }
}

fn build_encoder_for(params: &StreamParams) -> Result<PcmEncoder> {
    PcmEncoder::new(&params.encoder, params.engine_rate).context("initialize encoder")
}

fn build_client(server: &ServerConfig, ca_path: &str) -> Result<Client> {
    let mut builder = Client::builder().connect_timeout(Duration::from_secs(10));
    if server.trusted_certificate {
        builder = builder.danger_accept_invalid_certs(true);
    }
    let trimmed = ca_path.trim();
    if !trimmed.is_empty() {
        let path = Path::new(trimmed);
        if path.is_dir() {
            if let Ok(entries) = fs::read_dir(path) {
                for entry in entries.flatten() {
                    let candidate = entry.path();
                    if candidate.is_file()
                        && let Ok(bytes) = fs::read(&candidate)
                        && let Ok(cert) = reqwest::Certificate::from_pem(&bytes)
                            .or_else(|_| reqwest::Certificate::from_der(&bytes))
                    {
                        builder = builder.add_root_certificate(cert);
                    }
                }
            }
        } else if let Ok(bytes) = fs::read(path) {
            let cert = reqwest::Certificate::from_pem(&bytes)
                .or_else(|_| reqwest::Certificate::from_der(&bytes))
                .context("read CA certificate")?;
            builder = builder.add_root_certificate(cert);
        }
    }
    builder.build().context("create HTTP client")
}

fn expanded_server(server: &ServerConfig) -> ServerConfig {
    let now = Local::now();
    let mut server = server.clone();
    if server.expand_variables {
        server.station_name = expand_template(&server.station_name, &server.name, now);
        server.description = expand_template(&server.description, &server.name, now);
        server.genre = expand_template(&server.genre, &server.name, now);
        server.url = expand_template(&server.url, &server.name, now);
    }
    server
}

struct IcyInline {
    metaint: usize,
    since: usize,
    now_playing: Arc<RwLock<String>>,
}

impl IcyInline {
    fn new(now_playing: Arc<RwLock<String>>) -> Self {
        Self {
            metaint: 8192,
            since: 0,
            now_playing,
        }
    }

    fn wrap(&mut self, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(data.len() + 64);
        for byte in data {
            out.push(*byte);
            self.since += 1;
            if self.since >= self.metaint {
                self.since = 0;
                let song = self
                    .now_playing
                    .read()
                    .map(|guard| guard.clone())
                    .unwrap_or_default();
                let title = song.replace('\'', "\\'");
                let payload = format!("StreamTitle='{title}';");
                let mut bytes = payload.into_bytes();
                let max = 255 * 16;
                if bytes.len() > max {
                    bytes.truncate(max);
                }
                let blocks = bytes.len().div_ceil(16).max(1);
                let padded = blocks * 16;
                bytes.resize(padded, 0);
                out.push(blocks as u8);
                out.extend_from_slice(&bytes);
            }
        }
        out
    }
}

struct BodyState {
    receiver: broadcast::Receiver<AudioFrame>,
    encoder: PcmEncoder,
    pending: VecDeque<Vec<u8>>,
    token: CancellationToken,
    outro_file: Option<PathBuf>,
    play_outro: bool,
    engine_rate: u32,
    finished: bool,
    inline: Option<IcyInline>,
}

impl BodyState {
    fn push_chunk(&mut self, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        let bytes = if let Some(inline) = &mut self.inline {
            inline.wrap(&bytes)
        } else {
            bytes
        };
        self.pending.push_back(bytes);
    }

    fn finish_encoder(&mut self) {
        if self.finished {
            return;
        }
        if self.play_outro
            && let Some(path) = self.outro_file.clone()
            && let Ok(bytes) =
                append_audio_file_blocking(&mut self.encoder, &path, self.engine_rate)
        {
            self.push_chunk(bytes);
        }
        if let Ok(bytes) = self.encoder.finish() {
            self.push_chunk(bytes);
        }
        self.finished = true;
    }
}

fn icecast_body(
    state: BodyState,
) -> impl futures_util::Stream<Item = Result<Bytes, std::io::Error>> + Send {
    stream::unfold(state, |mut state| async move {
        loop {
            if let Some(chunk) = state.pending.pop_front() {
                return Some((Ok(Bytes::from(chunk)), state));
            }
            if state.finished {
                return None;
            }
            tokio::select! {
                biased;
                _ = state.token.cancelled() => {
                    state.finish_encoder();
                }
                message = state.receiver.recv() => {
                    match message {
                        Ok(frame) => {
                            match state.encoder.encode(&frame.pcm) {
                                Ok(bytes) => state.push_chunk(bytes),
                                Err(error) => {
                                    state.finished = true;
                                    return Some((Err(std::io::Error::other(error.to_string())), state));
                                }
                            }
                        }
                        Err(broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(broadcast::error::RecvError::Closed) => {
                            state.finish_encoder();
                        }
                    }
                }
            }
        }
    })
}

async fn stream_icecast(
    params: &StreamParams,
    audio: &broadcast::Sender<AudioFrame>,
    events: &mpsc::UnboundedSender<EngineEvent>,
    token: &CancellationToken,
) -> Result<()> {
    if params.server.legacy_icecast {
        return stream_icecast_attempt(params, audio, events, token, true).await;
    }
    match stream_icecast_attempt(params, audio, events, token, false).await {
        Ok(()) => Ok(()),
        Err(error) if error.to_string().contains("404") || error.to_string().contains("405") => {
            stream_icecast_attempt(params, audio, events, token, true).await
        }
        Err(error) => Err(error),
    }
}

fn html_to_text(body: &str) -> String {
    let mut text = String::new();
    let mut in_tag = false;
    for character in body.chars() {
        match character {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                text.push(' ');
            }
            _ if !in_tag => text.push(character),
            _ => {}
        }
    }
    let decoded = text
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'");
    decoded.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn http_error_summary(status: StatusCode, body: &str, mountpoint: &str) -> String {
    let lower = body.to_ascii_lowercase();
    if lower.contains("liquidsoap") && lower.contains("mountpoint isn't available") {
        let mount = mountpoint.trim_matches('/');
        let mount = if mount.is_empty() { "/" } else { mount };
        return format!(
            "Liquidsoap harbor: mountpoint '/{mount}' is not available. In Servers, set Mountpoint to the mount name configured in input.harbor(\"{mount}\") (without a leading slash), make sure that source is active and listening on this port, then reconnect."
        );
    }
    let plain = html_to_text(body);
    if plain.is_empty() {
        format!("server returned {status}")
    } else {
        let mut snippet: String = plain.chars().take(240).collect();
        if plain.chars().count() > 240 {
            snippet.push_str("...");
        }
        format!("server returned {status}: {snippet}")
    }
}

async fn stream_icecast_attempt(
    params: &StreamParams,
    audio: &broadcast::Sender<AudioFrame>,
    events: &mpsc::UnboundedSender<EngineEvent>,
    token: &CancellationToken,
    source_method: bool,
) -> Result<()> {
    let server = expanded_server(&params.server);
    let mut encoder = build_encoder_for(params)?;
    let mut pending: VecDeque<Vec<u8>> = VecDeque::new();
    if params.settings.play_intro && !params.settings.intro_file.as_os_str().is_empty() {
        let intro = append_audio_file_blocking(
            &mut encoder,
            &params.settings.intro_file,
            params.engine_rate,
        )
        .context("encode intro file")?;
        if !intro.is_empty() {
            pending.push_back(intro);
        }
    }
    let inline = if server.inline_metadata {
        Some(IcyInline::new(params.now_playing.clone()))
    } else {
        None
    };
    let state = BodyState {
        receiver: audio.subscribe(),
        encoder,
        pending,
        token: token.clone(),
        outro_file: if params.settings.outro_file.as_os_str().is_empty() {
            None
        } else {
            Some(params.settings.outro_file.clone())
        },
        play_outro: params.settings.play_outro,
        engine_rate: params.engine_rate,
        finished: false,
        inline,
    };
    let body = icecast_body(state);
    let client = build_client(&server, &params.tls_ca_path)?;
    let method = if source_method {
        Method::from_bytes(b"SOURCE").context("create SOURCE method")?
    } else {
        Method::PUT
    };
    let mut request = client
        .request(method, server.source_url())
        .basic_auth(&server.username, Some(&server.password))
        .header("Content-Type", params.encoder.codec.content_type())
        .header("User-Agent", concat!("BUTTno/", env!("CARGO_PKG_VERSION")))
        .header("Ice-Name", &server.station_name)
        .header("Ice-Genre", &server.genre)
        .header("Ice-Description", &server.description)
        .header("Ice-Public", if server.public { "1" } else { "0" })
        .header(
            "Ice-Audio-Info",
            format!(
                "ice-bitrate={};ice-channels={};ice-samplerate={}",
                params.encoder.bitrate_kbps,
                params.encoder.channels,
                encoder_rate(&params.encoder)
            ),
        );
    if !server.url.is_empty() {
        request = request.header("Ice-Url", &server.url);
    }
    if server.inline_metadata {
        request = request.header("icy-metaint", "8192");
    }
    if params.encoder.codec == Codec::Opus {
        request = request.header("Content-Type", "audio/ogg");
    }
    let response = request
        .body(reqwest::Body::wrap_stream(body))
        .send()
        .await
        .context("connect to Icecast server")?;
    let status = response.status();
    if !status.is_success() && status != StatusCode::PARTIAL_CONTENT {
        let text = response.text().await.unwrap_or_default();
        bail!("{}", http_error_summary(status, &text, &server.mountpoint));
    }
    let _ = events.send(EngineEvent::StationConnected {
        id: params.station.id,
        message: format!("Connected to {}", params.server.name),
    });
    let mut response = response;
    loop {
        tokio::select! {
            _ = token.cancelled() => {
                let _ = timeout(Duration::from_secs(2), async {
                    while let Ok(Some(_)) = response.chunk().await {}
                }).await;
                return Ok(());
            }
            chunk = response.chunk() => {
                match chunk {
                    Ok(Some(_)) => {}
                    Ok(None) => return Ok(()),
                    Err(error) => return Err(anyhow!("stream connection lost: {error}")),
                }
            }
        }
    }
}

fn encoder_rate(encoder: &EncoderConfig) -> u32 {
    if encoder.codec == Codec::Opus {
        48_000
    } else {
        encoder.sample_rate
    }
}

fn parse_shoutcast_credentials(server: &ServerConfig) -> (String, String, Option<u32>) {
    let password_field = if server.password.is_empty() {
        server.username.clone()
    } else {
        server.password.clone()
    };
    let mut user = server.username.clone();
    let mut password = password_field;
    if let Some((left, right)) = password.clone().split_once(':') {
        user = left.to_string();
        password = right.to_string();
    }
    let mut stream_id = None;
    if let Some((left, right)) = password.split_once('#') {
        if let Ok(id) = right.trim().parse::<u32>() {
            stream_id = Some(id);
        }
        password = left.to_string();
    }
    let password = password.trim_end_matches(':').to_string();
    let user = user.trim_end_matches(':').to_string();
    (user, password, stream_id)
}

async fn stream_shoutcast(
    params: &StreamParams,
    audio: &broadcast::Sender<AudioFrame>,
    events: &mpsc::UnboundedSender<EngineEvent>,
    token: &CancellationToken,
) -> Result<()> {
    let server = expanded_server(&params.server);
    let port = server.port.saturating_add(1);
    let address = format!("{}:{port}", server.address);
    let mut stream = timeout(Duration::from_secs(10), TcpStream::connect(&address))
        .await
        .context("connection timed out")?
        .context("connect to Shoutcast server")?;
    let host = if server.port == 80 {
        server.address.clone()
    } else {
        format!("{}:{}", server.address, server.port)
    };
    let password_line = if server.password.is_empty() {
        server.username.clone()
    } else {
        server.password.clone()
    };
    let mut handshake = String::new();
    handshake.push_str(&format!("{password_line}\r\n"));
    handshake.push_str(&format!("Host: {host}\r\n"));
    handshake.push_str(concat!(
        "User-Agent: BUTTno/",
        env!("CARGO_PKG_VERSION"),
        "\r\n"
    ));
    handshake.push_str(&format!("icy-name: {}\r\n", server.station_name));
    handshake.push_str(&format!("icy-genre: {}\r\n", server.genre));
    handshake.push_str(&format!("icy-url: {}\r\n", server.url));
    handshake.push_str(&format!(
        "icy-pub: {}\r\n",
        if server.public { 1 } else { 0 }
    ));
    handshake.push_str(&format!("icy-br: {}\r\n", params.encoder.bitrate_kbps));
    handshake.push_str(&format!(
        "content-type: {}\r\n\r\n",
        params.encoder.codec.content_type()
    ));
    stream
        .write_all(handshake.as_bytes())
        .await
        .context("send Shoutcast handshake")?;
    stream.flush().await.context("flush handshake")?;
    let mut response = [0_u8; 512];
    let read = timeout(Duration::from_secs(8), stream.read(&mut response))
        .await
        .context("waiting for Shoutcast response timed out")?
        .context("read Shoutcast response")?;
    let response_text = String::from_utf8_lossy(&response[..read]).to_string();
    let accepted = response_text.starts_with("OK")
        || response_text.contains("200 OK")
        || response_text.starts_with("HTTP/1.0 200")
        || response_text.starts_with("HTTP/1.1 200");
    if !accepted {
        if response_text.to_ascii_lowercase().contains("password") {
            bail!("Shoutcast: invalid password ({})", response_text.trim());
        }
        bail!("Shoutcast rejected connection: {}", response_text.trim());
    }
    let _ = events.send(EngineEvent::StationConnected {
        id: params.station.id,
        message: format!("Connected to {}", params.server.name),
    });
    let mut encoder = build_encoder_for(params)?;
    if params.settings.play_intro && !params.settings.intro_file.as_os_str().is_empty() {
        let intro = append_audio_file_blocking(
            &mut encoder,
            &params.settings.intro_file,
            params.engine_rate,
        )
        .context("encode intro file")?;
        if !intro.is_empty() {
            stream.write_all(&intro).await.context("send intro")?;
        }
    }
    let mut receiver = audio.subscribe();
    loop {
        tokio::select! {
            _ = token.cancelled() => {
                if params.settings.play_outro && !params.settings.outro_file.as_os_str().is_empty()
                    && let Ok(extra) = append_audio_file_blocking(&mut encoder, &params.settings.outro_file, params.engine_rate)
                        && !extra.is_empty() {
                            let _ = stream.write_all(&extra).await;
                        }
                if let Ok(final_bytes) = encoder.finish()
                    && !final_bytes.is_empty() {
                        let _ = stream.write_all(&final_bytes).await;
                    }
                let _ = stream.flush().await;
                let _ = stream.shutdown().await;
                return Ok(());
            }
            message = receiver.recv() => {
                match message {
                    Ok(frame) => {
                        let bytes = encoder.encode(&frame.pcm).context("encode stream frame")?;
                        if !bytes.is_empty() {
                            stream.write_all(&bytes).await.context("write stream data")?;
                            stream.flush().await.context("flush stream data")?;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        }
    }
    if let Ok(final_bytes) = encoder.finish() {
        let _ = stream.write_all(&final_bytes).await;
        let _ = stream.flush().await;
    }
    let _ = stream.shutdown().await;
    Ok(())
}

async fn stream_whip(
    params: &StreamParams,
    audio: &broadcast::Sender<AudioFrame>,
    events: &mpsc::UnboundedSender<EngineEvent>,
    token: &CancellationToken,
) -> Result<()> {
    let server = params.server.clone();
    let whip_url = server.whip_url.trim().to_string();
    if whip_url.is_empty() {
        bail!("WHIP URL is required for WebRTC streaming");
    }
    let mut media_engine = MediaEngine::default();
    media_engine
        .register_default_codecs()
        .map_err(|error| anyhow!("register WebRTC codecs: {error}"))?;
    let registry = Registry::new();
    let registry = register_default_interceptors(registry, &mut media_engine)
        .map_err(|error| anyhow!("register WebRTC interceptors: {error}"))?;
    let api = APIBuilder::new()
        .with_media_engine(media_engine)
        .with_interceptor_registry(registry)
        .build();
    let ice_servers: Vec<RTCIceServer> = server
        .ice_server
        .split([',', ';', '\n'])
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .map(|url| RTCIceServer {
            urls: vec![url.to_string()],
            username: String::new(),
            credential: String::new(),
        })
        .collect();
    let configuration = RTCConfiguration {
        ice_servers,
        ..Default::default()
    };
    let peer = api
        .new_peer_connection(configuration)
        .await
        .map_err(|error| anyhow!("create WebRTC peer connection: {error}"))?;

    let opus_channels = if params.encoder.channels <= 1 { 1 } else { 2 };
    let capability = RTCRtpCodecCapability {
        mime_type: MIME_TYPE_OPUS.to_string(),
        clock_rate: 48_000,
        channels: opus_channels,
        sdp_fmtp_line: "minptime=10;useinbandfec=1".to_string(),
        rtcp_feedback: Vec::new(),
    };
    let track = Arc::new(TrackLocalStaticRTP::new(
        capability,
        "audio".to_string(),
        "buttno".to_string(),
    ));
    let track_dyn: Arc<dyn TrackLocal + Send + Sync> = track.clone();
    peer.add_track(track_dyn)
        .await
        .map_err(|error| anyhow!("add WebRTC audio track: {error}"))?;

    let (state_tx, mut state_rx) = mpsc::unbounded_channel::<RTCPeerConnectionState>();
    let state_tx = Arc::new(Mutex::new(state_tx));
    peer.on_peer_connection_state_change(Box::new(move |state| {
        let sender = state_tx.clone();
        Box::pin(async move {
            if let Ok(guard) = sender.lock() {
                let _ = guard.send(state);
            }
        })
    }));
    let (gather_tx, gather_rx) = tokio::sync::oneshot::channel::<()>();
    let gather_tx = Arc::new(Mutex::new(Some(gather_tx)));
    peer.on_ice_gathering_state_change(Box::new(move |state| {
        let sender = gather_tx.clone();
        Box::pin(async move {
            if state == RTCIceGathererState::Complete
                && let Ok(mut guard) = sender.lock()
                && let Some(sender) = guard.take()
            {
                let _ = sender.send(());
            }
        })
    }));

    let offer = peer
        .create_offer(None)
        .await
        .map_err(|error| anyhow!("create WebRTC offer: {error}"))?;
    peer.set_local_description(offer)
        .await
        .map_err(|error| anyhow!("set WebRTC local description: {error}"))?;
    let _ = timeout(Duration::from_secs(5), gather_rx).await;
    let local = peer
        .local_description()
        .await
        .context("WebRTC local description unavailable")?;

    let client = build_client(&server, &params.tls_ca_path)?;
    let mut request = client
        .post(&whip_url)
        .header("Content-Type", "application/sdp")
        .timeout(Duration::from_secs(15))
        .body(local.sdp.clone());
    if !server.bearer_token.trim().is_empty() {
        request = request.bearer_auth(server.bearer_token.trim());
    }
    let response = request.send().await.context("connect to WHIP endpoint")?;
    let status = response.status();
    let location = response
        .headers()
        .get("location")
        .and_then(|value| value.to_str().ok())
        .map(|value| value.to_string());
    let location_url = location.and_then(|location| {
        reqwest::Url::parse(&whip_url)
            .ok()
            .and_then(|base| base.join(&location).ok())
            .map(|url| url.to_string())
    });
    if !status.is_success() {
        let text = response.text().await.unwrap_or_default();
        let _ = peer.close().await;
        bail!("WHIP server returned {status}: {text}");
    }
    let answer_sdp = response.text().await.context("read WHIP answer")?;
    let answer = RTCSessionDescription::answer(answer_sdp)
        .map_err(|error| anyhow!("parse WHIP answer: {error}"))?;
    peer.set_remote_description(answer)
        .await
        .map_err(|error| anyhow!("set WebRTC remote description: {error}"))?;

    let connection_result: Result<()> = tokio::select! {
        _ = token.cancelled() => {
            let _ = peer.close().await;
            delete_whip_resource(&client, location_url.as_deref(), &server).await;
            return Ok(());
        }
        result = async {
            loop {
                match state_rx.recv().await {
                    Some(RTCPeerConnectionState::Connected) => break Ok(()),
                    Some(RTCPeerConnectionState::Failed) | Some(RTCPeerConnectionState::Closed) | Some(RTCPeerConnectionState::Disconnected) => {
                        break Err(anyhow!("WebRTC connection failed"));
                    }
                    Some(_) => continue,
                    None => break Err(anyhow!("WebRTC state channel closed")),
                }
            }
        } => result,
        _ = sleep(Duration::from_secs(20)) => Err(anyhow!("WebRTC connection timed out")),
    };
    if let Err(error) = connection_result {
        let _ = peer.close().await;
        delete_whip_resource(&client, location_url.as_deref(), &server).await;
        return Err(error);
    }
    let _ = events.send(EngineEvent::StationConnected {
        id: params.station.id,
        message: format!("Connected to {}", params.server.name),
    });

    let mut encoder = OpusRtpEncoder::new(&params.encoder, params.engine_rate)?;
    let mut receiver = audio.subscribe();
    let mut sequence: u16 = 0;
    let mut timestamp: u32 = 0;
    let stream_result: Result<()> = async {
        loop {
            tokio::select! {
                _ = token.cancelled() => {
                    if let Ok(packets) = encoder.flush() {
                        for payload in packets {
                            let packet = rtp::packet::Packet {
                                header: rtp::header::Header {
                                    version: 2,
                                    payload_type: 111,
                                    sequence_number: sequence,
                                    timestamp,
                                    ..Default::default()
                                },
                                payload: Bytes::from(payload),
                            };
                            let _ = track.write_rtp_with_extensions(&packet, &[]).await;
                            sequence = sequence.wrapping_add(1);
                            timestamp = timestamp.wrapping_add(960);
                        }
                    }
                    return Ok(());
                }
                state = state_rx.recv() => {
                    match state {
                        Some(RTCPeerConnectionState::Failed) | Some(RTCPeerConnectionState::Closed) | Some(RTCPeerConnectionState::Disconnected) => {
                            return Err(anyhow!("WebRTC connection lost"));
                        }
                        Some(_) => {}
                        None => return Ok(()),
                    }
                }
                message = receiver.recv() => {
                    match message {
                        Ok(frame) => {
                            let packets = encoder.encode(&frame.pcm).context("encode Opus RTP audio")?;
                            for payload in packets {
                                let packet = rtp::packet::Packet {
                                    header: rtp::header::Header {
                                        version: 2,
                                        payload_type: 111,
                                        sequence_number: sequence,
                                        timestamp,
                                        ..Default::default()
                                    },
                                    payload: Bytes::from(payload),
                                };
                                track.write_rtp_with_extensions(&packet, &[]).await.map_err(|error| anyhow!("send WebRTC RTP packet: {error}"))?;
                                sequence = sequence.wrapping_add(1);
                                timestamp = timestamp.wrapping_add(960);
                            }
                        }
                        Err(broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(broadcast::error::RecvError::Closed) => return Ok(()),
                    }
                }
            }
        }
    }
    .await;
    let _ = peer.close().await;
    delete_whip_resource(&client, location_url.as_deref(), &server).await;
    stream_result
}

async fn delete_whip_resource(client: &Client, location: Option<&str>, server: &ServerConfig) {
    if let Some(location) = location {
        let mut request = client.delete(location);
        if !server.bearer_token.trim().is_empty() {
            request = request.bearer_auth(server.bearer_token.trim());
        }
        let _ = request.send().await;
    }
}

fn append_audio_file_blocking(
    encoder: &mut PcmEncoder,
    path: &Path,
    engine_rate: u32,
) -> Result<Vec<u8>> {
    let file = File::open(path).with_context(|| format!("open {}", path.display()))?;
    let decoder = rodio::Decoder::new(BufReader::new(file))
        .map_err(|error| anyhow!("decode {}: {error}", path.display()))?;
    let uniform = rodio::source::UniformSourceIterator::new(
        decoder,
        NonZero::new(2_u16).context("stereo")?,
        NonZero::new(engine_rate).context("sample rate")?,
    );
    let mut output = Vec::new();
    let mut chunk = Vec::new();
    for sample in uniform {
        let value = (sample * 32_767.0).clamp(-32_768.0, 32_767.0) as i16;
        chunk.push(value);
        if chunk.len() >= 4096 {
            output.extend_from_slice(&encoder.encode(&chunk)?);
            chunk.clear();
        }
    }
    if !chunk.is_empty() {
        if chunk.len() % 2 == 1 {
            chunk.push(0);
        }
        output.extend_from_slice(&encoder.encode(&chunk)?);
    }
    Ok(output)
}

pub async fn update_metadata(server: &ServerConfig, song: &str, ca_path: &str) -> Result<()> {
    let client = build_client(server, ca_path)?;
    let scheme = if server.encryption { "https" } else { "http" };
    if server.server_type == ServerType::Shoutcast {
        let (_, password, stream_id) = parse_shoutcast_credentials(server);
        let mut url = reqwest::Url::parse(&format!(
            "{scheme}://{}:{}/admin.cgi",
            server.address, server.port
        ))
        .context("parse metadata URL")?;
        {
            let mut query = url.query_pairs_mut();
            query.append_pair("pass", &password);
            query.append_pair("mode", "updinfo");
            query.append_pair("song", song);
            query.append_pair("url", "");
            if let Some(id) = stream_id {
                query.append_pair("sid", &id.to_string());
            }
        }
        let (user, password, _) = parse_shoutcast_credentials(server);
        let response = client
            .get(url)
            .basic_auth(&user, Some(&password))
            .header("User-Agent", "ShoutcastDSP (Mozilla Compatible)")
            .timeout(Duration::from_secs(15))
            .send()
            .await
            .context("update Shoutcast metadata")?;
        if !response.status().is_success() {
            bail!("metadata update returned {}", response.status());
        }
        return Ok(());
    }
    let mount = format!("/{}", server.mountpoint.trim_matches('/'));
    let mut url = reqwest::Url::parse(&format!(
        "{scheme}://{}:{}/admin/metadata",
        server.address, server.port
    ))
    .context("parse metadata URL")?;
    url.query_pairs_mut()
        .append_pair("mount", &mount)
        .append_pair("mode", "updinfo")
        .append_pair("song", song)
        .append_pair("charset", "UTF-8");
    let response = client
        .get(url)
        .basic_auth(&server.username, Some(&server.password))
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .context("update stream metadata")?;
    if !response.status().is_success() {
        bail!("metadata update returned {}", response.status());
    }
    Ok(())
}

pub fn parse_shoutcast_7html(text: &str) -> Option<u32> {
    let mut stripped = String::new();
    let mut in_tag = false;
    for character in text.chars() {
        match character {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                stripped.push(' ');
            }
            _ if !in_tag => stripped.push(character),
            _ => {}
        }
    }
    let parts: Vec<&str> = stripped
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect();
    if parts.len() >= 4
        && let Some(last) = parts.last()
    {
        let value = last.trim_matches(|character: char| !character.is_ascii_digit());
        if let Ok(listeners) = value.parse::<u32>() {
            return Some(listeners);
        }
    }
    stripped
        .split(|character: char| !character.is_ascii_digit())
        .rfind(|part| !part.is_empty())
        .and_then(|part| part.parse::<u32>().ok())
}

pub async fn fetch_listeners(server: &ServerConfig, ca_path: &str) -> Result<u32> {
    let client = build_client(server, ca_path)?;
    let scheme = if server.encryption { "https" } else { "http" };
    let base = format!("{scheme}://{}:{}", server.address, server.port);
    let url = if !server.listeners_url.trim().is_empty() {
        let custom = server.listeners_url.trim();
        if custom.starts_with("http://") || custom.starts_with("https://") {
            custom.to_string()
        } else if custom.starts_with('/') {
            format!("{base}{custom}")
        } else {
            format!("{base}/{custom}")
        }
    } else if server.server_type == ServerType::Shoutcast {
        format!("{base}/7.html")
    } else {
        format!("{base}/status-json.xsl")
    };
    let response = client
        .get(&url)
        .basic_auth(&server.username, Some(&server.password))
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .context("fetch listener statistics")?;
    if !response.status().is_success() {
        bail!("listener endpoint returned {}", response.status());
    }
    let text = response.text().await.context("read listener statistics")?;
    if (server.server_type == ServerType::Shoutcast || text.trim_start().starts_with('<'))
        && let Some(listeners) = parse_shoutcast_7html(&text)
    {
        return Ok(listeners);
    }
    let value: serde_json::Value =
        serde_json::from_str(&text).context("parse Icecast statistics JSON")?;
    let mount = server
        .listeners_mountpoint
        .trim()
        .trim_start_matches('/')
        .to_string();
    if let Some(sources) = value.pointer("/icestats/source") {
        let list = if let Some(array) = sources.as_array() {
            array.clone()
        } else {
            vec![sources.clone()]
        };
        let mut fallback = None;
        for source in list {
            let listeners = source
                .get("listeners")
                .or_else(|| source.get("listener_count"))
                .and_then(|value| value.as_u64())
                .unwrap_or(0) as u32;
            if fallback.is_none() {
                fallback = Some(listeners);
            }
            if !mount.is_empty() {
                let listenurl = source
                    .get("listenurl")
                    .and_then(|value| value.as_str())
                    .unwrap_or("");
                if listenurl.trim_end_matches('/').ends_with(&mount) {
                    return Ok(listeners);
                }
            }
        }
        if let Some(listeners) = fallback {
            return Ok(listeners);
        }
    }
    if let Some(listeners) = value
        .pointer("/icestats/listeners")
        .and_then(|value| value.as_u64())
    {
        return Ok(listeners as u32);
    }
    Ok(0)
}

pub async fn test_connection(server: &ServerConfig) -> Result<()> {
    let address = if server.server_type == ServerType::WebRtc {
        let url = reqwest::Url::parse(server.whip_url.trim()).context("parse WHIP URL")?;
        let host = url.host_str().context("WHIP URL has no host")?;
        let port = url
            .port_or_known_default()
            .context("WHIP URL has no port")?;
        format!("{host}:{port}")
    } else {
        format!("{}:{}", server.address, server.port)
    };
    let mut stream = timeout(Duration::from_secs(5), TcpStream::connect(&address))
        .await
        .context("connection timed out")?
        .context("connect to server")?;
    let _ = stream.shutdown().await;
    Ok(())
}

pub async fn fetch_song_from_url(url: &str) -> Result<String> {
    let client = Client::builder()
        .timeout(Duration::from_secs(8))
        .build()
        .context("create HTTP client")?;
    let text = client
        .get(url)
        .send()
        .await
        .context("fetch song URL")?
        .text()
        .await
        .context("read song URL response")?;
    for line in text.lines() {
        let line = line.trim();
        if !line.is_empty() {
            return Ok(line.to_string());
        }
    }
    bail!("song URL returned no text")
}

pub fn fetch_song_from_file(path: &Path, read_last_line: bool) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    if lines.is_empty() {
        return None;
    }
    if read_last_line {
        lines.last().map(|line| line.to_string())
    } else {
        Some(lines[0].to_string())
    }
}

pub fn file_modified(path: &Path) -> Option<std::time::SystemTime> {
    fs::metadata(path).ok()?.modified().ok()
}

pub async fn fetch_song_from_player(player: &str) -> Result<String> {
    if !cfg!(target_os = "macos") {
        bail!("player metadata is only supported on macOS");
    }
    let script = match player.to_ascii_lowercase().as_str() {
        "spotify" => {
            "tell application \"Spotify\" to if it is running then return (get artist of current track) & \" - \" & (get name of current track)"
        }
        "vox" => {
            "tell application \"Vox\" to if it is running then return (get artist of current track) & \" - \" & (get track name of current track)"
        }
        _ => {
            "tell application \"Music\" to if it is running then return (get artist of current track) & \" - \" & (get name of current track)"
        }
    };
    let output = tokio::process::Command::new("osascript")
        .arg("-e")
        .arg(script)
        .output()
        .await
        .context("run osascript")?;
    if !output.status.success() {
        bail!("{}", String::from_utf8_lossy(&output.stderr).trim());
    }
    let song = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if song.is_empty() || song.eq_ignore_ascii_case("missing value") {
        bail!("no current track");
    }
    Ok(song)
}

pub struct RecordingHandle {
    pub token: CancellationToken,
    pub split: Arc<Notify>,
}

pub fn spawn_recording(
    runtime: Handle,
    settings: RecordingSettings,
    encoder: Option<EncoderConfig>,
    server_name: String,
    audio: broadcast::Sender<AudioFrame>,
    engine_rate: u32,
    events: mpsc::UnboundedSender<EngineEvent>,
) -> RecordingHandle {
    let token = CancellationToken::new();
    let split = Arc::new(Notify::new());
    let task_token = token.clone();
    let task_split = split.clone();
    let sender = audio;
    runtime.spawn(async move {
        let result = record(
            settings,
            encoder,
            server_name,
            sender,
            engine_rate,
            task_token,
            task_split,
            events.clone(),
        )
        .await;
        if let Err(error) = result {
            let _ = events.send(EngineEvent::Status {
                message: format!("Recording failed: {error:#}"),
                error: true,
            });
        }
    });
    RecordingHandle { token, split }
}

#[allow(clippy::too_many_arguments)]
async fn record(
    settings: RecordingSettings,
    encoder_config: Option<EncoderConfig>,
    server_name: String,
    audio: broadcast::Sender<AudioFrame>,
    engine_rate: u32,
    token: CancellationToken,
    split_notify: Arc<Notify>,
    events: mpsc::UnboundedSender<EngineEvent>,
) -> Result<()> {
    let setup = (|| -> Result<(EncoderConfig, bool, Option<u32>, u32, RecordingSession)> {
        fs::create_dir_all(&settings.folder).context("create recordings folder")?;
        if settings.auto_delete {
            let _ = cleanup_old_recordings(
                &settings.folder,
                &settings.filename_pattern,
                settings.delete_older_days,
            );
        }
        let encoder_config = encoder_config.unwrap_or_else(|| EncoderConfig {
            codec: Codec::Wav,
            sample_rate: engine_rate,
            ..EncoderConfig::default()
        });
        let split_enabled = settings.split_minutes > 0;
        let base_index = if settings.filename_pattern.contains("%i") {
            if settings.overwrite {
                Some(0)
            } else {
                Some(next_free_index(&settings, &server_name, Local::now())?)
            }
        } else {
            None
        };
        let split_no = if split_enabled { 1_u32 } else { 0_u32 };
        let session = open_recording(
            &settings,
            &encoder_config,
            &server_name,
            base_index,
            split_enabled.then_some(split_no),
            Local::now(),
            engine_rate,
            None,
        )?;
        Ok((encoder_config, split_enabled, base_index, split_no, session))
    })();
    let (encoder_config, split_enabled, base_index, mut split_no, mut session) = match setup {
        Ok(values) => values,
        Err(error) => {
            let _ = events.send(EngineEvent::RecordingStopped {
                path: PathBuf::new(),
                error: Some(error.to_string()),
            });
            return Err(error);
        }
    };
    let mut receiver = audio.subscribe();
    let _ = events.send(EngineEvent::RecordingStarted {
        path: session.path.clone(),
    });
    let mut next_split = if split_enabled {
        Some(next_split_instant(&settings, Local::now()))
    } else {
        None
    };
    let mut session_error: Option<String> = None;
    loop {
        let split_sleep = async {
            match next_split {
                Some(at) => tokio::time::sleep_until(at).await,
                None => std::future::pending::<()>().await,
            }
        };
        tokio::select! {
            _ = token.cancelled() => break,
            _ = split_notify.notified() => {
                if let Err(error) = finish_recording_session(&mut session, &encoder_config) {
                    session_error = Some(format!("finish recording: {error:#}"));
                    break;
                }
                if encoder_config.codec == Codec::Wav
                    && let Err(error) = patch_wav_file(&session.path)
                {
                    session_error = Some(format!("finalize WAV: {error:#}"));
                    break;
                }
                split_no = split_no.saturating_add(1);
                let previous_path = session.path.clone();
                match open_recording(
                    &settings,
                    &encoder_config,
                    &server_name,
                    base_index,
                    split_enabled.then_some(split_no),
                    Local::now(),
                    engine_rate,
                    Some(&previous_path),
                ) {
                    Ok(next) => {
                        session = next;
                        let _ = events.send(EngineEvent::RecordingSplit {
                            path: session.path.clone(),
                        });
                        if split_enabled {
                            next_split = Some(next_split_instant(&settings, Local::now()));
                        }
                    }
                    Err(error) => {
                        session_error = Some(format!("start next recording file: {error:#}"));
                        break;
                    }
                }
            }
            _ = split_sleep => {
                if let Err(error) = finish_recording_session(&mut session, &encoder_config) {
                    session_error = Some(format!("finish recording: {error:#}"));
                    break;
                }
                if encoder_config.codec == Codec::Wav
                    && let Err(error) = patch_wav_file(&session.path)
                {
                    session_error = Some(format!("finalize WAV: {error:#}"));
                    break;
                }
                split_no = split_no.saturating_add(1);
                let previous_path = session.path.clone();
                match open_recording(
                    &settings,
                    &encoder_config,
                    &server_name,
                    base_index,
                    split_enabled.then_some(split_no),
                    Local::now(),
                    engine_rate,
                    Some(&previous_path),
                ) {
                    Ok(next) => {
                        session = next;
                        let _ = events.send(EngineEvent::RecordingSplit {
                            path: session.path.clone(),
                        });
                        next_split = Some(next_split_instant(&settings, Local::now()));
                    }
                    Err(error) => {
                        session_error = Some(format!("start next recording file: {error:#}"));
                        break;
                    }
                }
            }
            message = receiver.recv() => {
                match message {
                    Ok(frame) => {
                        let encoded = session.encoder.encode(&frame.pcm);
                        match encoded {
                            Ok(bytes) => {
                                if !bytes.is_empty()
                                    && let Err(error) = session.file.write_all(&bytes)
                                {
                                    session_error = Some(format!("write recording: {error}"));
                                    break;
                                }
                            }
                            Err(error) => {
                                session_error = Some(format!("encode recording: {error:#}"));
                                break;
                            }
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        }
    }
    let finish_result = finish_recording_session(&mut session, &encoder_config);
    let path = session.path.clone();
    if encoder_config.codec == Codec::Wav {
        let _ = patch_wav_file(&path);
    }
    let finish_error = finish_result.err().map(|error| error.to_string());
    let error = session_error.or(finish_error);
    let _ = events.send(EngineEvent::RecordingStopped {
        path,
        error: error.clone(),
    });
    match error {
        Some(message) => Err(anyhow!(message)),
        None => Ok(()),
    }
}

struct RecordingSession {
    file: File,
    path: PathBuf,
    encoder: PcmEncoder,
}

fn finish_recording_session(
    session: &mut RecordingSession,
    _encoder_config: &EncoderConfig,
) -> Result<()> {
    let bytes = session.encoder.finish()?;
    if !bytes.is_empty() {
        session.file.write_all(&bytes)?;
    }
    session.file.flush()?;
    session.file.sync_all().ok();
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn open_recording(
    settings: &RecordingSettings,
    encoder_config: &EncoderConfig,
    server_name: &str,
    base_index: Option<u32>,
    split_no: Option<u32>,
    now: DateTime<Local>,
    engine_rate: u32,
    previous: Option<&Path>,
) -> Result<RecordingSession> {
    let mut index = base_index;
    let mut path = recording_path(settings, server_name, now, index, split_no);
    if settings.overwrite {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
    } else {
        let mut attempts = 0;
        while path.exists() && attempts < 10_000 {
            attempts += 1;
            if settings.filename_pattern.contains("%i") {
                index = Some(index.unwrap_or(0) + 1);
                path = recording_path(settings, server_name, now, index, split_no);
            } else if let Some(current) = current_split_number(settings, split_no) {
                let base = recording_path(settings, server_name, now, index, None);
                let name = base
                    .file_name()
                    .and_then(|value| value.to_str())
                    .unwrap_or("recording");
                path = base.with_file_name(with_split_suffix(name, current + attempts));
            } else {
                let base = recording_path(settings, server_name, now, index, None);
                let name = base
                    .file_name()
                    .and_then(|value| value.to_str())
                    .unwrap_or("recording");
                path = base.with_file_name(with_collision_suffix(name, attempts));
            }
        }
    }
    let _ = previous;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).context("create recording directory")?;
    }
    let file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&path)
        .with_context(|| format!("create recording {}", path.display()))?;
    let encoder =
        PcmEncoder::new(encoder_config, engine_rate).context("initialize recording encoder")?;
    Ok(RecordingSession {
        file,
        path,
        encoder,
    })
}

fn current_split_number(settings: &RecordingSettings, split_no: Option<u32>) -> Option<u32> {
    if settings.split_minutes > 0 {
        Some(split_no.unwrap_or(1))
    } else {
        None
    }
}

fn recording_path(
    settings: &RecordingSettings,
    server_name: &str,
    now: DateTime<Local>,
    index: Option<u32>,
    split_no: Option<u32>,
) -> PathBuf {
    let safe_server: String = server_name
        .chars()
        .map(|character| {
            if matches!(character, '/' | '\\' | '\0' | ':') {
                '_'
            } else {
                character
            }
        })
        .collect::<String>()
        .replace("..", "_");
    let mut name = expand_filename(&settings.filename_pattern, &safe_server, now, index, None);
    if let Some(split) = split_no {
        name = with_split_suffix(&name, split);
    }
    let safe_name = Path::new(&name)
        .file_name()
        .and_then(|value| value.to_str())
        .filter(|value| !value.is_empty() && *value != "." && *value != "..")
        .unwrap_or("recording");
    settings.folder.join(safe_name)
}

fn with_split_suffix(filename: &str, split: u32) -> String {
    append_suffix_before_extension(filename, &format!("-{split}"))
}

fn with_collision_suffix(filename: &str, attempt: u32) -> String {
    append_suffix_before_extension(filename, &format!("_{attempt}"))
}

fn append_suffix_before_extension(filename: &str, suffix: &str) -> String {
    let path = Path::new(filename);
    let stem = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or(filename);
    let extension = path.extension().and_then(|value| value.to_str());
    match extension {
        Some(ext) => format!("{stem}{suffix}.{ext}"),
        None => format!("{stem}{suffix}"),
    }
}

fn next_free_index(
    settings: &RecordingSettings,
    server_name: &str,
    now: DateTime<Local>,
) -> Result<u32> {
    for index in 0..100_000_u32 {
        let path = recording_path(
            settings,
            server_name,
            now,
            Some(index),
            (settings.split_minutes > 0).then_some(1),
        );
        if !path.exists() {
            return Ok(index);
        }
    }
    bail!("could not find free recording filename index");
}

fn next_split_instant(settings: &RecordingSettings, now: DateTime<Local>) -> tokio::time::Instant {
    let minutes = settings.split_minutes.max(1) as i64;
    let target = if settings.sync_split_to_hour {
        let hour_start = now
            .date_naive()
            .and_hms_opt(now.hour(), 0, 0)
            .and_then(|naive| Local.from_local_datetime(&naive).single())
            .unwrap_or(now);
        let elapsed_minutes = ((now - hour_start).num_seconds() / 60).max(0);
        let next_minutes = ((elapsed_minutes / minutes) + 1) * minutes;
        if next_minutes >= 60 {
            hour_start + ChronoDuration::hours(1)
        } else {
            hour_start + ChronoDuration::minutes(next_minutes)
        }
    } else {
        now + ChronoDuration::minutes(minutes)
    };
    let duration = (target - now).to_std().unwrap_or(Duration::from_secs(60));
    tokio::time::Instant::now() + duration
}

pub fn expand_template(template: &str, server_name: &str, now: DateTime<Local>) -> String {
    expand_filename(template, server_name, now, None, None)
}

pub fn expand_filename(
    pattern: &str,
    server_name: &str,
    now: DateTime<Local>,
    index: Option<u32>,
    split_no: Option<u32>,
) -> String {
    let mut output = String::new();
    let mut chars = pattern.chars().peekable();
    while let Some(character) = chars.next() {
        if character != '%' {
            output.push(character);
            continue;
        }
        match chars.next() {
            Some('%') => output.push('%'),
            Some('N') => output.push_str(server_name),
            Some('i') => match index {
                Some(value) => output.push_str(&value.to_string()),
                None => output.push_str("%i"),
            },
            Some(spec) => {
                let token = format!("%{spec}");
                output.push_str(&now.format(&token).to_string());
            }
            None => output.push('%'),
        }
    }
    match split_no {
        Some(split) => with_split_suffix(&output, split),
        None => output,
    }
}

fn cleanup_old_recordings(folder: &Path, pattern: &str, days: u32) -> Result<usize> {
    let prefix = pattern.split('%').next().unwrap_or(pattern).trim();
    let cutoff = std::time::SystemTime::now()
        .checked_sub(Duration::from_secs(u64::from(days.max(1)) * 86_400))
        .unwrap_or(std::time::UNIX_EPOCH);
    let mut removed = 0;
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_file() {
            continue;
        }
        let path = entry.path();
        let name = path
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("");
        if !prefix.is_empty() && !name.starts_with(prefix) {
            continue;
        }
        let extension = path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !["mp3", "aac", "ogg", "opus", "flac", "wav"].contains(&extension.as_str()) {
            continue;
        }
        if let Ok(metadata) = entry.metadata()
            && let Ok(modified) = metadata.modified()
            && modified < cutoff
            && fs::remove_file(&path).is_ok()
        {
            removed += 1;
        }
    }
    Ok(removed)
}

pub fn db_to_gain(db: f32) -> f32 {
    10.0_f32.powf(db / 20.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filename_expands_server_and_date_variables() {
        let now = Local
            .with_ymd_and_hms(2026, 3, 8, 9, 5, 7)
            .single()
            .unwrap();
        let expanded = expand_filename("rec_%N_%Y%m%d_%H%M%S_%i", "icecast", now, Some(4), None);
        assert_eq!(expanded, "rec_icecast_20260308_090507_4");
    }

    #[test]
    fn filename_split_suffix_before_extension() {
        let now = Local
            .with_ymd_and_hms(2026, 3, 8, 9, 5, 7)
            .single()
            .unwrap();
        let expanded = expand_filename("rec_%Y_%i.mp3", "srv", now, Some(0), Some(2));
        assert_eq!(expanded, "rec_2026_0-2.mp3");
    }

    #[test]
    fn shoutcast_credentials_parse_user_password_and_id() {
        let server = ServerConfig {
            password: "MyUser:MyPassword:#3".into(),
            ..ServerConfig::default()
        };
        let (user, password, id) = parse_shoutcast_credentials(&server);
        assert_eq!(user, "MyUser");
        assert_eq!(password, "MyPassword");
        assert_eq!(id, Some(3));
    }

    #[test]
    fn whipexpand_template_replaces_date() {
        let now = Local
            .with_ymd_and_hms(2026, 12, 29, 4, 5, 6)
            .single()
            .unwrap();
        assert_eq!(
            expand_template("Show %Y-%m-%d %H:%M", "icecast", now),
            "Show 2026-12-29 04:05"
        );
    }

    #[test]
    fn icy_metadata_wraps_at_interval() {
        let song = Arc::new(RwLock::new("Artist - Song".to_string()));
        let mut inline = IcyInline::new(song);
        inline.metaint = 4;
        let wrapped = inline.wrap(&[1, 2, 3, 4, 5]);
        assert_eq!(&wrapped[..4], &[1, 2, 3, 4]);
        let blocks = wrapped[4] as usize;
        assert!(blocks >= 1);
        assert_eq!(wrapped.len(), 5 + 1 + blocks * 16);
    }

    #[test]
    fn icy_metadata_escapes_quotes() {
        let song = Arc::new(RwLock::new("A'B".to_string()));
        let mut inline = IcyInline::new(song);
        inline.metaint = 1;
        let wrapped = inline.wrap(&[1]);
        let payload = String::from_utf8_lossy(&wrapped[2..]);
        assert!(payload.contains("StreamTitle='A\\'B';"));
    }

    #[tokio::test]
    async fn icecast_stream_sends_encoded_audio() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mock icecast");
        let port = listener.local_addr().expect("local addr").port();
        let mock = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.expect("accept");
            let mut buffer = vec![0_u8; 8192];
            let mut request = Vec::new();
            loop {
                let read = socket.read(&mut buffer).await.expect("read headers");
                if read == 0 {
                    break;
                }
                request.extend_from_slice(&buffer[..read]);
                if request.windows(4).any(|window| window == b"\r\n\r\n") {
                    break;
                }
            }
            let header_end = request
                .windows(4)
                .position(|window| window == b"\r\n\r\n")
                .expect("header terminator")
                + 4;
            let header_text = String::from_utf8_lossy(&request[..header_end]).to_string();
            assert!(header_text.contains("PUT /stream"));
            assert!(
                header_text
                    .to_ascii_lowercase()
                    .contains("authorization: basic")
            );
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: audio/mpeg\r\n\r\n")
                .await
                .expect("write response");
            let mut body = request[header_end..].to_vec();
            while body.len() < 2048 {
                match timeout(Duration::from_secs(3), socket.read(&mut buffer)).await {
                    Ok(Ok(0)) | Err(_) => break,
                    Ok(Ok(read)) => body.extend_from_slice(&buffer[..read]),
                    Ok(Err(_)) => break,
                }
            }
            body.len()
        });
        let (audio_tx, _) = broadcast::channel(16);
        let (event_tx, mut event_rx) = mpsc::unbounded_channel();
        let params = StreamParams {
            station: Station {
                id: 1,
                name: "test".into(),
                server_id: 1,
                encoder_id: 1,
                enabled: true,
            },
            server: ServerConfig {
                id: 1,
                name: "mock".into(),
                server_type: ServerType::Icecast,
                address: "127.0.0.1".into(),
                port,
                username: "source".into(),
                password: "secret".into(),
                mountpoint: "stream".into(),
                ..ServerConfig::default()
            },
            encoder: EncoderConfig {
                codec: Codec::Mp3,
                bitrate_kbps: 128,
                sample_rate: 48_000,
                channels: 2,
                encoding_mode: "CBR".into(),
                ..EncoderConfig::default()
            },
            settings: StreamSettings {
                reconnect_mode: "Never".into(),
                ..StreamSettings::default()
            },
            engine_rate: 48_000,
            tls_ca_path: String::new(),
            now_playing: Arc::new(RwLock::new(String::new())),
        };
        let handle = spawn_stream(Handle::current(), params, audio_tx.clone(), event_tx);
        let pcm = vec![1200_i16; 4800 * 2];
        let _ = audio_tx.send(AudioFrame { pcm });
        let connected = timeout(Duration::from_secs(3), async {
            loop {
                match event_rx.recv().await {
                    Some(EngineEvent::StationConnected { .. }) => return true,
                    Some(_) => continue,
                    None => return false,
                }
            }
        })
        .await;
        assert!(connected.expect("connected timeout"));
        let _ = audio_tx.send(AudioFrame {
            pcm: vec![1200_i16; 4800 * 2],
        });
        let body_len = timeout(Duration::from_secs(4), mock)
            .await
            .expect("mock timeout")
            .expect("mock join");
        assert!(body_len > 100, "body_len={body_len}");
        handle.token.cancel();
    }

    #[tokio::test]
    async fn recording_writes_wav_and_splits_files() {
        let folder = std::env::temp_dir().join(format!(
            "buttno-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&folder).expect("create temp dir");
        let (audio_tx, _) = broadcast::channel(16);
        let (event_tx, mut event_rx) = mpsc::unbounded_channel();
        let settings = RecordingSettings {
            encoder_id: 1,
            folder: folder.clone(),
            filename_pattern: "rec_%i.wav".into(),
            split_minutes: 60,
            overwrite: false,
            auto_delete: false,
            ..RecordingSettings::default()
        };
        let encoder = EncoderConfig {
            codec: Codec::Wav,
            sample_rate: 48_000,
            channels: 2,
            ..EncoderConfig::default()
        };
        let handle = spawn_recording(
            Handle::current(),
            settings,
            Some(encoder),
            "mock".into(),
            audio_tx.clone(),
            48_000,
            event_tx,
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
        audio_tx
            .send(AudioFrame {
                pcm: vec![500_i16; 4800 * 2],
            })
            .expect("send first audio");
        let started = timeout(Duration::from_secs(2), async {
            loop {
                if let Some(EngineEvent::RecordingStarted { path }) = event_rx.recv().await {
                    return path;
                }
            }
        })
        .await
        .expect("recording start timeout");
        assert!(started.to_string_lossy().contains("rec_0-1.wav"));
        tokio::time::sleep(Duration::from_millis(80)).await;
        handle.split.notify_one();
        let split_path = timeout(Duration::from_secs(2), async {
            loop {
                if let Some(EngineEvent::RecordingSplit { path }) = event_rx.recv().await {
                    return path;
                }
            }
        })
        .await
        .expect("recording split timeout");
        assert!(split_path.to_string_lossy().contains("rec_0-2.wav"));
        audio_tx
            .send(AudioFrame {
                pcm: vec![500_i16; 4800 * 2],
            })
            .expect("send second audio");
        tokio::time::sleep(Duration::from_millis(100)).await;
        handle.token.cancel();
        let stopped = timeout(Duration::from_secs(2), async {
            loop {
                if let Some(EngineEvent::RecordingStopped { path, error }) = event_rx.recv().await {
                    assert!(error.is_none(), "recording error: {error:?}");
                    return path;
                }
            }
        })
        .await
        .expect("recording stop timeout");
        assert!(stopped.exists());
        assert!(started.exists());
        for path in [&started, &split_path] {
            let bytes = fs::read(path).expect("read wav");
            assert_eq!(&bytes[..4], b"RIFF");
            assert_eq!(&bytes[8..12], b"WAVE");
            assert!(bytes.len() > 44);
        }
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn liquidsoap_mount_error_is_explained() {
        let body = r#"<?xml version="1.0"?><html><head><title>Liquidsoap source harbor</title></head><body><p>This mountpoint isn't available.</p></body></html>"#;
        let message = http_error_summary(StatusCode::NOT_FOUND, body, "stream");
        assert!(message.contains("mountpoint '/stream' is not available"));
        assert!(message.contains("input.harbor"));
        assert!(!message.contains("<html"));
        let generic = http_error_summary(
            StatusCode::NOT_FOUND,
            "<html><body>Not here</body></html>",
            "stream",
        );
        assert!(generic.contains("404"));
        assert!(generic.contains("Not here"));
        assert!(!generic.contains("<body"));
    }

    #[test]
    fn recording_path_stays_inside_folder() {
        let settings = RecordingSettings {
            folder: PathBuf::from("/tmp/recordings"),
            filename_pattern: "%N_%i.wav".into(),
            split_minutes: 0,
            ..RecordingSettings::default()
        };
        let now = Local
            .with_ymd_and_hms(2026, 3, 8, 9, 5, 7)
            .single()
            .unwrap();
        let path = recording_path(&settings, "../../etc/passwd", now, Some(0), None);
        assert_eq!(path.parent(), Some(Path::new("/tmp/recordings")));
        assert!(path.file_name().is_some());
        assert!(!path.to_string_lossy().contains(".."));
    }

    #[test]
    fn song_file_first_and_last_line() {
        let path = std::env::temp_dir().join(format!("buttno-song-{}.txt", std::process::id()));
        fs::write(&path, "First Song\nSecond Song\n").expect("write song file");
        assert_eq!(
            fetch_song_from_file(&path, false).as_deref(),
            Some("First Song")
        );
        assert_eq!(
            fetch_song_from_file(&path, true).as_deref(),
            Some("Second Song")
        );
        let _ = fs::remove_file(path);
    }

    #[test]
    fn shoutcast_7html_extracts_listeners() {
        let body =
            "<HTML><HEAD><TITLE>Shoutcast Status</TITLE></HEAD><BODY>123,1,456,0,2,7</BODY></HTML>";
        assert_eq!(parse_shoutcast_7html(body), Some(7));
    }

    #[test]
    fn listener_json_parse_fallback() {
        let json =
            r#"{"icestats":{"source":{"listeners":42,"listenurl":"http://host:8000/stream"}}}"#;
        let value: serde_json::Value = serde_json::from_str(json).unwrap();
        assert_eq!(
            value
                .pointer("/icestats/source/listeners")
                .and_then(|v| v.as_u64()),
            Some(42)
        );
    }
}
