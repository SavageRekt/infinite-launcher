use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use chrono::Local;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::config::{AppConfig, Profile, default_data_dir};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn apply_no_window(cmd: &mut Command) {
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);
    #[cfg(not(target_os = "windows"))]
    let _ = cmd;
}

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
    #[serde(default)]
    pub digest: Option<String>,
}

impl ReleaseAsset {
    /// Extracts a lowercase hex SHA-256 digest when GitHub includes `"sha256:<hex>"`.
    pub fn sha256(&self) -> Option<&str> {
        self.digest
            .as_deref()
            .and_then(|d| d.strip_prefix("sha256:"))
            .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
    }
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

/// Port-Gellhorn style post-run crash diagnosis returned when a game session exits abnormally
/// or logs severe GPU/relay stalls.
#[derive(Debug, Clone)]
pub struct CrashReport {
    pub exit_code: Option<i32>,
    pub headline: String,
    pub detail: String,
    pub suggest_safe_mode: u8,
    pub world_entry_tdr: bool,
}

pub fn decode_exit_code(code: i32) -> &'static str {
    match code as u32 {
        0x887A_0005 => "DXGI_ERROR_DEVICE_REMOVED (GPU driver reset)",
        0x887A_0006 => "DXGI_ERROR_DEVICE_HUNG (GPU timed out / TDR)",
        0x887A_0007 => "DXGI_ERROR_DEVICE_RESET",
        0xC000_0409 => "STATUS_STACK_BUFFER_OVERRUN / FastFail (often OOM or guard abort)",
        0xC000_00FD => "STATUS_STACK_OVERFLOW",
        0xC000_0005 => "STATUS_ACCESS_VIOLATION",
        0xC000_013A => "STATUS_CONTROL_C_EXIT (console closed)",
        _ => "Abnormal termination",
    }
}

pub fn diagnose_run(exit_code: Option<i32>, play_log: &Path) -> Option<CrashReport> {
    let tail = {
        use std::io::{Read, Seek, SeekFrom};
        std::fs::File::open(play_log)
            .ok()
            .and_then(|mut f| {
                let len = f.metadata().ok()?.len();
                let keep = len.min(256 * 1024);
                let _ = f.seek(SeekFrom::End(-(keep as i64)));
                let mut buf = Vec::with_capacity(keep as usize);
                f.read_to_end(&mut buf).ok()?;
                Some(String::from_utf8_lossy(&buf).into_owned())
            })
            .unwrap_or_default()
    };
    let lower = tail.to_ascii_lowercase();
    let had_device_lost = lower.contains("device removed")
        || lower.contains("dxgi_error_device")
        || matches!(exit_code.map(|c| c as u32), Some(0x887A_0005 | 0x887A_0006 | 0x887A_0007));
    let had_relay_stall = lower.contains("card wait ended what=\"the relay\"")
        || lower.contains("wait on gpu fence timed out");
    let had_oom = lower.contains("out of memory") || lower.contains("e_outofmemory");

    // Check if the last draws/frame line showed <1000 draws (Port-Gellhorn AMD world-entry TDR heuristic).
    let last_draws: Option<u32> = tail
        .lines()
        .rev()
        .find_map(|l| {
            let pos = l.find(" draws/frame")?;
            let before = l[..pos].trim_end();
            before.split(|c: char| !c.is_ascii_digit()).next_back()?.parse().ok()
        });
    let world_entry_tdr = had_device_lost && last_draws.is_some_and(|d| d < 1000);

    let abnormal = exit_code.is_some_and(|c| c != 0 && c != 82 && (c as u32) != 0xC000_013A);
    if !abnormal && !had_device_lost && !had_relay_stall {
        return None;
    }

    if world_entry_tdr {
        return Some(CrashReport {
            exit_code,
            headline: "GPU timed out right as the world appeared".to_string(),
            detail: "Detected a device-hung/removed exit with low draw counts. Safe Mode extends RT world-entry holdback to 300 frames.".to_string(),
            suggest_safe_mode: 1,
            world_entry_tdr: true,
        });
    }
    if had_device_lost {
        let code_txt = exit_code.map(|c| format!(" (0x{:08X}: {})", c as u32, decode_exit_code(c))).unwrap_or_default();
        return Some(CrashReport {
            exit_code,
            headline: format!("GPU device lost or reset{code_txt}"),
            detail: "Try Safe Mode (disables experimental flags, trims VRAM retention) or Max Compatibility Mode (RT off + DRED).".to_string(),
            suggest_safe_mode: 1,
            world_entry_tdr: false,
        });
    }
    if had_oom {
        return Some(CrashReport {
            exit_code,
            headline: "Ran out of video or system memory".to_string(),
            detail: "Close heavy background apps, reduce Stream Budget / Texture Detail, or apply Safe Mode.".to_string(),
            suggest_safe_mode: 1,
            world_entry_tdr: false,
        });
    }
    if had_relay_stall && !abnormal {
        return Some(CrashReport {
            exit_code,
            headline: "Detected GPU relay stalls (>1s frame freezes)".to_string(),
            detail: "Ensure experimental Submit-Ahead, Hybrid ReBAR Memory, and Driver BG Priority are OFF in Graphics.".to_string(),
            suggest_safe_mode: 1,
            world_entry_tdr: false,
        });
    }
    let code = exit_code.unwrap_or(-1);
    Some(CrashReport {
        exit_code,
        headline: format!("Game exited unexpectedly (0x{:08X}: {})", code as u32, decode_exit_code(code)),
        detail: "Enable Safe Mode to run without experimental switches, or export a scrubbed diagnostic bundle.".to_string(),
        suggest_safe_mode: 1,
        world_entry_tdr: false,
    })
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpscalerKind {
    Dlss,
    DlssRr,
    DlssLateWarp,
    Fsr,
    Streamline,
    DlssNrRtx50,
    DlssNrCompat,
}

impl UpscalerKind {
    pub const ALL: [Self; 7] = [
        Self::Dlss,
        Self::DlssRr,
        Self::DlssLateWarp,
        Self::Fsr,
        Self::Streamline,
        Self::DlssNrRtx50,
        Self::DlssNrCompat,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Dlss => "NVIDIA DLSS (~59 MB)",
            Self::DlssRr => "NVIDIA DLSS Ray Reconstruction (~105 MB)",
            Self::DlssLateWarp => "NVIDIA Reflex 2 Frame Warp 310.7 (~0.9 MB)",
            Self::Fsr => "AMD FSR 3.1 (~84 MB)",
            Self::Streamline => "NVIDIA Streamline + DLSS-G (276 MB -> 10 MB)",
            Self::DlssNrRtx50 => "DLSS 5 Neural Rendering (RTX 50, Signed)",
            Self::DlssNrCompat => "DLSS 5 Neural Rendering (RTX 20/30/40, openNR)",
        }
    }

    pub fn repo(self) -> &'static str {
        match self {
            Self::Dlss | Self::DlssRr => "NVIDIA/DLSS",
            Self::DlssLateWarp => "skuza-oss/vodka-runtimes",
            Self::Fsr => "GPUOpen-LibrariesAndSDKs/FidelityFX-SDK",
            Self::Streamline => "NVIDIA-RTX/Streamline",
            Self::DlssNrRtx50 | Self::DlssNrCompat => "ShyVortex/dlss-unlocked",
        }
    }

    pub fn pinned_tag(self) -> &'static str {
        match self {
            Self::Dlss | Self::DlssRr => "v310.9.16",
            Self::DlssLateWarp => "latewarp-310.7",
            Self::Fsr => "v2.4.0",
            Self::Streamline => "v2.14.16",
            Self::DlssNrRtx50 | Self::DlssNrCompat => "NR-v0.10.11",
        }
    }

    /// True only when GitHub's `/releases/latest` matches this runtime's tag series.
    pub fn tracks_latest_release(self) -> bool {
        matches!(self, Self::Dlss | Self::Fsr | Self::Streamline)
    }

    pub fn folder(self) -> &'static str {
        match self {
            Self::Dlss | Self::DlssRr | Self::DlssLateWarp | Self::DlssNrRtx50 => "dlss",
            Self::DlssNrCompat => "dlss-nr-compat",
            Self::Fsr => "fsr",
            Self::Streamline => "streamline",
        }
    }

    pub fn version_file(self) -> &'static str {
        match self {
            Self::Dlss | Self::Fsr | Self::Streamline | Self::DlssNrCompat => "VERSION",
            Self::DlssRr => "VERSION_RR",
            Self::DlssLateWarp => "VERSION_LATEWARP",
            Self::DlssNrRtx50 => "VERSION_NR",
        }
    }

    pub fn files(self) -> &'static [&'static str] {
        match self {
            Self::Dlss => &["nvngx_dlss.dll"],
            Self::DlssRr => &["nvngx_dlssd.dll"],
            Self::DlssLateWarp => &["nvngx_latewarp.dll"],
            Self::DlssNrRtx50 | Self::DlssNrCompat => &["nvngx_dlssnr.dll"],
            Self::Fsr => &[
                "amd_fidelityfx_loader_dx12.dll",
                "amd_fidelityfx_upscaler_dx12.dll",
                "amd_fidelityfx_framegeneration_dx12.dll",
            ],
            Self::Streamline => &[
                "sl.interposer.dll",
                "sl.common.dll",
                "sl.dlss_g.dll",
                "sl.reflex.dll",
                "sl.pcl.dll",
                "nvngx_dlssg.dll",
            ],
        }
    }
}

pub fn upscaler_present(cfg: &AppConfig, kind: UpscalerKind) -> bool {
    let dir = cfg.install_dir.join("bin").join(kind.folder());
    kind.files().iter().all(|f| dir.join(f).exists())
}

pub fn upscaler_version(cfg: &AppConfig, kind: UpscalerKind) -> Option<String> {
    if !upscaler_present(cfg, kind) {
        return None;
    }
    let dir = cfg.install_dir.join("bin").join(kind.folder());
    let primary = dir.join(kind.version_file());
    let ver = std::fs::read_to_string(&primary)
        .ok()
        .or_else(|| {
            if kind.version_file() != "VERSION" {
                None
            } else {
                std::fs::read_to_string(dir.join("VERSION")).ok()
            }
        })
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| kind.pinned_tag().to_string());
    Some(ver)
}

fn http_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(std::time::Duration::from_secs(15))
        .timeout_read(std::time::Duration::from_secs(45))
        .build()
}

