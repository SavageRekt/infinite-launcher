#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod backend;
mod config;
mod mods;
mod saves;
mod system;
mod theme;
mod ui;

use config::Profile;
use ui::{LaunchDirectives, LauncherApp, Tab};

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let initial_tab = args.windows(2).find(|w| w[0] == "--tab").and_then(|w| match w[1].as_str() {
        "play" | "home" | "library" => Some(Tab::Play),
        "setup" => Some(Tab::Setup),
        "graphics" => Some(Tab::Graphics),
        "mods" => Some(Tab::Mods),
        "saves" => Some(Tab::Saves),
        "controls" => Some(Tab::Controls),
        "logs" => Some(Tab::Logs),
        "settings" => Some(Tab::Settings),
        _ => None,
    });
    let auto_play = args.iter().any(|a| a == "--play");
    let exit_on_close = args.iter().any(|a| a == "--exit-on-close");
    let profile_override = args.windows(2).find(|w| w[0] == "--profile" || w[0] == "--console").and_then(|w| {
        match w[1].to_ascii_lowercase().as_str() {
            "x" | "series-x" => Some(Profile::X),
            "s" | "series-s" => Some(Profile::S),
            _ => None,
        }
    });
    let directives = LaunchDirectives {
        initial_tab,
        auto_play,
        exit_on_close,
        profile_override,
    };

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
        Box::new(move |cc| Ok(Box::new(LauncherApp::new(directives, cc.egui_ctx.clone())))),
    )
}
