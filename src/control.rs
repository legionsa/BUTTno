use anyhow::{Context, Result, anyhow, bail};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::path::PathBuf;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

const CMD_PACKET_SIZE: usize = 16;
const CMD_MAX_PARAM_SIZE: usize = 1000;
const STATUS_PACKET_SIZE: usize = 34;
const STATUS_PACKET_VERSION: u16 = 3;
const STATUS_EXTENDED_PACKET: u32 = 31;

const CMD_CONNECT: u32 = 1;
const CMD_DISCONNECT: u32 = 2;
const CMD_START_RECORDING: u32 = 3;
const CMD_STOP_RECORDING: u32 = 4;
const CMD_GET_STATUS: u32 = 5;
const CMD_SPLIT_RECORDING: u32 = 6;
const CMD_QUIT: u32 = 7;
const CMD_UPDATE_SONGNAME: u32 = 8;
const CMD_SET_STREAM_SIGNAL_THRESHOLD: u32 = 9;
const CMD_SET_STREAM_SILENCE_THRESHOLD: u32 = 10;
const CMD_SET_RECORD_SIGNAL_THRESHOLD: u32 = 11;
const CMD_SET_RECORD_SILENCE_THRESHOLD: u32 = 12;

#[derive(Debug)]
pub struct ControlRequest {
    pub command: String,
    pub reply: Option<oneshot::Sender<String>>,
}

pub struct ControlServer {
    pub token: CancellationToken,
    pub _task: JoinHandle<()>,
    pub local_addr: String,
}

async fn ask_app(requests: &mpsc::UnboundedSender<ControlRequest>, command: String) -> String {
    let (reply_tx, reply_rx) = oneshot::channel();
    if requests
        .send(ControlRequest {
            command,
            reply: Some(reply_tx),
        })
        .is_err()
    {
        return String::new();
    }
    tokio::time::timeout(Duration::from_secs(5), reply_rx)
        .await
        .ok()
        .and_then(|result| result.ok())
        .unwrap_or_default()
}

fn looks_like_text(data: &[u8]) -> bool {
    data.first().is_some_and(|byte| *byte == b'-') || data.contains(&b'\n')
}

pub fn start_tcp_server(
    runtime: &tokio::runtime::Handle,
    bind: &str,
    port: u16,
    requests: mpsc::UnboundedSender<ControlRequest>,
) -> Result<ControlServer> {
    let listener = TcpListener::bind((bind, port))
        .with_context(|| format!("bind control server on {bind}:{port}"))?;
    listener.set_nonblocking(true)?;
    let _guard = runtime.enter();
    let local_addr = listener
        .local_addr()
        .map(|addr| addr.to_string())
        .unwrap_or_default();
    let listener = tokio::net::TcpListener::from_std(listener)?;
    let token = CancellationToken::new();
    let task_token = token.clone();
    let task = runtime.spawn(async move {
        loop {
            tokio::select! {
                _ = task_token.cancelled() => break,
                accepted = listener.accept() => {
                    let Ok((stream, peer)) = accepted else { continue };
                    let requests = requests.clone();
                    tokio::spawn(async move {
                        let _ = handle_tcp_connection(stream, peer, requests).await;
                    });
                }
            }
        }
    });
    Ok(ControlServer {
        token,
        _task: task,
        local_addr,
    })
}