fn stream_download(
    url: &str,
    dest: &Path,
    token: Option<&str>,
    octet_stream: bool,
    expected_sha256: Option<&str>,
    expect_pe: bool,
    tx: &Sender<LogEntry>,
) -> Result<(), String> {
    use std::io::Write;
    if let Some(p) = dest.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    let part = dest.with_extension("part");
    let fname = dest.file_name().unwrap_or_default().to_string_lossy().into_owned();
    push_log(tx, LogKind::Setup, format!("Downloading {fname}..."));

    let mut req = http_agent().get(url).set("User-Agent", "InfiniteLauncher/0.2");
    if octet_stream {
        req = req.set("Accept", "application/octet-stream");
    }
    if let Some(tok) = token {
        req = req.set("Authorization", &format!("Bearer {tok}"));
    }
    let resp = req.call().map_err(|e| format!("Download failed: {e}"))?;
    let total: Option<u64> = resp.header("Content-Length").and_then(|s| s.parse().ok());
    let mut reader = resp.into_reader();
    let mut out = std::fs::File::create(&part).map_err(|e| format!("Write failed: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    let mut downloaded: u64 = 0;
    let mut next_log: u64 = 16 * 1024 * 1024;
    let mut header = [0u8; 2];
    let mut header_len = 0usize;

    loop {
        let n = reader.read(&mut buf).map_err(|e| format!("Read failed: {e}"))?;
        if n == 0 {
            break;
        }
        if header_len < 2 {
            let take = (2 - header_len).min(n);
            header[header_len..header_len + take].copy_from_slice(&buf[..take]);
            header_len += take;
        }
        out.write_all(&buf[..n]).map_err(|e| format!("Write failed: {e}"))?;
        hasher.update(&buf[..n]);
        downloaded += n as u64;
        if downloaded >= next_log {
            next_log += 16 * 1024 * 1024;
            let msg = match total {
                Some(t) if t > 0 => format!(
                    "Downloading {fname}: {:.1} / {:.1} MB ({}%)",
                    downloaded as f64 / 1_048_576.0,
                    t as f64 / 1_048_576.0,
                    (downloaded * 100 / t).min(100)
                ),
                _ => format!("Downloading {fname}: {:.1} MB", downloaded as f64 / 1_048_576.0),
            };
            push_log(tx, LogKind::Setup, msg);
        }
    }
    drop(out);

    if downloaded == 0 {
        let _ = std::fs::remove_file(&part);
        return Err(format!("Empty response for {}", dest.display()));
    }
    if expect_pe && (header_len < 2 || &header != b"MZ") {
        let _ = std::fs::remove_file(&part);
        return Err(format!("Downloaded {} is not a valid Windows DLL", dest.display()));
    }
    let got: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if let Some(sha) = expected_sha256 {
        if !got.eq_ignore_ascii_case(sha) {
            let _ = std::fs::remove_file(&part);
            push_log(tx, LogKind::Error, format!("SHA-256 check failed for {fname}: expected {sha}, got {got}"));
            return Err(format!("SHA-256 mismatch for {}: expected {sha}, got {got}", dest.display()));
        }
        push_log(tx, LogKind::Info, format!("SHA-256 verified ({fname}): {got}"));
    } else {
        push_log(tx, LogKind::Info, format!("SHA-256 ({fname}): {got}"));
    }
    if dest.exists() {
        let _ = std::fs::remove_file(dest);
    }
    std::fs::rename(&part, dest).map_err(|e| format!("Rename failed: {e}"))?;
    push_log(tx, LogKind::Info, format!("Saved {fname} ({:.1} MB)", downloaded as f64 / 1_048_576.0));
    Ok(())
}

fn download_upscaler_file(url: &str, dest: &Path, expected_sha256: Option<&str>, expect_pe: bool, tx: &Sender<LogEntry>) -> Result<(), String> {
    stream_download(url, dest, None, false, expected_sha256, expect_pe, tx)
}

fn install_one_upscaler(cfg: &AppConfig, kind: UpscalerKind, tx: &Sender<LogEntry>) -> Result<String, String> {
    let dir = cfg.install_dir.join("bin").join(kind.folder());
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let tok = resolve_token(&cfg.github_token);
    let rel = if kind.tracks_latest_release() {
        latest_release(kind.repo(), tok.as_deref())
    } else {
        None
    };
    let tag = rel.as_ref().map_or_else(|| kind.pinned_tag().to_string(), |r| r.tag_name.clone());
    let is_pinned = tag == kind.pinned_tag();

    match kind {
        UpscalerKind::Dlss => {
            let url = format!("https://github.com/NVIDIA/DLSS/raw/{tag}/lib/Windows_x86_64/rel/nvngx_dlss.dll");
            let sha = is_pinned.then_some("d00b5b0ab29c3ca101b70c3a5ecb3a01b7ef33766a3383a28a18623083e6123e");
            download_upscaler_file(&url, &dir.join("nvngx_dlss.dll"), sha, true, tx)?;
        }
        UpscalerKind::DlssRr => {
            // VODKA v0.7.3+ pinned NVIDIA DLSS Ray Reconstruction 310.9.16 DLL.
            let url = "https://github.com/NVIDIA/DLSS/raw/9981c6350dc58c0ce21f024fd65e31e851c31689/lib/Windows_x86_64/rel/nvngx_dlssd.dll";
            let sha = Some("b49435ae346f227feafe7bbe937d88277ea0ee7323975ec06488f377fdb46cee");
            download_upscaler_file(url, &dir.join("nvngx_dlssd.dll"), sha, true, tx)?;
        }
        UpscalerKind::DlssLateWarp => {
            // VODKA v0.7.5 NVIDIA Authenticode-signed Reflex 2 Frame Warp 310.7.0.0 DLL (strict SHA-256).
            let url = "https://github.com/skuza-oss/vodka-runtimes/releases/download/latewarp-310.7/nvngx_latewarp.dll";
            let sha = Some("4cd075c1602458f731480db39c8c84965fb15c36e77c5ecc3304a6c199a893d2");
            download_upscaler_file(url, &dir.join("nvngx_latewarp.dll"), sha, true, tx)?;
        }
        UpscalerKind::DlssNrRtx50 | UpscalerKind::DlssNrCompat => {
            // VODKA v0.7.3 SHA-256-pinned DLSS 5 Neural Rendering archive (only extracts the exact verified DLL).
            const NR_URL: &str = "https://github.com/ShyVortex/dlss-unlocked/releases/download/NR-v0.10.11/dlss-unlocked-standalone-NR-v0.10.11.zip";
            const NR_ZIP_SHA: &str = "ccdaeed76f8a1cf4247909b11635b79aa23a727012a7baf867c8b4796f7488e4";
            let (member, dll_sha) = match kind {
                UpscalerKind::DlssNrRtx50 => (
                    "OptiScaler/streamline/nvngx_dlssnr.dll",
                    "2bc19bc09a7b89dd44f73e2ac0108fcc586e2154bdd0830f242f4f040e28789f",
                ),
                _ => (
                    "nvngx_dlssnr.dll",
                    "cdfa6c1ec784867182164c7836f324f087b5c9f374d0c9fe46f54999feabf3ed",
                ),
            };
            let archive_path = dir.join("dlss-nr.zip");
            download_upscaler_file(NR_URL, &archive_path, Some(NR_ZIP_SHA), false, tx)?;
            let file = std::fs::File::open(&archive_path).map_err(|e| e.to_string())?;
            let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
            let mut entry = archive.by_name(member).map_err(|e| format!("Archive missing {member}: {e}"))?;
            let dest = dir.join("nvngx_dlssnr.dll");
            let part = dir.join("nvngx_dlssnr.dll.part");
            let mut out = std::fs::File::create(&part).map_err(|e| e.to_string())?;
            let mut hasher = Sha256::new();
            let mut buf = vec![0u8; 256 * 1024];
            loop {
                let n = entry.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                std::io::Write::write_all(&mut out, &buf[..n]).map_err(|e| e.to_string())?;
                hasher.update(&buf[..n]);
            }
            drop(out);
            let _ = std::fs::remove_file(&archive_path);
            let got: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
            if !got.eq_ignore_ascii_case(dll_sha) {
                let _ = std::fs::remove_file(&part);
                return Err(format!("SHA-256 mismatch for {member}: expected {dll_sha}, got {got}"));
            }
            if dest.exists() {
                let _ = std::fs::remove_file(&dest);
            }
            std::fs::rename(&part, &dest).map_err(|e| e.to_string())?;
            push_log(tx, LogKind::Info, format!("Verified SHA-256 & extracted nvngx_dlssnr.dll into {}", dir.display()));
        }
        UpscalerKind::Fsr => {
            let base = format!("https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/raw/{tag}/Kits/FidelityFX/signedbin");
            let entries = [
                ("amd_fidelityfx_loader_dx12.dll", "e2191d3c0828be45eb8affd4e3ec0378f2293adc345b772a7170edcf3b021ecb"),
                ("amd_fidelityfx_upscaler_dx12.dll", "aad4fccccb29084a655f9a4f9f613bd22c8c03fb4a0f8840148cc6543b4ccace"),
                ("amd_fidelityfx_framegeneration_dx12.dll", "e6843252f58b0341a0d80f6a20bc0d840643ee95bc48c22cac08745344577bb6"),
            ];
            for (name, sha) in entries {
                download_upscaler_file(&format!("{base}/{name}"), &dir.join(name), is_pinned.then_some(sha), true, tx)?;
            }
        }
        UpscalerKind::Streamline => {
            let url = rel
                .as_ref()
                .and_then(|r| {
                    r.assets
                        .iter()
                        .find(|a| a.name.ends_with(".zip") && !a.name.contains("aarch64") && !a.name.contains("arm64"))
                        .map(|a| a.browser_download_url.clone())
                })
                .unwrap_or_else(|| format!("https://github.com/NVIDIA-RTX/Streamline/releases/download/{tag}/streamline-sdk-{tag}.zip"));
            let sha = is_pinned.then_some("32041e51db0cab709a271b72a352281b690c2abbd669a827809401a5dd23956b");
            let archive_path = dir.join("streamline-sdk.zip");
            download_upscaler_file(&url, &archive_path, sha, false, tx)?;
            let file = std::fs::File::open(&archive_path).map_err(|e| e.to_string())?;
            let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
            for name in kind.files() {
                let dest = dir.join(name);
                if dest.exists() {
                    let _ = std::fs::remove_file(&dest);
                }
                let entry_name = format!("bin/x64/{name}");
                let mut entry = archive.by_name(&entry_name).map_err(|e| format!("Archive missing {entry_name}: {e}"))?;
                let mut out = std::fs::File::create(&dest).map_err(|e| e.to_string())?;
                std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
            }
            let _ = std::fs::remove_file(&archive_path);
            push_log(tx, LogKind::Info, format!("Extracted Streamline {tag} DLLs into {}", dir.display()));
        }
    }
    let _ = std::fs::write(dir.join(kind.version_file()), &tag);
    Ok(tag)
}

pub fn remove_upscaler(cfg: &AppConfig, kind: UpscalerKind, tx: &Sender<LogEntry>) {
    let dir = cfg.install_dir.join("bin").join(kind.folder());
    let mut removed = 0usize;
    for name in kind.files() {
        let p = dir.join(name);
        if p.exists() && std::fs::remove_file(&p).is_ok() {
            removed += 1;
        }
    }
    let vf = dir.join(kind.version_file());
    if vf.exists() {
        let _ = std::fs::remove_file(&vf);
    }
    push_log(
        tx,
        LogKind::Setup,
        format!("Removed {} ({removed} file(s) from bin/{}).", kind.label(), kind.folder()),
    );
}

pub fn download_upscalers(cfg: AppConfig, kinds: Vec<UpscalerKind>, tx: Sender<LogEntry>, busy: Arc<AtomicBool>) {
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

    for kind in kinds {
        push_log(&tx, LogKind::Setup, format!("Fetching latest {}...", kind.label()));
        match install_one_upscaler(&cfg, kind, &tx) {
            Ok(tag) => push_log(&tx, LogKind::Info, format!("{} ready ({tag}).", kind.label())),
            Err(e) => push_log(&tx, LogKind::Error, format!("{} failed: {e}", kind.label())),
        }
    }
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
    let mut gh = Command::new("gh");
    gh.args(["auth", "token"]).stderr(Stdio::null());
    apply_no_window(&mut gh);
    if let Ok(out) = gh.output()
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
    let mut req = http_agent()
        .get(&url)
        .set("User-Agent", "InfiniteLauncher/0.6")
        .set("Accept", "application/vnd.github+json");
    if let Some(tok) = token {
        req = req.set("Authorization", &format!("Bearer {tok}"));
    }
    req.call()
        .map_err(|e| format!("Release lookup failed: {e}"))?
        .into_json::<Vec<ReleaseInfo>>()
        .map_err(|e| format!("Release parse failed: {e}"))
}

pub fn download_verified(
    url: &str,
    dest: &Path,
    token: Option<&str>,
    expected_sha256: Option<&str>,
    tx: &Sender<LogEntry>,
) -> Result<(), String> {
    stream_download(url, dest, token, false, expected_sha256, false, tx)
}

fn extract(zip_path: &Path, dest: &Path) -> Result<(), String> {
    let file = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;

    // Release zips (e.g. infinite-v0.3.0-win64.zip) often contain a top-level `bin/` directory.
    // When extracting into `<install_dir>/bin`, strip the leading `bin/` component so files land
    // in `<install_dir>/bin/larp.exe` instead of `<install_dir>/bin/bin/larp.exe`.
    let dest_is_bin = dest.file_name().is_some_and(|n| n.eq_ignore_ascii_case("bin"));
    let mut has_nested_bin = false;
    let mut has_root_larp = false;
    if dest_is_bin {
        for i in 0..archive.len() {
            if let Ok(entry) = archive.by_index(i)
                && let Some(rel) = entry.enclosed_name()
            {
                let mut comps = rel.components();
                if let Some(first) = comps.next() {
                    let s = first.as_os_str().to_string_lossy();
                    if s.eq_ignore_ascii_case("larp.exe") && comps.next().is_none() {
                        has_root_larp = true;
                    } else if s.eq_ignore_ascii_case("bin") {
                        has_nested_bin = true;
                    }
                }
            }
        }
    }
    let strip_bin = dest_is_bin && has_nested_bin && !has_root_larp;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = entry.enclosed_name() else { continue };
        let rel = if strip_bin {
            match rel.strip_prefix("bin").or_else(|_| rel.strip_prefix("BIN")) {
                Ok(stripped) if stripped.as_os_str().is_empty() => continue,
                Ok(stripped) => stripped.to_path_buf(),
                Err(_) => rel,
            }
        } else {
            rel
        };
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

fn merge_dir_into(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)?.flatten() {
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            merge_dir_into(&from, &to)?;
            let _ = std::fs::remove_dir(&from);
        } else {
            if to.exists() {
                let _ = std::fs::remove_file(&to);
            }
            if std::fs::rename(&from, &to).is_err() {
                std::fs::copy(&from, &to)?;
                let _ = std::fs::remove_file(&from);
            }
        }
    }
    Ok(())
}

/// Repairs installs from earlier launcher versions that extracted `bin/larp.exe` into `bin/bin/larp.exe`.
pub fn repair_nested_bin(install_dir: &Path) -> bool {
    let bin = install_dir.join("bin");
    let nested = bin.join("bin");
    if !nested.join("larp.exe").exists() {
        return false;
    }
    if merge_dir_into(&nested, &bin).is_ok() {
        let _ = std::fs::remove_dir_all(&nested);
        return bin.join("larp.exe").exists();
    }
    false
}

pub fn default_bindings() -> &'static str {
    include_str!("../assets/bindings.ini")
}

