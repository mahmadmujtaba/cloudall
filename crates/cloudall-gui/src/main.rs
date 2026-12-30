#![forbid(unsafe_code)]

use eframe::egui;

mod app;
mod fonts;
mod settings;
mod theme;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1500.0, 880.0])
            .with_min_inner_size([1220.0, 760.0])
            .with_title("CloudAll"),
        ..Default::default()
    };

    eframe::run_native(
        "CloudAll",
        options,
        Box::new(|cc| Ok(Box::new(app::CloudAllApp::new(cc)))),
    )
}