async fn handle_tcp_connection(
    mut stream: tokio::net::TcpStream,
    _peer: SocketAddr,
    requests: mpsc::UnboundedSender<ControlRequest>,
) -> Result<()> {
    let mut raw = Vec::with_capacity(128);
    let mut buffer = [0_u8; 1024];
    let first = tokio::time::timeout(Duration::from_secs(2), stream.read(&mut buffer))
        .await
        .context("control command timeout")??;
    if first == 0 {
        return Ok(());
    }
    raw.extend_from_slice(&buffer[..first]);

    if looks_like_text(&raw) {
        while !raw.contains(&b'\n') && raw.len() < 4096 {
            let read = tokio::time::timeout(Duration::from_secs(2), stream.read(&mut buffer))
                .await
                .context("control command timeout")??;
            if read == 0 {
                break;
            }
            raw.extend_from_slice(&buffer[..read]);
        }
        let command = String::from_utf8_lossy(&raw).trim().to_string();
        if command.is_empty() {
            return Ok(());
        }
        let response = ask_app(&requests, command).await;
        stream.write_all(response.as_bytes()).await?;
        stream.write_all(b"\n").await?;
        stream.flush().await?;
        return Ok(());
    }

    while raw.len() < CMD_PACKET_SIZE {
        let read = tokio::time::timeout(Duration::from_secs(2), stream.read(&mut buffer))
            .await
            .context("control command timeout")??;
        if read == 0 {
            return Ok(());
        }
        raw.extend_from_slice(&buffer[..read]);
    }
    let cmd = u32::from_le_bytes(raw[0..4].try_into().unwrap_or([0; 4]));
    let param_size = (u32::from_le_bytes(raw[4..8].try_into().unwrap_or([0; 4])) as usize)
        .min(CMD_MAX_PARAM_SIZE);
    while raw.len() < CMD_PACKET_SIZE + param_size {
        let read = tokio::time::timeout(Duration::from_secs(2), stream.read(&mut buffer))
            .await
            .context("control command timeout")??;
        if read == 0 {
            return Ok(());
        }
        raw.extend_from_slice(&buffer[..read]);
    }
    let param = &raw[CMD_PACKET_SIZE..CMD_PACKET_SIZE + param_size];
    if cmd == CMD_GET_STATUS {
        let report = ask_app(&requests, "-S".into()).await;
        let packet = status_packet_from_report(&report);
        stream.write_all(&packet).await?;
    } else {
        let text = binary_to_text(cmd, param)?;
        let _ = ask_app(&requests, text).await;
        stream.write_all(&0_i32.to_le_bytes()).await?;
    }
    stream.flush().await?;
    Ok(())
}

pub fn start_udp_server(
    runtime: &tokio::runtime::Handle,
    bind: &str,
    port: u16,
    requests: mpsc::UnboundedSender<ControlRequest>,
) -> Result<ControlServer> {
    let socket = UdpSocket::bind((bind, port))
        .with_context(|| format!("bind UDP control server on {bind}:{port}"))?;
    socket.set_nonblocking(true)?;
    let _guard = runtime.enter();
    let local_addr = socket
        .local_addr()
        .map(|addr| addr.to_string())
        .unwrap_or_default();
    let socket = tokio::net::UdpSocket::from_std(socket)?;
    let token = CancellationToken::new();
    let task_token = token.clone();
    let task = runtime.spawn(async move {
        let mut buffer = [0_u8; 4096];
        loop {
            tokio::select! {
                _ = task_token.cancelled() => break,
                received = socket.recv_from(&mut buffer) => {
                    let Ok((len, peer)) = received else { continue };
                    let data = &buffer[..len];
                    if data.is_empty() {
                        continue;
                    }
                    if looks_like_text(data) {
                        let command = String::from_utf8_lossy(data).trim().to_string();
                        if command.is_empty() {
                            continue;
                        }
                        let response = ask_app(&requests, command).await;
                        let _ = socket.send_to(response.as_bytes(), peer).await;
                        continue;
                    }
                    if len < CMD_PACKET_SIZE {
                        continue;
                    }
                    let cmd = u32::from_le_bytes(data[0..4].try_into().unwrap_or([0; 4]));
                    let param_size = (u32::from_le_bytes(data[4..8].try_into().unwrap_or([0; 4])) as usize)
                        .min(CMD_MAX_PARAM_SIZE)
                        .min(len.saturating_sub(CMD_PACKET_SIZE));
                    let param = &data[CMD_PACKET_SIZE..CMD_PACKET_SIZE + param_size];
                    if cmd == CMD_GET_STATUS {
                        let report = ask_app(&requests, "-S".into()).await;
                        let packet = status_packet_from_report(&report);
                        let _ = socket.send_to(&packet, peer).await;
                    } else {
                        match binary_to_text(cmd, param) {
                            Ok(text) => {
                                let _ = ask_app(&requests, text).await;
                                let _ = socket.send_to(&0_i32.to_le_bytes(), peer).await;
                            }
                            Err(_) => {
                                let _ = socket.send_to(&(-1_i32).to_le_bytes(), peer).await;
                            }
                        }
                    }
                }
            }
        }
    });
    Ok(ControlServer {
        token,
        _task: task,
        local_addr,
    })
}