/// Port-Gellhorn goodie: snapshots `bin/larp.exe` and `bin/shader-replace` into `bin.previous/`
/// before installing/upgrading so the user can roll back in 1 click.
fn backup_bin_for_rollback(install_dir: &Path) {
    let bin = install_dir.join("bin");
    if !bin.join("larp.exe").exists() {
        return;
    }
    let prev = install_dir.join("bin.previous");
    let _ = std::fs::remove_dir_all(&prev);
    if std::fs::create_dir_all(&prev).is_err() {
        return;
    }
    let _ = std::fs::copy(bin.join("larp.exe"), prev.join("larp.exe"));
    if let Ok(ver) = std::fs::read(install_dir.join("VERSION")) {
        let _ = std::fs::write(prev.join("VERSION"), ver);
    }
    let sr = bin.join("shader-replace");
    if sr.is_dir() {
        let _ = copy_dir_recursive(&sr, &prev.join("shader-replace"));
    }
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)?.flatten() {
        let p = entry.path();
        let target = dst.join(entry.file_name());
        if p.is_dir() {
            copy_dir_recursive(&p, &target)?;
        } else {
            let _ = std::fs::copy(&p, &target);
        }
    }
    Ok(())
}

pub fn has_rollback(cfg: &AppConfig) -> Option<String> {
    let prev = cfg.install_dir.join("bin.previous");
    if prev.join("larp.exe").exists() {
        Some(
            std::fs::read_to_string(prev.join("VERSION"))
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "previous".to_string()),
        )
    } else {
        None
    }
}

pub fn rollback_engine(cfg: &AppConfig, tx: &Sender<LogEntry>) -> Result<String, String> {
    let prev = cfg.install_dir.join("bin.previous");
    if !prev.join("larp.exe").exists() {
        return Err("No previous engine snapshot available.".to_string());
    }
    let bin = cfg.install_dir.join("bin");
    std::fs::create_dir_all(&bin).map_err(|e| e.to_string())?;
    std::fs::copy(prev.join("larp.exe"), bin.join("larp.exe")).map_err(|e| format!("Restore larp.exe: {e}"))?;
    let prev_sr = prev.join("shader-replace");
    if prev_sr.is_dir() {
        let dst_sr = bin.join("shader-replace");
        let _ = std::fs::remove_dir_all(&dst_sr);
        copy_dir_recursive(&prev_sr, &dst_sr).map_err(|e| format!("Restore shader-replace: {e}"))?;
    }
    let ver = std::fs::read_to_string(prev.join("VERSION"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "previous".to_string());
    let _ = std::fs::write(cfg.install_dir.join("VERSION"), &ver);
    push_log(tx, LogKind::Info, format!("Rolled back Infinite runner to {ver}."));
    Ok(ver)
}

/// Installs a locally built `larp.exe` and `shader-replace/` pack (including all promoted
/// `.cbvs`/`.srvs`/`.tsrvs`/`.tuavs`/`.views`/`.interface`/`.dxil` sidecars) into `install_dir/bin/`.
pub fn install_local_build(cfg: &AppConfig, exe_src: &Path, sr_src: &Path, version_tag: &str, tx: &Sender<LogEntry>) -> Result<(), String> {
    if !exe_src.is_file() {
        return Err(format!("Missing built runner: {}", exe_src.display()));
    }
    backup_bin_for_rollback(&cfg.install_dir);
    let bin = cfg.install_dir.join("bin");
    std::fs::create_dir_all(&bin).map_err(|e| e.to_string())?;
    std::fs::copy(exe_src, bin.join("larp.exe")).map_err(|e| format!("Copy larp.exe: {e}"))?;
    if sr_src.is_dir() {
        let dst_sr = bin.join("shader-replace");
        let _ = std::fs::remove_dir_all(&dst_sr);
        copy_dir_recursive(sr_src, &dst_sr).map_err(|e| format!("Copy shader-replace: {e}"))?;
    }
    let _ = std::fs::write(cfg.install_dir.join("VERSION"), version_tag);
    let bindings = cfg.install_dir.join("bindings.ini");
    if !bindings.exists() {
        let _ = std::fs::write(&bindings, default_bindings());
    }
    write_options(cfg);
    push_log(tx, LogKind::Info, format!("Installed local Infinite {version_tag} build + promoted shaders."));
    Ok(())
}

/// Downloads a specific release (or the newest when `tag` is `None`) into the install folder.
pub fn install_latest(cfg: AppConfig, tx: Sender<LogEntry>, busy: Arc<AtomicBool>) {
    install_release(cfg, None, tx, busy);
}

pub fn install_release(cfg: AppConfig, tag: Option<String>, tx: Sender<LogEntry>, busy: Arc<AtomicBool>) {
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

    match &tag {
        Some(t) => push_log(&tx, LogKind::Setup, format!("Looking up release {t}...")),
        None => push_log(&tx, LogKind::Setup, "Looking up the latest release..."),
    }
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
    let found = match &tag {
        Some(want) => releases
            .iter()
            .find(|r| r.tag_name == *want)
            .and_then(|r| r.assets.iter().find(|a| a.name.ends_with(".zip")).map(|a| (r, a))),
        None => releases
            .iter()
            .find_map(|r| r.assets.iter().find(|a| a.name.ends_with(".zip")).map(|a| (r, a))),
    };
    let Some((rel, asset)) = found else {
        return push_log(&tx, LogKind::Error, "No release with a .zip package was found.");
    };
    let zip_path = cfg.install_dir.join(&asset.name);
    let (dl_url, octet) = if token.is_some() && !asset.url.is_empty() {
        (asset.url.as_str(), true)
    } else {
        (asset.browser_download_url.as_str(), false)
    };
    if let Err(e) = stream_download(dl_url, &zip_path, token.as_deref(), octet, asset.sha256(), false, &tx) {
        return push_log(&tx, LogKind::Error, e);
    }
    backup_bin_for_rollback(&cfg.install_dir);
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
    prepare_wine_prefix(&cfg, &tx);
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
    backup_bin_for_rollback(&cfg.install_dir);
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
    prepare_wine_prefix(&cfg, &tx);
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

/// Atomically writes `data` to `path`, retrying transient `PermissionDenied`
/// errors caused by Windows antivirus scanners briefly holding the target file.
pub fn atomic_write_retry(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("tmp.{}", std::process::id()));
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
    }
    let mut retries = 20u8;
    loop {
        match std::fs::rename(&tmp, path) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied && retries > 0 => {
                retries -= 1;
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                return Err(e);
            }
        }
    }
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
    let _ = atomic_write_retry(&cfg.install_dir.join("options.ini"), text.as_bytes());
}

