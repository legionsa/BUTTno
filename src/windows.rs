use crate::app::ButtApp;
use crate::audio;
use crate::engine;
use crate::model::{
    Codec, MIXER_MASTER, MidiCcMode, MidiCommand, MidiMapping, MidiMessageType, ScheduleAction,
    ServerType, SettingsPage, ThemePreference,
};
use crate::widgets::*;
use eframe::egui::{
    self, Align, Align2, Color32, ComboBox, DragValue, Layout, RichText, ScrollArea, Slider,
    TextEdit, Ui, Vec2,
};
use std::path::PathBuf;
use std::time::Duration;

impl ButtApp {
    pub(crate) fn draw_windows(&mut self, ctx: &egui::Context) {
        self.draw_log_window(ctx);
        self.draw_settings_window(ctx);
        self.draw_station_manager(ctx);
        self.draw_server_manager(ctx);
        self.draw_encoder_manager(ctx);
        self.draw_player_window(ctx);
        self.draw_scheduler_window(ctx);
        self.draw_mixer_window(ctx);
        self.draw_effects_window(ctx);
        self.draw_modals(ctx);
    }

    fn draw_log_window(&mut self, ctx: &egui::Context) {
        if !self.show_log {
            return;
        }
        let mut open = true;
        egui::Window::new("Log")
            .open(&mut open)
            .default_size([230.0, 200.0])
            .min_size([200.0, 110.0])
            .max_width(250.0)
            .default_pos([806.0, 445.0])
            .show(ctx, |ui| {
                ScrollArea::vertical().stick_to_bottom(true).show(ui, |ui| {
                    if self.log.is_empty() {
                        ui.label(
                            RichText::new("No log entries yet.")
                                .size(11.0)
                                .color(self.palette.muted),
                        );
                    }
                    for line in &self.log {
                        ui.add(
                            egui::Label::new(
                                RichText::new(line)
                                    .size(10.5)
                                    .monospace()
                                    .color(self.palette.muted),
                            )
                            .wrap(),
                        );
                    }
                });
            });
        if !open {
            self.show_log = false;
        }
    }

