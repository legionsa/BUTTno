use anyhow::{Context, Result, anyhow};
use midir::{Ignore, MidiInput, MidiInputConnection, MidiInputPort};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

#[derive(Clone, Copy, Debug)]
pub enum MidiEvent {
    Cc {
        channel: u8,
        controller: u8,
        value: u8,
    },
    NoteOn {
        channel: u8,
        note: u8,
        velocity: u8,
    },
}

pub fn list_midi_devices() -> Vec<String> {
    let Ok(input) = MidiInput::new("BUTTno") else {
        return Vec::new();
    };
    let ports = input.ports();
    ports
        .iter()
        .filter_map(|port| input.port_name(port).ok())
        .collect()
}

pub struct MidiListener {
    shutdown: Sender<()>,
    pub receiver: Receiver<MidiEvent>,
    pub device: String,
    _thread: Option<thread::JoinHandle<()>>,
}

impl Drop for MidiListener {
    fn drop(&mut self) {
        let _ = self.shutdown.send(());
    }
}

pub fn open(device: &str) -> Result<MidiListener> {
    let device = device.trim().to_string();
    let (result_tx, result_rx) = mpsc::channel::<Result<String, String>>();
    let (event_tx, event_rx) = mpsc::channel::<MidiEvent>();
    let (shutdown_tx, shutdown_rx) = mpsc::channel::<()>();
    let thread_device = device.clone();
    let thread = thread::Builder::new()
        .name("buttno-midi".into())
        .spawn(move || {
            let connection = match connect(&thread_device, event_tx) {
                Ok((connection, name)) => {
                    let _ = result_tx.send(Ok(name));
                    Some(connection)
                }
                Err(error) => {
                    let _ = result_tx.send(Err(error.to_string()));
                    None
                }
            };
            if connection.is_some() {
                while shutdown_rx
                    .recv_timeout(Duration::from_millis(250))
                    .is_err()
                {
                    // Keep the connection alive until the listener is dropped.
                }
            }
        })
        .context("spawn MIDI thread")?;
    match result_rx
        .recv_timeout(Duration::from_secs(3))
        .context("MIDI device open timeout")?
    {
        Ok(name) => Ok(MidiListener {
            shutdown: shutdown_tx,
            receiver: event_rx,
            device: name,
            _thread: Some(thread),
        }),
        Err(message) => {
            let _ = shutdown_tx.send(());
            Err(anyhow!(message))
        }
    }
}

fn connect(device: &str, events: Sender<MidiEvent>) -> Result<(MidiInputConnection<()>, String)> {
    let mut input = MidiInput::new("BUTTno").context("create MIDI input")?;
    input.ignore(Ignore::None);
    let ports = input.ports();
    let mut selected: Option<MidiInputPort> = None;
    let mut selected_name = String::new();
    let wanted = device.to_ascii_lowercase();
    for port in ports {
        let name = input.port_name(&port).unwrap_or_default();
        if wanted.is_empty() || name.eq_ignore_ascii_case(device) {
            selected = Some(port);
            selected_name = name;
            break;
        }
    }
    if selected.is_none() {
        for port in input.ports() {
            let name = input.port_name(&port).unwrap_or_default();
            if name.to_ascii_lowercase().contains(&wanted) {
                selected = Some(port);
                selected_name = name;
                break;
            }
        }
    }
    let Some(port) = selected else {
        return Err(anyhow!("MIDI device not found"));
    };
    let connection = input
        .connect(
            &port,
            "BUTTno input",
            move |_timestamp, message, _| {
                if message.is_empty() {
                    return;
                }
                let status = message[0] & 0xF0;
                let channel = message[0] & 0x0F;
                match status {
                    0xB0 if message.len() >= 3 => {
                        let _ = events.send(MidiEvent::Cc {
                            channel,
                            controller: message[1] & 0x7F,
                            value: message[2] & 0x7F,
                        });
                    }
                    0x90 if message.len() >= 3 => {
                        let velocity = message[2] & 0x7F;
                        if velocity > 63 {
                            let _ = events.send(MidiEvent::NoteOn {
                                channel,
                                note: message[1] & 0x7F,
                                velocity,
                            });
                        }
                    }
                    _ => {}
                }
            },
            (),
        )
        .map_err(|_| anyhow!("could not connect MIDI input"))?;
    Ok((connection, selected_name))
}
