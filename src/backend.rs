use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use chrono::Local;
use serde::{Deserialize, Serialize};

use crate::config::{AppConfig, Profile, default_data_dir};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogKind {
    Info,
    Setup,
    Game,
    Error,
}

#[derive(Debug, Clone)]
pub struct LogEntry {
    pub timestamp: String,
    pub kind: LogKind,
    pub message: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ReleaseAsset {
    pub name: String,
    #[serde(default)]
    pub url: String,
    pub browser_download_url: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ReleaseInfo {
    pub tag_name: String,
    #[serde(default)]
    pub body: Option<String>,
    pub assets: Vec<ReleaseAsset>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Stats {
    pub launches: u32,
    pub play_secs: u64,
    pub last_played: Option<String>,
}

pub type RunningChild = Arc<Mutex<Option<Child>>>;

pub fn push_log(tx: &Sender<LogEntry>, kind: LogKind, message: impl Into<String>) {
    let _ = tx.send(LogEntry { timestamp: Local::now().format("%H:%M:%S").to_string(), kind, message: message.into() });
}

fn stats_path() -> PathBuf {
    default_data_dir().join("stats.json")
}

pub fn load_stats() -> Stats {
    std::fs::read_to_string(stats_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save_stats(s: &Stats) {
    let _ = std::fs::create_dir_all(default_data_dir());
    if let Ok(j) = serde_json::to_string_pretty(s) {
        let _ = std::fs::write(stats_path(), j);
    }
}

pub fn wine_available(wine: &str) -> bool {
    if !cfg!(target_os = "linux") {
        return true;
    }
    Path::new(wine).exists()
        || Command::new(wine).arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

pub fn to_wine_path(path: &Path) -> String {
    if !cfg!(target_os = "linux") {
        return path.to_string_lossy().into_owned();
    }
    let abs = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let s = abs.to_string_lossy().replace('/', "\\");
    if s.starts_with("Z:") { s } else { format!("Z:{s}") }
}

/// Components the game uses when present: (label, folder under bin, file).
pub const COMPONENTS: [(&str, &str, &str); 3] = [
    ("DLSS", "dlss", "nvngx_dlss.dll"),
    ("FSR", "fsr", "amd_fidelityfx_upscaler_dx12.dll"),
    ("Streamline", "streamline", "sl.interposer.dll"),
];

pub fn component_present(cfg: &AppConfig, folder: &str, file: &str) -> bool {
    cfg.install_dir.join("bin").join(folder).join(file).exists()
}

pub fn resolve_token(cfg_token: &str) -> Option<String> {
    let t = cfg_token.trim();
    if !t.is_empty() {
        return Some(t.to_string());
    }
    for var in ["GITHUB_TOKEN", "GH_TOKEN"] {
        if let Ok(val) = std::env::var(var)
            && !val.trim().is_empty()
        {
            return Some(val.trim().to_string());
        }
    }
    if let Ok(out) = Command::new("gh").args(["auth", "token"]).stderr(Stdio::null()).output()
        && out.status.success()
    {
        let tok = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !tok.is_empty() {
            return Some(tok);
        }
    }
    None
}

pub fn fetch_releases(repo: &str, token: Option<&str>) -> Result<Vec<ReleaseInfo>, String> {
    let url = format!("https://api.github.com/repos/{repo}/releases?per_page=15");
    let mut req = ureq::get(&url)
        .set("User-Agent", "InfiniteLauncher/0.2")
        .set("Accept", "application/vnd.github+json");
    if let Some(tok) = token {
        req = req.set("Authorization", &format!("Bearer {tok}"));
    }
    req.call()
        .map_err(|e| format!("Release lookup failed: {e}"))?
        .into_json::<Vec<ReleaseInfo>>()
        .map_err(|e| format!("Release parse failed: {e}"))
}

fn download(url: &str, dest: &Path, token: Option<&str>, octet_stream: bool, tx: &Sender<LogEntry>) -> Result<(), String> {
    if let Some(p) = dest.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    push_log(tx, LogKind::Setup, format!("Downloading {url}"));
    let mut req = ureq::get(url).set("User-Agent", "InfiniteLauncher/0.2");
    if octet_stream {
        req = req.set("Accept", "application/octet-stream");
    }
    if let Some(tok) = token {
        req = req.set("Authorization", &format!("Bearer {tok}"));
    }
    let resp = req.call().map_err(|e| format!("Download failed: {e}"))?;
    let mut bytes = Vec::new();
    resp.into_reader().read_to_end(&mut bytes).map_err(|e| format!("Read failed: {e}"))?;
    std::fs::write(dest, &bytes).map_err(|e| format!("Write failed: {e}"))?;
    push_log(tx, LogKind::Setup, format!("Saved {:.1} MB", bytes.len() as f64 / 1_048_576.0));
    Ok(())
}

fn extract(zip_path: &Path, dest: &Path) -> Result<(), String> {
    let file = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = entry.enclosed_name() else { continue };
        let out = dest.join(rel);
        if entry.is_dir() {
            let _ = std::fs::create_dir_all(&out);
        } else {
            if let Some(p) = out.parent() {
                let _ = std::fs::create_dir_all(p);
            }
            if out.exists() {
                let _ = std::fs::remove_file(&out);
            }
            let mut f = std::fs::File::create(&out).map_err(|e| e.to_string())?;
            std::io::copy(&mut entry, &mut f).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

pub fn default_bindings() -> &'static str {
    include_str!("../assets/bindings.ini")
}

/// Downloads the newest release into the install folder.
pub fn install_latest(cfg: AppConfig, tx: Sender<LogEntry>, busy: Arc<AtomicBool>) {
    if busy.swap(true, Ordering::AcqRel) {
        return;
    }
    struct Guard(Arc<AtomicBool>);
    impl Drop for Guard {
        fn drop(&mut self) {
            self.0.store(false, Ordering::Release);
        }
    }
    let _guard = Guard(busy);

    push_log(&tx, LogKind::Setup, "Looking up the latest release...");
    let token = resolve_token(&cfg.github_token);
    let releases = match fetch_releases(&cfg.release_repo, token.as_deref()) {
        Ok(r) => r,
        Err(e) => {
            if e.contains("404") && token.is_none() {
                push_log(&tx, LogKind::Error, format!("{e} (if the repo is private, add a GitHub token in Settings or use Install from .zip)"));
            } else {
                push_log(&tx, LogKind::Error, e);
            }
            return;
        }
    };
    let Some((rel, asset)) = releases.iter().find_map(|r| r.assets.iter().find(|a| a.name.ends_with(".zip")).map(|a| (r, a))) else {
        return push_log(&tx, LogKind::Error, "No release with a .zip package was found.");
    };
    let zip_path = cfg.install_dir.join(&asset.name);
    let (dl_url, octet) = if token.is_some() && !asset.url.is_empty() {
        (asset.url.as_str(), true)
    } else {
        (asset.browser_download_url.as_str(), false)
    };
    if let Err(e) = download(dl_url, &zip_path, token.as_deref(), octet, &tx) {
        return push_log(&tx, LogKind::Error, e);
    }
    let bin = cfg.install_dir.join("bin");
    if let Err(e) = extract(&zip_path, &bin) {
        return push_log(&tx, LogKind::Error, format!("Unpack failed: {e}"));
    }
    let _ = std::fs::remove_file(&zip_path);
    let _ = std::fs::write(cfg.install_dir.join("VERSION"), &rel.tag_name);
    let bindings = cfg.install_dir.join("bindings.ini");
    if !bindings.exists() {
        let _ = std::fs::write(&bindings, default_bindings());
    }
    write_options(&cfg);
    push_log(&tx, LogKind::Info, format!("Installed release {}.", rel.tag_name));
}

pub fn install_from_zip(cfg: AppConfig, zip_path: PathBuf, tx: Sender<LogEntry>, busy: Arc<AtomicBool>) {
    if busy.swap(true, Ordering::AcqRel) {
        return;
    }
    struct Guard(Arc<AtomicBool>);
    impl Drop for Guard {
        fn drop(&mut self) {
            self.0.store(false, Ordering::Release);
        }
    }
    let _guard = Guard(busy);

    push_log(&tx, LogKind::Setup, format!("Unpacking {}...", zip_path.display()));
    let bin = cfg.install_dir.join("bin");
    if let Err(e) = extract(&zip_path, &bin) {
        return push_log(&tx, LogKind::Error, format!("Unpack failed: {e}"));
    }
    let _ = std::fs::write(cfg.install_dir.join("VERSION"), "local");
    let bindings = cfg.install_dir.join("bindings.ini");
    if !bindings.exists() {
        let _ = std::fs::write(&bindings, default_bindings());
    }
    write_options(&cfg);
    push_log(&tx, LogKind::Info, "Installed from local .zip.");
}

/// Newest release of a repo: tag and notes.
pub fn latest_release(repo: &str, token: Option<&str>) -> Option<ReleaseInfo> {
    fetch_releases(repo, token).ok()?.into_iter().next()
}

/// Whether `latest` is a newer version than `have` (dotted numbers, a leading v allowed).
pub fn is_newer(latest: &str, have: &str) -> bool {
    let nums = |s: &str| -> Vec<u64> { s.trim_start_matches('v').split('.').map(|p| p.parse().unwrap_or(0)).collect() };
    nums(latest) > nums(have)
}

/// Writes options.ini beside bin\, as the package's own scripts do.
pub fn write_options(cfg: &AppConfig) {
    let text = format!(
        "; Written by Infinite Launcher; every line can also be edited by hand.\n\
         game_dir = {}\n\
         frame_rate = {}\n\
         resolution = {}\n\
         stream_budget = {}\n\
         licenses = {}\n",
        cfg.game_dir.display(),
        cfg.frame_rate,
        cfg.resolution,
        cfg.stream_budget,
        cfg.licenses.ini()
    );
    let _ = std::fs::create_dir_all(&cfg.install_dir);
    let _ = std::fs::write(cfg.install_dir.join("options.ini"), text);
}

pub fn read_bindings(cfg: &AppConfig) -> String {
    std::fs::read_to_string(cfg.install_dir.join("bindings.ini")).unwrap_or_else(|_| default_bindings().to_string())
}

pub fn write_bindings(cfg: &AppConfig, text: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(&cfg.install_dir)?;
    std::fs::write(cfg.install_dir.join("bindings.ini"), text)
}

pub fn clear_shader_cache(cfg: &AppConfig, tx: &Sender<LogEntry>) {
    let cache = cfg.install_dir.join("cache");
    match std::fs::remove_dir_all(&cache) {
        Ok(()) => push_log(tx, LogKind::Info, "Shader and pipeline cache cleared."),
        Err(_) => push_log(tx, LogKind::Info, "No cache to clear."),
    }
}

pub fn dir_size_mb(path: &Path) -> u64 {
    fn walk(p: &Path) -> u64 {
        let Ok(rd) = std::fs::read_dir(p) else { return 0 };
        rd.flatten()
            .map(|e| match e.metadata() {
                Ok(m) if m.is_dir() => walk(&e.path()),
                Ok(m) => m.len(),
                Err(_) => 0,
            })
            .sum()
    }
    walk(path) / 1_048_576
}

fn apply_env(cmd: &mut Command, cfg: &AppConfig) {
    let root = &cfg.install_dir;
    let (cache, data) = (root.join("cache"), root.join("data"));
    let _ = std::fs::create_dir_all(&cache);
    let _ = std::fs::create_dir_all(&data);
    for (k, _) in std::env::vars() {
        if k.starts_with("LARP_") {
            cmd.env_remove(k);
        }
    }
    cmd.env("LARP_CACHE_DIR", to_wine_path(&cache));
    cmd.env("LARP_DATA_DIR", to_wine_path(&data));
    cmd.env("LARP_FRAME_RATE", cfg.frame_rate.to_string());
    if cfg.resolution != "default" {
        cmd.env("LARP_RESOLUTION", &cfg.resolution);
    }
    let bin = root.join("bin");
    cmd.env("LARP_DLSS_PATH", to_wine_path(&bin.join("dlss")));
    cmd.env("LARP_FSR_PATH", to_wine_path(&bin.join("fsr")));
    let owned = cfg.licenses.owned_ids();
    if !owned.is_empty() {
        cmd.env("LARP_OWNED", owned.join(","));
    }
    let bindings = root.join("bindings.ini");
    if cfg.mouse_keyboard && bindings.exists() {
        cmd.env("LARP_MNK_BINDINGS", to_wine_path(&bindings));
    }
    if cfg!(target_os = "linux") {
        cmd.env("WINEPREFIX", &cfg.linux.wine_prefix);
        cmd.env("WINEDLLOVERRIDES", "dxgi,d3d12,d3d12core,nvapi64,_nvngx,nvngx=n,b");
        cmd.env("DXVK_ENABLE_NVAPI", "1");
        cmd.env("VKD3D_CONFIG", &cfg.linux.vkd3d_config);
        cmd.env("VKD3D_DISABLE_EXTENSIONS", "VK_EXT_descriptor_buffer,VK_EXT_device_generated_commands");
        cmd.env("WINEFSYNC", "1");
        cmd.env("WINEESYNC", "1");
        cmd.env("__GL_SHADER_DISK_CACHE", "1");
        cmd.env("__GL_SHADER_DISK_CACHE_SKIP_CLEANUP", "1");
        cmd.env("__GL_SHADER_DISK_CACHE_PATH", cache.join("nv_cache"));
        cmd.env("VKD3D_SHADER_CACHE_PATH", cache.join("vkd3d_cache"));
        if cfg.linux.disable_reflex {
            cmd.env("LARP_REFLEX", "off");
        }
    }
}

/// Starts the game through the layer and waits for it to end.
pub fn launch_game(cfg: AppConfig, running: RunningChild, tx: Sender<LogEntry>) {
    let exe = cfg.larp_exe();
    if !exe.exists() {
        return push_log(&tx, LogKind::Error, "Compatibility layer is not installed yet.");
    }
    if !cfg.game_found() {
        return push_log(&tx, LogKind::Error, "No game executable found in the selected game folder; set it in Setup.");
    }
    write_options(&cfg);

    let mut args = vec!["run".to_string(), to_wine_path(&cfg.game_exe()), "--execute".to_string()];
    if cfg.profile == Profile::S {
        args.extend(["--console".to_string(), "series-s".to_string()]);
    }
    if cfg.stream_budget != "default" {
        args.extend(["--stream-budget".to_string(), cfg.stream_budget.clone()]);
    }
    args.push("--".to_string());
    if !cfg.intro {
        args.push("-skipToIIS".to_string());
    }

    let mut cmd = if cfg!(target_os = "linux") {
        let mut c = Command::new(&cfg.linux.wine_binary);
        c.arg(&exe);
        c
    } else {
        Command::new(&exe)
    };
    cmd.current_dir(&cfg.install_dir).args(&args);
    apply_env(&mut cmd, &cfg);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

    push_log(&tx, LogKind::Game, format!("Starting the game as {}", cfg.profile.label()));
    let started = Instant::now();
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return push_log(&tx, LogKind::Error, format!("Could not start: {e}")),
    };
    let out = child.stdout.take();
    let err = child.stderr.take();
    *running.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);

    let logs_dir = cfg.install_dir.join("logs");
    let _ = std::fs::create_dir_all(&logs_dir);
    let file = std::fs::File::create(logs_dir.join("play.log")).ok().map(|f| Arc::new(Mutex::new(f)));
    let pipe = |r: Option<Box<dyn Read + Send>>, tx: Sender<LogEntry>, file: Option<Arc<Mutex<std::fs::File>>>| {
        std::thread::spawn(move || {
            if let Some(r) = r {
                for line in BufReader::new(r).lines().map_while(Result::ok) {
                    if let Some(f) = &file {
                        use std::io::Write;
                        let _ = writeln!(f.lock().unwrap_or_else(|e| e.into_inner()), "{line}");
                    }
                    push_log(&tx, LogKind::Game, line);
                }
            }
        })
    };
    let h1 = pipe(out.map(|o| Box::new(o) as Box<dyn Read + Send>), tx.clone(), file.clone());
    let h2 = pipe(err.map(|e| Box::new(e) as Box<dyn Read + Send>), tx.clone(), file);

    loop {
        std::thread::sleep(std::time::Duration::from_millis(250));
        let mut slot = running.lock().unwrap_or_else(|e| e.into_inner());
        match slot.as_mut().map(Child::try_wait) {
            Some(Ok(None)) => {}
            _ => {
                *slot = None;
                break;
            }
        }
    }
    let _ = h1.join();
    let _ = h2.join();

    let secs = started.elapsed().as_secs();
    let mut s = load_stats();
    s.launches += 1;
    s.play_secs += secs;
    s.last_played = Some(Local::now().format("%b %d, %H:%M").to_string());
    save_stats(&s);
    push_log(&tx, LogKind::Info, format!("Game closed after {}m {}s.", secs / 60, secs % 60));
}

pub fn stop_game(running: &RunningChild, tx: &Sender<LogEntry>) {
    let mut slot = running.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(c) = slot.as_mut() {
        let _ = c.kill();
        push_log(tx, LogKind::Info, "Stopping the game.");
    }
}