fn binary_to_text(cmd: u32, param: &[u8]) -> Result<String> {
    let param_string = || -> String {
        let end = param
            .iter()
            .position(|byte| *byte == 0)
            .unwrap_or(param.len());
        String::from_utf8_lossy(&param[..end]).trim().to_string()
    };
    let threshold = || -> Result<f32> {
        if param.len() < 4 {
            bail!("threshold parameter too short");
        }
        Ok(f32::from_le_bytes(param[0..4].try_into()?))
    };
    let command = match cmd {
        CMD_CONNECT => {
            let name = param_string();
            if name.is_empty() {
                "-s".to_string()
            } else {
                format!("-s {name}")
            }
        }
        CMD_DISCONNECT => "-d".to_string(),
        CMD_START_RECORDING => "-r".to_string(),
        CMD_STOP_RECORDING => "-t".to_string(),
        CMD_SPLIT_RECORDING => "-n".to_string(),
        CMD_QUIT => "-q".to_string(),
        CMD_UPDATE_SONGNAME => format!("-u {}", param_string()),
        CMD_SET_STREAM_SIGNAL_THRESHOLD => format!("-M {}", threshold()?),
        CMD_SET_STREAM_SILENCE_THRESHOLD => format!("-m {}", threshold()?),
        CMD_SET_RECORD_SIGNAL_THRESHOLD => format!("-O {}", threshold()?),
        CMD_SET_RECORD_SILENCE_THRESHOLD => format!("-o {}", threshold()?),
        other => bail!("unknown binary command {other}"),
    };
    Ok(command)
}

fn parse_report_fields(report: &str) -> std::collections::HashMap<String, String> {
    let mut fields = std::collections::HashMap::new();
    for line in report.lines() {
        if let Some((key, value)) = line.split_once(':') {
            fields.insert(key.trim().to_string(), value.trim().to_string());
        }
    }
    fields
}

fn field_u32(fields: &std::collections::HashMap<String, String>, key: &str) -> u32 {
    fields
        .get(key)
        .and_then(|value| value.parse::<u32>().ok())
        .unwrap_or(0)
}

fn field_f32(fields: &std::collections::HashMap<String, String>, key: &str) -> f32 {
    fields
        .get(key)
        .and_then(|value| value.parse::<f32>().ok())
        .unwrap_or(-120.0)
}

