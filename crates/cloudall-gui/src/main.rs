#![forbid(unsafe_code)]

use eframe::egui;

mod app;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1080.0, 720.0])
            .with_min_inner_size([860.0, 560.0])
            .with_title("CloudAll"),
        ..Default::default()
    };

    eframe::run_native(
        "CloudAll",
        options,
        Box::new(|cc| Ok(Box::new(app::CloudAllApp::new(cc)))),
    )
}
