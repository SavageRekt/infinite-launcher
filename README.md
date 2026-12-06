# Infinite Launcher

A fast, single-purpose launcher for the **Infinite** D3D12 layer, written in Rust for **Linux** and **Windows**. Pick your game folder, install Infinite, press Play.

> Use it only with a game you legally own, unpacked on your own PC. The launcher ships no game files, keys or SDKs.

![Play](docs/images/play.png)

## Features

- **One-click install and update** of Infinite from its GitHub releases, with a version check and an optional **auto update** when the launcher opens.
- **Play / Stop** with Profile X or Profile S, play time, launch count and last-played tracking.
- **Graphics page:** frame-rate target (30 / 40 / 60), output size, owned add-ons, streaming budget, intro video. Saved to `options.ini` and applied at every launch.
- **Controls page:** mouse and keyboard on or off, with an in-app editor for `bindings.ini`.
- **Setup checklist:** game folder detection, install state, update state, Wine/Proton detection, optional DLSS / FSR / Streamline library status.
- **Release notes** and a **launcher update notice** on the home page.
- **Live log** with filters, plus a `play.log` file for every run.
- **Linux done for you:** Wine / Proton Experimental detection, `WINEPREFIX`, VKD3D-Proton settings, `Z:\` paths, shader caches, Reflex off under Wine.
- **Maintenance:** clear the shader cache, open the game log and data folders.
- **Themes:** dark and light, six accent presets, adjustable glow.

| Setup | Graphics |
|---|---|
| ![Setup](docs/images/setup.png) | ![Graphics](docs/images/graphics.png) |

| Controls | Settings |
|---|---|
| ![Controls](docs/images/controls.png) | ![Settings](docs/images/settings.png) |

## Install

Download from the [latest release](https://github.com/SavageRekt/infinite-launcher/releases/latest):

- **Windows:** `infinite-launcher-win64.exe`, run it.
- **Linux:** `infinite-launcher-linux-x64.tar.gz`
  ```bash
  tar -xzf infinite-launcher-linux-x64.tar.gz
  ./infinite-launcher
  ```
  Needs Wine or Proton (Proton Experimental is detected automatically), a Vulkan driver, and Wayland or X11.

## First run

1. **Setup > Game folder:** choose the folder that holds `game_scarlett_master.exe`.
2. **Setup > Install:** downloads the newest Infinite.
3. Optional: drop the DLSS, FSR or Streamline libraries into their folders under `bin` (the Open bin folder button takes you there).
4. **Play**. In game, F9 shows the performance panel and F10 the settings menu.

## Build from source

Requires Rust 1.85 or newer.

**Linux** (Arch: `sudo pacman -S --needed base-devel libxkbcommon wayland mesa`; Debian/Ubuntu: `sudo apt install build-essential libxkbcommon-dev libwayland-dev libgl1-mesa-dev libgtk-3-dev`)
```bash
git clone https://github.com/SavageRekt/infinite-launcher.git
cd infinite-launcher
cargo build --release
./target/release/infinite-launcher
```

**Windows** (Rust via [rustup](https://rustup.rs) and the Visual Studio C++ Build Tools)
```powershell
git clone https://github.com/SavageRekt/infinite-launcher.git
cd infinite-launcher
cargo build --release
.\target\release\infinite-launcher.exe
```

**Windows build from Linux:** `cargo install cargo-xwin && cargo xwin build --release --target x86_64-pc-windows-msvc`

## Files

Settings live in your OS config folder (`config.json`). Infinite, its cache, saves and logs live in the install folder (Settings shows it).

## License

GPL-3.0-or-later.