fn status_packet_from_report(report: &str) -> Vec<u8> {
    let fields = parse_report_fields(report);
    let mut flags = 0_u32;
    if fields.get("connected").is_some_and(|value| value == "1") {
        flags |= 1 << 0;
    }
    if fields.get("connecting").is_some_and(|value| value == "1") {
        flags |= 1 << 1;
    }
    if fields.get("recording").is_some_and(|value| value == "1") {
        flags |= 1 << 2;
    }
    if fields
        .get("signal present")
        .is_some_and(|value| value == "1")
    {
        flags |= 1 << 3;
    }
    if fields
        .get("signal absent")
        .is_some_and(|value| value == "1")
    {
        flags |= 1 << 4;
    }
    flags |= 1 << STATUS_EXTENDED_PACKET;

    let mut song: Vec<u8> = fields.get("song").cloned().unwrap_or_default().into_bytes();
    if song.len() > 60_000 {
        song.truncate(60_000);
    }
    let mut record_path: Vec<u8> = fields
        .get("record path")
        .cloned()
        .unwrap_or_default()
        .into_bytes();
    if record_path.len() > 60_000 {
        record_path.truncate(60_000);
    }
    let song_len = (song.len() + 1).min(u16::MAX as usize) as u16;
    let record_path_len = (record_path.len() + 1).min(u16::MAX as usize) as u16;
    song.push(0);
    record_path.push(0);

    let mut packet = Vec::with_capacity(STATUS_PACKET_SIZE + song.len() + record_path.len());
    packet.extend_from_slice(&flags.to_le_bytes());
    packet.extend_from_slice(&STATUS_PACKET_VERSION.to_le_bytes());
    let volume_left = (field_f32(&fields, "volume left") * 10.0).round() as i16;
    let volume_right = (field_f32(&fields, "volume right") * 10.0).round() as i16;
    packet.extend_from_slice(&volume_left.to_le_bytes());
    packet.extend_from_slice(&volume_right.to_le_bytes());
    packet.extend_from_slice(&field_u32(&fields, "stream seconds").to_le_bytes());
    packet.extend_from_slice(&field_u32(&fields, "stream kBytes").to_le_bytes());
    packet.extend_from_slice(&field_u32(&fields, "record seconds").to_le_bytes());
    packet.extend_from_slice(&field_u32(&fields, "record kBytes").to_le_bytes());
    packet.extend_from_slice(&song_len.to_le_bytes());
    packet.extend_from_slice(&record_path_len.to_le_bytes());
    let listeners = fields
        .get("listeners")
        .and_then(|value| value.parse::<i32>().ok())
        .unwrap_or(0);
    packet.extend_from_slice(&listeners.to_le_bytes());
    packet.extend_from_slice(&song);
    packet.extend_from_slice(&record_path);
    packet
}

fn format_status_packet(packet: &[u8]) -> Result<String> {
    if packet.len() < STATUS_PACKET_SIZE {
        if packet.len() >= 4 {
            let status = u32::from_le_bytes(packet[0..4].try_into()?);
            if status & (1 << STATUS_EXTENDED_PACKET) == 0 {
                return Ok(format!(
                    "connected: {}\nconnecting: {}\nrecording: {}\nsignal present: {}\nsignal absent: {}",
                    u8::from(status & 1 != 0),
                    u8::from(status & 2 != 0),
                    u8::from(status & 4 != 0),
                    u8::from(status & 8 != 0),
                    u8::from(status & 16 != 0),
                ));
            }
        }
        bail!("status packet too short");
    }
    let status = u32::from_le_bytes(packet[0..4].try_into()?);
    let version = u16::from_le_bytes(packet[4..6].try_into()?);
    if status & (1 << STATUS_EXTENDED_PACKET) == 0 || version != STATUS_PACKET_VERSION {
        return Ok(format!(
            "connected: {}\nconnecting: {}\nrecording: {}\nsignal present: {}\nsignal absent: {}",
            u8::from(status & 1 != 0),
            u8::from(status & 2 != 0),
            u8::from(status & 4 != 0),
            u8::from(status & 8 != 0),
            u8::from(status & 16 != 0),
        ));
    }
    let volume_left = i16::from_le_bytes(packet[6..8].try_into()?) as f32 / 10.0;
    let volume_right = i16::from_le_bytes(packet[8..10].try_into()?) as f32 / 10.0;
    let stream_seconds = u32::from_le_bytes(packet[10..14].try_into()?);
    let stream_kbyte = u32::from_le_bytes(packet[14..18].try_into()?);
    let record_seconds = u32::from_le_bytes(packet[18..22].try_into()?);
    let record_kbyte = u32::from_le_bytes(packet[22..26].try_into()?);
    let song_len = u16::from_le_bytes(packet[26..28].try_into()?) as usize;
    let record_path_len = u16::from_le_bytes(packet[28..30].try_into()?) as usize;
    let listeners = i32::from_le_bytes(packet[30..34].try_into()?);
    let song_start = STATUS_PACKET_SIZE;
    let path_start = song_start + song_len;
    if packet.len() < path_start + record_path_len {
        bail!("status packet truncated");
    }
    let song = String::from_utf8_lossy(&packet[song_start..path_start])
        .trim_end_matches('\0')
        .to_string();
    let record_path = String::from_utf8_lossy(&packet[path_start..path_start + record_path_len])
        .trim_end_matches('\0')
        .to_string();
    Ok(format!(
        "connected: {}\nconnecting: {}\nrecording: {}\nsignal present: {}\nsignal absent: {}\nstream seconds: {stream_seconds}\nstream kBytes: {stream_kbyte}\nrecord seconds: {record_seconds}\nrecord kBytes: {record_kbyte}\nvolume left: {volume_left:.1}\nvolume right: {volume_right:.1}\nsong: {song}\nrecord path: {record_path}\nlisteners: {listeners}",
        u8::from(status & 1 != 0),
        u8::from(status & 2 != 0),
        u8::from(status & 4 != 0),
        u8::from(status & 8 != 0),
        u8::from(status & 16 != 0),
    ))
}

