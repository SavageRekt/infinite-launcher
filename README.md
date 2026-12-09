# Infinite Launcher

A fast, focused compatibility launcher written in Rust for **Linux** and **Windows**. Pick your game folder, install the runtime, and press Play.

> Use it only with a game you legally own, unpacked on your own PC. The launcher ships no game files, keys, or proprietary SDKs.

![Play (Linux)](docs/images/play.png)
*Captured on Linux (Wayland) — Play view with live checklist and release notes.*

## Features

- **One-click install & update:** Downloads the newest release archive (supporting public or private repos via `gh` CLI / token, plus local `.zip` install), unpacks it cleanly, checks for updates on startup, and supports optional auto-update.
- **Play / Stop & profiles:** Launch with Profile X or Profile S, with play time, launch counter, and last-played tracking.
- **Save Manager (Prebuilt Saves, Snapshots & Folder Links):** Inspect live `XGameSave` containers, 1-click **Quick Backup Now**, load from **11 curated prebuilt story & test saves** (automatically backs up your live save first!), create named snapshots with notes, Export/Import `.zip`, 1-click import from standalone `larp\data`, and direct clickable links to your live saves & backups folders.
- **4K 60fps RT Rig Advisor, Custom Presets & Hover Tooltips:** Auto-detects GPU/VRAM/CPU/RAM with 1-click **Auto-Tune for My PC**, 6 streamlined built-in presets (*4K Quality*, *4K Performance*, *Ultrawide 1440p*, *1440p Balanced*, *1080p High FPS*, *Low VRAM Safe*), **Save / Load / Import / Export `.json` Custom Presets** directly on the Play screen (and via `Custom (Browse file...)` in the Presets dropdown), concise mouse-hover tooltips on every option, and full upscaler/FG/budget tuning.
- **Full-Bleed Wallpapers, Dynamic Material You (Monet) & Master OLED:** 4 built-in 1080p focal-framed wallpapers + custom image picker, real-time **Material You (Monet)** color extraction with 6 flavors (*Expressive*, *Vibrant*, *Tonal Spot*, *Fidelity*, *Fruit Salad*, *Neutral*), 22 curated themes, **Master OLED Black** pure `#000000` switch, pure-color toggle, animation toggle (0% idle GPU), and silky smooth Gaussian hover-only glow.
- **One-Click GE-Proton Downloader (Linux):** Automatically downloads and installs the latest **GE-Proton** (`GloriousEggroll/proton-ge-custom`) whenever Wine/Proton is missing.
- **Controls (`bindings.ini`):** Enable/disable mouse & keyboard mapping and edit `bindings.ini` directly in the app.
- **Setup checklist & release notes:** Verifies the game folder, runtime install state, update status, and Wine/Proton availability, and shows release notes on the home page.
- **Live Logs & Diagnostics:** Virtualized log viewer with live search, Copy Log, `stalls.log` shortcut, and one-click redacted Diagnostic Bundle (`.zip`) export.
- **Interactive Cache Visualizer & Maintenance:** Visual stacked cache usage bar (`shaders`, `pipelines`, `vkd3d_cache`, `nv_cache`, `ngx`) with 1-click per-bucket cleanup and 1-click NVIDIA driver profile (`nvprofile`).

## Screenshots (Linux)

| Setup | Graphics |
|---|---|
| ![Setup](docs/images/setup.png) | ![Graphics](docs/images/graphics.png) |

| Controls | Settings |
|---|---|
| ![Controls](docs/images/controls.png) | ![Settings](docs/images/settings.png) |

---

## Wine & Proton Compatibility (Linux)

On Linux, the launcher runs the Windows D3D12 compatibility layer seamlessly through **Wine** or **Proton** with zero manual scripts required:

- **Automatic Wine / Proton Detection:** Automatically checks for Steam's **Proton Experimental** (`~/.local/share/Steam/steamapps/common/Proton - Experimental/files/bin/wine`) and falls back to `wine` on `PATH` (or any custom binary path you set in **Settings**).
- **Isolated Prefix, Proton DLL Sync & Automatic Win11 FSR FG Fix:** Initializes an isolated `WINEPREFIX` (`wineboot -u`), automatically syncs Proton's `lib/vkd3d`, `dxvk`, `vkd3d-proton`, and `nvapi` DLLs into `system32` / `syswow64` and `WINEDLLPATH`, configures `HKCU\Software\Wine\AppDefaults\larp.exe` → `Version=win11` once per prefix so AMD FidelityFX FSR Frame Generation initializes cleanly under Proton, enables `WINEFSYNC=1` / `WINEESYNC=1`, sets `DXVK_ENABLE_NVAPI=1`, and applies `WINEDLLOVERRIDES="dxgi,d3d12,d3d12core,nvapi64,_nvngx,nvngx=n,b"`.
- **VKD3D-Proton & Persistent Shader Caches:** Sets `VKD3D_CONFIG=dxr,dxr11` (customizable in Settings), disables conflicting Vulkan extensions (`VK_EXT_descriptor_buffer,VK_EXT_device_generated_commands`), and persists both NVIDIA GL (`__GL_SHADER_DISK_CACHE_PATH`) and VKD3D (`VKD3D_SHADER_CACHE_PATH`) caches inside the install folder's `cache/` directory.
- **Low-Latency Reflex Gating:** Disables NVIDIA Reflex under Wine (`LARP_REFLEX=off`) by default to avoid `vkLatencySleepNV` Vulkan synchronization stalls (~45ms latency), while leaving native Windows D3D12 Reflex behavior intact.
- **Automatic `Z:\` Path Translation:** Converts Linux host paths (game folder, cache, data, DLSS/FSR paths, and `bindings.ini`) to Windows `Z:\...` paths automatically on launch.

### Linux Requirements
- **Wine** or **Steam Proton Experimental**
- A **Vulkan**-capable GPU driver (`nvidia`, `mesa-vulkan-drivers` / `vulkan-radeon`)
- Wayland or X11 display server

---

## Install (Prebuilt Binaries)

Download from the [latest release](https://github.com/SavageRekt/infinite-launcher/releases/latest):

- **Windows:** Download `infinite-launcher-win64.exe` and run it.
- **Linux:** Download `infinite-launcher-linux-x64.tar.gz`:
  ```bash
  tar -xzf infinite-launcher-linux-x64.tar.gz
  chmod +x infinite-launcher
  ./infinite-launcher
  ```

## First Run

1. **Setup > Game folder:** Select the folder containing your unpacked game files.
2. **Setup > Install:** Downloads and unpacks the latest runtime release.
3. *(Optional)* Download **NVIDIA DLSS**, **AMD FSR**, and **NVIDIA Streamline** directly inside **Setup > 3 Upscaler libraries** (automatically SHA-256 verified and placed into `bin/dlss`, `bin/fsr`, and `bin/streamline`).
4. **Play:** Press **Play**. In-game, press **F9** for the performance overlay and **F10** for the in-game settings menu.

## Build from Source

Requires Rust 1.85+.

**Linux**
- Arch / CachyOS / Omarchy: `sudo pacman -S --needed base-devel libxkbcommon wayland mesa`
- Debian / Ubuntu: `sudo apt install build-essential libxkbcommon-dev libwayland-dev libgl1-mesa-dev libgtk-3-dev`
```bash
git clone https://github.com/SavageRekt/infinite-launcher.git
cd infinite-launcher
cargo build --release
./target/release/infinite-launcher
```

**Windows** (Rust via [rustup](https://rustup.rs) + Visual Studio C++ Build Tools)
```powershell
git clone https://github.com/SavageRekt/infinite-launcher.git
cd infinite-launcher
cargo build --release
.\target\release\infinite-launcher.exe
```

**Cross-compile Windows `.exe` from Linux:**
```bash
cargo install cargo-xwin
rustup target add x86_64-pc-windows-msvc
cargo xwin build --release --target x86_64-pc-windows-msvc
```

## Credits

- **AmericasLauncher** — inspiration for the launcher workflow and save-management feature set.
- **[Infinite](https://github.com/SavageRekt/infinite)** (built on **[LarpCity](https://github.com/larpcity/larp)** v1.3.0, **GimzzyLarp**, **CNF**, **VIctory**, **XCL**, and **Darner**) — the unified NVIDIA/AMD/Linux D3D12 compatibility runner powered by this launcher, including the Wine `win11` AMD FSR Frame Generation prefix fix from LarpCity v1.3.0.

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).