    fn draw_modals(&mut self, ctx: &egui::Context) {
        if self.locked {
            let mut unlock = false;
            egui::Window::new("Unlock BUTTno")
                .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.set_width(320.0);
                    ui.label("BUTTno is locked. Enter the password to continue.");
                    let edit = ui.add(
                        TextEdit::singleline(&mut self.password_input)
                            .password(true)
                            .hint_text("Password")
                            .desired_width(280.0),
                    );
                    if self.password_error {
                        ui.label(RichText::new("Incorrect password").color(self.palette.danger));
                    }
                    if edit.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                        unlock = true;
                    }
                    if ui.button("Unlock").clicked() {
                        unlock = true;
                    }
                });
            if unlock {
                if self.password_input == self.config.security.password {
                    self.locked = false;
                    self.password_error = false;
                    self.password_input.clear();
                } else {
                    self.password_error = true;
                }
            }
            return;
        }
        if let Some((server_id, message)) = self.certificate_prompt.clone() {
            let mut trust = false;
            let mut reject = false;
            egui::Window::new("TLS Certificate")
                .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.set_width(460.0);
                    ui.label(RichText::new("The server certificate is not trusted.").strong());
                    ui.label(message);
                    ui.label("Trust this certificate and connect anyway?");
                    ui.horizontal(|ui| {
                        if button_with_icon(
                            ui,
                            None,
                            "Trust certificate",
                            ButtonKind::Primary,
                            self.palette,
                        )
                        .clicked()
                        {
                            trust = true;
                        }
                        if ui.button("Do not trust").clicked() {
                            reject = true;
                        }
                    });
                });
            if trust {
                self.trust_certificate(server_id);
            } else if reject {
                self.certificate_prompt = None;
            }
        }
        if self.show_confirm_stop {
            let mut confirm = false;
            let mut cancel = false;
            egui::Window::new("Stop recording?")
                .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.label("Stop the current recording?");
                    ui.horizontal(|ui| {
                        if button_with_icon(
                            ui,
                            None,
                            "Stop recording",
                            ButtonKind::Destructive,
                            self.palette,
                        )
                        .clicked()
                        {
                            confirm = true;
                        }
                        if ui.button("Cancel").clicked() {
                            cancel = true;
                        }
                    });
                });
            if confirm {
                self.stop_recording();
                self.show_confirm_stop = false;
            } else if cancel {
                self.show_confirm_stop = false;
            }
        }
        if self.show_confirm_disconnect {
            let mut confirm = false;
            let mut cancel = false;
            egui::Window::new("Disconnect all stations?")
                .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.label("Disconnect all enabled stations from their servers?");
                    ui.horizontal(|ui| {
                        if button_with_icon(
                            ui,
                            None,
                            "Disconnect all",
                            ButtonKind::Destructive,
                            self.palette,
                        )
                        .clicked()
                        {
                            confirm = true;
                        }
                        if ui.button("Cancel").clicked() {
                            cancel = true;
                        }
                    });
                });
            if confirm {
                self.show_confirm_disconnect = false;
                self.disconnect_all();
            } else if cancel {
                self.show_confirm_disconnect = false;
            }
        }
        if self.show_microphone_prompt {
            let mut open_settings = false;
            let mut retry = false;
            let mut close = false;
            egui::Window::new("Microphone permission")
                .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.set_width(460.0);
                    ui.label(
                        RichText::new("BUTTno needs microphone access")
                            .size(15.0)
                            .strong(),
                    );
                    ui.label(
                        "Windows release builds (Windows 10 and Windows 11, including 24H2/25H2) do not show a per-app microphone prompt for desktop apps, so BUTTno asks here first and probes the default microphone. Open Windows Settings > Privacy & security > Microphone, turn on Let desktop apps access your microphone, then return and retry. If the probe reports MMRESULT 11 while those toggles are on, a security suite (Kaspersky, ESET, Avast, McAfee, etc.) is blocking BUTTno's microphone access: allow BUTTno in its microphone protection. Security policies that block unsigned apps require the signed build.",
                    );
                    if let Some(probe) = self.audio.probe_status() {
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!("Microphone probe: {probe}"))
                                    .size(11.0)
                                    .color(self.palette.muted),
                            )
                            .wrap(),
                        );
                    }
                    if !self.windows_mic_status.is_empty() {
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!(
                                    "Detected: {}",
                                    self.windows_mic_status
                                ))
                                .size(11.0)
                                .color(self.palette.muted),
                            )
                            .wrap(),
                        );
                    }
                    ui.horizontal(|ui| {
                        if button_with_icon(
                            ui,
                            None,
                            "Open Microphone settings",
                            ButtonKind::Primary,
                            self.palette,
                        )
                        .clicked()
                        {
                            open_settings = true;
                        }
                        if button_with_icon(
                            ui,
                            None,
                            "Retry microphone",
                            ButtonKind::Secondary,
                            self.palette,
                        )
                        .clicked()
                        {
                            retry = true;
                        }
                        if ui.button("Not now").clicked() {
                            close = true;
                        }
                    });
                });
            if open_settings {
                self.open_microphone_settings();
                self.show_microphone_prompt = false;
            } else if retry {
                self.audio.restart_capture();
                self.refresh_windows_microphone_status();
                self.show_microphone_prompt = false;
                self.show_toast("Retrying microphone capture", false);
            } else if close {
                self.show_microphone_prompt = false;
                self.config.misc.windows_microphone_prompted = true;
            }
        }
        if self.show_confirm_quit {
            let mut quit = false;
            let mut cancel = false;
            egui::Window::new("Quit BUTTno?")
                .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    if self.any_connected() || self.is_recording() {
                        ui.label("Streaming or recording is still active.");
                    }
                    ui.label("Are you sure you want to quit?");
                    ui.horizontal(|ui| {
                        if button_with_icon(ui, None, "Quit", ButtonKind::Destructive, self.palette)
                            .clicked()
                        {
                            quit = true;
                        }
                        if ui.button("Cancel").clicked() {
                            cancel = true;
                        }
                    });
                });
            if quit {
                self.show_confirm_quit = false;
                self.disconnect_all();
                self.stop_recording();
                self.quit_requested = true;
            } else if cancel {
                self.show_confirm_quit = false;
            }
        }
        if self.help_visible {
            let mut open = true;
            egui::Window::new("BUTTno help")
                .open(&mut open)
                .default_size([520.0, 420.0])
                .show(ctx, |ui| {
                    ScrollArea::vertical().show(ui, |ui| {
                        ui.heading("Keyboard shortcuts");
                        ui.label(
                            "Cmd/Ctrl+Shift+C: connect all enabled stations. Cmd/Ctrl+Shift+D: disconnect all enabled stations (asks for confirmation). Cmd/Ctrl+Shift+R: start recording. Cmd/Ctrl+Shift+S: stop recording (asks for confirmation).",
                        );
                        ui.separator();
                        ui.heading("Stations");
                        ui.label(
                            "Use each station checkbox in the Stations list or Station Manager to enable or disable it. Disabled stations are ignored by Connect All and Disconnect All and are disconnected when disabled.",
                        );
                        ui.separator();
                        ui.heading("Broadcast delay (safety buffer)");
                        ui.label(
                            "Enable Broadcast delay in the main window to delay the outgoing stream. If something goes wrong, press CUT (or send -C via the command server) to discard the buffered seconds and silence the stream while the buffer refills. Go live bypasses the delay immediately; Re-arm starts a fresh delayed window; Mute silences the stream output.",
                        );
                        ui.separator();
                        ui.heading("Command line control");
                        ui.label(
                            "-s [name] start, -d stop, -r start recording, -t stop recording, -n split recording, -q quit, -u <song> update song, -M/-m/-O/-o thresholds, -S status, -C cut delay, -D <seconds> set delay.",
                        );
                        ui.separator();
                        ui.heading("Midnight song safety");
                        ui.label(
                            "Song metadata is updated via Icecast /admin/metadata or Shoutcast /admin.cgi. Automatic sources support a song file, a URL and Music/Spotify/Vox player metadata with optional delay, prefix and suffix.",
                        );
                    });
                });
            if !open {
                self.help_visible = false;
            }
        }
    }

    fn draw_settings_window(&mut self, ctx: &egui::Context) {
        if !self.show_settings {
            return;
        }
        let mut open = self.show_settings;
        let mut commit = false;
        let mut cancel = false;
        let mut window = egui::Window::new("Settings")
            .open(&mut open)
            .default_size([900.0, 540.0])
            .min_width(840.0)
            .min_height(420.0);
        if self.config.misc.attach_settings {
            window = window.anchor(Align2::RIGHT_TOP, [-8.0, 80.0]);
        }
        window.show(ctx, |ui| {
            egui::TopBottomPanel::bottom("settings-footer")
                .resizable(false)
                .exact_height(40.0)
                .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(0, 8)))
                .show_inside(ui, |ui| {
                    ui.horizontal(|ui| {
                        if button_with_icon(ui, None, "Save", ButtonKind::Primary, self.palette)
                            .clicked()
                        {
                            commit = true;
                        }
                        if ui.button("Cancel").clicked() {
                            cancel = true;
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new("Changes apply after Save")
                                    .size(11.0)
                                    .color(self.palette.muted),
                            );
                        });
                    });
                });
            egui::SidePanel::left("settings-navigation")
                .resizable(false)
                .exact_width(160.0)
                .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(0, 0)))
                .show_inside(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 3.0);
                    for page in SettingsPage::ALL {
                        if list_row(ui, page.label(), self.settings_page == page, self.palette)
                            .clicked()
                        {
                            self.settings_page = page;
                        }
                    }
                });
            egui::CentralPanel::default()
                .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 0)))
                .show_inside(ui, |ui| {
                    ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| match self.settings_page {
                            SettingsPage::Audio => self.settings_audio(ui),
                            SettingsPage::Stream => self.settings_stream(ui),
                            SettingsPage::Record => self.settings_record(ui),
                            SettingsPage::SongUpdate => self.settings_song_update(ui),
                            SettingsPage::SongProtocol => self.settings_song_protocol(ui),
                            SettingsPage::AudioPlayer => self.settings_player(ui),
                            SettingsPage::NetworkControl => self.settings_network(ui),
                            SettingsPage::MidiControl => self.settings_midi(ui),
                            SettingsPage::Tls => self.settings_tls(ui),
                            SettingsPage::Notifications => self.settings_notifications(ui),
                            SettingsPage::Security => self.settings_security(ui),
                            SettingsPage::Misc => self.settings_misc(ui),
                            SettingsPage::Updates => self.settings_update(ui),
                            SettingsPage::ButtLink => self.settings_butt_link(ui),
                        });
                });
        });
        self.show_settings = open;
        if commit {
            self.commit_edit();
        } else if cancel {
            self.cancel_edit();
        }
    }

    fn settings_audio(&mut self, ui: &mut Ui) {
        let palette = self.palette;
        section_heading(ui, "Audio devices", palette);
        ui.horizontal(|ui| {
            if ui.button("Update device list").clicked() {
                self.audio_devices = audio::input_device_options();
                self.output_devices = audio::output_device_names();
            }
            ComboBox::from_id_salt("remember-by")
                .selected_text(self.config.audio.remember_by.clone())
                .show_ui(ui, |ui| {
                    for option in ["Name", "ID"] {
                        ui.selectable_value(
                            &mut self.config.audio.remember_by,
                            option.to_string(),
                            option,
                        );
                    }
                });
            ui.label(
                RichText::new("Remember device by")
                    .size(11.0)
                    .color(palette.muted),
            );
        });
        let input_options = self.audio_devices.clone();
        let mut secondary_options = vec![audio::DeviceOption {
            value: "Disabled".into(),
            label: "Disabled".into(),
        }];
        secondary_options.extend(self.audio_devices.clone());
        egui::Grid::new("audio-devices")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                ui.label("Primary input");
                device_combo(
                    ui,
                    "input1",
                    &mut self.config.audio.input_1,
                    &input_options,
                    280.0,
                );
                ui.end_row();
                ui.label("Secondary input");
                device_combo(
                    ui,
                    "input2",
                    &mut self.config.audio.input_2,
                    &secondary_options,
                    280.0,
                );
                ui.end_row();
            });
        ui.label(
            RichText::new("Output devices are listed as [Loopback] inputs when they can be captured as system audio. macOS loopback capture requires macOS 14.6+ (Core Audio tap); Windows uses WASAPI loopback. Windows WMME inputs are listed as [Windows WMME] and are also used automatically when WASAPI capture fails or stays silent.")
                .size(11.0)
                .color(palette.muted),
        );
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.config.audio.input_1_mono, "Input 1 mono");
            ui.checkbox(&mut self.config.audio.input_2_mono, "Input 2 mono");
        });
        ui.horizontal(|ui| {
            ui.label("Sample rate");
            ComboBox::from_id_salt("sample-rate")
                .selected_text(format!("{} Hz", self.config.audio.sample_rate))
                .show_ui(ui, |ui| {
                    for rate in [
                        8_000, 11_025, 16_000, 22_050, 24_000, 32_000, 44_100, 48_000, 96_000,
                    ] {
                        ui.selectable_value(
                            &mut self.config.audio.sample_rate,
                            rate,
                            format!("{rate} Hz"),
                        );
                    }
                });
            ui.label("Buffer");
            ui.add(
                DragValue::new(&mut self.config.audio.buffer_ms)
                    .range(10..=200)
                    .suffix(" ms"),
            );
        });
        section_heading(ui, "Channel mapping (1-based input channels)", palette);
        egui::Grid::new("channel-map")
            .num_columns(3)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                ui.label("");
                ui.label("Left");
                ui.label("Right");
                ui.end_row();
                ui.label("Input 1");
                ui.add(DragValue::new(&mut self.config.audio.input_1_left).range(1..=32));
                ui.add(DragValue::new(&mut self.config.audio.input_1_right).range(1..=32));
                ui.end_row();
                ui.label("Input 2");
                ui.add(DragValue::new(&mut self.config.audio.input_2_left).range(1..=32));
                ui.add(DragValue::new(&mut self.config.audio.input_2_right).range(1..=32));
                ui.end_row();
            });
        section_heading(ui, "Channel mode", palette);
        ui.horizontal(|ui| {
            ui.label("Streaming");
            ComboBox::from_id_salt("stream-channels")
                .selected_text(self.config.audio.stream_channels.clone())
                .show_ui(ui, |ui| {
                    for option in ["Stereo", "Mono"] {
                        ui.selectable_value(
                            &mut self.config.audio.stream_channels,
                            option.to_string(),
                            option,
                        );
                    }
                });
            ui.label("Recording");
            ComboBox::from_id_salt("record-channels")
                .selected_text(self.config.audio.record_channels.clone())
                .show_ui(ui, |ui| {
                    for option in ["Stereo", "Mono"] {
                        ui.selectable_value(
                            &mut self.config.audio.record_channels,
                            option.to_string(),
                            option,
                        );
                    }
                });
        });
        section_heading(ui, "Auto ducking", palette);
        ui.checkbox(
            &mut self.config.audio.auto_duck,
            "Lower Secondary input while Primary input is active",
        );
        ui.add_enabled_ui(self.config.audio.auto_duck, |ui| {
            ui.horizontal(|ui| {
                ui.label("Threshold");
                ui.add(
                    DragValue::new(&mut self.config.audio.duck_threshold_db)
                        .range(-80.0..=0.0)
                        .suffix(" dB"),
                );
                ui.label("Amount");
                ui.add(
                    DragValue::new(&mut self.config.audio.duck_amount_db)
                        .range(0.0..=40.0)
                        .suffix(" dB"),
                );
            });
            ui.horizontal(|ui| {
                ui.label("Attack");
                ui.add(
                    DragValue::new(&mut self.config.audio.duck_attack_ms)
                        .range(1..=2000)
                        .suffix(" ms"),
                );
                ui.label("Release");
                ui.add(
                    DragValue::new(&mut self.config.audio.duck_release_ms)
                        .range(1..=5000)
                        .suffix(" ms"),
                );
            });
        });
        section_heading(ui, "Signal detection", palette);
        ui.horizontal(|ui| {
            ui.label("Signal present above");
            ui.add(
                DragValue::new(&mut self.config.audio.signal_threshold_db)
                    .range(-90.0..=0.0)
                    .suffix(" dB"),
            );
            ui.label("Signal absent below");
            ui.add(
                DragValue::new(&mut self.config.audio.silence_threshold_db)
                    .range(-90.0..=0.0)
                    .suffix(" dB"),
            );
        });
        ui.label(
            RichText::new(
                "Signal durations are configured per stream and recording in their tabs.",
            )
            .size(11.0)
            .color(palette.muted),
        );
        section_heading(ui, "Streaming permissions", palette);
        if let Some(warning) = self.audio.warning() {
            ui.add(
                egui::Label::new(
                    RichText::new(format!("Audio input warning: {warning}"))
                        .size(12.0)
                        .color(palette.danger),
                )
                .wrap(),
            );
        } else {
            ui.label(
                RichText::new("Audio input is active and ready for streaming and recording.")
                    .size(12.0)
                    .color(palette.success),
            );
        }
        #[cfg(target_os = "macos")]
        ui.add(
            egui::Label::new(
                RichText::new("If the microphone level stays at silence, allow BUTTno in System Settings > Privacy & Security > Microphone, then reconnect the device. Outgoing connections and the localhost command server need no extra permission; enable Allow remote hosts only when remote control is required.")
                    .size(11.0)
                    .color(palette.muted),
            )
            .wrap(),
        );
        #[cfg(target_os = "windows")]
        ui.add(
            egui::Label::new(
                RichText::new("Windows release builds do not show a per-app desktop microphone prompt. BUTTno shows its own dialog and probes the default microphone so Windows lists BUTTno under Let desktop apps access your microphone. If the level stays at silence, open Windows Settings > Privacy & security > Microphone, enable Let desktop apps access your microphone, then retry. An MMRESULT 11 waveInOpen error while those toggles are on means a security suite is blocking BUTTno; allow it there. Policies that reject unsigned apps need the signed build.")
                    .size(11.0)
                    .color(palette.muted),
            )
            .wrap(),
        );
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            if button_with_icon(
                ui,
                None,
                "Open Microphone settings",
                ButtonKind::Secondary,
                palette,
            )
            .clicked()
            {
                self.open_microphone_settings();
            }
        }
        #[cfg(target_os = "windows")]
        {
            ui.label(
                RichText::new("Windows does not show a per-app microphone prompt on every version. Open Microphone settings, enable Let desktop apps access your microphone, then click Retry microphone. On Windows 11 24H2+ the system prompt appears when capture starts.")
                    .size(11.0)
                    .color(palette.muted),
            );
            if !self.windows_mic_status.is_empty() {
                ui.add(
                    egui::Label::new(
                        RichText::new(format!(
                            "Windows microphone status: {}",
                            self.windows_mic_status
                        ))
                        .size(11.0)
                        .color(palette.muted),
                    )
                    .wrap(),
                );
            }
            if let Some(probe) = self.audio.probe_status() {
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("Microphone probe: {probe}"))
                            .size(11.0)
                            .color(palette.muted),
                    )
                    .wrap(),
                );
            }
            if button_with_icon(ui, None, "Probe microphone", ButtonKind::Secondary, palette)
                .clicked()
            {
                self.audio.probe_windows_microphone();
                self.show_toast("Probing Windows default microphone", false);
            }
        }
    }

    fn settings_stream(&mut self, ui: &mut Ui) {
        let palette = self.palette;
        let s = &mut self.config.stream;
        section_heading(ui, "Streaming", palette);
        ui.checkbox(&mut s.auto_start, "Start streaming when BUTTno starts");
        ui.checkbox(
            &mut s.confirm_disconnect,
            "Ask before disconnecting all stations with the shortcut",
        );
        ui.horizontal(|ui| {
            ui.checkbox(
                &mut s.start_on_signal,
                "Start streaming if signal is present for",
            );
            ui.add_enabled(
                s.start_on_signal,
                DragValue::new(&mut s.start_signal_s)
                    .range(0.0..=600.0)
                    .speed(0.1)
                    .suffix(" s"),
            );
        });
        ui.horizontal(|ui| {
            ui.checkbox(
                &mut s.stop_on_silence,
                "Stop streaming if signal is absent for",
            );
            ui.add_enabled(
                s.stop_on_silence,
                DragValue::new(&mut s.stop_silence_s)
                    .range(0.0..=3600.0)
                    .speed(0.1)
                    .suffix(" s"),
            );
        });
        section_heading(ui, "Reconnect", palette);
        ui.horizontal(|ui| {
            ui.label("Reconnect mode");
            ComboBox::from_id_salt("reconnect-mode")
                .selected_text(s.reconnect_mode.clone())
                .show_ui(ui, |ui| {
                    for option in ["Normal", "Never", "Always"] {
                        ui.selectable_value(&mut s.reconnect_mode, option.to_string(), option);
                    }
                });
            ui.label("Delay");
            ui.add(
                DragValue::new(&mut s.reconnect_delay_s)
                    .range(0.2..=60.0)
                    .speed(0.1)
                    .suffix(" s"),
            );
        });
        section_heading(ui, "Broadcast delay", palette);
        ui.checkbox(
            &mut s.delay_enabled,
            "Enable broadcast delay (safety buffer)",
        );
        ui.horizontal(|ui| {
            ui.label("Delay");
            let minutes = s.delay_unit.eq_ignore_ascii_case("Minutes");
            let mut value = if minutes { s.delay_s / 60.0 } else { s.delay_s };
            let range = if minutes { 0.0..=10.0 } else { 0.0..=600.0 };
            let speed = if minutes { 0.05 } else { 0.5 };
            if ui
                .add(DragValue::new(&mut value).range(range).speed(speed))
                .changed()
            {
                s.delay_s = if minutes { value * 60.0 } else { value };
            }
            ComboBox::from_id_salt("settings-delay-unit")
                .selected_text(if minutes { "Minutes" } else { "Seconds" })
                .width(88.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut s.delay_unit, "Seconds".to_string(), "Seconds");
                    ui.selectable_value(&mut s.delay_unit, "Minutes".to_string(), "Minutes");
                });
            ui.label(
                RichText::new("Cut, Go live and Mute controls are on the main screen.")
                    .size(11.0)
                    .color(palette.muted),
            );
        });
        section_heading(ui, "Listeners", palette);
        ui.checkbox(&mut s.show_listeners, "Show listener count");
        ui.horizontal(|ui| {
            ui.label("Refresh every");
            ui.add(
                DragValue::new(&mut s.listener_refresh_s)
                    .range(1..=3600)
                    .suffix(" s"),
            );
        });
        section_heading(ui, "Intro / Outro", palette);
        ui.checkbox(&mut s.play_intro, "Play intro file before streaming");
        ui.horizontal(|ui| {
            let mut text = s.intro_file.display().to_string();
            let edit = ui.add(TextEdit::singleline(&mut text).desired_width(360.0));
            if edit.changed() {
                s.intro_file = PathBuf::from(text);
            }
            if ui.button("Browse").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("Audio", &["mp3", "wav", "flac", "ogg", "m4a", "opus"])
                    .pick_file()
            {
                s.intro_file = path;
            }
        });
        ui.checkbox(&mut s.play_outro, "Play outro file when streaming stops");
        ui.horizontal(|ui| {
            let mut text = s.outro_file.display().to_string();
            let edit = ui.add(TextEdit::singleline(&mut text).desired_width(360.0));
            if edit.changed() {
                s.outro_file = PathBuf::from(text);
            }
            if ui.button("Browse").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("Audio", &["mp3", "wav", "flac", "ogg", "m4a", "opus"])
                    .pick_file()
            {
                s.outro_file = path;
            }
        });
        ui.label(
            RichText::new("Stream infos support %N (server name) and date placeholders such as %Y, %m, %d, %H, %M, %S.")
                .size(11.0)
                .color(palette.muted),
        );
    }

    fn settings_record(&mut self, ui: &mut Ui) {
        let palette = self.palette;
        let encoders: Vec<(u64, String)> = self
            .config
            .encoders
            .iter()
            .map(|encoder| {
                (
                    encoder.id,
                    format!("{} ({})", encoder.name, encoder.codec.label()),
                )
            })
            .collect();
        let mut record = self.config.recording.clone();
        section_heading(ui, "Recording", palette);
        ui.horizontal(|ui| {
            ui.label("Encoder");
            let selected_name = encoders
                .iter()
                .find(|(id, _)| *id == record.encoder_id)
                .map(|(_, name)| name.clone())
                .unwrap_or_else(|| "WAV".into());
            ComboBox::from_id_salt("record-encoder")
                .selected_text(selected_name)
                .width(240.0)
                .show_ui(ui, |ui| {
                    for (id, name) in &encoders {
                        ui.selectable_value(&mut record.encoder_id, *id, name);
                    }
                });
        });
        ui.horizontal(|ui| {
            ui.label("Folder");
            let mut text = record.folder.display().to_string();
            let edit = ui.add(TextEdit::singleline(&mut text).desired_width(360.0));
            if edit.changed() {
                record.folder = PathBuf::from(text);
            }
            if ui.button("Browse").clicked()
                && let Some(path) = rfd::FileDialog::new().pick_folder()
            {
                record.folder = path;
            }
            if ui.button("Open").clicked() {
                self.open_recording_folder();
            }
        });
        ui.horizontal(|ui| {
            ui.label("Filename pattern");
            ui.add(TextEdit::singleline(&mut record.filename_pattern).desired_width(360.0));
        });
        ui.label(
            RichText::new("Variables: %N server name, %i next free index, %Y %y %m %d %H %I %M %S %p %a %A %b %B %j %U %W %w %Z date/time. Splitting appends -1, -2, ... before the extension. Example: rec_(%m_%d_%y)_%i.mp3")
                .size(11.0)
                .color(palette.muted),
        );
        ui.horizontal(|ui| {
            ui.label("Split every");
            ui.add(
                DragValue::new(&mut record.split_minutes)
                    .range(0..=1440)
                    .suffix(" min"),
            );
            ui.checkbox(&mut record.sync_split_to_hour, "Sync split to hour");
            ui.checkbox(&mut record.overwrite, "Overwrite existing files");
        });
        ui.horizontal(|ui| {
            if ui
                .add_enabled(self.is_recording(), egui::Button::new("Split now"))
                .clicked()
            {
                self.split_recording();
            }
            ui.checkbox(
                &mut record.confirm_stop_shortcut,
                "Ask before stopping recording with the shortcut",
            );
        });
        section_heading(ui, "Automatic recording", palette);
        ui.checkbox(&mut record.auto_record_enabled, "Auto recording");
        ui.label(
            RichText::new("Off by default. Manual Record and the keyboard shortcut always work.")
                .size(11.0)
                .color(palette.muted),
        );
        ui.add_enabled_ui(record.auto_record_enabled, |ui| {
            ui.checkbox(
                &mut record.auto_start_launch,
                "Start recording when BUTTno starts",
            );
            ui.checkbox(
                &mut record.auto_start_connecting,
                "Start recording when connecting to a server",
            );
            ui.checkbox(
                &mut record.auto_start_connected,
                "Start recording when connected to a server",
            );
            ui.checkbox(
                &mut record.auto_stop_disconnected,
                "Stop recording when disconnected from all servers",
            );
            ui.horizontal(|ui| {
                ui.checkbox(
                    &mut record.start_on_signal,
                    "Start recording if signal is present for",
                );
                ui.add_enabled(
                    record.start_on_signal,
                    DragValue::new(&mut record.start_signal_s)
                        .range(0.0..=600.0)
                        .speed(0.1)
                        .suffix(" s"),
                );
            });
            ui.horizontal(|ui| {
                ui.checkbox(
                    &mut record.stop_on_silence,
                    "Stop recording if signal is absent for",
                );
                ui.add_enabled(
                    record.stop_on_silence,
                    DragValue::new(&mut record.stop_silence_s)
                        .range(0.0..=3600.0)
                        .speed(0.1)
                        .suffix(" s"),
                );
            });
        });
        section_heading(ui, "Automatic deletion", palette);
        ui.horizontal(|ui| {
            ui.checkbox(&mut record.auto_delete, "Delete recordings older than");
            ui.add_enabled(
                record.auto_delete,
                DragValue::new(&mut record.delete_older_days)
                    .range(1..=3650)
                    .suffix(" days"),
            );
        });
        self.config.recording = record;
    }

    fn settings_song_update(&mut self, ui: &mut Ui) {
        let palette = self.palette;
        let s = &mut self.config.song;
        section_heading(ui, "Song metadata", palette);
        ui.checkbox(&mut s.update_on_change, "Only update when the song changes");
        ui.horizontal(|ui| {
            ui.label("Update interval");
            ui.add(
                DragValue::new(&mut s.update_interval_s)
                    .range(1..=3600)
                    .suffix(" s"),
            );
        });
        ui.checkbox(
            &mut s.read_last_line,
            "Read song from the last line of the file",
        );
        section_heading(ui, "Song file", palette);
        ui.checkbox(
            &mut s.file_enabled,
            "Update from a file (first non-empty line)",
        );
        ui.horizontal(|ui| {
            let mut text = s.file_path.display().to_string();
            let edit = ui.add(TextEdit::singleline(&mut text).desired_width(340.0));
            if edit.changed() {
                s.file_path = PathBuf::from(text);
            }
            if ui.button("Browse").clicked()
                && let Some(path) = rfd::FileDialog::new().pick_file()
            {
                s.file_path = path;
            }
        });
        section_heading(ui, "URL", palette);
        ui.checkbox(
            &mut s.url_enabled,
            "Update from a URL (first line of the response)",
        );
        ui.add(
            TextEdit::singleline(&mut s.url)
                .hint_text("https://example.com/song.txt")
                .desired_width(400.0),
        );
        section_heading(ui, "Player", palette);
        ui.horizontal(|ui| {
            ui.checkbox(&mut s.player_enabled, "Update from player");
            ComboBox::from_id_salt("song-player")
                .selected_text(s.player.clone())
                .show_ui(ui, |ui| {
                    for option in ["Music", "Spotify", "Vox"] {
                        ui.selectable_value(&mut s.player, option.to_string(), option);
                    }
                });
        });
        section_heading(ui, "Formatting", palette);
        ui.horizontal(|ui| {
            ui.label("Delay");
            ui.add(DragValue::new(&mut s.delay_s).range(0..=300).suffix(" s"));
            ui.label("Prefix");
            ui.add(TextEdit::singleline(&mut s.prefix).desired_width(120.0));
            ui.label("Suffix");
            ui.add(TextEdit::singleline(&mut s.suffix).desired_width(120.0));
        });
        ui.checkbox(&mut s.remove_parentheses, "Remove parentheses (...)");
        ui.checkbox(&mut s.uppercase, "Convert to uppercase");
        ui.horizontal(|ui| {
            ui.label("Fallback artist");
            ui.add(TextEdit::singleline(&mut s.fallback_artist).desired_width(140.0));
            ui.label("Fallback title");
            ui.add(TextEdit::singleline(&mut s.fallback_title).desired_width(140.0));
        });
    }

    fn settings_song_protocol(&mut self, ui: &mut Ui) {
        let palette = self.palette;
        section_heading(ui, "Song metadata protocol", palette);
        ui.add(
            egui::Label::new(
                RichText::new(
                    "Metadata is sent using the protocol of the connected station server. Icecast uses /admin/metadata with mount, mode=updinfo and song parameters. Shoutcast uses /admin.cgi?mode=updinfo. Inline ICY metadata can be enabled per server in the Servers window.",
                )
                .size(12.0)
                .color(palette.text),
            )
            .wrap(),
        );
    }

    fn settings_player(&mut self, ui: &mut Ui) {
        let palette = self.palette;
        section_heading(ui, "Audio Player", palette);
        ui.checkbox(
            &mut self.config.player.auto_crossfade,
            "Automatic crossfade between decks",
        );
        ui.horizontal(|ui| {
            ui.label("Crossfade duration");
            ui.add(
                DragValue::new(&mut self.config.player.crossfade_s)
                    .range(0.0..=30.0)
                    .suffix(" s"),
            );
            ui.checkbox(&mut self.config.player.repeat_show, "Repeat show");
            ui.checkbox(&mut self.config.player.sequential, "Play show sequentially");
        });
        ui.checkbox(&mut self.config.player.gapless, "Gapless playback");
        ui.label(
            RichText::new("Player audio is monitored and also mixed into the Audio Player mixer channel for streaming/recording.")
                .size(11.0)
                .color(palette.muted),
        );
    }

    fn settings_network(&mut self, ui: &mut Ui) {
        let palette = self.palette;
        section_heading(ui, "Network control", palette);
        ui.checkbox(
            &mut self.config.network.enabled,
            "Accept remote control commands",
        );
        ui.horizontal(|ui| {
            ui.label("Port");
            ui.add(DragValue::new(&mut self.config.network.port).range(1..=65535));
            ui.checkbox(
                &mut self.config.network.allow_remote,
                "Allow remote hosts (-A)",
            );
        });
        ui.label(
            RichText::new("BUTTno uses port 1257 by default so it can run alongside BUTT (which uses 1256). The command server listens on 127.0.0.1 by default. Use -A to allow remote hosts, -U for UDP, -x to disable. Command line: -s start, -d stop, -r/-t record, -n split, -u <song>, -S status, -q quit, -C cut delay, -D <seconds>.")
                .size(11.0)
                .color(palette.muted),
        );
    }

    fn settings_midi(&mut self, ui: &mut Ui) {
        let palette = self.palette;
        section_heading(ui, "MIDI control", palette);
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.config.midi.enabled, "Enable MIDI input");
            let indicator = if self
                .midi_activity
                .is_some_and(|at| at.elapsed() < Duration::from_millis(250))
            {
                palette.success
            } else {
                palette.meter_off
            };
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), egui::Sense::hover());
            ui.painter().circle_filled(rect.center(), 6.0, indicator);
        });
        let mut devices = vec![String::new()];
        devices.extend(self.midi_devices.clone());
        ui.horizontal(|ui| {
            ui.label("Device");
            ComboBox::from_id_salt("midi-device")
                .selected_text(if self.config.midi.device.is_empty() {
                    "First available".to_string()
                } else {
                    self.config.midi.device.clone()
                })
                .width(260.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.config.midi.device,
                        String::new(),
                        "First available",
                    );
                    for device in self.midi_devices.clone() {
                        let label = device.clone();
                        ui.selectable_value(&mut self.config.midi.device, device, label);
                    }
                });
            if ui.button("Refresh").clicked() {
                self.midi_devices = crate::midi::list_midi_devices();
            }
        });
        commands_missing(&mut self.config.midi.mappings);
        section_heading(ui, "Assignments", palette);
        ui.label(
            RichText::new("CC commands: values 64-127 trigger switch commands; 0-63 stop them. NOTE ON messages trigger with velocity > 63. Channel 0 listens on all channels. Soft takeover and relative CC modes are supported.")
                .size(11.0)
                .color(palette.muted),
        );
        let mut learn: Option<MidiCommand> = None;
        let learn_command = self.midi_learn_command;
        egui::Grid::new("midi-grid")
            .num_columns(7)
            .spacing([10.0, 6.0])
            .striped(true)
            .show(ui, |ui| {
                ui.label(RichText::new("Command").strong());
                ui.label(RichText::new("On").strong());
                ui.label(RichText::new("Ch").strong());
                ui.label(RichText::new("CC / Note").strong());
                ui.label(RichText::new("Type").strong());
                ui.label(RichText::new("Mode").strong());
                ui.label("");
                ui.end_row();
                for mapping in &mut self.config.midi.mappings {
                    ui.label(mapping.command.label());
                    ui.checkbox(&mut mapping.enabled, "");
                    ui.add(DragValue::new(&mut mapping.channel).range(0..=16));
                    ui.add(DragValue::new(&mut mapping.cc).range(0..=127));
                    ComboBox::from_id_salt(("midi-type", mapping.command as u8))
                        .selected_text(mapping.msg_type.label())
                        .show_ui(ui, |ui| {
                            for message_type in MidiMessageType::ALL {
                                ui.selectable_value(
                                    &mut mapping.msg_type,
                                    message_type,
                                    message_type.label(),
                                );
                            }
                        });
                    ComboBox::from_id_salt(("midi-mode", mapping.command as u8))
                        .selected_text(mapping.mode.label())
                        .show_ui(ui, |ui| {
                            for mode in MidiCcMode::ALL {
                                ui.selectable_value(&mut mapping.mode, mode, mode.label());
                            }
                        });
                    if learn_command == Some(mapping.command) {
                        ui.label(RichText::new("Move a control...").color(palette.warning));
                    } else if ui.small_button("Learn").clicked() {
                        learn = Some(mapping.command);
                    }
                    ui.end_row();
                }
            });
        if let Some(command) = learn {
            self.midi_learn_command = Some(command);
            self.config.midi.learn_mode = true;
            self.selected_midi_command = command;
            self.set_status(
                format!("MIDI learn: move a CC for {}", command.label()),
                false,
            );
        }
    }

    fn settings_tls(&mut self, ui: &mut Ui) {
        let palette = self.palette;
        section_heading(ui, "TLS / SSL", palette);
        ui.label("Custom CA certificates file or folder:");
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(&mut self.config.tls.ca_path)
                    .hint_text("/path/to/ca.pem or folder")
                    .desired_width(360.0),
            );
            if ui.button("Choose file").clicked()
                && let Some(path) = rfd::FileDialog::new().pick_file()
            {
                self.config.tls.ca_path = path.display().to_string();
            }
            if ui.button("Choose folder").clicked()
                && let Some(path) = rfd::FileDialog::new().pick_folder()
            {
                self.config.tls.ca_path = path.display().to_string();
            }
        });
        ui.label(
            RichText::new("If a server uses an untrusted certificate, BUTTno shows a prompt. Trusted certificates are remembered per server and can be revoked in the Servers window.")
                .size(11.0)
                .color(palette.muted),
        );
    }

    fn settings_notifications(&mut self, ui: &mut Ui) {
        section_heading(ui, "Notifications", self.palette);
        ui.checkbox(
            &mut self.config.notifications.connect,
            "Notify when connected to a server",
        );
        ui.checkbox(
            &mut self.config.notifications.disconnect,
            "Notify when disconnected from a server",
        );
        ui.checkbox(
            &mut self.config.notifications.recording,
            "Notify when recording starts or stops",
        );
        ui.checkbox(&mut self.config.notifications.errors, "Notify on errors");
        ui.checkbox(
            &mut self.config.notifications.sound,
            "Play notification sound",
        );
    }

    fn settings_security(&mut self, ui: &mut Ui) {
        section_heading(ui, "Security", self.palette);
        ui.checkbox(
            &mut self.config.security.lock_while_streaming,
            "Lock controls while streaming",
        );
        ui.checkbox(
            &mut self.config.security.require_password,
            "Require password on startup",
        );
        ui.add_enabled(
            self.config.security.require_password,
            TextEdit::singleline(&mut self.config.security.password)
                .password(self.config.security.hide_passwords)
                .hint_text("Password")
                .desired_width(220.0),
        );
        ui.checkbox(
            &mut self.config.security.hide_passwords,
            "Hide passwords in server settings",
        );
    }

    fn settings_misc(&mut self, ui: &mut Ui) {
        let palette = self.palette;
        section_heading(ui, "Appearance", palette);
        ui.horizontal(|ui| {
            ui.label("Theme");
            ComboBox::from_id_salt("theme")
                .selected_text(self.config.misc.theme.label())
                .show_ui(ui, |ui| {
                    for theme in [
                        ThemePreference::System,
                        ThemePreference::Light,
                        ThemePreference::Dark,
                    ] {
                        ui.selectable_value(&mut self.config.misc.theme, theme, theme.label());
                    }
                });
            ui.label("Display color");
            let edit = ui
                .add(TextEdit::singleline(&mut self.config.misc.display_color).desired_width(90.0));
            if edit.changed()
                && let Some(_color) = parse_hex_color(&self.config.misc.display_color)
            {
                // Valid color; value is applied live in the main display.
            }
            if let Some(color) = parse_hex_color(&self.config.misc.display_color) {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, 4.0, color);
            }
        });
        ui.horizontal(|ui| {
            ui.label("VU meter style");
            ComboBox::from_id_salt("vu-style")
                .selected_text(self.config.misc.vu_style.clone())
                .show_ui(ui, |ui| {
                    for option in ["Solid", "Gradient"] {
                        ui.selectable_value(
                            &mut self.config.misc.vu_style,
                            option.to_string(),
                            option,
                        );
                    }
                });
            ui.label("Screen scaling");
            ui.add(
                DragValue::new(&mut self.config.misc.scale_percent)
                    .range(25..=300)
                    .suffix(" %"),
            );
        });
        ui.checkbox(
            &mut self.config.misc.always_show_vu_tabs,
            "Always show VU meter tabs",
        );
        section_heading(ui, "Window", palette);
        ui.checkbox(
            &mut self.config.misc.attach_settings,
            "Attach settings window to main window",
        );
        ui.checkbox(&mut self.config.misc.always_on_top, "Always on top");
        ui.checkbox(
            &mut self.config.misc.remember_position,
            "Remember window position",
        );
        ui.checkbox(
            &mut self.config.misc.hide_log_on_start,
            "Hide log on startup",
        );
        ui.checkbox(
            &mut self.config.misc.cycle_display_5s,
            "Change main display every 5 seconds",
        );
        ui.checkbox(&mut self.config.misc.start_minimized, "Start minimized");
        ui.checkbox(
            &mut self.config.misc.disable_gain_control,
            "Disable gain control",
        );
        section_heading(ui, "Application", palette);
        ui.checkbox(
            &mut self.config.misc.confirm_quit,
            "Confirm before quitting",
        );
    }

    fn settings_update(&mut self, ui: &mut Ui) {
        let palette = self.palette;
        section_heading(ui, "Updates", palette);
        ui.horizontal(|ui| {
            icon(ui, AppIcon::Radio, 34.0, palette.accent);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(
                    RichText::new("BUTTno")
                        .size(16.0)
                        .strong()
                        .color(palette.text),
                );
                let platform = match crate::update::platform_key() {
                    "macos" => "macOS",
                    "windows" => "Windows",
                    other => other,
                };
                ui.label(
                    RichText::new(format!(
                        "Version {} ({platform})",
                        crate::update::current_version()
                    ))
                    .size(11.5)
                    .color(palette.muted),
                );
            });
        });
        ui.add_space(4.0);
        ui.checkbox(
            &mut self.config.misc.check_updates,
            "Check for updates when BUTTno starts",
        );
        ui.label(
            RichText::new("Updates are checked from the official GitHub manifest and downloaded platform builds are only accepted after verifying their SHA-256 checksum.")
                .size(11.0)
                .color(palette.muted),
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let can_check = !self.update_checking && !self.update_downloading;
            let clicked = ui
                .add_enabled_ui(can_check, |ui| {
                    button_with_icon(ui, None, "Check now", ButtonKind::Secondary, palette)
                })
                .inner
                .clicked();
            if clicked {
                self.update_check_manual = true;
                self.check_for_updates();
            }
            if self.update_checking {
                ui.spinner();
                ui.label("Checking...");
            }
            if self.update_downloading {
                ui.spinner();
                ui.label("Downloading and verifying...");
            }
        });
        if !self.update_status.is_empty() {
            ui.add(
                egui::Label::new(RichText::new(&self.update_status).size(12.0).color(
                    if self.update_error {
                        palette.danger
                    } else {
                        palette.text
                    },
                ))
                .wrap(),
            );
        }
        if let Some(manifest) = self.update_manifest.clone()
            && crate::update::is_newer(&manifest.version, crate::update::current_version())
        {
            {
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(6.0);
                section_heading(
                    ui,
                    &format!("Version {} available", manifest.version),
                    palette,
                );
                if !manifest.pub_date.is_empty() {
                    ui.label(
                        RichText::new(format!("Published {}", manifest.pub_date))
                            .size(11.0)
                            .color(palette.muted),
                    );
                }
                if !manifest.notes.is_empty() {
                    ScrollArea::vertical().max_height(86.0).show(ui, |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(&manifest.notes)
                                    .size(12.0)
                                    .color(palette.text),
                            )
                            .wrap(),
                        );
                    });
                }
                if let Some(asset) = manifest.asset_for(crate::update::platform_key()) {
                    let file_name = if asset.name.trim().is_empty() {
                        asset
                            .url
                            .rsplit('/')
                            .next()
                            .unwrap_or("download")
                            .to_string()
                    } else {
                        asset.name.clone()
                    };
                    ui.label(
                        RichText::new(if asset.size > 0 {
                            format!("Download: {file_name} ({} bytes)", asset.size)
                        } else {
                            format!("Download: {file_name}")
                        })
                        .size(12.0)
                        .color(palette.text),
                    );
                    if asset.sha256.trim().is_empty() {
                        ui.label(
                            RichText::new("The manifest entry has no SHA-256 checksum, so download is disabled.")
                                .size(11.0)
                                .color(palette.danger),
                        );
                    } else {
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!("SHA-256: {}", asset.sha256))
                                    .size(10.5)
                                    .monospace()
                                    .color(palette.muted),
                            )
                            .wrap(),
                        );
                    }
                    if self.update_downloaded.is_none() {
                        let can = !self.update_downloading && !asset.sha256.trim().is_empty();
                        let clicked = ui
                            .add_enabled_ui(can, |ui| {
                                button_with_icon(
                                    ui,
                                    None,
                                    "Download update",
                                    ButtonKind::Primary,
                                    palette,
                                )
                            })
                            .inner
                            .clicked();
                        if clicked {
                            self.download_update();
                        }
                    }
                } else {
                    ui.label(
                        RichText::new(
                            "No download is published for this platform in the manifest yet.",
                        )
                        .size(11.5)
                        .color(palette.muted),
                    );
                }
            }
        }
        if let Some(path) = self.update_downloaded.clone() {
            ui.add_space(6.0);
            ui.label(
                RichText::new(format!("Downloaded: {}", path.display()))
                    .size(11.5)
                    .color(palette.muted),
            );
            if button_with_icon(ui, None, "Open installer", ButtonKind::Primary, palette).clicked()
            {
                self.open_update_download();
            }
        }
        ui.add_space(8.0);
        ui.add(
            egui::Label::new(
                RichText::new("Manifest format: version, notes, pub_date and platforms (macos, windows) with url, sha256, size and name.")
                    .size(11.0)
                    .color(palette.muted),
            )
            .wrap(),
        );
    }

    fn settings_butt_link(&mut self, ui: &mut Ui) {
        let palette = self.palette;
        section_heading(ui, "BUTTno Link", palette);
        ui.label(
            RichText::new("BUTTno Link is an experimental extension and is not part of the BUTT feature set. Audio from linked peers is mixed into the LINK channel.")
                .size(11.5)
                .color(palette.muted),
        );
        ui.add_enabled_ui(false, |ui| {
            ui.checkbox(
                &mut self.config.butt_link.enabled,
                "Enable BUTTno Link (coming soon)",
            );
            ui.horizontal(|ui| {
                ui.label("Host");
                ui.add(TextEdit::singleline(&mut self.config.butt_link.host).desired_width(180.0));
                ui.label("Port");
                ui.add(DragValue::new(&mut self.config.butt_link.port).range(1..=65535));
            });
        });
    }

    fn draw_station_manager(&mut self, ctx: &egui::Context) {
        if !self.show_stations {
            return;
        }
        let mut open = true;
        let mut commit = false;
        let mut cancel = false;
        let mut add = false;
        let mut copy = false;
        let mut delete = false;
        egui::Window::new("Station Manager")
            .open(&mut open)
            .default_size([840.0, 520.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(190.0);
                        let ids: Vec<u64> = self
                            .config
                            .stations
                            .iter()
                            .map(|station| station.id)
                            .collect();
                        for id in ids {
                            let runtime =
                                self.station_runtime.get(&id).cloned().unwrap_or_default();
                            let name = self
                                .config
                                .stations
                                .iter()
                                .find(|station| station.id == id)
                                .map(|station| station.name.clone())
                                .unwrap_or_default();
                            ui.horizontal(|ui| {
                                status_dot(
                                    ui,
                                    runtime.state == ConnectionState::Connected,
                                    self.palette,
                                );
                                if ui
                                    .selectable_label(self.selected_station == id, name)
                                    .clicked()
                                {
                                    self.selected_station = id;
                                }
                            });
                        }
                        ui.separator();
                        ui.horizontal(|ui| {
                            if ui.button("Add").clicked() {
                                add = true;
                            }
                            if ui.button("Copy").clicked() {
                                copy = true;
                            }
                            if ui.button("Delete").clicked() {
                                delete = true;
                            }
                        });
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        let server_names: Vec<(u64, String)> = self
                            .config
                            .servers
                            .iter()
                            .map(|server| {
                                (
                                    server.id,
                                    format!("{} ({})", server.name, server.server_type.label()),
                                )
                            })
                            .collect();
                        let encoder_names: Vec<(u64, String)> = self
                            .config
                            .encoders
                            .iter()
                            .map(|encoder| {
                                (
                                    encoder.id,
                                    format!("{} ({})", encoder.name, encoder.codec.label()),
                                )
                            })
                            .collect();
                        let pos = self
                            .config
                            .stations
                            .iter()
                            .position(|station| station.id == self.selected_station);
                        if let Some(pos) = pos {
                            let (station_id, server_id) = {
                                let station = &mut self.config.stations[pos];
                                ui.horizontal(|ui| {
                                    ui.label("Name");
                                    ui.add(
                                        TextEdit::singleline(&mut station.name)
                                            .desired_width(260.0),
                                    );
                                    ui.checkbox(&mut station.enabled, "Enabled");
                                });
                                ui.horizontal(|ui| {
                                    ui.label("Server");
                                    let selected = server_names
                                        .iter()
                                        .find(|(id, _)| *id == station.server_id)
                                        .map(|(_, name)| name.clone())
                                        .unwrap_or_else(|| "None".into());
                                    ComboBox::from_id_salt("station-server")
                                        .selected_text(selected)
                                        .width(260.0)
                                        .show_ui(ui, |ui| {
                                            for (id, name) in &server_names {
                                                ui.selectable_value(
                                                    &mut station.server_id,
                                                    *id,
                                                    name,
                                                );
                                            }
                                        });
                                });
                                ui.horizontal(|ui| {
                                    ui.label("Encoder");
                                    let selected = encoder_names
                                        .iter()
                                        .find(|(id, _)| *id == station.encoder_id)
                                        .map(|(_, name)| name.clone())
                                        .unwrap_or_else(|| "None".into());
                                    ComboBox::from_id_salt("station-encoder")
                                        .selected_text(selected)
                                        .width(260.0)
                                        .show_ui(ui, |ui| {
                                            for (id, name) in &encoder_names {
                                                ui.selectable_value(
                                                    &mut station.encoder_id,
                                                    *id,
                                                    name,
                                                );
                                            }
                                        });
                                });
                                (station.id, station.server_id)
                            };
                            let runtime = self
                                .station_runtime
                                .get(&station_id)
                                .cloned()
                                .unwrap_or_default();
                            ui.label(
                                RichText::new(format!(
                                    "State: {:?}: {}",
                                    runtime.state, runtime.message
                                ))
                                .size(12.0),
                            );
                            ui.horizontal(|ui| {
                                if matches!(
                                    runtime.state,
                                    ConnectionState::Connected | ConnectionState::Connecting
                                ) {
                                    if ui.button("Disconnect").clicked() {
                                        self.disconnect_station(station_id);
                                    }
                                } else if ui.button("Connect").clicked() {
                                    self.connect_station(station_id);
                                }
                                if ui.button("Open server settings").clicked() {
                                    self.selected_server = server_id;
                                    self.show_servers = true;
                                }
                            });
                        }
                    });
                });
                ui.separator();
                ui.horizontal(|ui| {
                    if button_with_icon(ui, None, "Save", ButtonKind::Primary, self.palette)
                        .clicked()
                    {
                        commit = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        self.show_stations = open;
        if add {
            self.add_station();
        }
        if copy {
            self.copy_station();
        }
        if delete {
            self.delete_station();
        }
        if commit {
            self.commit_edit();
        } else if cancel {
            self.cancel_edit();
        }
    }

    fn draw_server_manager(&mut self, ctx: &egui::Context) {
        if !self.show_servers {
            return;
        }
        let mut open = true;
        let mut commit = false;
        let mut cancel = false;
        let mut add = false;
        let mut copy = false;
        let mut delete = false;
        let mut test: Option<u64> = None;
        let mut trust_toggle: Option<(u64, bool)> = None;
        egui::Window::new("Server Manager")
            .open(&mut open)
            .default_size([900.0, 540.0])
            .min_width(820.0)
            .show(ctx, |ui| {
                let palette = self.palette;
                let selected_server = self.selected_server;
                let hide_password = self.config.security.hide_passwords;
                let form_height = 360.0;
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(172.0);
                        ScrollArea::vertical()
                            .id_salt("server-list-scroll")
                            .max_height(330.0)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let servers = self.config.servers.clone();
                                for server in &servers {
                                    if ui
                                        .selectable_label(
                                            self.selected_server == server.id,
                                            format!(
                                                "{} ({})",
                                                server.name,
                                                server.server_type.label()
                                            ),
                                        )
                                        .clicked()
                                    {
                                        self.selected_server = server.id;
                                    }
                                }
                            });
                        ui.separator();
                        ui.horizontal(|ui| {
                            if ui.button("Add").clicked() {
                                add = true;
                            }
                            if ui.button("Copy").clicked() {
                                copy = true;
                            }
                            if ui.button("Delete").clicked() {
                                delete = true;
                            }
                        });
                    });
                    let (separator_rect, _) =
                        ui.allocate_exact_size(Vec2::new(1.0, form_height), egui::Sense::hover());
                    ui.painter().vline(
                        separator_rect.center().x,
                        separator_rect.y_range(),
                        egui::Stroke::new(1.0_f32, palette.separator),
                    );
                    ui.vertical(|ui| {
                        ui.set_min_width(648.0);
                        ScrollArea::vertical()
                            .id_salt("server-form-scroll")
                            .max_height(form_height)
                            .scroll_bar_visibility(
                                egui::scroll_area::ScrollBarVisibility::AlwaysVisible,
                            )
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let pos = self
                                    .config
                                    .servers
                                    .iter()
                                    .position(|server| server.id == selected_server);
                                let Some(pos) = pos else {
                                    ui.label("No server selected");
                                    return;
                                };
                                let server = &mut self.config.servers[pos];
                                egui::Grid::new("server-grid")
                                    .num_columns(2)
                                    .spacing([12.0, 8.0])
                                    .show(ui, |ui| {
                                        ui.label("Name");
                                        ui.add(
                                            TextEdit::singleline(&mut server.name)
                                                .desired_width(300.0),
                                        );
                                        ui.end_row();
                                        ui.label("Type");
                                        ComboBox::from_id_salt("server-type")
                                            .selected_text(server.server_type.label())
                                            .width(300.0)
                                            .show_ui(ui, |ui| {
                                                for kind in [
                                                    ServerType::Icecast,
                                                    ServerType::Shoutcast,
                                                    ServerType::WebRtc,
                                                ] {
                                                    ui.selectable_value(
                                                        &mut server.server_type,
                                                        kind,
                                                        kind.label(),
                                                    );
                                                }
                                            });
                                        ui.end_row();
                                        if server.server_type == ServerType::WebRtc {
                                            ui.label("WHIP URL");
                                            ui.add(
                                                TextEdit::singleline(&mut server.whip_url)
                                                    .hint_text("https://host/whip/endpoint")
                                                    .desired_width(300.0),
                                            );
                                            ui.end_row();
                                            ui.label("ICE server");
                                            ui.add(
                                                TextEdit::singleline(&mut server.ice_server)
                                                    .hint_text("stun:stun.l.google.com:19302")
                                                    .desired_width(300.0),
                                            );
                                            ui.end_row();
                                            ui.label("Bearer token");
                                            ui.add(
                                                TextEdit::singleline(&mut server.bearer_token)
                                                    .password(hide_password)
                                                    .desired_width(300.0),
                                            );
                                            ui.end_row();
                                            ui.label("");
                                            ui.label(
                                        RichText::new(
                                            "WebRTC (WHIP) sends Opus audio. Use an Opus encoder.",
                                        )
                                        .size(11.0)
                                        .color(palette.muted),
                                    );
                                            ui.end_row();
                                            ui.label("Certificate");
                                            let trusted = server.trusted_certificate;
                                            ui.horizontal(|ui| {
                                                ui.label(if trusted {
                                                    RichText::new("Trusted").color(palette.success)
                                                } else {
                                                    RichText::new("Not trusted")
                                                        .color(palette.muted)
                                                });
                                                if ui
                                                    .button(if trusted {
                                                        "Revoke trust"
                                                    } else {
                                                        "Trust certificate"
                                                    })
                                                    .clicked()
                                                {
                                                    trust_toggle = Some((server.id, !trusted));
                                                }
                                            });
                                            ui.end_row();
                                        } else {
                                            ui.label("Server address");
                                            ui.add(
                                                TextEdit::singleline(&mut server.address)
                                                    .desired_width(300.0),
                                            );
                                            ui.end_row();
                                            ui.label("Port");
                                            ui.add(
                                                DragValue::new(&mut server.port).range(1..=65535),
                                            );
                                            ui.end_row();
                                            ui.label("Username");
                                            ui.add(
                                                TextEdit::singleline(&mut server.username)
                                                    .desired_width(300.0),
                                            );
                                            ui.end_row();
                                            ui.label("Password");
                                            ui.add(
                                                TextEdit::singleline(&mut server.password)
                                                    .password(hide_password)
                                                    .hint_text(
                                                        if server.server_type
                                                            == ServerType::Shoutcast
                                                        {
                                                            "password or user:password:#streamid"
                                                        } else {
                                                            "source password"
                                                        },
                                                    )
                                                    .desired_width(300.0),
                                            );
                                            ui.end_row();
                                            ui.label("Mountpoint");
                                            ui.add(
                                                TextEdit::singleline(&mut server.mountpoint)
                                                    .desired_width(300.0),
                                            );
                                            ui.end_row();
                                            ui.label("");
                                            ui.label(
                                                RichText::new(
                                                    "Liquidsoap: use the exact input.harbor(\"mount\") name without a leading slash.",
                                                )
                                                .size(10.5)
                                                .color(palette.muted),
                                            );
                                            ui.end_row();
                                            ui.label("Encryption");
                                            ui.checkbox(&mut server.encryption, "Use SSL/TLS");
                                            ui.end_row();
                                            ui.label("Legacy Icecast");
                                            ui.checkbox(
                                                &mut server.legacy_icecast,
                                                "Use SOURCE method (Icecast < 2.4)",
                                            );
                                            ui.end_row();
                                            ui.label("Inline metadata");
                                            ui.checkbox(
                                                &mut server.inline_metadata,
                                                "Send metadata in-stream (ICY, 8192 bytes)",
                                            );
                                            ui.end_row();
                                            ui.label("Certificate");
                                            let trusted = server.trusted_certificate;
                                            ui.horizontal(|ui| {
                                                ui.label(if trusted {
                                                    RichText::new("Trusted").color(palette.success)
                                                } else {
                                                    RichText::new("Not trusted")
                                                        .color(palette.muted)
                                                });
                                                if ui
                                                    .button(if trusted {
                                                        "Revoke trust"
                                                    } else {
                                                        "Trust certificate"
                                                    })
                                                    .clicked()
                                                {
                                                    trust_toggle = Some((server.id, !trusted));
                                                }
                                            });
                                            ui.end_row();
                                        }
                                        ui.label("Station info");
                                        ui.label(
                                            RichText::new("Supports %N and date placeholders")
                                                .size(11.0)
                                                .color(palette.muted),
                                        );
                                        ui.end_row();
                                        ui.label("Name");
                                        ui.add(
                                            TextEdit::singleline(&mut server.station_name)
                                                .desired_width(300.0),
                                        );
                                        ui.end_row();
                                        ui.label("Description");
                                        ui.add(
                                            TextEdit::singleline(&mut server.description)
                                                .desired_width(300.0),
                                        );
                                        ui.end_row();
                                        ui.label("Genre");
                                        ui.add(
                                            TextEdit::singleline(&mut server.genre)
                                                .desired_width(300.0),
                                        );
                                        ui.end_row();
                                        ui.label("URL");
                                        ui.add(
                                            TextEdit::singleline(&mut server.url)
                                                .desired_width(300.0),
                                        );
                                        ui.end_row();
                                        ui.label("Public");
                                        ui.checkbox(&mut server.public, "List in public directory");
                                        ui.end_row();
                                        ui.label("Variables");
                                        ui.checkbox(
                                            &mut server.expand_variables,
                                            "Expand variables in station infos",
                                        );
                                        ui.end_row();
                                        ui.label("Listener URL");
                                        ui.add(
                                            TextEdit::singleline(&mut server.listeners_url)
                                                .hint_text("/status-json.xsl or /7.html")
                                                .desired_width(300.0),
                                        );
                                        ui.end_row();
                                        ui.label("Listener mount");
                                        ui.add(
                                            TextEdit::singleline(&mut server.listeners_mountpoint)
                                                .hint_text("mountpoint for Icecast JSON")
                                                .desired_width(300.0),
                                        );
                                        ui.end_row();
                                    });
                            });
                        ui.separator();
                        ui.horizontal(|ui| {
                            if button_with_icon(ui, None, "Save", ButtonKind::Primary, palette)
                                .clicked()
                            {
                                commit = true;
                            }
                            if ui.button("Cancel").clicked() {
                                cancel = true;
                            }
                            ui.separator();
                            if ui.button("Test connection").clicked() {
                                test = Some(selected_server);
                            }
                            if !self.server_test_message.is_empty() {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&self.server_test_message)
                                            .size(11.5)
                                            .color(palette.muted),
                                    )
                                    .truncate(),
                                );
                            }
                        });
                    });
                });
            });
        self.show_servers = open;
        if add {
            self.add_server();
        }
        if copy {
            self.copy_server();
        }
        if delete {
            self.delete_server();
        }
        if let Some((id, trusted)) = trust_toggle
            && let Some(server) = self
                .config
                .servers
                .iter_mut()
                .find(|server| server.id == id)
        {
            server.trusted_certificate = trusted;
            if server.trusted_certificate {
                self.certificate_prompt = None;
            }
        }
        if let Some(id) = test
            && let Some(server) = self.config.server(id).cloned()
        {
            self.server_test_message = "Testing connection...".into();
            let runtime = self.runtime.clone();
            let events = self.event_tx.clone();
            runtime.spawn(async move {
                let result = if server.server_type == ServerType::WebRtc {
                    if server.whip_url.trim().is_empty() {
                        Err(anyhow::anyhow!("WHIP URL is required"))
                    } else {
                        engine::test_connection(&server).await
                    }
                } else {
                    engine::test_connection(&server).await
                };
                let (message, error) = match result {
                    Ok(()) => (format!("Connection to {} succeeded", server.address), false),
                    Err(error) => (format!("Connection failed: {error:#}"), true),
                };
                let _ = events.send(crate::engine::EngineEvent::Status { message, error });
            });
        }
        if commit {
            self.commit_edit();
        } else if cancel {
            self.cancel_edit();
        }
    }

    fn draw_encoder_manager(&mut self, ctx: &egui::Context) {
        if !self.show_encoders {
            return;
        }
        let mut open = true;
        let mut commit = false;
        let mut cancel = false;
        let mut add = false;
        let mut copy = false;
        let mut delete = false;
        egui::Window::new("Encoder Manager")
            .open(&mut open)
            .default_size([820.0, 480.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(190.0);
                        let encoders = self.config.encoders.clone();
                        for encoder in &encoders {
                            if ui
                                .selectable_label(
                                    self.selected_encoder == encoder.id,
                                    format!("{} ({})", encoder.name, encoder.codec.label()),
                                )
                                .clicked()
                            {
                                self.selected_encoder = encoder.id;
                            }
                        }
                        ui.separator();
                        ui.horizontal(|ui| {
                            if ui.button("Add").clicked() {
                                add = true;
                            }
                            if ui.button("Copy").clicked() {
                                copy = true;
                            }
                            if ui.button("Delete").clicked() {
                                delete = true;
                            }
                        });
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        let pos = self
                            .config
                            .encoders
                            .iter()
                            .position(|encoder| encoder.id == self.selected_encoder);
                        let Some(pos) = pos else {
                            return;
                        };
                        let encoder = &mut self.config.encoders[pos];
                        egui::Grid::new("encoder-grid")
                            .num_columns(2)
                            .spacing([12.0, 8.0])
                            .show(ui, |ui| {
                                ui.label("Name");
                                ui.add(TextEdit::singleline(&mut encoder.name).desired_width(260.0));
                                ui.end_row();
                                ui.label("Codec");
                                ComboBox::from_id_salt("encoder-codec")
                                    .selected_text(encoder.codec.label())
                                    .width(260.0)
                                    .show_ui(ui, |ui| {
                                        for codec in Codec::ALL {
                                            ui.selectable_value(&mut encoder.codec, codec, codec.label());
                                        }
                                    });
                                ui.end_row();
                                if encoder.codec != Codec::Flac && encoder.codec != Codec::Wav {
                                    ui.label("Bitrate");
                                    ComboBox::from_id_salt("encoder-bitrate")
                                        .selected_text(format!("{} kbps", encoder.bitrate_kbps))
                                        .width(260.0)
                                        .show_ui(ui, |ui| {
                                            for rate in [32, 48, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320] {
                                                ui.selectable_value(
                                                    &mut encoder.bitrate_kbps,
                                                    rate,
                                                    format!("{rate} kbps"),
                                                );
                                            }
                                        });
                                    ui.end_row();
                                }
                                ui.label("Sample rate");
                                let rates: &[u32] = if encoder.codec == Codec::Opus {
                                    &[48_000]
                                } else {
                                    &[8_000, 11_025, 16_000, 22_050, 24_000, 32_000, 44_100, 48_000, 96_000]
                                };
                                ComboBox::from_id_salt("encoder-rate")
                                    .selected_text(format!("{} Hz", if encoder.codec == Codec::Opus { 48_000 } else { encoder.sample_rate }))
                                    .width(260.0)
                                    .show_ui(ui, |ui| {
                                        for rate in rates {
                                            ui.selectable_value(&mut encoder.sample_rate, *rate, format!("{rate} Hz"));
                                        }
                                    });
                                ui.end_row();
                                ui.label("Channels");
                                ui.horizontal(|ui| {
                                    ui.radio_value(&mut encoder.channels, 2, "Stereo");
                                    ui.radio_value(&mut encoder.channels, 1, "Mono");
                                });
                                ui.end_row();
                                if encoder.codec == Codec::Mp3 || encoder.codec == Codec::Opus || encoder.codec == Codec::Vorbis {
                                    ui.label("Encoding mode");
                                    ComboBox::from_id_salt("encoder-mode")
                                        .selected_text(encoder.encoding_mode.clone())
                                        .width(260.0)
                                        .show_ui(ui, |ui| {
                                            for option in ["CBR", "VBR", "ABR"] {
                                                ui.selectable_value(&mut encoder.encoding_mode, option.to_string(), option);
                                            }
                                        });
                                    ui.end_row();
                                }
                                if encoder.codec == Codec::Aac {
                                    ui.label("Profile");
                                    ComboBox::from_id_salt("encoder-profile")
                                        .selected_text(encoder.profile.clone())
                                        .width(260.0)
                                        .show_ui(ui, |ui| {
                                            for option in ["Auto", "LC", "HE", "HEv2", "Main"] {
                                                ui.selectable_value(&mut encoder.profile, option.to_string(), option);
                                            }
                                        });
                                    ui.end_row();
                                }
                                if encoder.codec == Codec::Mp3 {
                                    ui.label("Options");
                                    ui.checkbox(&mut encoder.afterburner, "Afterburner");
                                    ui.end_row();
                                    ui.label("Bandwidth");
                                    ui.horizontal(|ui| {
                                        ui.checkbox(&mut encoder.manual_bandwidth, "Manual");
                                        ui.add_enabled(encoder.manual_bandwidth, DragValue::new(&mut encoder.bandwidth_hz).range(1000..=24000).suffix(" Hz"));
                                    });
                                    ui.end_row();
                                }
                            });
                        ui.label(
                            RichText::new("MP3 uses LAME, AAC uses a pure Rust AAC-LC encoder, Opus uses libopus, Vorbis uses libvorbis, FLAC and WAV are native. Opus is always delivered at 48 kHz. Some advanced encoder fields are stored for compatibility and mapped where the backend supports them.")
                                .size(11.0)
                                .color(self.palette.muted),
                        );
                        ui.separator();
                        ui.horizontal(|ui| {
                            if button_with_icon(ui, None, "Save", ButtonKind::Primary, self.palette).clicked() {
                                commit = true;
                            }
                            if ui.button("Cancel").clicked() {
                                cancel = true;
                            }
                        });
                    });
                });
            });
        self.show_encoders = open;
        if add {
            self.add_encoder();
        }
        if copy {
            self.copy_encoder();
        }
        if delete {
            self.delete_encoder();
        }
        if commit {
            self.commit_edit();
        } else if cancel {
            self.cancel_edit();
        }
    }

    fn draw_mixer_window(&mut self, ctx: &egui::Context) {
        if !self.show_mixer {
            return;
        }
        let mut window_open = true;
        let mut close = false;
        egui::Window::new("Audio Mixer")
            .open(&mut window_open)
            .default_size([900.0, 470.0])
            .show(ctx, |ui| {
                let palette = self.palette;
                ui.label(
                    RichText::new("Input faders and bus gains are applied live. Master slider is also on the main window.")
                        .size(11.0)
                        .color(palette.muted),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    for index in [0usize, 1, 2, 4, 5, MIXER_MASTER] {
                        if index >= self.config.mixer.len() {
                            continue;
                        }
                        let is_master = index == MIXER_MASTER;
                        let name = if is_master {
                            "Master Gain".to_string()
                        } else {
                            self.config.mixer[index].name.clone()
                        };
                        ui.vertical(|ui| {
                            ui.set_width(96.0);
                            ui.label(RichText::new(name).size(12.0).strong().color(palette.text));
                            let (gain_range, default_gain) = if is_master {
                                (24.0, 0.0)
                            } else {
                                (18.0, 0.0)
                            };
                            let mut gain = if is_master {
                                self.config.dsp.master_gain_db
                            } else {
                                self.config.mixer[index].gain_db
                            };
                            let response = vertical_fader(ui, &mut gain, -gain_range, gain_range, 170.0);
                            if response.double_clicked() {
                                gain = default_gain;
                            }
                            ui.label(format!("{:+.1} dB", gain));
                            if is_master {
                                self.config.dsp.master_gain_db = gain;
                            } else {
                                self.config.mixer[index].gain_db = gain;
                                let muted = self.config.mixer[index].muted;
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Mute").size(11.0).color(
                                                if muted {
                                                    Color32::WHITE
                                                } else {
                                                    palette.text
                                                },
                                            ),
                                        )
                                        .fill(if muted {
                                            palette.danger_fill
                                        } else {
                                            palette.control
                                        })
                                        .min_size(Vec2::new(44.0, 22.0)),
                                    )
                                    .clicked()
                                {
                                    self.config.mixer[index].muted = !muted;
                                }
                            }
                            let active = match index {
                                4 => {
                                    self.config.stream.delay_enabled
                                        && self.audio.delay.status()
                                            != crate::audio::DelayStatus::Live
                                }
                                5 => self.is_recording(),
                                _ => false,
                            };
                            if active {
                                ui.label(RichText::new("active").size(10.0).color(palette.success));
                            }
                        });
                        if index != MIXER_MASTER {
                            ui.separator();
                        }
                    }
                });
                ui.add_space(12.0);
                egui::Frame::new()
                    .fill(palette.panel_alt)
                    .corner_radius(egui::CornerRadius::same(8))
                    .inner_margin(egui::Margin::same(8))
                    .show(ui, |ui| {
                        ui.label(RichText::new("Crossfader").strong());
                        ui.horizontal(|ui| {
                            ui.label("Input 1");
                            let mut value = self.crossfader;
                            let response = ui.add(
                                Slider::new(&mut value, 0.0..=100.0).show_value(false),
                            );
                            if response.double_clicked() {
                                value = 50.0;
                            }
                            self.crossfader = value;
                            ui.label("Input 2");
                            ui.label(RichText::new(format!("{:.0}%", self.crossfader)).size(11.0).color(palette.muted));
                        });
                    });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if button_with_icon(ui, None, "Close", ButtonKind::Primary, palette).clicked() {
                        close = true;
                    }
                    if ui.button("Reset all gains").clicked() {
                        for index in 0..self.config.mixer.len() {
                            self.config.mixer[index].gain_db = 0.0;
                            self.config.mixer[index].muted = false;
                        }
                        self.config.dsp.master_gain_db = 0.0;
                        self.crossfader = 50.0;
                    }
                });
            });
        self.show_mixer = window_open && !close;
    }

    fn draw_effects_window(&mut self, ctx: &egui::Context) {
        if !self.show_effects {
            return;
        }
        let mut window_open = true;
        let mut close = false;
        egui::Window::new("Audio Effects")
            .open(&mut window_open)
            .default_size([880.0, 620.0])
            .show(ctx, |ui| {
                let palette = self.palette;
                egui::ScrollArea::vertical().show(ui, |ui| {
                    section_heading(ui, "10-band equalizer", palette);
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.config.dsp.eq_stream, "Stream");
                        ui.checkbox(&mut self.config.dsp.eq_record, "Rec");
                    });
                    let eq_freqs = ["31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"];
                    ui.horizontal(|ui| {
                        for (index, label) in eq_freqs.iter().enumerate() {
                            ui.vertical(|ui| {
                                let mut value = self.config.dsp.eq[index];
                                let response = vertical_fader(ui, &mut value, -15.0, 15.0, 130.0);
                                if response.double_clicked() {
                                    value = 0.0;
                                }
                                self.config.dsp.eq[index] = value;
                                ui.label(format!("{:+.1}", value));
                                ui.label(RichText::new(*label).size(11.0).color(palette.muted));
                            });
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui.button("Flat").clicked() {
                            self.config.dsp.eq = [0.0; 10];
                        }
                        if ui.button("Voice").clicked() {
                            self.config.dsp.eq = [0.0, 0.0, 2.0, 3.0, 3.0, 3.0, 2.0, 0.0, -1.0, -1.0];
                        }
                        if ui.button("Music").clicked() {
                            self.config.dsp.eq = [2.0, 1.0, 0.0, -1.0, -1.0, 0.0, 1.0, 2.0, 3.0, 3.0];
                        }
                    });
                    section_heading(ui, "Compressor", palette);
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.config.dsp.compressor_enabled, "Enable");
                        ui.add_enabled_ui(self.config.dsp.compressor_enabled, |ui| {
                            ui.checkbox(&mut self.config.dsp.compressor_stream, "Stream");
                            ui.checkbox(&mut self.config.dsp.compressor_record, "Rec");
                            ui.checkbox(&mut self.config.dsp.aggressive_mode, "Aggressive mode");
                        });
                    });
                    ui.add_enabled_ui(self.config.dsp.compressor_enabled, |ui| {
                        egui::Grid::new("comp-grid").num_columns(4).spacing([12.0, 6.0]).show(ui, |ui| {
                            ui.label("Threshold");
                            ui.add(DragValue::new(&mut self.config.dsp.compressor_threshold_db).range(-60.0..=0.0).suffix(" dB"));
                            ui.label("Ratio");
                            ui.add(DragValue::new(&mut self.config.dsp.compressor_ratio).range(1.0..=20.0).speed(0.1));
                            ui.end_row();
                            ui.label("Attack");
                            ui.add(DragValue::new(&mut self.config.dsp.compressor_attack_ms).range(0.1..=200.0).speed(0.1).suffix(" ms"));
                            ui.label("Release");
                            ui.add(DragValue::new(&mut self.config.dsp.compressor_release_ms).range(1.0..=2000.0).speed(1.0).suffix(" ms"));
                            ui.end_row();
                            ui.label("Makeup gain");
                            ui.add(DragValue::new(&mut self.config.dsp.compressor_makeup_db).range(-12.0..=24.0).speed(0.1).suffix(" dB"));
                            ui.label("");
                            ui.label("");
                            ui.end_row();
                        });
                    });
                    section_heading(ui, "Limiter", palette);
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.config.dsp.limiter_enabled, "Enable");
                        ui.add_enabled_ui(self.config.dsp.limiter_enabled, |ui| {
                            ui.checkbox(&mut self.config.dsp.limiter_stream, "Stream");
                            ui.checkbox(&mut self.config.dsp.limiter_record, "Rec");
                        });
                    });
                    ui.add_enabled_ui(self.config.dsp.limiter_enabled, |ui| {
                        egui::Grid::new("limiter-grid").num_columns(4).spacing([12.0, 6.0]).show(ui, |ui| {
                            ui.label("Ceiling");
                            ui.add(DragValue::new(&mut self.config.dsp.limiter_ceiling_db).range(-24.0..=0.0).speed(0.1).suffix(" dB"));
                            ui.label("Release");
                            ui.add(DragValue::new(&mut self.config.dsp.limiter_release_ms).range(0.1..=500.0).speed(0.1).suffix(" ms"));
                            ui.end_row();
                            ui.label("Attack");
                            ui.add(DragValue::new(&mut self.config.dsp.limiter_attack_ms).range(0.05..=50.0).speed(0.05).suffix(" ms"));
                            ui.label("");
                            ui.label("");
                            ui.end_row();
                        });
                    });
                    ui.label(
                        RichText::new("Equalizer, compressor and limiter run independently on the streaming and recording paths according to the Stream/Rec checkboxes.")
                            .size(11.0)
                            .color(palette.muted),
                    );
                    ui.separator();
                    ui.horizontal(|ui| {
                        if button_with_icon(ui, None, "Save", ButtonKind::Primary, palette).clicked() {
                            self.commit_edit();
                        }
                        if ui.button("Close").clicked() {
                            close = true;
                        }
                    });
                });
            });
        self.show_effects = window_open && !close;
    }

    fn draw_player_window(&mut self, ctx: &egui::Context) {
        if !self.show_player {
            return;
        }
        let mut open = true;
        egui::Window::new("Audio Player")
            .open(&mut open)
            .default_size([960.0, 620.0])
            .show(ctx, |ui| {
                let palette = self.palette;
                ui.horizontal(|ui| {
                    if ui.button("Open file").clicked() {
                        self.choose_track(self.active_deck);
                    }
                    if ui.button("Add to library").clicked()
                        && let Some(paths) = rfd::FileDialog::new()
                            .add_filter(
                                "Audio",
                                &["mp3", "m4a", "aac", "wav", "flac", "ogg", "opus"],
                            )
                            .pick_files()
                    {
                        for path in paths {
                            self.library.push(crate::app::Track {
                                title: path
                                    .file_stem()
                                    .and_then(|stem| stem.to_str())
                                    .unwrap_or("Track")
                                    .to_string(),
                                artist: String::new(),
                                duration: 0.0,
                                path,
                            });
                        }
                    }
                    if !self.library.is_empty() {
                        let track =
                            self.library[self.show_index.min(self.library.len() - 1)].clone();
                        ui.label(
                            RichText::new(format!("{} - {}", track.artist, track.title))
                                .color(palette.muted),
                        );
                    }
                });
                ui.add_space(8.0);
                let deck_count = self.decks.len();
                for index in 0..deck_count {
                    let palette = self.palette;
                    let active = self.active_deck == index;
                    egui::Frame::new()
                        .fill(if active {
                            palette.accent_soft
                        } else {
                            palette.panel_alt
                        })
                        .corner_radius(egui::CornerRadius::same(8))
                        .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.set_width(220.0);
                                ui.label(
                                    RichText::new(format!(
                                        "DECK {}",
                                        if index == 0 { "A" } else { "B" }
                                    ))
                                    .size(11.0)
                                    .color(palette.muted),
                                );
                                ui.label(
                                    RichText::new(&self.decks[index].title)
                                        .size(17.0)
                                        .strong()
                                        .color(palette.text),
                                );
                                ui.label(
                                    RichText::new(&self.decks[index].artist)
                                        .size(12.0)
                                        .color(palette.muted),
                                );
                                ui.horizontal(|ui| {
                                    if ui.button("Load").clicked() {
                                        self.choose_track(index);
                                    }
                                    if ui.button("Select").clicked() {
                                        self.active_deck = index;
                                    }
                                    ui.label(format!(
                                        "{} / {}",
                                        format_time(self.decks[index].position),
                                        format_time(self.decks[index].duration)
                                    ));
                                });
                            });
                            ui.vertical(|ui| {
                                waveform(
                                    ui,
                                    430.0,
                                    82.0,
                                    self.decks[index].waveform_seed,
                                    if self.decks[index].duration > 0.0 {
                                        (self.decks[index].position / self.decks[index].duration)
                                            as f32
                                    } else {
                                        0.0
                                    },
                                    palette,
                                );
                                ui.horizontal(|ui| {
                                    let playing = self.decks[index]
                                        .player
                                        .as_ref()
                                        .is_some_and(|player| !player.is_paused());
                                    if button_with_icon(
                                        ui,
                                        Some(if playing {
                                            AppIcon::Pause
                                        } else {
                                            AppIcon::Play
                                        }),
                                        if playing { "Pause" } else { "Play" },
                                        ButtonKind::Primary,
                                        palette,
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
                                    if button_with_icon(
                                        ui,
                                        Some(AppIcon::Stop),
                                        "Stop",
                                        ButtonKind::Secondary,
                                        palette,
                                    )
                                    .clicked()
                                    {
                                        if let Some(player) = self.decks[index].player.take() {
                                            player.stop();
                                        }
                                        self.decks[index].position = 0.0;
                                    }
                                    let repeat = self.decks[index].repeat;
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("Repeat").size(13.0).color(
                                                    if repeat {
                                                        palette.accent
                                                    } else {
                                                        palette.text
                                                    },
                                                ),
                                            )
                                            .fill(if repeat {
                                                palette.accent_soft
                                            } else {
                                                palette.control
                                            }),
                                        )
                                        .clicked()
                                    {
                                        self.decks[index].repeat = !repeat;
                                    }
                                });
                            });
                        });
                    });
                    ui.add_space(6.0);
                }
                section_heading(ui, "Library", palette);
                if self.library.is_empty() {
                    ui.label(
                        RichText::new("No tracks in the library yet. Open a file or add tracks to the library.")
                            .size(11.5)
                            .color(palette.muted),
                    );
                }
                ScrollArea::vertical().max_height(130.0).show(ui, |ui| {
                    let tracks = self.library.clone();
                    for (index, track) in tracks.iter().enumerate() {
                        ui.horizontal(|ui| {
                            let duration = if track.duration > 0.0 {
                                format!(" [{}]", format_time(track.duration))
                            } else {
                                String::new()
                            };
                            if ui
                                .selectable_label(
                                    index == self.show_index,
                                    format!("{} - {}{}", track.artist, track.title, duration),
                                )
                                .clicked()
                            {
                                self.show_index = index;
                                self.load_track(self.active_deck, track.path.clone(), false);
                            }
                        });
                    }
                });
                section_heading(ui, "Soundboard", palette);
                ui.horizontal(|ui| {
                    for index in 0..4 {
                        let label = self.soundboard[index]
                            .as_ref()
                            .and_then(|path| path.file_stem())
                            .and_then(|stem| stem.to_str())
                            .map(|name| name.to_string())
                            .unwrap_or_else(|| format!("Slot {}", index + 1));
                        if ui.button(label).clicked() {
                            self.play_soundboard(index);
                        }
                        if ui.small_button("...").clicked()
                            && let Some(path) = rfd::FileDialog::new()
                                .add_filter("Audio", &["mp3", "wav", "flac", "ogg", "m4a"])
                                .pick_file()
                        {
                            self.soundboard[index] = Some(path);
                        }
                    }
                });
            });
        self.show_player = open;
    }

    fn draw_scheduler_window(&mut self, ctx: &egui::Context) {
        if !self.show_scheduler {
            return;
        }
        let mut open = true;
        let mut commit = false;
        let mut cancel = false;
        let mut delete_event = false;
        egui::Window::new("Scheduler")
            .open(&mut open)
            .default_size([760.0, 500.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(180.0);
                        let events = self.config.scheduler.clone();
                        for event in &events {
                            if ui
                                .selectable_label(
                                    self.selected_schedule == event.id,
                                    format!("{} ({})", event.name, event.time),
                                )
                                .clicked()
                            {
                                self.selected_schedule = event.id;
                            }
                        }
                        if ui.button("Add event").clicked() {
                            self.add_schedule();
                        }
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        let pos = self
                            .config
                            .scheduler
                            .iter()
                            .position(|event| event.id == self.selected_schedule)
                            .or_else(|| (!self.config.scheduler.is_empty()).then_some(0));
                        let Some(pos) = pos else {
                            ui.label(
                                "No scheduled events. Add one to automate streaming or recording.",
                            );
                            return;
                        };
                        self.selected_schedule = self.config.scheduler[pos].id;
                        let event = &mut self.config.scheduler[pos];
                        ui.horizontal(|ui| {
                            ui.label("Name");
                            ui.add(
                                egui::TextEdit::singleline(&mut event.name).desired_width(220.0),
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.label("Action");
                            egui::ComboBox::from_id_salt("schedule-action")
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
                            ui.label("Time");
                            ui.add(egui::TextEdit::singleline(&mut event.time).desired_width(60.0));
                        });
                        ui.label("Days");
                        ui.horizontal(|ui| {
                            for (index, label) in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
                                .iter()
                                .enumerate()
                            {
                                ui.checkbox(&mut event.days[index], *label);
                            }
                        });
                        ui.checkbox(&mut event.enabled, "Enabled");
                        if let Some(last) = &event.last_fired {
                            ui.label(
                                RichText::new(format!("Last fired: {last}"))
                                    .size(11.0)
                                    .color(self.palette.muted),
                            );
                        }
                        if ui.button("Delete event").clicked() {
                            delete_event = true;
                        }
                    });
                });
                ui.separator();
                ui.horizontal(|ui| {
                    if button_with_icon(ui, None, "Save", ButtonKind::Primary, self.palette)
                        .clicked()
                    {
                        commit = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        self.show_scheduler = open;
        if delete_event {
            self.config
                .scheduler
                .retain(|item| item.id != self.selected_schedule);
            self.selected_schedule = self
                .config
                .scheduler
                .first()
                .map(|event| event.id)
                .unwrap_or(0);
        }
        if commit {
            self.commit_edit();
        } else if cancel {
            self.cancel_edit();
        }
    }
}

fn device_combo(
    ui: &mut Ui,
    id: &str,
    value: &mut String,
    options: &[audio::DeviceOption],
    width: f32,
) {
    let selected = audio::device_display_label(value, options);
    ComboBox::from_id_salt(id)
        .selected_text(selected)
        .width(width)
        .show_ui(ui, |ui| {
            for option in options {
                ui.selectable_value(value, option.value.clone(), &option.label);
            }
        });
}

fn commands_missing(mappings: &mut Vec<MidiMapping>) {
    for command in MidiCommand::ALL {
        if !mappings.iter().any(|mapping| mapping.command == command) {
            mappings.push(MidiMapping {
                command,
                ..MidiMapping::default()
            });
        }
    }
}

use crate::app::ConnectionState;
