# Infinite Launcher

A fast, focused compatibility launcher written in Rust for **Linux** and **Windows**. Pick your game folder, install the runtime, and press Play.

> Use it only with a game you legally own, unpacked on your own PC. The launcher ships no game files, keys, or proprietary SDKs.

![Play (Linux)](docs/images/play.png)
*Captured on Linux (Wayland) — Play view with live checklist and release notes.*

## Features

- **One-click install, rollback & repair:** Downloads SHA-256 verified runtime releases (public or private repos via `gh` CLI / token, plus local `.zip` install), supports picking any release tag to install or roll back, includes a **1-click Repair** tool (cleans partial downloads, fixes nested directories, verifies compiled shaders, reapplies `nvprofile`), and supports automatic startup update checks.
- **Mods (1-Click Menyoo DX12, Kerosene & Plugins):** Dedicated **Mods** tab with native Infinite v1.0.0 mod loading (`LARP_MODS_DIR` / `mods/`). Install, update, enable/disable, or uninstall **Menyoo DX12** (`joeplenty/menyoo-dx12`, loaded as `mods/MenyooDX12.dll` + `menyooStuff/` with zero `dxgi.dll` proxy conflict) and **Kerosene** (`ACDevkit/Kerosene`, loaded natively with `ViceHook.dll` + `Kerosene.asi`) in one click on both Windows and Linux/Proton, or drop in any `.asi`, `.dll`, `.zip`, or `.rpf` mod.
- **Play / Stop, Shader Warm-Up & Shortcuts:** Launch with Profile X or Profile S, pre-compile shaders before playing with **Warm Up Shaders** (`larp.exe prepare-shaders`), auto-minimize to 0% CPU/GPU during gameplay, create native Desktop Shortcuts (`.cmd` on Windows / `.desktop` on Linux), copy Steam launch commands (`--play`, `--profile x|s`, `--exit-on-close`, `--tab mods`), and navigate with `Ctrl+1..7` / `Ctrl+,` / `Esc`.
- **Save Manager (Prebuilt Saves, Snapshots & Folder Links):** Inspect live `XGameSave` containers, 1-click **Quick Backup Now**, load from **11 curated prebuilt story & test saves** (automatically backs up your live save first!), create named snapshots with notes, Export/Import `.zip`, 1-click import from standalone `larp\data`, and direct clickable links to your live saves & backups folders.
- **Infinite v1.2.0 Engine Controls, Hardware Runtime Integrity, Rig Advisor & Crash Self-Healing:** Auto-detects NVIDIA (RTX 50 Blackwell / RTX 40 Ada / RTX 20–30 / GTX), AMD Radeon, and Intel Arc GPUs + driver version + OS (`Windows` vs `Linux / Proton`) to enforce **hardware-aware runtime integrity** — locking incompatible downloads (e.g. RTX 50-only or Windows-only DLLs on Linux/RTX 40), offering 1-click **Download / Update Recommended** and **Remove** cleanup, and guarding unsupported Graphics toggles. Includes **1-click NVIDIA Reflex 2 Frame Warp 310.7 (`nvngx_latewarp.dll`)** SHA-256-verified download, Reflex 2 Frame Warp + Reach (`1.0°–4.0°`), **Free-Roam Rain Fix (`LARP_RAIN_FIX`)**, **DLSS 5 Neural Rendering** (25%–100% scale, RTX 50 Signed & RTX 20/30/40 SHA-256-pinned openNR), **DLSS Ray Reconstruction**, **Subrender Workers (`Auto` / `5–8`)**, **Dynamic LPT (`LARP_SUBRENDER_LPT`)**, AV-safe atomic config/INI writes with `PermissionDenied` retry, **automatic crash/stall diagnosis & progressive Safe Mode**, **1-click local engine rollback (`bin.previous`)**, **automatic SHA-256-deduplicated pre-play save backups**, offline **Achievements** tracker, custom `LARP_CACHE_DIR` relocation, rotating run logs, and privacy-scrubbed diagnostic bundles.
- **Full-Bleed Wallpapers, Dynamic Material You (Monet) & Master OLED:** 18 built-in 1080p official Rockstar focal-framed wallpapers (with 1-click cycling) + custom image picker, real-time **Material You (Monet)** color extraction with 6 flavors (*Expressive*, *Vibrant*, *Tonal Spot*, *Fidelity*, *Fruit Salad*, *Neutral*), 22 curated themes, **Master OLED Black** pure `#000000` switch, pure-color toggle, animation toggle (0% idle GPU), and silky smooth Gaussian hover-only glow.
- **One-Click GE-Proton Downloader (Linux):** Automatically downloads and installs the latest **GE-Proton** (`GloriousEggroll/proton-ge-custom`) whenever Wine/Proton is missing.
- **Controls (`bindings.ini`):** Enable/disable mouse & keyboard mapping and edit `bindings.ini` directly in the app.
- **Setup checklist, Quick Folders & Release Notes:** Verifies the game folder, runtime install state, compiled `shader-replace/` shaders, update status, and Wine/Proton availability; provides 1-click Quick Folders (Game, Install, Mods, Saves, Cache, Logs) and a versioned Release Notes browser on the home page.
- **Live Telemetry Sparkline, Logs & Diagnostics:** Real-time FPS / 1% low / frame-time sparkline, virtualized log viewer with live search, error count badge, auto-scroll toggle, Copy Log, `stalls.log` shortcut, and one-click redacted Diagnostic Bundle (`.zip`) export.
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

- **AmericasLauncher**
- **[Infinite](https://github.com/SavageRekt/infinite)**
- **[VODKA](https://github.com/skuza-oss/vodka)**
- **[LarpCity](https://github.com/larpcity/larp)**
- **GimzzyLarp**
- **[CNF](https://github.com/Oryx89/cnf)**
- **[VIctory](https://github.com/Marvisak/VIctory)**
- **[XCL](https://github.com/ivall/xcl)**
- **[Darner](https://git.gtahub.st/TrustNo1/Darner)**

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).
