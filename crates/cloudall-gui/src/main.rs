#![forbid(unsafe_code)]

use eframe::egui;

mod app;
mod fonts;
mod settings;
mod theme;

fn main() -> eframe::Result {
    let paths = cloudalld::Paths::from_env();
    let daemon = match cloudalld::RunningDaemon::spawn(paths, Some("127.0.0.1:0".to_owned())) {
        Ok(daemon) => daemon,
        Err(error) => {
            eprintln!("cloudall-gui: embedded daemon failed to start: {error}");
            std::process::exit(1);
        }
    };
    let api_url = daemon.base_url.clone();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1500.0, 880.0])
            .with_min_inner_size([1220.0, 760.0])
            .with_title("CloudAll"),
        ..Default::default()
    };

    // The daemon lives in this same process and serves the local REST API;
    // the GUI talks to it over HTTP and shuts it down on exit.
    let result = eframe::run_native(
        "CloudAll",
        options,
        Box::new(move |cc| Ok(Box::new(app::CloudAllApp::new(cc, api_url)))),
    );
    drop(daemon);
    result
}