fn encode_command(command: &str) -> Result<Option<Vec<u8>>> {
    let command = command.trim();
    if command.starts_with("-C") || command.starts_with("-D") {
        return Ok(None);
    }
    let mut parts = command.splitn(2, ' ');
    let flag = parts.next().unwrap_or("");
    let rest = parts.next().unwrap_or("").trim();
    let (cmd, param): (u32, Vec<u8>) = match flag {
        "-s" => {
            let mut param = rest.as_bytes().to_vec();
            if !param.is_empty() {
                param.push(0);
            }
            (CMD_CONNECT, param)
        }
        "-d" => (CMD_DISCONNECT, Vec::new()),
        "-r" => (CMD_START_RECORDING, Vec::new()),
        "-t" => (CMD_STOP_RECORDING, Vec::new()),
        "-n" => (CMD_SPLIT_RECORDING, Vec::new()),
        "-q" => (CMD_QUIT, Vec::new()),
        "-S" => (CMD_GET_STATUS, Vec::new()),
        "-u" => {
            let mut param = rest.as_bytes().to_vec();
            if param.len() > CMD_MAX_PARAM_SIZE - 1 {
                param.truncate(CMD_MAX_PARAM_SIZE - 1);
            }
            param.push(0);
            (CMD_UPDATE_SONGNAME, param)
        }
        "-M" | "-m" | "-O" | "-o" => {
            let value: f32 = rest
                .parse()
                .with_context(|| format!("invalid threshold {rest}"))?;
            let cmd = match flag {
                "-M" => CMD_SET_STREAM_SIGNAL_THRESHOLD,
                "-m" => CMD_SET_STREAM_SILENCE_THRESHOLD,
                "-O" => CMD_SET_RECORD_SIGNAL_THRESHOLD,
                _ => CMD_SET_RECORD_SILENCE_THRESHOLD,
            };
            (cmd, value.to_le_bytes().to_vec())
        }
        other => bail!("unknown command {other}"),
    };
    let mut packet = Vec::with_capacity(CMD_PACKET_SIZE + param.len());
    packet.extend_from_slice(&cmd.to_le_bytes());
    packet.extend_from_slice(&(param.len() as u32).to_le_bytes());
    packet.extend_from_slice(&[0_u8; 8]);
    packet.extend_from_slice(&param);
    Ok(Some(packet))
}

