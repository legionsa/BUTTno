mod app;
mod audio;
mod engine;
mod model;
mod widgets;
mod windows;

use app::ButtApp;
use eframe::NativeOptions;
use egui::ViewportBuilder;

fn main() -> eframe::Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("create Tokio runtime");
    let options = NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size([1280.0, 760.0])
            .with_min_inner_size([1040.0, 720.0])
            .with_position([80.0, 80.0])
            .with_app_id("buttno"),
        vsync: true,
        persist_window: false,
        ..Default::default()
    };
    eframe::run_native(
        "BUTTno 0.1.0",
        options,
        Box::new(move |cc| Ok(Box::new(ButtApp::new(cc, runtime.handle().clone())))),
    )
}