pub fn read_bindings(cfg: &AppConfig) -> String {
    std::fs::read_to_string(cfg.install_dir.join("bindings.ini")).unwrap_or_else(|_| default_bindings().to_string())
}

pub fn write_bindings(cfg: &AppConfig, text: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(&cfg.install_dir)?;
    atomic_write_retry(&cfg.install_dir.join("bindings.ini"), text.as_bytes())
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

fn apply_env(cmd: &mut Command, cfg: &AppConfig, for_play: bool) {
    let root = &cfg.install_dir;
    let cache = cfg.effective_cache_dir();
    let (data, logs) = (root.join("data"), root.join("logs"));
    for dir in [
        &cache,
        &data,
        &logs,
        &cache.join("ngx"),
        &cache.join("nv_cache"),
        &cache.join("vkd3d_cache"),
        &cache.join("pipelines"),
        &cache.join("shaders"),
    ] {
        let _ = std::fs::create_dir_all(dir);
    }
    for (k, _) in std::env::vars() {
        if k.starts_with("LARP_") || k.starts_with("VODKA_") {
            cmd.env_remove(k);
        }
    }
    cmd.env("LARP_CACHE_DIR", to_wine_path(&cache));
    cmd.env("LARP_DATA_DIR", to_wine_path(&data));
    if !cfg.game_dir.as_os_str().is_empty() {
        cmd.env("LARP_GAME_DIR", to_wine_path(&cfg.game_dir));
    }
    cmd.env("NO_COLOR", "1");
    cmd.env("LARP_FRAME_RATE", cfg.frame_rate.to_string());
    if cfg.resolution != "default" {
        cmd.env("LARP_RESOLUTION", &cfg.resolution);
    }
    if cfg.upscaler != "auto" {
        cmd.env("LARP_UPSCALER", &cfg.upscaler);
    }
    if cfg.upscaler_scale != "default" {
        cmd.env("LARP_UPSCALER_SCALE", &cfg.upscaler_scale);
    }
    if cfg.dlss_preset != "default" {
        cmd.env("LARP_DLSS_PRESET", &cfg.dlss_preset);
    }
    cmd.env("LARP_DLSS_REACTIVE", if cfg.dlss_reactive { "1" } else { "0" });
    if cfg.dlss_rr {
        cmd.env("LARP_RR", "1");
    }
    if cfg.dlss_nr {
        cmd.env("LARP_NEURAL_RENDERING", "1");
        if cfg.dlss_nr_scale != "100%" && !cfg.dlss_nr_scale.trim().is_empty() {
            cmd.env("LARP_NEURAL_RENDERING_SCALE", cfg.dlss_nr_scale.trim());
        }
    }
    if cfg.frame_warp && cfg.safe_mode == 0 {
        cmd.env("LARP_FRAME_WARP", "1");
        let reach = cfg.frame_warp_reach.trim();
        if !reach.is_empty() && reach != "1.9" {
            cmd.env("LARP_FRAME_WARP_MAX_DEG", reach);
        }
    }
    if for_play && cfg.rain_fix && cfg.safe_mode == 0 {
        cmd.env("LARP_RAIN_FIX", "1");
    }
    if (5..=8).contains(&cfg.subrender_workers) {
        cmd.env("LARP_SUBRENDER_WORKERS", cfg.subrender_workers.to_string());
    }
    if cfg.hdr {
        cmd.env("LARP_HDR", "1");
    }
    if cfg.first_person_fov != "default" && !cfg.first_person_fov.trim().is_empty() {
        cmd.env("LARP_FP_FOV", cfg.first_person_fov.trim());
    }
    if cfg.frame_generation != "off" {
        cmd.env("LARP_FRAME_GENERATION", &cfg.frame_generation);
    }
    if cfg.reflex != "default" {
        cmd.env("LARP_REFLEX", &cfg.reflex);
    }
    if cfg.texture_detail != "default" {
        cmd.env("LARP_TEXTURE_DETAIL", &cfg.texture_detail);
    }
    if cfg.anisotropy != "default" && !cfg.anisotropy.trim().is_empty() {
        cmd.env("LARP_ANISOTROPY", cfg.anisotropy.trim());
    }
    cmd.env("LARP_HEAP_AHEAD", if cfg.heap_ahead && cfg.safe_mode == 0 { "1" } else { "0" });
    cmd.env("LARP_DESCRIPTOR_STRIPES", cfg.descriptor_stripes.to_string());
    // Infinite v1.2.0 (VODKA v0.7.5 + SHADDER v10.0 + Port-Gellhorn) switches
    match cfg.defer_lists.as_str() {
        "off" => {
            cmd.env("LARP_DEFER_LISTS", "0");
        }
        "auto" => {
            cmd.env("LARP_DEFER_LISTS", "auto");
        }
        _ => {
            cmd.env("LARP_DEFER_LISTS", "1");
        }
    }
    cmd.env("LARP_ASYNC_COMPUTE", if cfg.async_compute && cfg.safe_mode == 0 { "1" } else { "0" });
    // Experimental flags: strictly opt-in ("on") and force-disabled in Safe Mode to prevent relay stalls.
    if cfg.safe_mode == 0 && cfg.submit_ahead == "on" {
        cmd.env("LARP_SUBMIT_AHEAD", "1");
    } else {
        cmd.env("LARP_SUBMIT_AHEAD", "0");
    }
    if cfg.safe_mode == 0 && cfg.hybrid_mem == "on" {
        cmd.env("LARP_HEAP_DIRECT", "1");
        cmd.env("LARP_OBJECT_DIRECT", "1");
    } else {
        cmd.env("LARP_HEAP_DIRECT", "0");
        cmd.env("LARP_OBJECT_DIRECT", "0");
    }
    if cfg.adaptive_mip_limits {
        cmd.env("LARP_ADAPTIVE_MIP_LIMITS", "1");
    }
    if cfg.safe_mode == 0 && cfg.scoped_barriers {
        cmd.env("VODKA_SCOPED_BARRIERS", "1");
    }
    if cfg.safe_mode == 0 && cfg.batch_detile {
        cmd.env("VODKA_BATCH_DETILE", "1");
    }
    cmd.env("LARP_RESIDENCY_PRIORITY", if cfg.residency_priority { "1" } else { "0" });
    cmd.env("LARP_SUBRENDER_LPT", if cfg.record_order && cfg.safe_mode == 0 { "dynamic" } else { "0" });
    cmd.env("LARP_HAIR_TILE_SHADOWS", if cfg.hair_tile_shadows { "on" } else { "off" });
    if cfg.safe_mode >= 1 {
        cmd.env("LARP_RT_HOLD_FRAMES", "300");
        cmd.env("LARP_KEPT_MIPS_MB", "256");
    } else if cfg.rt_hold_frames != "auto" && !cfg.rt_hold_frames.trim().is_empty() {
        cmd.env("LARP_RT_HOLD_FRAMES", cfg.rt_hold_frames.trim());
    }
    if cfg.safe_mode >= 2 {
        cmd.env("LARP_RT", "off");
        cmd.env("LARP_D3D12_DRED", "1");
    }
    // Mods & mod menus (`MenyooDX12.dll`, `Kerosene.asi`, `ViceHook.dll`, custom `.asi`/`.dll`)
    let mods_folder = crate::mods::mods_dir(root);
    if !cfg.mods_enabled {
        cmd.env("LARP_NO_MODS", "1");
    } else if mods_folder.exists() {
        cmd.env("LARP_MODS_DIR", to_wine_path(&mods_folder));
    }
    let bin = root.join("bin");
    let shader_replace = bin.join("shader-replace");
    if shader_replace.exists() {
        cmd.env("LARP_SHADER_REPLACE", to_wine_path(&shader_replace));
    }
    cmd.env("LARP_DLSS_PATH", to_wine_path(&bin.join("dlss")));
    cmd.env("LARP_FSR_PATH", to_wine_path(&bin.join("fsr")));
    cmd.env("LARP_XESS_PATH", to_wine_path(&bin.join("xess")));
    cmd.env("LARP_STREAMLINE_DIR", to_wine_path(&bin.join("streamline")));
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
        match cfg.linux.loop_shape.as_str() {
            "on" => {
                cmd.env("LARP_LOOP_SHAPE", "1");
            }
            "off" => {
                cmd.env("LARP_LOOP_SHAPE", "0");
            }
            _ => {}
        }
        if let Some(files) = proton_files_dir(&cfg.linux.wine_binary) {
            let dll_dirs = [
                files.join("lib/wine/vkd3d-proton/x86_64-windows"),
                files.join("lib/wine/dxvk/x86_64-windows"),
                files.join("lib/wine/nvapi/x86_64-windows"),
                files.join("lib/vkd3d/x86_64-windows"),
            ];
            let paths: Vec<String> = dll_dirs
                .iter()
                .filter(|d| d.exists())
                .map(|d| d.to_string_lossy().into_owned())
                .collect();
            if !paths.is_empty() {
                let mut joined = paths.join(":");
                if let Ok(existing) = std::env::var("WINEDLLPATH")
                    && !existing.is_empty()
                {
                    joined.push(':');
                    joined.push_str(&existing);
                }
                cmd.env("WINEDLLPATH", joined);
            }
        }
    }
    // Custom KEY=VAL overrides (applied last so power users can test any switch).
    for line in cfg.custom_env.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim();
            if !key.is_empty() {
                cmd.env(key, v.trim());
            }
        }
    }
}

fn proton_files_dir(wine_binary: &str) -> Option<PathBuf> {
    let bin = Path::new(wine_binary);
    // e.g. .../Proton - Experimental/files/bin/wine -> .../files
    let parent = bin.parent()?.parent()?;
    if parent.join("lib/wine").exists() {
        Some(parent.to_path_buf())
    } else {
        None
    }
}