pub fn send_command_tcp(host: &str, port: u16, command: &str) -> Result<String> {
    let Some(packet) = encode_command(command)? else {
        return send_text_tcp(host, port, command);
    };
    let address = resolve(host, port)?;
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(3))
        .with_context(|| format!("connect to {host}:{port}"))?;
    stream.set_read_timeout(Some(Duration::from_secs(4)))?;
    stream.set_write_timeout(Some(Duration::from_secs(3)))?;
    stream.write_all(&packet)?;
    stream.flush()?;
    if command.trim() == "-S" {
        let mut header = [0_u8; 4];
        stream
            .read_exact(&mut header)
            .context("read status reply")?;
        let status = u32::from_le_bytes(header);
        let extended = status & (1 << STATUS_EXTENDED_PACKET) != 0;
        if !extended {
            return format_status_packet(&header);
        }
        let mut rest = [0_u8; STATUS_PACKET_SIZE - 4];
        stream.read_exact(&mut rest).context("read status packet")?;
        let mut packet_bytes = header.to_vec();
        packet_bytes.extend_from_slice(&rest);
        let version = u16::from_le_bytes(packet_bytes[4..6].try_into()?);
        if version != STATUS_PACKET_VERSION {
            bail!("client and server status versions do not match");
        }
        let song_len = u16::from_le_bytes(packet_bytes[26..28].try_into()?) as usize;
        let path_len = u16::from_le_bytes(packet_bytes[28..30].try_into()?) as usize;
        let mut tail = vec![0_u8; song_len + path_len];
        stream
            .read_exact(&mut tail)
            .context("read status strings")?;
        packet_bytes.extend_from_slice(&tail);
        format_status_packet(&packet_bytes)
    } else {
        let mut response = [0_u8; 4];
        stream
            .read_exact(&mut response)
            .context("read command response")?;
        let code = i32::from_le_bytes(response);
        if code != 0 {
            bail!("server returned error {code}");
        }
        Ok("OK".into())
    }
}

fn send_text_tcp(host: &str, port: u16, command: &str) -> Result<String> {
    let address = resolve(host, port)?;
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(3))
        .with_context(|| format!("connect to {host}:{port}"))?;
    stream.set_read_timeout(Some(Duration::from_secs(4)))?;
    stream.set_write_timeout(Some(Duration::from_secs(3)))?;
    stream.write_all(command.as_bytes())?;
    stream.write_all(b"\n")?;
    stream.flush()?;
    let mut response = String::new();
    stream.read_to_string(&mut response).ok();
    Ok(response.trim().to_string())
}

pub fn send_command_udp(host: &str, port: u16, command: &str) -> Result<String> {
    let Some(packet) = encode_command(command)? else {
        return send_text_udp(host, port, command);
    };
    let address = resolve(host, port)?;
    let bind = if address.is_ipv6() {
        "[::]:0"
    } else {
        "0.0.0.0:0"
    };
    let socket = UdpSocket::bind(bind).context("bind UDP client")?;
    socket.set_read_timeout(Some(Duration::from_secs(3)))?;
    socket.send_to(&packet, address)?;
    let mut buffer = [0_u8; 8192];
    let (len, _) = socket.recv_from(&mut buffer).context("receive UDP reply")?;
    let data = &buffer[..len];
    if command.trim() == "-S" {
        format_status_packet(data)
    } else if data.len() >= 4 {
        let code = i32::from_le_bytes(data[0..4].try_into()?);
        if code != 0 {
            bail!("server returned error {code}");
        }
        Ok("OK".into())
    } else {
        Ok(String::from_utf8_lossy(data).trim().to_string())
    }
}

fn send_text_udp(host: &str, port: u16, command: &str) -> Result<String> {
    let address = resolve(host, port)?;
    let bind = if address.is_ipv6() {
        "[::]:0"
    } else {
        "0.0.0.0:0"
    };
    let socket = UdpSocket::bind(bind).context("bind UDP client")?;
    socket.set_read_timeout(Some(Duration::from_secs(3)))?;
    socket.send_to(command.as_bytes(), address)?;
    let mut buffer = [0_u8; 8192];
    match socket.recv_from(&mut buffer) {
        Ok((len, _)) => Ok(String::from_utf8_lossy(&buffer[..len]).trim().to_string()),
        Err(error) => Err(anyhow!("no reply from control server: {error}")),
    }
}

