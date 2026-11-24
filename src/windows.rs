use crate::app::{ButtApp, Track};
use crate::engine;
use crate::model::{Codec, ScheduleAction, ServerType, SettingsPage, ThemePreference};
use crate::widgets::*;
use egui::{ComboBox, DragValue, Grid, Layout, RichText, ScrollArea, Slider, TextEdit, Ui, Vec2};
use std::path::PathBuf;

impl ButtApp {
    pub fn draw_windows(&mut self, ctx: &egui::Context) {
        self.draw_settings_window(ctx);
        self.draw_station_manager(ctx);
        self.draw_server_manager(ctx);
        self.draw_encoder_manager(ctx);
        self.draw_player_window(ctx);
        self.draw_scheduler_window(ctx);
        self.draw_mixer_window(ctx);
        self.draw_effects_window(ctx);
    }

    fn window_actions(&mut self, ui: &mut Ui, action: &mut u8) {
        ui.horizontal(|ui| {
            if ui
                .add(egui::Button::new("Cancel").min_size(Vec2::new(90.0, 34.0)))
                .clicked()
            {
                *action = 2;
            }
            if ui
                .add(
                    egui::Button::new(RichText::new("Save & Close").strong())
                        .fill(self.palette.accent)
                        .min_size(Vec2::new(120.0, 34.0)),
                )
                .clicked()
            {
                *action = 1;
            }
        });
    }