fn copy_dlls_if_missing(src_dir: &Path, dst_dir: &Path, force_update: bool) -> usize {
    let Ok(rd) = std::fs::read_dir(src_dir) else { return 0 };
    let _ = std::fs::create_dir_all(dst_dir);
    let mut copied = 0usize;
    for entry in rd.flatten() {
        let p = entry.path();
        if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dll"))
            && let Some(name) = p.file_name()
        {
            let target = dst_dir.join(name);
            let same_len = target.metadata().ok().map(|m| m.len()) == p.metadata().ok().map(|m| m.len());
            if !target.exists() || (force_update && !same_len) {
                if target.exists() {
                    let _ = std::fs::remove_file(&target);
                }
                if std::fs::copy(&p, &target).is_ok() {
                    copied += 1;
                }
            }
        }
    }
    copied
}

fn prepare_wine_prefix(cfg: &AppConfig, tx: &Sender<LogEntry>) {
    if !cfg!(target_os = "linux") {
        return;
    }
    let pfx = &cfg.linux.wine_prefix;
    let sys32 = pfx.join("drive_c/windows/system32");
    let syswow = pfx.join("drive_c/windows/syswow64");

    if !sys32.exists() {
        push_log(tx, LogKind::Setup, "Initializing Wine prefix...");
        let _ = std::fs::create_dir_all(pfx);
        let status = Command::new(&cfg.linux.wine_binary)
            .args(["wineboot", "-u"])
            .env("WINEPREFIX", pfx)
            .env("WINEDLLOVERRIDES", "mscoree,mshtml=")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if let Err(e) = status {
            push_log(tx, LogKind::Error, format!("wineboot failed: {e}"));
        }
    }

    if let Some(files) = proton_files_dir(&cfg.linux.wine_binary) {
        let mut total = 0usize;
        for rel in [
            "lib/vkd3d/x86_64-windows",
            "lib/wine/dxvk/x86_64-windows",
            "lib/wine/vkd3d-proton/x86_64-windows",
            "lib/wine/nvapi/x86_64-windows",
        ] {
            total += copy_dlls_if_missing(&files.join(rel), &sys32, true);
        }
        for rel in [
            "lib/vkd3d/i386-windows",
            "lib/wine/dxvk/i386-windows",
            "lib/wine/vkd3d-proton/i386-windows",
        ] {
            total += copy_dlls_if_missing(&files.join(rel), &syswow, true);
        }
        if total > 0 {
            push_log(tx, LogKind::Setup, format!("Synced {total} Proton DXVK/VKD3D/NVAPI DLLs into prefix."));
        }
    }

    // Report Windows 11 to larp.exe once per prefix so AMD FidelityFX FSR Frame Generation
    // initializes cleanly under Proton (fixes FidelityFX error 6 on default Win10 version).
    let win11_marker = pfx.join(".infinite_win11");
    let skip_win11 = std::env::var("LARP_WIN11").is_ok_and(|v| v.trim() == "0");
    if !skip_win11 && !win11_marker.exists() {
        let status = Command::new(&cfg.linux.wine_binary)
            .args([
                "reg",
                "add",
                r"HKCU\Software\Wine\AppDefaults\larp.exe",
                "/v",
                "Version",
                "/t",
                "REG_SZ",
                "/d",
                "win11",
                "/f",
            ])
            .env("WINEPREFIX", pfx)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if status.is_ok_and(|s| s.success()) {
            let _ = std::fs::write(&win11_marker, b"win11\n");
            push_log(tx, LogKind::Setup, "Configured Wine prefix to report Windows 11 for larp.exe (AMD FSR FG fix).");
        }
    }
}

/// Rotates `logs/play.log` into timestamped history (keeping last 3 runs) like Port-Gellhorn.
fn rotate_play_logs(logs_dir: &Path) {
    let play_log = logs_dir.join("play.log");
    if play_log.is_file() && std::fs::metadata(&play_log).is_ok_and(|m| m.len() > 0) {
        let stamp = Local::now().format("%Y%m%d-%H%M%S").to_string();
        let _ = std::fs::copy(&play_log, logs_dir.join(format!("play-{stamp}.log")));
    }
    let mut rotated: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(logs_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let name = p.file_name()?.to_str()?;
            if name.starts_with("play-") && name.ends_with(".log") {
                let mtime = e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
                Some((mtime, p))
            } else {
                None
            }
        })
        .collect();
    rotated.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, old) in rotated.into_iter().skip(3) {
        let _ = std::fs::remove_file(old);
    }
}

/// Starts the game through the layer and waits for it to end.
/// Takes a deduplicated pre-play save backup when enabled, rotates logs, supports F10
/// Restart-to-Apply (`exit code 82`), and sends a `CrashReport` if the session failed.
pub fn launch_game(
    cfg: AppConfig,
    running: RunningChild,
    tx: Sender<LogEntry>,
    crash_tx: Sender<Option<CrashReport>>,
) {
    let exe = cfg.larp_exe();
    if !exe.exists() {
        return push_log(&tx, LogKind::Error, "Compatibility layer is not installed yet.");
    }
    if !cfg.game_found() {
        return push_log(&tx, LogKind::Error, "No game executable found in the selected game folder; set it in Setup.");
    }
    if let Some(id) = crate::saves::auto_backup_before_play(&cfg) {
        push_log(&tx, LogKind::Setup, format!("Auto-backed up saves before play ({id})."));
    }
    write_options(&cfg);
    prepare_wine_prefix(&cfg, &tx);

    let mut args = vec!["run".to_string(), to_wine_path(&cfg.game_exe()), "--execute".to_string()];
    if cfg.profile == Profile::S {
        args.extend(["--console".to_string(), "series-s".to_string()]);
    }
    if cfg.stream_budget != "default" {
        args.extend(["--stream-budget".to_string(), cfg.stream_budget.clone()]);
    }
    if cfg.card_budget_mb != "default" && !cfg.card_budget_mb.trim().is_empty() {
        args.extend(["--card-budget".to_string(), cfg.card_budget_mb.trim().to_string()]);
    }
    args.push("--".to_string());
    if !cfg.intro {
        args.push("-skipToIIS".to_string());
    }
    for tok in cfg.custom_args.split_whitespace() {
        args.push(tok.to_string());
    }

    let started = Instant::now();
    let logs_dir = cfg.install_dir.join("logs");
    let _ = std::fs::create_dir_all(&logs_dir);
    let mut last_exit_code: Option<i32> = None;

    loop {
        rotate_play_logs(&logs_dir);
        let mut cmd = if cfg!(target_os = "linux") {
            let mut c = Command::new(&cfg.linux.wine_binary);
            c.arg(&exe);
            c
        } else {
            let mut c = Command::new(&exe);
            apply_no_window(&mut c);
            c
        };
        cmd.current_dir(&cfg.install_dir).args(&args);
        apply_env(&mut cmd, &cfg, true);
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

        let mode_note = match cfg.safe_mode {
            1 => " [Safe Mode]",
            2 => " [Max Compatibility Mode]",
            _ => "",
        };
        push_log(&tx, LogKind::Game, format!("Starting the game as {}{mode_note}", cfg.profile.label()));
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => return push_log(&tx, LogKind::Error, format!("Could not start: {e}")),
        };
        let out = child.stdout.take();
        let err = child.stderr.take();
        *running.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);

        let file = std::fs::File::create(logs_dir.join("play.log")).ok().map(|f| Arc::new(Mutex::new(f)));
        let pipe = |r: Option<Box<dyn Read + Send>>, tx: Sender<LogEntry>, file: Option<Arc<Mutex<std::fs::File>>>| {
            std::thread::spawn(move || {
                if let Some(r) = r {
                    use std::io::{BufRead, Write};
                    let mut reader = BufReader::new(r);
                    let mut buf = Vec::with_capacity(256);
                    loop {
                        buf.clear();
                        match reader.read_until(b'\n', &mut buf) {
                            Ok(0) | Err(_) => break,
                            Ok(_) => {
                                let line = strip_ansi(
                                    String::from_utf8_lossy(&buf).trim_end_matches(['\r', '\n']),
                                );
                                if let Some(f) = &file {
                                    let _ = writeln!(f.lock().unwrap_or_else(|e| e.into_inner()), "{line}");
                                }
                                push_log(&tx, LogKind::Game, line);
                            }
                        }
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
                Some(Ok(Some(status))) => {
                    last_exit_code = status.code();
                    *slot = None;
                    break;
                }
                _ => {
                    *slot = None;
                    break;
                }
            }
        }
        let _ = h1.join();
        let _ = h2.join();

        if last_exit_code == Some(82) {
            push_log(&tx, LogKind::Setup, "Game requested restart to apply settings (exit 82); relaunching...");
            continue;
        }
        break;
    }

    let secs = started.elapsed().as_secs();
    let mut s = load_stats();
    s.launches += 1;
    s.play_secs += secs;
    s.last_played = Some(Local::now().format("%b %d, %H:%M").to_string());
    save_stats(&s);
    let report = diagnose_run(last_exit_code, &logs_dir.join("play.log"));
    if let Some(ref r) = report {
        push_log(&tx, LogKind::Error, format!("Crash/stall detected: {} — {}", r.headline, r.detail));
    }
    let _ = crash_tx.send(report);
    push_log(&tx, LogKind::Info, format!("Game closed after {}m {}s.", secs / 60, secs % 60));
}

pub fn stop_game(running: &RunningChild, tx: &Sender<LogEntry>) {
    let mut slot = running.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(c) = slot.as_mut() {
        let _ = c.kill();
        push_log(tx, LogKind::Info, "Stopping the running task.");
    }
}

/// Strips ANSI CSI/OSC escape sequences (e.g. `\x1b[32m`) from subprocess log output.
pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            match chars.peek() {
                Some('[') => {
                    chars.next();
                    for next in chars.by_ref() {
                        if ('@'..='~').contains(&next) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    chars.next();
                    while let Some(next) = chars.next() {
                        if next == '\x07' {
                            break;
                        }
                        if next == '\x1b' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                _ => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Builds the CLI arguments for `larp.exe prepare-shaders`.
/// `prepare-shaders` scans the game folder for shader containers and does not accept `--console`.
pub fn prepare_shaders_args(cfg: &AppConfig) -> Vec<String> {
    vec!["prepare-shaders".to_string(), to_wine_path(&cfg.game_dir)]
}

/// Runs `larp.exe prepare-shaders <game_dir>` to pre-warm the shader cache ahead of play.
pub fn prepare_shaders(cfg: AppConfig, running: RunningChild, tx: Sender<LogEntry>) {
    let exe = cfg.larp_exe();
    if !exe.exists() {
        return push_log(&tx, LogKind::Error, "Compatibility layer is not installed yet.");
    }
    if !cfg.game_found() {
        return push_log(&tx, LogKind::Error, "No game executable found in the selected game folder; set it in Setup.");
    }
    prepare_wine_prefix(&cfg, &tx);

    let args = prepare_shaders_args(&cfg);
    let mut cmd = if cfg!(target_os = "linux") {
        let mut c = Command::new(&cfg.linux.wine_binary);
        c.arg(&exe);
        c
    } else {
        let mut c = Command::new(&exe);
        apply_no_window(&mut c);
        c
    };
    cmd.current_dir(&cfg.install_dir).args(&args);
    apply_env(&mut cmd, &cfg, false);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

    push_log(&tx, LogKind::Setup, "Starting shader warm-up...");
    let started = Instant::now();
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return push_log(&tx, LogKind::Error, format!("Could not start shader warm-up: {e}")),
    };
    let out = child.stdout.take();
    let err = child.stderr.take();
    *running.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);

    let pipe = |r: Option<Box<dyn Read + Send>>, tx: Sender<LogEntry>| {
        std::thread::spawn(move || {
            if let Some(r) = r {
                let mut reader = BufReader::new(r);
                let mut buf = Vec::with_capacity(256);
                loop {
                    buf.clear();
                    match reader.read_until(b'\n', &mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            let line = strip_ansi(
                                String::from_utf8_lossy(&buf).trim_end_matches(['\r', '\n']),
                            );
                            if !line.is_empty() {
                                let kind = if line.starts_with("error:") || line.starts_with("Error:") {
                                    LogKind::Error
                                } else {
                                    LogKind::Setup
                                };
                                push_log(&tx, kind, line);
                            }
                        }
                    }
                }
            }
        })
    };
    let h1 = pipe(out.map(|o| Box::new(o) as Box<dyn Read + Send>), tx.clone());
    let h2 = pipe(err.map(|e| Box::new(e) as Box<dyn Read + Send>), tx.clone());

    let mut exit_ok = false;
    let mut exit_code: Option<i32> = None;
    loop {
        std::thread::sleep(std::time::Duration::from_millis(250));
        let mut slot = running.lock().unwrap_or_else(|e| e.into_inner());
        match slot.as_mut().map(Child::try_wait) {
            Some(Ok(None)) => {}
            Some(Ok(Some(st))) => {
                exit_ok = st.success();
                exit_code = st.code();
                *slot = None;
                break;
            }
            _ => {
                *slot = None;
                break;
            }
        }
    }
    let _ = h1.join();
    let _ = h2.join();
    let secs = started.elapsed().as_secs();
    if exit_ok {
        push_log(&tx, LogKind::Info, format!("Shader warm-up finished in {}m {}s.", secs / 60, secs % 60));
    } else if let Some(code) = exit_code {
        push_log(
            &tx,
            LogKind::Error,
            format!("Shader warm-up exited with code {code} after {}m {}s.", secs / 60, secs % 60),
        );
    } else {
        push_log(&tx, LogKind::Setup, format!("Shader warm-up stopped after {}m {}s.", secs / 60, secs % 60));
    }
}

/// Kelvaroq-style 1-click Repair: fixes nested bin layout, removes stale temp files,
/// verifies shader replacements, and reapplies the NVIDIA driver profile on Windows (never touches saves).
pub fn repair_install(cfg: AppConfig, tx: Sender<LogEntry>) {
    push_log(&tx, LogKind::Setup, "Running Infinite Repair (saves are never touched)...");
    if repair_nested_bin(&cfg.install_dir) {
        push_log(&tx, LogKind::Setup, "Repaired nested bin/bin/ layout.");
    }
    // Remove leftover temporary download files (`.part`, `.tmp_*`).
    let mut cleaned = 0usize;
    for dir in [cfg.install_dir.clone(), cfg.install_dir.join("bin"), crate::mods::mods_dir(&cfg.install_dir)] {
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let p = e.path();
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if (name.ends_with(".part") || name.starts_with(".tmp_")) && std::fs::remove_file(&p).is_ok() {
                    cleaned += 1;
                }
            }
        }
    }
    if cleaned > 0 {
        push_log(&tx, LogKind::Setup, format!("Cleaned {cleaned} stale temporary file(s)."));
    }
    if !cfg.larp_exe().exists() {
        push_log(&tx, LogKind::Error, "Runtime missing: bin/larp.exe not found. Reinstall from Setup.");
    } else if !cfg.shader_replace_present() {
        push_log(&tx, LogKind::Error, "Missing compiled shaders in bin/shader-replace/. Reinstall runtime from Setup.");
    } else {
        push_log(&tx, LogKind::Info, "Verified bin/larp.exe and compiled shader-replace/ directory.");
    }
    write_options(&cfg);
    if cfg!(target_os = "windows") && cfg.larp_exe().exists() {
        run_nvprofile(cfg, tx.clone());
    }
    push_log(&tx, LogKind::Info, "Repair check complete.");
}