fn resolve(host: &str, port: u16) -> Result<SocketAddr> {
    if let Ok(address) = format!("{host}:{port}").parse::<SocketAddr>() {
        return Ok(address);
    }
    format!("{host}:{port}")
        .to_socket_addrs()?
        .next()
        .ok_or_else(|| anyhow!("could not resolve {host}:{port}"))
}

#[derive(Debug, Default)]
pub struct CliOptions {
    pub config_path: Option<PathBuf>,
    pub list_devices: bool,
    pub allow_remote: bool,
    pub udp: bool,
    pub no_server: bool,
    pub port: Option<u16>,
    pub control_command: Option<String>,
    pub role_status: bool,
    pub control_host: String,
}

pub enum CliOutcome {
    Gui(CliOptions),
    ListDevices,
    Control {
        host: String,
        port: u16,
        udp: bool,
        command: String,
        status: bool,
        quiet: bool,
    },
    Help,
}

pub fn parse_cli(args: &[String]) -> Result<CliOutcome> {
    let mut options = CliOptions::default();
    let mut control_command: Option<String> = None;
    let mut status = false;
    let mut quiet = false;
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        let next = |index: &mut usize| -> Result<String> {
            *index += 1;
            args.get(*index)
                .cloned()
                .ok_or_else(|| anyhow!("missing value for {arg}"))
        };
        match arg.as_str() {
            "--help" | "-h" => return Ok(CliOutcome::Help),
            "-c" => options.config_path = Some(PathBuf::from(next(&mut index)?)),
            "-L" => options.list_devices = true,
            "-A" => options.allow_remote = true,
            "-U" => options.udp = true,
            "-x" => options.no_server = true,
            "-p" => {
                let value = next(&mut index)?;
                let port: u16 = value
                    .parse()
                    .with_context(|| format!("invalid port {value}"))?;
                options.port = Some(port);
            }
            "-a" => {
                options.allow_remote = true;
                options.control_host = next(&mut index)?;
            }
            "-s" => {
                if index + 1 < args.len() && !args[index + 1].starts_with('-') {
                    let name = next(&mut index)?;
                    control_command = Some(format!("-s {name}"));
                } else {
                    control_command = Some("-s".into());
                }
            }
            "-d" => control_command = Some("-d".into()),
            "-r" => control_command = Some("-r".into()),
            "-t" => control_command = Some("-t".into()),
            "-n" => control_command = Some("-n".into()),
            "-q" => {
                control_command = Some("-q".into());
                quiet = true;
            }
            "-u" => control_command = Some(format!("-u {}", next(&mut index)?)),
            "-M" | "-m" | "-O" | "-o" => {
                let value = next(&mut index)?;
                control_command = Some(format!("{arg} {value}"));
            }
            "-S" => {
                control_command = Some("-S".into());
                status = true;
            }
            "-C" => control_command = Some("-C".into()),
            "-D" => control_command = Some(format!("-D {}", next(&mut index)?)),
            other => bail!("unknown argument: {other}"),
        }
        index += 1;
    }
    if let Some(command) = control_command {
        let host = if options.control_host.is_empty() {
            "127.0.0.1".to_string()
        } else {
            options.control_host.clone()
        };
        let port = options.port.unwrap_or(1257);
        return Ok(CliOutcome::Control {
            host,
            port,
            udp: options.udp,
            command,
            status,
            quiet,
        });
    }
    options.role_status = status;
    options.control_command = None;
    if options.list_devices {
        return Ok(CliOutcome::ListDevices);
    }
    Ok(CliOutcome::Gui(options))
}