    fn draw_station_manager(&mut self, ctx: &egui::Context) {
        if !self.show_stations {
            return;
        }
        let mut open = true;
        let mut action = 0;
        egui::Window::new("Station Manager")
            .open(&mut open)
            .default_size([820.0, 560.0])
            .show(ctx, |ui| {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(220.0);
                        ui.horizontal(|ui| {
                            if ui.button("Add").clicked() {
                                self.add_station();
                            }
                            if ui.button("Copy").clicked() {
                                self.copy_station();
                            }
                            if ui.button("Delete").clicked() {
                                self.delete_station();
                            }
                        });
                        ScrollArea::vertical().id_salt("station-list").show(ui, |ui| {
                            let stations = self.config.stations.clone();
                            for station in stations {
                                let selected = self.selected_station == station.id;
                                if ui.selectable_label(selected, &station.name).clicked() {
                                    self.selected_station = station.id;
                                }
                            }
                        });
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        let Some(mut station) = self.config.stations.iter().find(|station| station.id == self.selected_station).cloned() else {
                            ui.label("Select or add a station.");
                            return;
                        };
                        Grid::new("station-form").num_columns(2).spacing([12.0, 10.0]).show(ui, |ui| {
                            ui.label("Name");
                            ui.text_edit_singleline(&mut station.name);
                            ui.end_row();
                            ui.label("Server");
                            ComboBox::from_id_salt("station-server")
                                .selected_text(self.config.server(station.server_id).map(|server| server.name.as_str()).unwrap_or("Missing"))
                                .show_ui(ui, |ui| {
                                    for server in &self.config.servers {
                                        ui.selectable_value(&mut station.server_id, server.id, &server.name);
                                    }
                                });
                            ui.end_row();
                            ui.label("Encoder");
                            ComboBox::from_id_salt("station-encoder")
                                .selected_text(self.config.encoder(station.encoder_id).map(|encoder| encoder.name.as_str()).unwrap_or("Missing"))
                                .show_ui(ui, |ui| {
                                    for encoder in &self.config.encoders {
                                        ui.selectable_value(&mut station.encoder_id, encoder.id, &encoder.name);
                                    }
                                });
                            ui.end_row();
                        });
                        if let Some(existing) = self.config.stations.iter_mut().find(|existing| existing.id == station.id) {
                            *existing = station;
                        }
                        ui.add_space(12.0);
                        ui.label(RichText::new("Stations connect to one server and one encoder. Use Copy to create a backup stream.").color(self.palette.muted));
                        ui.separator();
                        self.window_actions(ui, &mut action);
                    });
                });
            });
        self.show_stations = open;
        if action == 1 {
            self.commit_edit();
            self.show_stations = false;
        } else if action == 2 {
            self.cancel_edit();
        }
    }

    fn draw_server_manager(&mut self, ctx: &egui::Context) {
        if !self.show_servers {
            return;
        }
        let mut open = true;
        let mut action = 0;
        egui::Window::new("Server Manager")
            .open(&mut open)
            .default_size([900.0, 650.0])
            .show(ctx, |ui| {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(210.0);
                        ui.horizontal(|ui| {
                            if ui.button("Add").clicked() {
                                self.add_server();
                            }
                            if ui.button("Copy").clicked() {
                                self.copy_server();
                            }
                            if ui.button("Delete").clicked() {
                                self.delete_server();
                            }
                        });
                        ScrollArea::vertical()
                            .id_salt("server-list")
                            .show(ui, |ui| {
                                let servers = self.config.servers.clone();
                                for server in servers {
                                    if ui
                                        .selectable_label(
                                            self.selected_server == server.id,
                                            &server.name,
                                        )
                                        .clicked()
                                    {
                                        self.selected_server = server.id;
                                    }
                                }
                            });
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width());
                        ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.with_layout(Layout::top_down(egui::Align::Min), |ui| {
                                    let Some(mut server) = self
                                        .config
                                        .servers
                                        .iter()
                                        .find(|server| server.id == self.selected_server)
                                        .cloned()
                                    else {
                                        ui.label("Select or add a server.");
                                        return;
                                    };
                                    Grid::new("server-form")
                                        .num_columns(2)
                                        .spacing([12.0, 9.0])
                                        .show(ui, |ui| {
                                            ui.label("Name");
                                            ui.text_edit_singleline(&mut server.name);
                                            ui.end_row();
                                            ui.label("Type");
                                            ComboBox::from_id_salt("server-type")
                                                .selected_text(server.server_type.label())
                                                .show_ui(ui, |ui| {
                                                    for server_type in [
                                                        ServerType::Icecast,
                                                        ServerType::Shoutcast,
                                                        ServerType::Rtmp,
                                                        ServerType::ButtLink,
                                                    ] {
                                                        ui.selectable_value(
                                                            &mut server.server_type,
                                                            server_type,
                                                            server_type.label(),
                                                        );
                                                    }
                                                });
                                            ui.end_row();
                                            ui.label("Address");
                                            ui.text_edit_singleline(&mut server.address);
                                            ui.end_row();
                                            ui.label("Port");
                                            ui.add(
                                                DragValue::new(&mut server.port).range(1..=65_535),
                                            );
                                            ui.end_row();
                                            ui.label("Username");
                                            ui.text_edit_singleline(&mut server.username);
                                            ui.end_row();
                                            ui.label("Password");
                                            ui.add(
                                                TextEdit::singleline(&mut server.password)
                                                    .password(true),
                                            );
                                            ui.end_row();
                                            ui.label("Mountpoint");
                                            ui.text_edit_singleline(&mut server.mountpoint);
                                            ui.end_row();
                                        });
                                    ui.checkbox(&mut server.encryption, "Use SSL/TLS");
                                    ui.checkbox(
                                        &mut server.legacy_icecast,
                                        "Legacy Icecast protocol",
                                    );
                                    ui.checkbox(
                                        &mut server.inline_metadata,
                                        "Send inline metadata",
                                    );
                                    ui.checkbox(&mut server.public, "Public stream");
                                    ui.collapsing("Station information", |ui| {
                                        Grid::new("server-station-info")
                                            .num_columns(2)
                                            .spacing([12.0, 9.0])
                                            .show(ui, |ui| {
                                                ui.label("Station name");
                                                ui.text_edit_singleline(&mut server.station_name);
                                                ui.end_row();
                                                ui.label("Description");
                                                ui.text_edit_singleline(&mut server.description);
                                                ui.end_row();
                                                ui.label("Genre");
                                                ui.text_edit_singleline(&mut server.genre);
                                                ui.end_row();
                                                ui.label("Website");
                                                ui.text_edit_singleline(&mut server.url);
                                                ui.end_row();
                                            });
                                    });
                                    ui.collapsing("Listener statistics", |ui| {
                                        ui.label("Listeners URL");
                                        ui.text_edit_singleline(&mut server.listeners_url);
                                        ui.label("Mountpoint");
                                        ui.text_edit_singleline(&mut server.listeners_mountpoint);
                                    });
                                    if let Some(existing) = self
                                        .config
                                        .servers
                                        .iter_mut()
                                        .find(|existing| existing.id == server.id)
                                    {
                                        *existing = server.clone();
                                    }
                                    ui.horizontal(|ui| {
                                        if ui.button("Test connection").clicked() {
                                            let runtime = self.runtime.clone();
                                            let events = self.event_tx.clone();
                                            let server = server.clone();
                                            self.server_test_message =
                                                "Testing connection...".into();
                                            runtime.spawn(async move {
                                                match engine::test_connection(&server).await {
                                                    Ok(()) => {
                                                        let _ = events.send(
                                                            engine::EngineEvent::Status {
                                                                message: format!(
                                                                    "{} is reachable",
                                                                    server.name
                                                                ),
                                                                error: false,
                                                            },
                                                        );
                                                    }
                                                    Err(error) => {
                                                        let _ = events.send(
                                                            engine::EngineEvent::Status {
                                                                message: format!(
                                                                    "Connection failed: {error}"
                                                                ),
                                                                error: true,
                                                            },
                                                        );
                                                    }
                                                }
                                            });
                                        }
                                        ui.label(
                                            RichText::new(&self.server_test_message)
                                                .color(self.palette.muted),
                                        );
                                    });
                                    self.window_actions(ui, &mut action);
                                });
                            });
                    });
                });
            });
        self.show_servers = open;
        if action == 1 {
            self.commit_edit();
            self.show_servers = false;
        } else if action == 2 {
            self.cancel_edit();
        }
    }

    fn draw_encoder_manager(&mut self, ctx: &egui::Context) {
        if !self.show_encoders {
            return;
        }
        let mut open = true;
        let mut action = 0;
        egui::Window::new("Encoder Manager")
            .open(&mut open)
            .default_size([820.0, 570.0])
            .show(ctx, |ui| {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(230.0);
                        ui.horizontal(|ui| {
                            if ui.button("Add").clicked() {
                                self.add_encoder();
                            }
                            if ui.button("Copy").clicked() {
                                self.copy_encoder();
                            }
                            if ui.button("Delete").clicked() {
                                self.delete_encoder();
                            }
                        });
                        ScrollArea::vertical().id_salt("encoder-list").show(ui, |ui| {
                            let encoders = self.config.encoders.clone();
                            for encoder in encoders {
                                if ui.selectable_label(self.selected_encoder == encoder.id, &encoder.name).clicked() {
                                    self.selected_encoder = encoder.id;
                                }
                            }
                        });
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        let Some(mut encoder) = self.config.encoders.iter().find(|encoder| encoder.id == self.selected_encoder).cloned() else {
                            ui.label("Select or add an encoder.");
                            return;
                        };
                        Grid::new("encoder-form").num_columns(2).spacing([12.0, 10.0]).show(ui, |ui| {
                            ui.label("Name");
                            ui.text_edit_singleline(&mut encoder.name);
                            ui.end_row();
                            ui.label("Codec");
                            ComboBox::from_id_salt("encoder-codec").selected_text(encoder.codec.label()).show_ui(ui, |ui| {
                                for codec in [Codec::Mp3, Codec::Aac, Codec::Opus, Codec::Vorbis, Codec::Flac, Codec::Wav] {
                                    ui.selectable_value(&mut encoder.codec, codec, codec.label());
                                }
                            });
                            ui.end_row();
                            ui.label("Bitrate");
                            ui.add_enabled(encoder.codec != Codec::Flac && encoder.codec != Codec::Wav, DragValue::new(&mut encoder.bitrate_kbps).suffix(" kbps").range(8..=512));
                            ui.end_row();
                            ui.label("Sample rate");
                            ComboBox::from_id_salt("encoder-rate").selected_text(format!("{} Hz", encoder.sample_rate)).show_ui(ui, |ui| {
                                for rate in [32_000, 44_100, 48_000, 96_000] {
                                    ui.selectable_value(&mut encoder.sample_rate, rate, format!("{rate} Hz"));
                                }
                            });
                            ui.end_row();
                            ui.label("Channels");
                            ui.horizontal(|ui| {
                                ui.selectable_value(&mut encoder.channels, 1, "Mono");
                                ui.selectable_value(&mut encoder.channels, 2, "Stereo");
                            });
                            ui.end_row();
                            ui.label("Encoding mode");
                            ComboBox::from_id_salt("encoder-mode").selected_text(&encoder.encoding_mode).show_ui(ui, |ui| {
                                for mode in ["CBR", "VBR", "ABR", "Lossless", "PCM"] {
                                    ui.selectable_value(&mut encoder.encoding_mode, mode.into(), mode);
                                }
                            });
                            ui.end_row();
                            ui.label("Profile");
                            ComboBox::from_id_salt("encoder-profile").selected_text(&encoder.profile).show_ui(ui, |ui| {
                                for profile in ["Auto", "LC", "HE", "HEv2", "Main", "Speech"] {
                                    ui.selectable_value(&mut encoder.profile, profile.into(), profile);
                                }
                            });
                            ui.end_row();
                        });
                        ui.checkbox(&mut encoder.afterburner, "Afterburner");
                        ui.checkbox(&mut encoder.manual_bandwidth, "Manual bandwidth");
                        if encoder.manual_bandwidth {
                            ui.add(DragValue::new(&mut encoder.bandwidth_hz).suffix(" Hz").range(1_000..=48_000));
                        }
                        ui.label(RichText::new("The Rust audio engine currently outputs MP3 and WAV. Other codecs fall back to MP3 with a visible status message.").color(self.palette.muted));
                        if let Some(existing) = self.config.encoders.iter_mut().find(|existing| existing.id == encoder.id) {
                            *existing = encoder;
                        }
                        ui.separator();
                        self.window_actions(ui, &mut action);
                    });
                });
            });
        self.show_encoders = open;
        if action == 1 {
            self.commit_edit();
            self.show_encoders = false;
        } else if action == 2 {
            self.cancel_edit();
        }
    }

    fn draw_settings_window(&mut self, ctx: &egui::Context) {
        if !self.show_settings {
            return;
        }
        let mut open = true;
        let mut action = 0;
        egui::Window::new("Settings")
            .open(&mut open)
            .default_size([900.0, 650.0])
            .show(ctx, |ui| {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(175.0);
                        for page in SettingsPage::ALL {
                            if ui
                                .selectable_label(self.settings_page == page, page.label())
                                .clicked()
                            {
                                self.settings_page = page;
                            }
                        }
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width());
                        ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.with_layout(Layout::top_down(egui::Align::Min), |ui| {
                                    ui.heading(self.settings_page.label());
                                    ui.separator();
                                    self.draw_settings_page(ui);
                                    ui.separator();
                                    self.window_actions(ui, &mut action);
                                });
                            });
                    });
                });
            });
        self.show_settings = open;
        if action == 1 {
            self.commit_edit();
            self.show_settings = false;
        } else if action == 2 {
            self.cancel_edit();
        }
    }

    fn draw_settings_page(&mut self, ui: &mut Ui) {
        match self.settings_page {
            SettingsPage::Audio => {
                Grid::new("audio-settings")
                    .num_columns(2)
                    .spacing([12.0, 9.0])
                    .show(ui, |ui| {
                        ui.label("Sample rate");
                        ComboBox::from_id_salt("audio-rate")
                            .selected_text(format!("{} Hz", self.config.audio.sample_rate))
                            .show_ui(ui, |ui| {
                                for rate in [44_100, 48_000, 96_000] {
                                    ui.selectable_value(
                                        &mut self.config.audio.sample_rate,
                                        rate,
                                        format!("{rate} Hz"),
                                    );
                                }
                            });
                        ui.end_row();
                        ui.label("Buffer size");
                        ui.add(
                            DragValue::new(&mut self.config.audio.buffer_ms)
                                .suffix(" ms")
                                .range(5..=500),
                        );
                        ui.end_row();
                        ui.label("Input 1");
                        ui.text_edit_singleline(&mut self.config.audio.input_1);
                        ui.end_row();
                        ui.label("Input 2");
                        ui.text_edit_singleline(&mut self.config.audio.input_2);
                        ui.end_row();
                        ui.label("Monitor device");
                        ui.text_edit_singleline(&mut self.config.audio.monitor);
                        ui.end_row();
                    });
                ui.collapsing("Routing", |ui| {
                    Grid::new("audio-routing")
                        .num_columns(2)
                        .spacing([12.0, 8.0])
                        .show(ui, |ui| {
                            for (label, value) in [
                                ("Input 1 left", &mut self.config.audio.input_1_left),
                                ("Input 1 right", &mut self.config.audio.input_1_right),
                                ("Input 2 left", &mut self.config.audio.input_2_left),
                                ("Input 2 right", &mut self.config.audio.input_2_right),
                                ("Monitor left", &mut self.config.audio.monitor_left),
                                ("Monitor right", &mut self.config.audio.monitor_right),
                            ] {
                                ui.label(label);
                                ui.add(DragValue::new(value).range(0..=8));
                                ui.end_row();
                            }
                        });
                    ui.checkbox(&mut self.config.audio.input_1_mono, "Input 1 mono");
                    ui.checkbox(&mut self.config.audio.input_2_mono, "Input 2 mono");
                    ui.horizontal(|ui| {
                        ui.label("Stream channels");
                        ComboBox::from_id_salt("stream-channels")
                            .selected_text(&self.config.audio.stream_channels)
                            .width(160.0)
                            .show_ui(ui, |ui| {
                                for value in ["Stereo", "Mono", "Dual mono"] {
                                    ui.selectable_value(
                                        &mut self.config.audio.stream_channels,
                                        value.into(),
                                        value,
                                    );
                                }
                            });
                    });
                    ui.horizontal(|ui| {
                        ui.label("Record channels");
                        ComboBox::from_id_salt("record-channels")
                            .selected_text(&self.config.audio.record_channels)
                            .width(160.0)
                            .show_ui(ui, |ui| {
                                for value in ["Stereo", "Mono", "Dual mono"] {
                                    ui.selectable_value(
                                        &mut self.config.audio.record_channels,
                                        value.into(),
                                        value,
                                    );
                                }
                            });
                    });
                });
                ui.collapsing("Auto ducking", |ui| {
                    ui.checkbox(&mut self.config.audio.auto_duck, "Enable auto ducking");
                    ui.label("Duck source");
                    ui.text_edit_singleline(&mut self.config.audio.duck_source);
                    ui.add(
                        Slider::new(&mut self.config.audio.duck_threshold_db, -60.0..=0.0)
                            .text("Threshold dB"),
                    );
                    ui.add(
                        Slider::new(&mut self.config.audio.duck_amount_db, 0.0..=40.0)
                            .text("Amount dB"),
                    );
                    ui.add(
                        Slider::new(&mut self.config.audio.duck_attack_ms, 0..=100)
                            .text("Attack ms"),
                    );
                    ui.add(
                        Slider::new(&mut self.config.audio.duck_release_ms, 0..=1000)
                            .text("Release ms"),
                    );
                });
                ui.collapsing("Signal detection", |ui| {
                    ui.add(
                        Slider::new(&mut self.config.audio.signal_threshold_db, -80.0..=0.0)
                            .text("Signal threshold dB"),
                    );
                    ui.add(
                        Slider::new(&mut self.config.audio.signal_duration_s, 0.0..=10.0)
                            .text("Signal duration s"),
                    );
                    ui.add(
                        Slider::new(&mut self.config.audio.silence_threshold_db, -80.0..=0.0)
                            .text("Silence threshold dB"),
                    );
                    ui.add(
                        Slider::new(&mut self.config.audio.silence_duration_s, 0.0..=60.0)
                            .text("Silence duration s"),
                    );
                });
            }
            SettingsPage::Stream => {
                ui.checkbox(
                    &mut self.config.stream.auto_start,
                    "Start streaming when BUTTno launches",
                );
                ui.checkbox(
                    &mut self.config.stream.start_on_signal,
                    "Start streaming when signal is detected",
                );
                ui.checkbox(
                    &mut self.config.stream.stop_on_silence,
                    "Stop streaming after silence",
                );
                ui.checkbox(
                    &mut self.config.stream.show_listeners,
                    "Show listener statistics",
                );
                ui.checkbox(
                    &mut self.config.stream.mute_other_sources,
                    "Mute other sources while streaming",
                );
                ui.add(
                    Slider::new(&mut self.config.stream.listener_refresh_s, 1..=120)
                        .text("Listener refresh seconds"),
                );
                ui.add(
                    Slider::new(&mut self.config.stream.reconnect_delay_s, 0.0..=60.0)
                        .text("Reconnect delay seconds"),
                );
                ui.horizontal(|ui| {
                    ui.label("Reconnect mode");
                    ComboBox::from_id_salt("reconnect-mode")
                        .selected_text(&self.config.stream.reconnect_mode)
                        .width(160.0)
                        .show_ui(ui, |ui| {
                            for mode in ["Normal", "Always", "Never"] {
                                ui.selectable_value(
                                    &mut self.config.stream.reconnect_mode,
                                    mode.into(),
                                    mode,
                                );
                            }
                        });
                });
                ui.separator();
                ui.label("Intro file");
                ui.horizontal(|ui| {
                    ui.label(self.config.stream.intro_file.to_string_lossy());
                    if ui.button("Choose").clicked()
                        && let Some(path) = rfd::FileDialog::new().pick_file()
                    {
                        self.config.stream.intro_file = path;
                    }
                });
                ui.checkbox(
                    &mut self.config.stream.play_intro,
                    "Play intro before streaming",
                );
                ui.label("Outro file");
                ui.horizontal(|ui| {
                    ui.label(self.config.stream.outro_file.to_string_lossy());
                    if ui.button("Choose").clicked()
                        && let Some(path) = rfd::FileDialog::new().pick_file()
                    {
                        self.config.stream.outro_file = path;
                    }
                });
                ui.checkbox(
                    &mut self.config.stream.play_outro,
                    "Play outro after streaming",
                );
            }
            SettingsPage::Record => {
                Grid::new("record-settings")
                    .num_columns(2)
                    .spacing([12.0, 9.0])
                    .show(ui, |ui| {
                        ui.label("Encoder");
                        ComboBox::from_id_salt("record-encoder")
                            .selected_text(
                                self.config
                                    .encoder(self.config.recording.encoder_id)
                                    .map(|encoder| encoder.name.as_str())
                                    .unwrap_or("Missing"),
                            )
                            .show_ui(ui, |ui| {
                                for encoder in &self.config.encoders {
                                    ui.selectable_value(
                                        &mut self.config.recording.encoder_id,
                                        encoder.id,
                                        &encoder.name,
                                    );
                                }
                            });
                        ui.end_row();
                        ui.label("Folder");
                        let mut folder = self.config.recording.folder.to_string_lossy().to_string();
                        if ui.text_edit_singleline(&mut folder).changed() {
                            self.config.recording.folder = folder.into();
                        }
                        ui.end_row();
                        ui.label("Filename pattern");
                        ui.text_edit_singleline(&mut self.config.recording.filename_pattern);
                        ui.end_row();
                        ui.label("Split every");
                        ui.add(
                            DragValue::new(&mut self.config.recording.split_minutes)
                                .suffix(" min")
                                .range(0..=1_440),
                        );
                        ui.end_row();
                    });
                ui.horizontal(|ui| {
                    if ui.button("Choose folder").clicked()
                        && let Some(path) = rfd::FileDialog::new().pick_folder()
                    {
                        self.config.recording.folder = path;
                    }
                    if ui.button("Open folder").clicked() {
                        self.open_recording_folder();
                    }
                });
                ui.checkbox(
                    &mut self.config.recording.sync_split_to_hour,
                    "Synchronize split to the hour",
                );
                ui.checkbox(
                    &mut self.config.recording.overwrite,
                    "Overwrite existing files",
                );
                ui.checkbox(
                    &mut self.config.recording.auto_start_launch,
                    "Start recording on launch",
                );
                ui.checkbox(
                    &mut self.config.recording.auto_start_connecting,
                    "Start recording when connecting",
                );
                ui.checkbox(
                    &mut self.config.recording.auto_start_connected,
                    "Start recording when connected",
                );
                ui.checkbox(
                    &mut self.config.recording.auto_stop_disconnected,
                    "Stop recording when disconnected",
                );
                ui.checkbox(
                    &mut self.config.recording.start_on_signal,
                    "Start recording on signal",
                );
                ui.checkbox(
                    &mut self.config.recording.stop_on_silence,
                    "Stop recording on silence",
                );
                ui.checkbox(
                    &mut self.config.recording.confirm_stop_shortcut,
                    "Confirm stop with keyboard shortcut",
                );
                ui.checkbox(
                    &mut self.config.recording.auto_delete,
                    "Automatically delete old recordings",
                );
                ui.add(
                    Slider::new(&mut self.config.recording.delete_older_days, 1..=365)
                        .text("Delete older than days"),
                );
            }
            SettingsPage::SongUpdate => {
                ui.add(
                    Slider::new(&mut self.config.song.update_interval_s, 1..=300)
                        .text("Update interval seconds"),
                );
                ui.checkbox(
                    &mut self.config.song.update_on_change,
                    "Update when the song changes",
                );
                ui.label("Fallback artist");
                ui.text_edit_singleline(&mut self.config.song.fallback_artist);
                ui.label("Fallback title");
                ui.text_edit_singleline(&mut self.config.song.fallback_title);
                ui.checkbox(
                    &mut self.config.song.remove_parentheses,
                    "Remove parentheses from titles",
                );
                ui.checkbox(
                    &mut self.config.song.uppercase,
                    "Convert metadata to uppercase",
                );
            }
            SettingsPage::SongProtocol => {
                ui.horizontal(|ui| {
                    ui.label("Protocol");
                    ComboBox::from_id_salt("song-protocol")
                        .selected_text(&self.config.song.protocol)
                        .width(160.0)
                        .show_ui(ui, |ui| {
                            for protocol in ["ICY", "Shoutcast v1", "Shoutcast v2", "RTMP"] {
                                ui.selectable_value(
                                    &mut self.config.song.protocol,
                                    protocol.into(),
                                    protocol,
                                );
                            }
                        });
                });
                ui.label(RichText::new("Icecast and Shoutcast metadata are sent through the server admin endpoint.").color(self.palette.muted));
            }
            SettingsPage::AudioPlayer => {
                ui.checkbox(&mut self.config.player.auto_crossfade, "Auto crossfade");
                ui.add(
                    Slider::new(&mut self.config.player.crossfade_s, 0.0..=30.0)
                        .text("Crossfade seconds"),
                );
                ui.checkbox(&mut self.config.player.repeat_show, "Repeat show list");
                ui.checkbox(&mut self.config.player.sequential, "Sequential playback");
                ui.checkbox(&mut self.config.player.gapless, "Gapless playback");
                ui.label("Monitor device");
                ui.text_edit_singleline(&mut self.config.player.monitor_device);
            }
            SettingsPage::NetworkControl => {
                ui.checkbox(&mut self.config.network.enabled, "Enable network control");
                ui.checkbox(
                    &mut self.config.network.allow_remote,
                    "Allow remote connections",
                );
                ui.checkbox(
                    &mut self.config.network.require_token,
                    "Require access token",
                );
                ui.add(DragValue::new(&mut self.config.network.port).range(1..=65_535));
                ui.label("Access token");
                ui.add(TextEdit::singleline(&mut self.config.network.token).password(true));
                ui.label(RichText::new("Network control settings are stored but the listener is not implemented in this build.").color(self.palette.muted));
            }
            SettingsPage::MidiControl => {
                ui.checkbox(&mut self.config.midi.enabled, "Enable MIDI control");
                ui.checkbox(&mut self.config.midi.learn_mode, "MIDI learn mode");
                ui.label("Device");
                ui.text_edit_singleline(&mut self.config.midi.device);
                ui.label(
                    RichText::new("MIDI mappings are stored for configuration only.")
                        .color(self.palette.muted),
                );
                for (index, mapping) in self.config.midi.mappings.iter_mut().enumerate() {
                    ui.label(format!("Mapping {}", index + 1));
                    ui.text_edit_singleline(mapping);
                }
                if ui.button("Add mapping").clicked() {
                    self.config.midi.mappings.push(String::new());
                }
            }
            SettingsPage::ButtLink => {
                ui.checkbox(&mut self.config.butt_link.enabled, "Enable BUTTno Link");
                ui.label("Host");
                ui.text_edit_singleline(&mut self.config.butt_link.host);
                ui.add(DragValue::new(&mut self.config.butt_link.port).range(1..=65_535));
                ui.label("Room");
                ui.text_edit_singleline(&mut self.config.butt_link.room);
                ui.label("Username");
                ui.text_edit_singleline(&mut self.config.butt_link.username);
                ui.label("Password");
                ui.add(TextEdit::singleline(&mut self.config.butt_link.password).password(true));
                ui.label(
                    RichText::new("BUTTno Link transport is not implemented in this build.")
                        .color(self.palette.muted),
                );
            }
            SettingsPage::Notifications => {
                ui.checkbox(&mut self.config.notifications.connect, "Connected");
                ui.checkbox(&mut self.config.notifications.disconnect, "Disconnected");
                ui.checkbox(
                    &mut self.config.notifications.recording,
                    "Recording started or stopped",
                );
                ui.checkbox(&mut self.config.notifications.errors, "Errors");
                ui.checkbox(
                    &mut self.config.notifications.sound,
                    "Play notification sounds",
                );
            }
            SettingsPage::Security => {
                ui.checkbox(
                    &mut self.config.security.lock_while_streaming,
                    "Lock controls while streaming",
                );
                ui.checkbox(
                    &mut self.config.security.require_password,
                    "Require password",
                );
                ui.label("Password");
                ui.add(TextEdit::singleline(&mut self.config.security.password).password(true));
                ui.checkbox(
                    &mut self.config.security.hide_passwords,
                    "Hide passwords by default",
                );
            }
            SettingsPage::Misc => {
                ui.label(
                    RichText::new("Appearance")
                        .size(15.0)
                        .strong()
                        .color(self.palette.text),
                );
                ui.horizontal(|ui| {
                    ui.label("Theme");
                    ComboBox::from_id_salt("theme-select")
                        .selected_text(self.config.misc.theme.label())
                        .width(160.0)
                        .show_ui(ui, |ui| {
                            for theme in [
                                ThemePreference::System,
                                ThemePreference::Light,
                                ThemePreference::Dark,
                            ] {
                                ui.selectable_value(
                                    &mut self.config.misc.theme,
                                    theme,
                                    theme.label(),
                                );
                            }
                        });
                });
                ui.label(
                    RichText::new("Follow macOS or choose a fixed theme.")
                        .size(12.5)
                        .color(self.palette.muted),
                );
                ui.separator();
                ui.checkbox(&mut self.config.misc.start_minimized, "Start minimized");
                ui.checkbox(
                    &mut self.config.misc.confirm_quit,
                    "Confirm before quitting",
                );
                ui.checkbox(&mut self.config.misc.check_updates, "Check for updates");
                ui.horizontal(|ui| {
                    ui.label("Language");
                    ComboBox::from_id_salt("language-select")
                        .selected_text(&self.config.misc.language)
                        .width(160.0)
                        .show_ui(ui, |ui| {
                            for language in ["English", "Deutsch", "Francais", "Espanol"] {
                                ui.selectable_value(
                                    &mut self.config.misc.language,
                                    language.into(),
                                    language,
                                );
                            }
                        });
                });
                ui.horizontal(|ui| {
                    ui.label("Log level");
                    ComboBox::from_id_salt("log-level-select")
                        .selected_text(&self.config.misc.log_level)
                        .width(160.0)
                        .show_ui(ui, |ui| {
                            for level in ["Trace", "Debug", "Info", "Warning", "Error"] {
                                ui.selectable_value(
                                    &mut self.config.misc.log_level,
                                    level.into(),
                                    level,
                                );
                            }
                        });
                });
            }
        }
    }

    fn draw_player_window(&mut self, ctx: &egui::Context) {
        if !self.show_player {
            return;
        }
        let mut open = true;
        egui::Window::new("Audio Player")
            .open(&mut open)
            .default_size([1080.0, 720.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Start Show").strong())
                                .fill(self.palette.accent)
                                .min_size(Vec2::new(120.0, 36.0)),
                        )
                        .clicked()
                    {
                        self.show_running = true;
                        self.show_started = Some(std::time::Instant::now());
                        if !self.show_list.is_empty() && self.decks[self.active_deck].path.is_none()
                        {
                            self.play_next_show_track();
                        }
                    }
                    if ui
                        .add(egui::Button::new("Stop Show").min_size(Vec2::new(110.0, 36.0)))
                        .clicked()
                    {
                        self.show_running = false;
                        self.show_started = None;
                    }
                    let elapsed = self
                        .show_started
                        .map(|started| started.elapsed().as_secs_f64())
                        .unwrap_or(0.0);
                    ui.label(
                        RichText::new(format!("Show Time  {}", format_time(elapsed))).strong(),
                    );
                    ui.checkbox(&mut self.config.player.auto_crossfade, "Auto crossfade");
                    ui.add(
                        Slider::new(&mut self.config.player.crossfade_s, 0.0..=30.0)
                            .text("seconds"),
                    );
                });
                ui.separator();
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(290.0);
                        section_heading(ui, "Show List", self.palette);
                        ui.horizontal(|ui| {
                            if ui.button("Add files").clicked()
                                && let Some(paths) = rfd::FileDialog::new()
                                    .add_filter(
                                        "Audio",
                                        &[
                                            "mp3", "m4a", "aac", "wav", "flac", "ogg", "opus",
                                            "aiff",
                                        ],
                                    )
                                    .pick_files()
                            {
                                for path in paths {
                                    if !self.show_list.contains(&path) {
                                        self.show_list.push(path.clone());
                                        self.add_library_path(path);
                                    }
                                }
                            }
                            if ui.button("Clear").clicked() {
                                self.show_list.clear();
                                self.show_index = 0;
                            }
                        });
                        ScrollArea::vertical()
                            .max_height(220.0)
                            .id_salt("show-list")
                            .show(ui, |ui| {
                                let show_list = self.show_list.clone();
                                for (index, path) in show_list.iter().enumerate() {
                                    ui.horizontal(|ui| {
                                        if ui
                                            .selectable_label(
                                                self.show_index == index,
                                                path.file_name()
                                                    .and_then(|name| name.to_str())
                                                    .unwrap_or("Track"),
                                            )
                                            .clicked()
                                        {
                                            self.show_index = index;
                                            self.load_track(self.active_deck, path.clone(), false);
                                        }
                                        if ui.button("x").clicked() {
                                            self.show_list.remove(index);
                                        }
                                    });
                                }
                            });
                        ui.separator();
                        section_heading(ui, "Library", self.palette);
                        ScrollArea::vertical()
                            .max_height(180.0)
                            .id_salt("library-list")
                            .show(ui, |ui| {
                                let library = self.library.clone();
                                for track in library {
                                    ui.horizontal(|ui| {
                                        let subtitle = if track.artist.is_empty() {
                                            track.title.clone()
                                        } else {
                                            format!("{} - {}", track.artist, track.title)
                                        };
                                        ui.label(format!(
                                            "{subtitle}  {}",
                                            format_time(track.duration)
                                        ));
                                        if ui.small_button("A").clicked() {
                                            self.load_track(0, track.path.clone(), false);
                                        }
                                        if ui.small_button("B").clicked() {
                                            self.load_track(1, track.path.clone(), false);
                                        }
                                    });
                                }
                            });
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_top(|ui| {
                            self.draw_deck(ui, 0);
                            self.draw_deck(ui, 1);
                        });
                        ui.separator();
                        ui.label("Crossfader");
                        ui.add(Slider::new(&mut self.crossfader, 0.0..=100.0).show_value(true));
                        ui.horizontal(|ui| {
                            ui.label("A");
                            ui.add_space(ui.available_width() - 24.0);
                            ui.label("B");
                        });
                        ui.separator();
                        section_heading(ui, "Soundboard", self.palette);
                        ui.horizontal(|ui| {
                            for index in 0..4 {
                                let name = self.soundboard[index]
                                    .as_ref()
                                    .and_then(|path| path.file_name())
                                    .and_then(|name| name.to_str())
                                    .unwrap_or("Empty");
                                if ui
                                    .add(
                                        egui::Button::new(format!("{}\n{}", index + 1, name))
                                            .min_size(Vec2::new(130.0, 56.0)),
                                    )
                                    .clicked()
                                {
                                    self.play_soundboard(index);
                                }
                            }
                        });
                    });
                });
            });
        self.show_player = open;
    }

    fn draw_deck(&mut self, ui: &mut Ui, index: usize) {
        ui.vertical(|ui| {
            ui.set_width((ui.available_width() - 8.0).max(240.0));
            frame(self.palette.panel, self.palette.border, 16, 16).show(ui, |ui| {
                ui.label(
                    RichText::new(if index == 0 { "DECK A" } else { "DECK B" })
                        .size(12.0)
                        .color(self.palette.muted),
                );
                ui.label(RichText::new(&self.decks[index].title).size(18.0).strong());
                ui.label(
                    RichText::new(&self.decks[index].artist)
                        .size(13.0)
                        .color(self.palette.muted),
                );
                let progress = if self.decks[index].duration > 0.0 {
                    (self.decks[index].position / self.decks[index].duration).clamp(0.0, 1.0) as f32
                } else {
                    0.0
                };
                waveform(
                    ui,
                    (ui.available_width() - 4.0).max(220.0),
                    86.0,
                    self.decks[index].waveform_seed,
                    progress,
                    self.palette,
                );
                ui.horizontal(|ui| {
                    ui.label(format_time(self.decks[index].position));
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(format_time(self.decks[index].duration));
                    });
                });
                ui.horizontal(|ui| {
                    if ui.button("Load").clicked() {
                        self.choose_track(index);
                    }
                    let playing = self.decks[index]
                        .player
                        .as_ref()
                        .is_some_and(|player| !player.is_paused() && !player.empty());
                    if ui
                        .add_enabled(
                            self.decks[index].player.is_some(),
                            egui::Button::new(if playing { "Pause" } else { "Play" }),
                        )
                        .clicked()
                        && let Some(player) = &self.decks[index].player
                    {
                        if playing {
                            player.pause();
                        } else {
                            player.play();
                        }
                    }
                    if ui
                        .add_enabled(
                            self.decks[index].player.is_some(),
                            egui::Button::new("Stop"),
                        )
                        .clicked()
                    {
                        if let Some(player) = &self.decks[index].player {
                            player.stop();
                            player.clear();
                        }
                        self.decks[index].position = 0.0;
                    }
                    if ui
                        .checkbox(&mut self.decks[index].repeat, "Repeat")
                        .changed()
                    {}
                });
                ui.label("Volume");
                ui.add(
                    Slider::new(&mut self.config.mixer[2].gain_db, -60.0..=12.0).show_value(true),
                );
            });
        });
    }

    fn add_library_path(&mut self, path: PathBuf) {
        if self.library.iter().any(|track| track.path == path) {
            return;
        }
        let filename = path
            .file_stem()
            .and_then(|name| name.to_str())
            .unwrap_or("Track")
            .to_string();
        let (title, artist) = filename.split_once(" - ").map_or_else(
            || (filename.clone(), String::new()),
            |(artist, title)| (title.to_string(), artist.to_string()),
        );
        self.library.push(Track {
            path,
            title,
            artist,
            duration: 0.0,
        });
    }

    pub(crate) fn play_next_show_track(&mut self) {
        if self.show_list.is_empty() {
            self.show_running = false;
            return;
        }
        if self.show_index >= self.show_list.len() {
            if self.config.player.repeat_show {
                self.show_index = 0;
            } else {
                self.show_running = false;
                return;
            }
        }
        let deck = 1 - self.active_deck;
        let path = self.show_list[self.show_index].clone();
        self.load_track(deck, path, false);
        self.show_index += 1;
    }

    fn draw_scheduler_window(&mut self, ctx: &egui::Context) {
        if !self.show_scheduler {
            return;
        }
        let mut open = true;
        let mut action = 0;
        egui::Window::new("Scheduler")
            .open(&mut open)
            .default_size([820.0, 560.0])
            .show(ctx, |ui| {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(230.0);
                        ui.horizontal(|ui| {
                            if ui.button("Add").clicked() {
                                self.add_schedule();
                            }
                            if ui.button("Delete").clicked() {
                                self.config
                                    .scheduler
                                    .retain(|event| event.id != self.selected_schedule);
                                self.selected_schedule = self
                                    .config
                                    .scheduler
                                    .first()
                                    .map(|event| event.id)
                                    .unwrap_or(0);
                            }
                        });
                        ScrollArea::vertical()
                            .id_salt("schedule-list")
                            .show(ui, |ui| {
                                let events = self.config.scheduler.clone();
                                for event in events {
                                    if ui
                                        .selectable_label(
                                            self.selected_schedule == event.id,
                                            format!("{}  {}", event.time, event.name),
                                        )
                                        .clicked()
                                    {
                                        self.selected_schedule = event.id;
                                    }
                                }
                            });
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        let Some(mut event) = self
                            .config
                            .scheduler
                            .iter()
                            .find(|event| event.id == self.selected_schedule)
                            .cloned()
                        else {
                            ui.label("Select or add a scheduled event.");
                            return;
                        };
                        Grid::new("schedule-form")
                            .num_columns(2)
                            .spacing([12.0, 10.0])
                            .show(ui, |ui| {
                                ui.label("Name");
                                ui.text_edit_singleline(&mut event.name);
                                ui.end_row();
                                ui.label("Action");
                                ComboBox::from_id_salt("schedule-action")
                                    .selected_text(event.action.label())
                                    .show_ui(ui, |ui| {
                                        for action in [
                                            ScheduleAction::StartStreaming,
                                            ScheduleAction::StopStreaming,
                                            ScheduleAction::StartRecording,
                                            ScheduleAction::StopRecording,
                                            ScheduleAction::StartShow,
                                            ScheduleAction::StopShow,
                                        ] {
                                            ui.selectable_value(
                                                &mut event.action,
                                                action,
                                                action.label(),
                                            );
                                        }
                                    });
                                ui.end_row();
                                ui.label("Time");
                                ui.add(TextEdit::singleline(&mut event.time).desired_width(100.0));
                                ui.end_row();
                            });
                        ui.checkbox(&mut event.enabled, "Enabled");
                        ui.horizontal(|ui| {
                            for (index, day) in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
                                .iter()
                                .enumerate()
                            {
                                ui.checkbox(&mut event.days[index], *day);
                            }
                        });
                        if let Some(existing) = self
                            .config
                            .scheduler
                            .iter_mut()
                            .find(|existing| existing.id == event.id)
                        {
                            *existing = event;
                        }
                        ui.separator();
                        self.window_actions(ui, &mut action);
                    });
                });
            });
        self.show_scheduler = open;
        if action == 1 {
            self.commit_edit();
            self.show_scheduler = false;
        } else if action == 2 {
            self.cancel_edit();
        }
    }

    fn draw_mixer_window(&mut self, ctx: &egui::Context) {
        if !self.show_mixer {
            return;
        }
        let mut open = true;
        let mut action = 0;
        egui::Window::new("Mixer")
            .open(&mut open)
            .default_size([960.0, 520.0])
            .show(ctx, |ui| {
                ScrollArea::horizontal().show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        for index in 0..self.config.mixer.len() {
                            ui.vertical(|ui| {
                                ui.set_width(104.0);
                                ui.label(
                                    RichText::new(&self.config.mixer[index].name)
                                        .size(12.0)
                                        .strong(),
                                );
                                vu_meter(
                                    ui,
                                    self.audio.peak_db(),
                                    self.audio.rms_db(),
                                    220.0,
                                    self.palette,
                                );
                                vertical_fader(
                                    ui,
                                    &mut self.config.mixer[index].gain_db,
                                    -60.0,
                                    12.0,
                                    180.0,
                                );
                                ui.label(format!("{:.1} dB", self.config.mixer[index].gain_db));
                                if ui
                                    .add_enabled(
                                        index < 7,
                                        egui::Button::new("M")
                                            .selected(self.config.mixer[index].muted),
                                    )
                                    .clicked()
                                {
                                    self.config.mixer[index].muted =
                                        !self.config.mixer[index].muted;
                                }
                                if ui
                                    .add_enabled(
                                        index < 7,
                                        egui::Button::new("MON")
                                            .selected(self.config.mixer[index].monitor),
                                    )
                                    .clicked()
                                {
                                    self.config.mixer[index].monitor =
                                        !self.config.mixer[index].monitor;
                                }
                            });
                            ui.separator();
                        }
                    });
                });
                ui.separator();
                ui.label("Input 1 / Input 2 crossfader");
                ui.add(Slider::new(&mut self.crossfader, 0.0..=100.0));
                self.window_actions(ui, &mut action);
            });
        self.show_mixer = open;
        if action == 1 {
            self.commit_edit();
            self.show_mixer = false;
        } else if action == 2 {
            self.cancel_edit();
        }
    }

    fn draw_effects_window(&mut self, ctx: &egui::Context) {
        if !self.show_effects {
            return;
        }
        let mut open = true;
        let mut action = 0;
        egui::Window::new("Effects")
            .open(&mut open)
            .default_size([960.0, 650.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.selectable_label(self.effects_tab == 0, "Built-in effects").clicked() {
                        self.effects_tab = 0;
                    }
                    if ui.selectable_label(self.effects_tab == 1, "VST3 plugins").clicked() {
                        self.effects_tab = 1;
                    }
                });
                ui.separator();
                ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    if self.effects_tab == 1 {
                        ui.label(RichText::new("VST3 plugin hosting is not available in this Rust build.").color(self.palette.muted));
                    } else {
                        ui.horizontal(|ui| {
                            ui.label("Order");
                            ComboBox::from_id_salt("effect-order").selected_text(if self.effect_order == 0 { "EQ > Compressor > Limiter" } else { "Compressor > EQ > Limiter" }).show_ui(ui, |ui| {
                                ui.selectable_value(&mut self.effect_order, 0, "EQ > Compressor > Limiter");
                                ui.selectable_value(&mut self.effect_order, 1, "Compressor > EQ > Limiter");
                            });
                            ui.label("Routing");
                            ComboBox::from_id_salt("effect-routing").selected_text(if self.effect_routing == 0 { "Streaming" } else { "Streaming + Recording" }).show_ui(ui, |ui| {
                                ui.selectable_value(&mut self.effect_routing, 0, "Streaming");
                                ui.selectable_value(&mut self.effect_routing, 1, "Streaming + Recording");
                            });
                        });
                        ui.separator();
                        section_heading(ui, "10-band equalizer", self.palette);
                        ui.horizontal(|ui| {
                            if ui.button("Flat").clicked() { self.config.dsp.eq = [0.0; 10]; }
                            if ui.button("Voice").clicked() { self.config.dsp.eq = [-2.0, -1.0, 1.0, 3.0, 5.0, 4.0, 2.0, 0.0, -1.0, -2.0]; }
                            if ui.button("Music").clicked() { self.config.dsp.eq = [3.5, 6.5, 5.0, 0.0, 2.5, 3.5, 6.0, 4.5, 4.0, 0.0]; }
                        });
                        ui.horizontal_top(|ui| {
                            let frequencies = ["31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"];
                            for (index, frequency) in frequencies.iter().enumerate() {
                                ui.vertical(|ui| {
                                    ui.set_width(72.0);
                                    ui.label(RichText::new(format!("{:+.1}", self.config.dsp.eq[index])).size(11.0));
                                    vertical_fader(ui, &mut self.config.dsp.eq[index], -18.0, 18.0, 150.0);
                                    ui.label(RichText::new(*frequency).size(11.0).color(self.palette.muted));
                                });
                            }
                        });
                        ui.separator();
                        section_heading(ui, "Compressor", self.palette);
                        ui.checkbox(&mut self.config.dsp.compressor_enabled, "Enabled");
                        ui.add(Slider::new(&mut self.config.dsp.compressor_threshold_db, -60.0..=0.0).text("Threshold dB"));
                        ui.add(Slider::new(&mut self.config.dsp.compressor_ratio, 1.0..=20.0).text("Ratio"));
                        ui.add(Slider::new(&mut self.config.dsp.compressor_attack_ms, 0.1..=100.0).text("Attack ms"));
                        ui.add(Slider::new(&mut self.config.dsp.compressor_release_ms, 1.0..=1000.0).text("Release ms"));
                        ui.add(Slider::new(&mut self.config.dsp.compressor_makeup_db, -12.0..=24.0).text("Makeup dB"));
                        ui.separator();
                        section_heading(ui, "Limiter", self.palette);
                        ui.checkbox(&mut self.config.dsp.limiter_enabled, "Enabled");
                        ui.add(Slider::new(&mut self.config.dsp.limiter_ceiling_db, -12.0..=0.0).text("Ceiling dB"));
                        ui.add(Slider::new(&mut self.config.dsp.limiter_attack_ms, 0.1..=100.0).text("Attack ms"));
                        ui.add(Slider::new(&mut self.config.dsp.limiter_release_ms, 1.0..=1000.0).text("Release ms"));
                        ui.label(RichText::new("Master gain, compression, and limiting affect captured audio. EQ controls are stored but not applied by this build.").color(self.palette.muted));
                    }
                    ui.separator();
                    self.window_actions(ui, &mut action);
                });
            });
        self.show_effects = open;
        if action == 1 {
            self.commit_edit();
            self.show_effects = false;
        } else if action == 2 {
            self.cancel_edit();
        }
    }
}