/// Builds a direct-launch command suitable for Steam ("Add a Non-Steam Game") or desktop shortcuts.
pub fn shortcut_command(cfg: &AppConfig) -> String {
    let exe = std::env::current_exe()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| "infinite-launcher".to_string());
    let prof = match cfg.profile {
        Profile::X => "x",
        Profile::S => "s",
    };
    format!("\"{exe}\" --play --profile {prof} --exit-on-close")
}

/// Creates a desktop shortcut (.cmd on Windows, .desktop on Linux) for 1-click direct launch.
pub fn create_desktop_shortcut(cfg: &AppConfig) -> Result<PathBuf, String> {
    let user_dirs = directories::UserDirs::new().ok_or_else(|| "Could not locate user directories.".to_string())?;
    let desktop = user_dirs
        .desktop_dir()
        .ok_or_else(|| "Desktop folder not found.".to_string())?;
    let _ = std::fs::create_dir_all(desktop);
    let exe = std::env::current_exe().map_err(|e| format!("Current exe path failed: {e}"))?;
    let prof = match cfg.profile {
        Profile::X => "x",
        Profile::S => "s",
    };
    #[cfg(target_os = "windows")]
    {
        let dest = desktop.join("Play Infinite.cmd");
        let body = format!(
            "@echo off\r\nstart \"\" \"{}\" --play --profile {prof} --exit-on-close\r\n",
            exe.display()
        );
        std::fs::write(&dest, body).map_err(|e| format!("Write shortcut failed: {e}"))?;
        Ok(dest)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let dest = desktop.join("infinite-launcher-play.desktop");
        let body = format!(
            "[Desktop Entry]\nType=Application\nName=Play Infinite\nComment=Launch directly via Infinite Launcher\nExec=\"{}\" --play --profile {prof} --exit-on-close\nTerminal=false\nCategories=Game;\n",
            exe.display()
        );
        std::fs::write(&dest, body).map_err(|e| format!("Write shortcut failed: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755));
        }
        Ok(dest)
    }
}

/// Returns per-bucket cache sizes under the effective cache directory.
pub fn cache_buckets(cfg: &AppConfig) -> Vec<(&'static str, PathBuf, u64)> {
    let cache = cfg.effective_cache_dir();
    [
        ("Translated Shaders", "shaders"),
        ("Compiled Pipelines", "pipelines"),
        ("VKD3D-Proton Cache", "vkd3d_cache"),
        ("NVIDIA Shader Cache", "nv_cache"),
        ("NGX / DLSS Cache", "ngx"),
    ]
    .into_iter()
    .map(|(label, sub)| {
        let p = cache.join(sub);
        let bytes = dir_size_bytes(&p);
        (label, p, bytes)
    })
    .collect()
}

/// Port-Gellhorn goodie: removes superseded driver pipeline folders (`blobs-*`) when multiple
/// exist in `pipelines/` or `shaders/`, keeping only the newest one. Returns `(removed_dirs, bytes_freed)`.
pub fn prune_stale_caches(cfg: &AppConfig) -> Result<(usize, u64), String> {
    let cache = cfg.effective_cache_dir();
    let mut removed = 0usize;
    let mut freed = 0u64;
    for sub in ["pipelines", "shaders"] {
        let dir = cache.join(sub);
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        let mut blobs: Vec<(std::time::SystemTime, PathBuf)> = rd
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                let name = p.file_name()?.to_str()?;
                if p.is_dir() && name.starts_with("blobs-") {
                    let mtime = e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
                    Some((mtime, p))
                } else {
                    None
                }
            })
            .collect();
        if blobs.len() > 1 {
            blobs.sort_by(|a, b| b.0.cmp(&a.0));
            for (_, stale) in blobs.into_iter().skip(1) {
                let sz = dir_size_bytes(&stale);
                if std::fs::remove_dir_all(&stale).is_ok() {
                    removed += 1;
                    freed += sz;
                }
            }
        }
    }
    Ok((removed, freed))
}

fn dir_size_bytes(path: &Path) -> u64 {
    let mut total = 0;
    if let Ok(rd) = std::fs::read_dir(path) {
        for e in rd.flatten() {
            let Ok(meta) = e.metadata() else { continue };
            if meta.is_dir() {
                total += dir_size_bytes(&e.path());
            } else {
                total += meta.len();
            }
        }
    }
    total
}

/// Removes any leftover `.old` executable left behind by a previous Windows self-update.
pub fn cleanup_old_launcher_binary() {
    if let Ok(exe) = std::env::current_exe() {
        let mut old = exe.as_os_str().to_os_string();
        old.push(".old");
        let old_path = PathBuf::from(old);
        if old_path.exists() {
            let _ = std::fs::remove_file(&old_path);
        }
    }
}

