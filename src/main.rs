#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]
mod app;
mod audio;
mod control;
mod credential;
mod encoder;
mod engine;
mod midi;
mod model;
mod update;
mod widgets;
mod windows;

use app::ButtApp;
use control::CliOutcome;
use eframe::NativeOptions;
use egui::ViewportBuilder;

fn main() -> eframe::Result<()> {
    #[cfg(target_os = "windows")]
    set_windows_app_id();
    #[cfg(all(target_os = "windows", not(debug_assertions)))]
    attach_parent_console();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let outcome = match control::parse_cli(&args) {
        Ok(outcome) => outcome,
        Err(error) => {
            eprintln!("{error}");
            eprintln!("\n{}", control::help_text());
            std::process::exit(2);
        }
    };
    match outcome {
        CliOutcome::Help => {
            println!("{}", control::help_text());
            Ok(())
        }
        CliOutcome::ListDevices => {
            println!("{}", audio::list_audio_devices());
            Ok(())
        }
        CliOutcome::Control {
            host,
            port,
            udp,
            command,
            status,
            quiet,
        } => {
            let result = if udp {
                control::send_command_udp(&host, port, &command)
            } else {
                control::send_command_tcp(&host, port, &command)
            };
            match result {
                Ok(response) => {
                    if status
                        || response.starts_with("ERR")
                        || (!quiet && !response.is_empty() && response != "OK")
                    {
                        println!("{response}");
                    }
                    if response.starts_with("ERR") {
                        std::process::exit(1);
                    }
                }
                Err(error) => {
                    eprintln!("{error}");
                    std::process::exit(1);
                }
            }
            Ok(())
        }
        CliOutcome::Gui(options) => {
            if let Some(path) = &options.config_path {
                model::set_config_path(path.clone());
            }
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("create Tokio runtime");
            let config = model::Config::load();
            let mut viewport = ViewportBuilder::default()
                .with_inner_size([1060.0, 720.0])
                .with_min_inner_size([900.0, 620.0])
                .with_position([80.0, 80.0])
                .with_app_id("buttno");
            if config.misc.remember_position
                && let Some(state) = model::load_window_state()
            {
                viewport = viewport
                    .with_position([state.x, state.y])
                    .with_inner_size([state.width.max(900.0), state.height.max(620.0)]);
            }
            let icon_data =
                eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon_256.png"))
                    .expect("decode BUTTno app icon");
            let viewport = viewport.with_icon(icon_data);
            let native_options = NativeOptions {
                viewport,
                vsync: true,
                persist_window: false,
                ..Default::default()
            };
            let handle = runtime.handle().clone();
            let result = eframe::run_native(
                "BUTTno 0.3.6f",
                native_options,
                Box::new(move |cc| Ok(Box::new(ButtApp::new(cc, handle, options)))),
            );
            drop(runtime);
            result
        }
    }
}

#[cfg(all(target_os = "windows", not(debug_assertions)))]
fn attach_parent_console() {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_WRITE, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AttachConsole, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle,
    };
    unsafe {
        if AttachConsole(ATTACH_PARENT_PROCESS) != 0 {
            let wide: Vec<u16> = "CONOUT$".encode_utf16().chain(std::iter::once(0)).collect();
            let handle = CreateFileW(
                wide.as_ptr(),
                FILE_GENERIC_WRITE,
                FILE_SHARE_WRITE,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                std::ptr::null_mut(),
            );
            if handle != INVALID_HANDLE_VALUE {
                SetStdHandle(STD_OUTPUT_HANDLE, handle);
                SetStdHandle(STD_ERROR_HANDLE, handle);
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn set_windows_app_id() {
    let wide: Vec<u16> = "Legionsa.BUTTno"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(wide.as_ptr());
    }
}