pub fn help_text() -> &'static str {
    "BUTTno command line options\n\
     \n\
     Operating mode:\n\
       -c <path>     use a specific configuration file\n\
       -L            list available audio devices\n\
       -A            accept control commands from remote hosts\n\
       -U            use UDP for the command server\n\
       -x            disable the command server\n\
       -p <port>     command server port (default 1257)\n\
     \n\
     Control mode:\n\
       -s [name]     start broadcasting (optionally a server/station name)\n\
       -d            stop broadcasting\n\
       -r            start recording\n\
       -t            stop recording\n\
       -n            split the current recording now\n\
       -q            quit the running instance\n\
       -u <song>     update the song name\n\
       -M <sec>      streaming signal start threshold\n\
       -m <sec>      streaming silence stop threshold\n\
       -O <sec>      recording signal start threshold\n\
       -o <sec>      recording silence stop threshold\n\
       -S            request status information\n\
       -a <address>  remote host to control\n\
       -p <port>     remote control port (default 1257)\n\
       -U            send the command via UDP\n\
       -C            cut the delayed broadcast buffer\n\
       -D <seconds>  set broadcast delay in seconds\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn parses_control_command() {
        let outcome = parse_cli(&args(&[
            "-a",
            "example.com",
            "-p",
            "1257",
            "-u",
            "Artist - Song",
        ]))
        .expect("parse");
        match outcome {
            CliOutcome::Control {
                host,
                port,
                command,
                ..
            } => {
                assert_eq!(host, "example.com");
                assert_eq!(port, 1257);
                assert_eq!(command, "-u Artist - Song");
            }
            _ => panic!("expected control outcome"),
        }
    }

    #[test]
    fn optional_station_name() {
        let outcome = parse_cli(&args(&["-s", "icecast"])).expect("parse");
        match outcome {
            CliOutcome::Control { command, .. } => assert_eq!(command, "-s icecast"),
            _ => panic!("expected control"),
        }
        let outcome = parse_cli(&args(&["-s"])).expect("parse");
        match outcome {
            CliOutcome::Control { command, .. } => assert_eq!(command, "-s"),
            _ => panic!("expected control"),
        }
    }

    #[test]
    fn parses_gui_operating_options() {
        let outcome = parse_cli(&args(&["-c", "/tmp/x.json", "-p", "2000", "-A"])).expect("parse");
        match outcome {
            CliOutcome::Gui(options) => {
                assert_eq!(options.config_path.unwrap(), PathBuf::from("/tmp/x.json"));
                assert_eq!(options.port, Some(2000));
                assert!(options.allow_remote);
            }
            _ => panic!("expected gui"),
        }
    }

    #[test]
    fn binary_status_packet_round_trip() {
        let report = "connected: 1\nconnecting: 0\nrecording: 1\nsignal present: 0\nsignal absent: 1\nstream seconds: 10\nstream kBytes: 164\nrecord seconds: 38\nrecord kBytes: 3581\nvolume left: -6.2\nvolume right: -6.2\nsong: Artist - Song\nrecord path: /tmp/rec.flac\nlisteners: 256";
        let packet = status_packet_from_report(report);
        let formatted = format_status_packet(&packet).expect("format");
        assert_eq!(formatted, report);
    }

    #[test]
    fn encodes_binary_control_command_matching_butt() {
        let packet = encode_command("-u Artist - Song")
            .expect("encode")
            .expect("binary");
        assert_eq!(&packet[0..4], &CMD_UPDATE_SONGNAME.to_le_bytes());
        let size = u32::from_le_bytes(packet[4..8].try_into().unwrap()) as usize;
        assert_eq!(size, "Artist - Song".len() + 1);
        assert_eq!(&packet[16..16 + size - 1], b"Artist - Song");
        assert_eq!(packet[16 + size - 1], 0);
        assert_eq!(
            binary_to_text(CMD_UPDATE_SONGNAME, &packet[16..]).unwrap(),
            "-u Artist - Song"
        );
    }

    #[test]
    fn encodes_threshold_as_float() {
        let packet = encode_command("-M 2.5").expect("encode").expect("binary");
        assert_eq!(
            &packet[0..4],
            &CMD_SET_STREAM_SIGNAL_THRESHOLD.to_le_bytes()
        );
        assert_eq!(f32::from_le_bytes(packet[16..20].try_into().unwrap()), 2.5);
    }
}