/// Downloads and installs a newer launcher release in-place on Windows or Linux.
/// Returns the path of the updated executable ready to relaunch.
pub fn update_launcher(
    release: &ReleaseInfo,
    token: Option<&str>,
    tx: &Sender<LogEntry>,
) -> Result<PathBuf, String> {
    let current_exe = std::env::current_exe()
        .map_err(|e| format!("Cannot locate current launcher binary: {e}"))?;
    let exe_dir = current_exe
        .parent()
        .ok_or_else(|| "Launcher binary has no parent directory".to_string())?;

    if cfg!(target_os = "windows") {
        let asset = release
            .assets
            .iter()
            .find(|a| {
                let n = a.name.to_ascii_lowercase();
                n.ends_with(".exe") && n.contains("win")
            })
            .or_else(|| {
                release
                    .assets
                    .iter()
                    .find(|a| a.name.to_ascii_lowercase().ends_with(".exe"))
            })
            .ok_or_else(|| format!("Release {} has no Windows .exe asset", release.tag_name))?;

        let mut new_os = current_exe.as_os_str().to_os_string();
        new_os.push(".new");
        let new_path = PathBuf::from(new_os);

        let mut old_os = current_exe.as_os_str().to_os_string();
        old_os.push(".old");
        let old_path = PathBuf::from(old_os);

        push_log(
            tx,
            LogKind::Setup,
            format!("Downloading launcher {} ({})...", release.tag_name, asset.name),
        );
        let (url, octet) = if token.is_some() && !asset.url.is_empty() {
            (asset.url.as_str(), true)
        } else {
            (asset.browser_download_url.as_str(), false)
        };
        stream_download(url, &new_path, token, octet, asset.sha256(), true, tx)?;

        // Windows forbids overwriting a running .exe, but allows renaming it out of the way.
        if old_path.exists() {
            let _ = std::fs::remove_file(&old_path);
        }
        std::fs::rename(&current_exe, &old_path).map_err(|e| {
            let _ = std::fs::remove_file(&new_path);
            format!(
                "Cannot replace launcher in {} (folder may require admin rights): {e}",
                exe_dir.display()
            )
        })?;
        if let Err(e) = std::fs::rename(&new_path, &current_exe) {
            let _ = std::fs::rename(&old_path, &current_exe);
            let _ = std::fs::remove_file(&new_path);
            return Err(format!("Failed to finalize launcher update: {e}"));
        }
        push_log(
            tx,
            LogKind::Setup,
            format!("Launcher {} installed. Ready to restart.", release.tag_name),
        );
        Ok(current_exe)
    } else {
        let asset = release
            .assets
            .iter()
            .find(|a| {
                let n = a.name.to_ascii_lowercase();
                n.contains("linux") && (n.ends_with(".tar.gz") || n.ends_with(".tgz"))
            })
            .or_else(|| {
                release
                    .assets
                    .iter()
                    .find(|a| a.name.to_ascii_lowercase().ends_with(".tar.gz"))
            })
            .ok_or_else(|| format!("Release {} has no Linux .tar.gz asset", release.tag_name))?;

        let archive_path = exe_dir.join(".infinite-launcher-update.tar.gz");
        let stage_dir = exe_dir.join(".infinite-launcher-update-stage");
        let _ = std::fs::remove_dir_all(&stage_dir);
        std::fs::create_dir_all(&stage_dir).map_err(|e| {
            format!(
                "Cannot write to {} (folder may be read-only): {e}",
                exe_dir.display()
            )
        })?;

        push_log(
            tx,
            LogKind::Setup,
            format!("Downloading launcher {} ({})...", release.tag_name, asset.name),
        );
        let (url, octet) = if token.is_some() && !asset.url.is_empty() {
            (asset.url.as_str(), true)
        } else {
            (asset.browser_download_url.as_str(), false)
        };
        if let Err(e) = stream_download(url, &archive_path, token, octet, asset.sha256(), false, tx) {
            let _ = std::fs::remove_dir_all(&stage_dir);
            let _ = std::fs::remove_file(&archive_path);
            return Err(e);
        }

        let status = Command::new("tar")
            .arg("-xzf")
            .arg(&archive_path)
            .arg("-C")
            .arg(&stage_dir)
            .status()
            .map_err(|e| format!("Failed to run tar: {e}"))?;
        let _ = std::fs::remove_file(&archive_path);
        if !status.success() {
            let _ = std::fs::remove_dir_all(&stage_dir);
            return Err("Extracting launcher update archive failed".to_string());
        }

        let new_bin = find_extracted_launcher(&stage_dir).ok_or_else(|| {
            let _ = std::fs::remove_dir_all(&stage_dir);
            "Extracted archive did not contain infinite-launcher binary".to_string()
        })?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&new_bin, std::fs::Permissions::from_mode(0o755));
        }

        std::fs::rename(&new_bin, &current_exe).map_err(|e| {
            let _ = std::fs::remove_dir_all(&stage_dir);
            format!("Failed to replace launcher binary: {e}")
        })?;
        let _ = std::fs::remove_dir_all(&stage_dir);
        push_log(
            tx,
            LogKind::Setup,
            format!("Launcher {} installed. Ready to restart.", release.tag_name),
        );
        Ok(current_exe)
    }
}

fn find_extracted_launcher(dir: &Path) -> Option<PathBuf> {
    let direct = dir.join("infinite-launcher");
    if direct.is_file() {
        return Some(direct);
    }
    let rd = std::fs::read_dir(dir).ok()?;
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            if let Some(found) = find_extracted_launcher(&p) {
                return Some(found);
            }
        } else if p.file_name().and_then(|n| n.to_str()) == Some("infinite-launcher") {
            return Some(p);
        }
    }
    None
}

/// Spawns the updated launcher binary and exits the current process.
pub fn restart_launcher(exe: &Path) -> Result<(), String> {
    Command::new(exe)
        .spawn()
        .map_err(|e| format!("Failed to relaunch {}: {e}", exe.display()))?;
    std::process::exit(0);
}

pub fn clear_cache_bucket(path: &Path) -> Result<(), String> {
    if path.exists() {
        std::fs::remove_dir_all(path).map_err(|e| format!("Remove {}: {e}", path.display()))?;
        let _ = std::fs::create_dir_all(path);
    }
    Ok(())
}

/// Runs `larp.exe nvprofile` to ensure the NVIDIA 512 MiB shader heap driver profile is applied.
pub fn run_nvprofile(cfg: AppConfig, tx: Sender<LogEntry>) {
    let exe = cfg.larp_exe();
    if !exe.exists() {
        push_log(&tx, LogKind::Error, "Infinite runner is not installed yet.");
        return;
    }
    let mut cmd = if cfg!(target_os = "linux") {
        let mut c = Command::new(&cfg.linux.wine_binary);
        c.arg(&exe);
        c
    } else {
        let mut c = Command::new(&exe);
        apply_no_window(&mut c);
        c
    };
    cmd.arg("nvprofile");
    match cmd.output() {
        Ok(out) => {
            let stdout = strip_ansi(String::from_utf8_lossy(&out.stdout).trim());
            let stderr = strip_ansi(String::from_utf8_lossy(&out.stderr).trim());
            if !stdout.is_empty() {
                push_log(&tx, LogKind::Setup, stdout);
            }
            if !stderr.is_empty() {
                push_log(&tx, LogKind::Error, stderr);
            }
            if out.status.code() == Some(2) {
                push_log(&tx, LogKind::Error, "NVIDIA profile update requires Administrator privileges.");
            }
        }
        Err(e) => push_log(&tx, LogKind::Error, format!("Failed to run nvprofile: {e}")),
    }
}

/// Scrubs usernames, computer/host names, and local home paths from diagnostic text (Port-Gellhorn privacy scrubber).
fn scrub_text(raw: &str) -> String {
    let mut out = raw.to_string();
    for var in ["HOME", "USERPROFILE"] {
        if let Ok(val) = std::env::var(var)
            && val.len() >= 4
        {
            out = out.replace(&val, "<HOME>");
            out = out.replace(&val.replace('\\', "/"), "<HOME>");
        }
    }
    for (var, tag) in [
        ("USER", "<USER>"),
        ("USERNAME", "<USER>"),
        ("COMPUTERNAME", "<HOST>"),
        ("HOSTNAME", "<HOST>"),
    ] {
        if let Ok(val) = std::env::var(var)
            && val.len() >= 3
        {
            out = out.replace(&val, tag);
        }
    }
    out
}

/// Reads a log file capped to head 64 KiB + tail 512 KiB so multi-megabyte logs stay compact.
fn read_capped_log(path: &Path) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    const HEAD: u64 = 64 * 1024;
    const TAIL: u64 = 512 * 1024;
    if len <= HEAD + TAIL {
        let mut buf = Vec::with_capacity(len as usize);
        f.read_to_end(&mut buf).ok()?;
        return Some(String::from_utf8_lossy(&buf).into_owned());
    }
    let mut head = vec![0u8; HEAD as usize];
    let _ = f.read_exact(&mut head);
    let _ = f.seek(SeekFrom::End(-(TAIL as i64)));
    let mut tail = vec![0u8; TAIL as usize];
    let _ = f.read_exact(&mut tail);
    Some(format!(
        "{}\n\n... [truncated {} KiB] ...\n\n{}",
        String::from_utf8_lossy(&head),
        (len - HEAD - TAIL) / 1024,
        String::from_utf8_lossy(&tail)
    ))
}

/// Exports a deep-scrubbed diagnostic bundle `.zip` containing a structured `report.txt`,
/// capped & scrubbed rotating run logs, `crashes.log`, settings, and redacted launcher config.
pub fn export_diagnostic_bundle(
    cfg: &AppConfig,
    hw: &crate::system::HardwareInfo,
    last_crash: Option<&CrashReport>,
    dest: &Path,
) -> Result<usize, String> {
    use std::io::Write;
    let file = std::fs::File::create(dest).map_err(|e| format!("Create bundle: {e}"))?;
    let mut zip = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut count = 0usize;

    let mut add_text = |zip_name: &str, text: String| {
        let clean = scrub_text(&text);
        if zip.start_file(zip_name, opts).is_ok() && zip.write_all(clean.as_bytes()).is_ok() {
            count += 1;
        }
    };

    // Structured hardware + settings + crash summary (Port-Gellhorn report.txt)
    let mut summary = format!(
        "Infinite Launcher v{} Diagnostic Report\nGenerated: {}\nOS: {}\nCPU: {} ({} threads, AVX2={})\nGPU: {} ({} MiB VRAM, driver={}, laptop={})\nRAM: {} GB total ({} GB free, {} GB pagefile/swap)\nInstalled Runner: {}\nGame Version: {}\nProfile: {} | Res: {} | FPS Cap: {} | Upscaler: {} ({}) | FG: {} | Safe Mode: {}\n",
        env!("CARGO_PKG_VERSION"),
        Local::now().format("%Y-%m-%d %H:%M:%S"),
        std::env::consts::OS,
        hw.cpu_name,
        hw.cpu_threads,
        hw.avx2,
        hw.gpu_name,
        hw.vram_mb,
        if hw.gpu_driver.is_empty() { "unknown" } else { &hw.gpu_driver },
        hw.is_laptop_gpu,
        hw.ram_gb,
        hw.free_ram_gb,
        hw.pagefile_total_gb,
        cfg.installed_version().unwrap_or_else(|| "not installed".into()),
        cfg.game_version().unwrap_or_else(|| "unknown".into()),
        cfg.profile.label(),
        cfg.resolution,
        cfg.frame_rate,
        cfg.upscaler,
        cfg.upscaler_scale,
        cfg.frame_generation,
        cfg.safe_mode,
    );
    if let Some(c) = last_crash {
        summary.push_str(&format!(
            "Last Crash: {} (exit={:?})\nDetail: {}\n",
            c.headline, c.exit_code, c.detail
        ));
    }
    add_text("report.txt", summary);

    let logs_dir = cfg.install_dir.join("logs");
    if let Some(txt) = read_capped_log(&logs_dir.join("play.log")) {
        add_text("play.log", txt);
    }
    for entry in std::fs::read_dir(&logs_dir).into_iter().flatten().flatten() {
        let p = entry.path();
        if let Some(name) = p.file_name().and_then(|n| n.to_str())
            && name.starts_with("play-")
            && name.ends_with(".log")
            && let Some(txt) = read_capped_log(&p)
        {
            add_text(name, txt);
        }
    }
    for (zip_name, path) in [
        ("crashes.log", cfg.install_dir.join("data").join("crashes.log")),
        ("stalls.log", cfg.install_dir.join("data").join("stalls.log")),
        ("options.ini", cfg.install_dir.join("options.ini")),
        ("VERSION.txt", cfg.install_dir.join("VERSION")),
    ] {
        if let Some(txt) = read_capped_log(&path) {
            add_text(zip_name, txt);
        }
    }
    if let Some(tid) = crate::saves::discover_title_id(cfg) {
        let spath = cfg.install_dir.join("data").join(&tid).join("settings.ini");
        if let Some(txt) = read_capped_log(&spath) {
            add_text(&format!("{tid}-settings.ini"), txt);
        }
    }

    // Redacted launcher config (never leak github_token)
    let mut redacted = cfg.clone();
    if !redacted.github_token.is_empty() {
        redacted.github_token = "<REDACTED>".to_string();
    }
    if let Ok(json) = serde_json::to_string_pretty(&redacted) {
        add_text("launcher-config-redacted.json", json);
    }

    zip.finish().map_err(|e| format!("Finalize bundle: {e}"))?;
    Ok(count)
}

