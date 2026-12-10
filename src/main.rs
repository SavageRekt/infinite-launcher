#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod backend;
mod config;
mod saves;
mod system;
mod theme;
mod ui;

use ui::{LauncherApp, Tab};

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let initial_tab = args.windows(2).find(|w| w[0] == "--tab").and_then(|w| match w[1].as_str() {
        "play" | "home" | "library" => Some(Tab::Play),
        "setup" => Some(Tab::Setup),
        "graphics" => Some(Tab::Graphics),
        "saves" => Some(Tab::Saves),
        "controls" => Some(Tab::Controls),
        "logs" => Some(Tab::Logs),
        "settings" => Some(Tab::Settings),
        _ => None,
    });

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1180.0, 740.0])
            .with_min_inner_size([920.0, 600.0])
            .with_title("Infinite Launcher"),
        vsync: false,
        ..Default::default()
    };

    eframe::run_native(
        "Infinite Launcher",
        options,
        Box::new(move |cc| Ok(Box::new(LauncherApp::new(initial_tab, cc.egui_ctx.clone())))),
    )
}