/// Downloads and installs the latest GE-Proton release (`GloriousEggroll/proton-ge-custom`)
/// into `<install_dir>/proton/` on Linux, then sends the resolved `files/bin/wine` path on `done_tx`.
pub fn download_ge_proton(
    cfg: AppConfig,
    tx: Sender<LogEntry>,
    busy: Arc<AtomicBool>,
    done_tx: Sender<String>,
) {
    if busy.swap(true, Ordering::AcqRel) {
        return;
    }
    struct Guard(Arc<AtomicBool>);
    impl Drop for Guard {
        fn drop(&mut self) {
            self.0.store(false, Ordering::Release);
        }
    }
    let _g = Guard(busy);

    push_log(&tx, LogKind::Setup, "Checking latest GE-Proton release (GloriousEggroll/proton-ge-custom)...");
    let tok = resolve_token(&cfg.github_token);
    let Some(rel) = latest_release("GloriousEggroll/proton-ge-custom", tok.as_deref()) else {
        push_log(&tx, LogKind::Error, "Could not fetch GE-Proton release info from GitHub.");
        return;
    };
    let Some(asset) = rel
        .assets
        .iter()
        .find(|a| a.name.ends_with(".tar.gz") && !a.name.ends_with(".sha512sum"))
    else {
        push_log(&tx, LogKind::Error, format!("No .tar.gz asset found in GE-Proton {}.", rel.tag_name));
        return;
    };

    let proton_root = cfg.install_dir.join("proton");
    if let Err(e) = std::fs::create_dir_all(&proton_root) {
        push_log(&tx, LogKind::Error, format!("Create proton dir: {e}"));
        return;
    }
    let tarball = proton_root.join(&asset.name);
    push_log(&tx, LogKind::Setup, format!("Downloading {} ({})...", asset.name, rel.tag_name));
    if let Err(e) = stream_download(&asset.browser_download_url, &tarball, tok.as_deref(), false, None, false, &tx) {
        push_log(&tx, LogKind::Error, format!("GE-Proton download failed: {e}"));
        let _ = std::fs::remove_file(&tarball);
        return;
    }

    push_log(&tx, LogKind::Setup, format!("Extracting {}...", asset.name));
    let status = Command::new("tar")
        .args(["-xzf"])
        .arg(&tarball)
        .arg("-C")
        .arg(&proton_root)
        .status();
    let _ = std::fs::remove_file(&tarball);
    match status {
        Ok(s) if s.success() => {}
        Ok(s) => {
            push_log(&tx, LogKind::Error, format!("tar extraction failed with exit code {s}."));
            return;
        }
        Err(e) => {
            push_log(&tx, LogKind::Error, format!("Could not run tar: {e}"));
            return;
        }
    }

    // Locate <proton_root>/<tag_or_dir>/files/bin/wine
    let direct = proton_root.join(&rel.tag_name).join("files/bin/wine");
    let wine_bin = if direct.exists() {
        Some(direct)
    } else {
        std::fs::read_dir(&proton_root)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path().join("files/bin/wine"))
            .find(|p| p.exists())
    };

    if let Some(bin) = wine_bin {
        let bin_str = bin.to_string_lossy().into_owned();
        let _ = std::fs::write(proton_root.join("VERSION"), &rel.tag_name);
        push_log(&tx, LogKind::Setup, format!("Installed GE-Proton {} -> {bin_str}", rel.tag_name));
        let _ = done_tx.send(bin_str);
    } else {
        push_log(&tx, LogKind::Error, "GE-Proton extracted, but files/bin/wine was not found.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn make_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let f = std::fs::File::create(path).unwrap();
        let mut zw = zip::ZipWriter::new(f);
        let opts = zip::write::SimpleFileOptions::default();
        for (name, data) in entries {
            zw.start_file(*name, opts).unwrap();
            zw.write_all(data).unwrap();
        }
        zw.finish().unwrap();
    }

    #[test]
    fn extract_strips_nested_bin_prefix() {
        let tmp = std::env::temp_dir().join(format!("inf-test-nested-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let zip_path = tmp.join("pkg.zip");
        make_zip(&zip_path, &[("bin/larp.exe", b"MZ"), ("bin/shader-replace/a.dxil", b"dx")]);

        let bin = tmp.join("bin");
        extract(&zip_path, &bin).unwrap();
        assert!(bin.join("larp.exe").exists());
        assert!(bin.join("shader-replace/a.dxil").exists());
        assert!(!bin.join("bin").exists());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn extract_keeps_flat_zip() {
        let tmp = std::env::temp_dir().join(format!("inf-test-flat-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let zip_path = tmp.join("pkg.zip");
        make_zip(&zip_path, &[("larp.exe", b"MZ"), ("shader-replace/a.dxil", b"dx")]);

        let bin = tmp.join("bin");
        extract(&zip_path, &bin).unwrap();
        assert!(bin.join("larp.exe").exists());
        assert!(bin.join("shader-replace/a.dxil").exists());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn repair_nested_bin_migrates_files() {
        let tmp = std::env::temp_dir().join(format!("inf-test-repair-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("bin/bin/shader-replace")).unwrap();
        std::fs::write(tmp.join("bin/bin/larp.exe"), b"MZ").unwrap();
        std::fs::write(tmp.join("bin/bin/shader-replace/x.dxil"), b"ok").unwrap();

        assert!(repair_nested_bin(&tmp));
        assert!(tmp.join("bin/larp.exe").exists());
        assert!(tmp.join("bin/shader-replace/x.dxil").exists());
        assert!(!tmp.join("bin/bin").exists());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn prepare_shaders_args_pass_game_dir_without_console_flag() {
        let tmp = std::env::temp_dir().join(format!("inf-test-prep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("game.exe"), b"MZ").unwrap();

        for profile in [Profile::X, Profile::S] {
            let cfg = AppConfig {
                game_dir: tmp.clone(),
                profile,
                ..Default::default()
            };
            let args = prepare_shaders_args(&cfg);
            assert_eq!(args.len(), 2, "unexpected args for {profile:?}: {args:?}");
            assert_eq!(args[0], "prepare-shaders");
            assert_eq!(args[1], to_wine_path(&tmp));
            assert!(!args.iter().any(|a| a == "--console" || a == "series-s"));
            assert!(!args[1].ends_with("game.exe"));
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn strip_ansi_removes_sgr_sequences() {
        let raw = "\x1b[2m2026-12-14T05:12:00.140345Z\x1b[0m \x1b[32m INFO\x1b[0m \x1b[2mlarp\x1b[0m\x1b[2m:\x1b[0m Infinite v1.0.0 build \x1b[3mbuild\x1b[0m\x1b[2m=\x1b[0m\"VODKA-BUILD-ID:dev;\"";
        assert_eq!(
            strip_ansi(raw),
            "2026-12-14T05:12:00.140345Z  INFO larp: Infinite v1.0.0 build build=\"VODKA-BUILD-ID:dev;\""
        );
    }

    #[test]
    fn atomic_write_retry_creates_and_replaces_without_leaving_temp() {
        let tmp = std::env::temp_dir().join(format!("inf-test-atomic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let target = tmp.join("settings.ini");
        atomic_write_retry(&target, b"first").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"first");
        atomic_write_retry(&target, b"second").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"second");
        let entries: Vec<_> = std::fs::read_dir(&tmp).unwrap().flatten().collect();
        assert_eq!(entries.len(), 1);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn dlss_folder_runtimes_have_distinct_version_files_and_latewarp_is_pinned() {
        let mut dlss_ver_files = std::collections::HashSet::new();
        for kind in UpscalerKind::ALL {
            if kind.folder() == "dlss" {
                assert!(
                    dlss_ver_files.insert(kind.version_file()),
                    "duplicate version file {} in dlss/",
                    kind.version_file()
                );
            }
        }
        assert_eq!(UpscalerKind::DlssLateWarp.files(), &["nvngx_latewarp.dll"]);
        assert_eq!(UpscalerKind::DlssLateWarp.pinned_tag(), "latewarp-310.7");
        assert!(!UpscalerKind::DlssLateWarp.tracks_latest_release());
    }

    #[test]
    fn legacy_config_deserializes_with_safe_v090_defaults() {
        let cfg: AppConfig = serde_json::from_str(r#"{"frame_rate":60,"upscaler":"dlss"}"#).unwrap();
        assert!(!cfg.frame_warp);
        assert_eq!(cfg.frame_warp_reach, "1.9");
        assert!(!cfg.rain_fix);
        assert_eq!(cfg.subrender_workers, 0);
        assert!(cfg.record_order);
        assert!(crate::config::NR_SCALES.contains(&"25%"));
    }
}
