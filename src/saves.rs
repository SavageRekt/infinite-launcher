use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use chrono::Local;
use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;

use crate::config::AppConfig;

#[derive(Debug, Clone)]
pub struct LiveContainer {
    pub name: String,
    pub display_name: String,
    pub blob_count: usize,
    pub size_bytes: u64,
    pub version: u32,
}

#[derive(Debug, Clone)]
pub struct LiveSaveSummary {
    pub title_id: String,
    pub saves_dir: PathBuf,
    pub containers: Vec<LiveContainer>,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveBackup {
    pub id: String,
    pub name: String,
    pub notes: String,
    pub title_id: String,
    pub created_at: String,
    pub size_bytes: u64,
    pub container_count: usize,
    pub includes_settings: bool,
    #[serde(skip)]
    pub zip_path: PathBuf,
}

pub fn backups_dir(cfg: &AppConfig) -> PathBuf {
    cfg.install_dir.join("save-backups")
}

/// Discovers the 8-hex-digit Title ID from `<install_dir>/data/` or `<game_dir>/MicrosoftGame.config`.
pub fn discover_title_id(cfg: &AppConfig) -> Option<String> {
    // 1. Check MicrosoftGame.config in game_dir
    if !cfg.game_dir.as_os_str().is_empty() {
        let mgc = cfg.game_dir.join("MicrosoftGame.config");
        if let Ok(text) = fs::read_to_string(&mgc)
            && let Some(id) = parse_title_id_from_xml(&text)
        {
            return Some(id);
        }
    }
    // 2. Scan <install_dir>/data/ for 8-hex-char directory containing saves/
    let data_dir = cfg.install_dir.join("data");
    if let Ok(rd) = fs::read_dir(&data_dir) {
        let mut fallback: Option<String> = None;
        for entry in rd.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if is_title_id(name) {
                if path.join("saves").is_dir() {
                    return Some(name.to_uppercase());
                }
                if fallback.is_none() {
                    fallback = Some(name.to_uppercase());
                }
            }
        }
        if fallback.is_some() {
            return fallback;
        }
    }
    None
}

fn is_title_id(s: &str) -> bool {
    s.len() == 8 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn parse_title_id_from_xml(xml: &str) -> Option<String> {
    let start_tag = "<TitleId>";
    let end_tag = "</TitleId>";
    let start = xml.find(start_tag)? + start_tag.len();
    let end = xml[start..].find(end_tag)?;
    let raw = xml[start..start + end].trim();
    let hex = raw.strip_prefix("0x").or_else(|| raw.strip_prefix("0X")).unwrap_or(raw);
    let val = u32::from_str_radix(hex, 16).ok()?;
    Some(format!("{val:08X}"))
}

/// Parses an XGameSave `v<N>/manifest` file (length-prefixed u32 LE UTF-8 strings).
pub fn parse_manifest(bytes: &[u8]) -> Option<(String, String, usize)> {
    let mut pos = 0usize;
    let mut strings = Vec::new();
    while pos + 4 <= bytes.len() {
        let len = u32::from_le_bytes(bytes[pos..pos + 4].try_into().ok()?) as usize;
        pos += 4;
        if pos + len > bytes.len() {
            return None;
        }
        let s = String::from_utf8_lossy(&bytes[pos..pos + len]).into_owned();
        pos += len;
        strings.push(s);
    }
    let name = strings.first()?.clone();
    let display_name = strings.get(1).cloned().unwrap_or_default();
    let blob_count = strings.len().saturating_sub(2);
    Some((name, display_name, blob_count))
}

fn dir_size(path: &Path) -> u64 {
    let mut total = 0;
    if let Ok(rd) = fs::read_dir(path) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                total += dir_size(&p);
            } else if let Ok(m) = entry.metadata() {
                total += m.len();
            }
        }
    }
    total
}

/// Inspects live XGameSave containers under `<install_dir>/data/<title_id>/saves/`.
pub fn inspect_live_saves(cfg: &AppConfig) -> Option<LiveSaveSummary> {
    let title_id = discover_title_id(cfg)?;
    let saves_dir = cfg.install_dir.join("data").join(&title_id).join("saves");
    let mut containers = Vec::new();
    let mut total_bytes = 0u64;

    if saves_dir.is_dir() {
        total_bytes = dir_size(&saves_dir);
        // Walk saves/<xuid>/<scid>/<container_dir>/
        for xuid_entry in fs::read_dir(&saves_dir).into_iter().flatten().flatten() {
            if !xuid_entry.path().is_dir() {
                continue;
            }
            for scid_entry in fs::read_dir(xuid_entry.path()).into_iter().flatten().flatten() {
                if !scid_entry.path().is_dir() {
                    continue;
                }
                for cont_entry in fs::read_dir(scid_entry.path()).into_iter().flatten().flatten() {
                    let cont_path = cont_entry.path();
                    if !cont_path.is_dir() {
                        continue;
                    }
                    // Pick highest committed v<N> folder (ignore *.new)
                    let best_v = fs::read_dir(&cont_path)
                        .into_iter()
                        .flatten()
                        .flatten()
                        .filter_map(|e| {
                            let fname = e.file_name().to_string_lossy().into_owned();
                            let num = fname.strip_prefix('v')?.parse::<u32>().ok()?;
                            let p = e.path();
                            if p.is_dir() && p.join("manifest").is_file() {
                                Some((num, p))
                            } else {
                                None
                            }
                        })
                        .max_by_key(|(n, _)| *n);

                    if let Some((version, vdir)) = best_v
                        && let Ok(raw) = fs::read(vdir.join("manifest"))
                        && let Some((name, display_name, blob_count)) = parse_manifest(&raw)
                    {
                        containers.push(LiveContainer {
                            name,
                            display_name,
                            blob_count,
                            size_bytes: dir_size(&vdir),
                            version,
                        });
                    }
                }
            }
        }
    }
    containers.sort_by(|a, b| a.name.cmp(&b.name));
    Some(LiveSaveSummary { title_id, saves_dir, containers, total_bytes })
}

pub fn list_backups(cfg: &AppConfig) -> Vec<SaveBackup> {
    let dir = backups_dir(cfg);
    let Ok(rd) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path();
        if p.extension().is_some_and(|e| e == "json")
            && let Ok(raw) = fs::read_to_string(&p)
            && let Ok(mut meta) = serde_json::from_str::<SaveBackup>(&raw)
        {
            let zip_path = dir.join(format!("{}.zip", meta.id));
            if zip_path.exists() {
                meta.zip_path = zip_path;
                out.push(meta);
            }
        }
    }
    out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    out
}

fn add_dir_to_zip<W: Write + std::io::Seek>(
    zip: &mut zip::ZipWriter<W>,
    src_dir: &Path,
    prefix: &str,
    opts: SimpleFileOptions,
) -> Result<(), String> {
    if !src_dir.is_dir() {
        return Ok(());
    }
    for entry in fs::read_dir(src_dir).map_err(|e| format!("Read {}: {e}", src_dir.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let rel = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
        if path.is_dir() {
            add_dir_to_zip(zip, &path, &rel, opts)?;
        } else {
            zip.start_file(&rel, opts).map_err(|e| e.to_string())?;
            let bytes = fs::read(&path).map_err(|e| format!("Read {}: {e}", path.display()))?;
            zip.write_all(&bytes).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn sanitize_slug(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect();
    let trimmed = s.trim_matches('-');
    if trimmed.is_empty() { "snapshot".to_string() } else { trimmed.chars().take(32).collect() }
}

/// Creates a named save snapshot zip + metadata JSON in `<install_dir>/save-backups/`.
pub fn create_backup(
    cfg: &AppConfig,
    name: &str,
    notes: &str,
    include_settings: bool,
) -> Result<SaveBackup, String> {
    let summary = inspect_live_saves(cfg).ok_or("No Title ID detected yet. Launch the game once or set the game folder.")?;
    let title_dir = cfg.install_dir.join("data").join(&summary.title_id);
    if !summary.saves_dir.is_dir() {
        return Err(format!("No saves folder found at {}", summary.saves_dir.display()));
    }

    let bdir = backups_dir(cfg);
    fs::create_dir_all(&bdir).map_err(|e| format!("Create save-backups dir: {e}"))?;

    let stamp = Local::now().format("%Y%m%d-%H%M%S").to_string();
    let created_at = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    let clean_name = if name.trim().is_empty() { format!("Snapshot {stamp}") } else { name.trim().to_string() };
    let id = format!("{stamp}-{}", sanitize_slug(&clean_name));
    let zip_path = bdir.join(format!("{id}.zip"));

    let file = fs::File::create(&zip_path).map_err(|e| format!("Create backup zip: {e}"))?;
    let mut zip = zip::ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    add_dir_to_zip(&mut zip, &summary.saves_dir, "saves", opts)?;
    if include_settings {
        add_dir_to_zip(&mut zip, &title_dir.join("storage"), "storage", opts)?;
        let settings_ini = title_dir.join("settings.ini");
        if settings_ini.is_file() {
            zip.start_file("settings.ini", opts).map_err(|e| e.to_string())?;
            let bytes = fs::read(&settings_ini).map_err(|e| e.to_string())?;
            zip.write_all(&bytes).map_err(|e| e.to_string())?;
        }
    }
    zip.finish().map_err(|e| format!("Finalize backup zip: {e}"))?;

    let size_bytes = fs::metadata(&zip_path).map_or(0, |m| m.len());
    let meta = SaveBackup {
        id: id.clone(),
        name: clean_name,
        notes: notes.trim().to_string(),
        title_id: summary.title_id,
        created_at,
        size_bytes,
        container_count: summary.containers.len(),
        includes_settings: include_settings,
        zip_path,
    };
    let meta_path = bdir.join(format!("{id}.meta.json"));
    let json = serde_json::to_string_pretty(&meta).map_err(|e| e.to_string())?;
    fs::write(&meta_path, json).map_err(|e| format!("Write backup metadata: {e}"))?;
    Ok(meta)
}

/// Restores a save backup zip into `<install_dir>/data/<title_id>/`.
/// Automatically snapshots current live saves first as a safety backup.
pub fn restore_backup(cfg: &AppConfig, backup: &SaveBackup) -> Result<String, String> {
    let title_dir = cfg.install_dir.join("data").join(&backup.title_id);
    let saves_dir = title_dir.join("saves");

    // Safety auto-backup before overwriting live saves
    let mut note = String::new();
    if saves_dir.is_dir() && dir_size(&saves_dir) > 0 {
        if let Ok(safety) = create_backup(cfg, "Auto pre-restore safety", &format!("Before restoring '{}'", backup.name), backup.includes_settings) {
            note = format!(" (auto-saved current state as '{}')", safety.id);
        }
    }

    let file = fs::File::open(&backup.zip_path).map_err(|e| format!("Open backup zip: {e}"))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("Invalid backup zip: {e}"))?;

    // Extract into a staging directory first so a bad zip never wipes live saves
    let staging = title_dir.join(".restore-staging");
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging).map_err(|e| format!("Create staging dir: {e}"))?;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = entry.enclosed_name().map(PathBuf::from) else {
            continue;
        };
        let out_path = staging.join(&rel);
        if entry.is_dir() {
            fs::create_dir_all(&out_path).map_err(|e| e.to_string())?;
        } else {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf).map_err(|e| e.to_string())?;
            fs::write(&out_path, buf).map_err(|e| e.to_string())?;
        }
    }

    // Swap staged saves/ into live saves/
    let staged_saves = staging.join("saves");
    if staged_saves.is_dir() {
        if saves_dir.exists() {
            fs::remove_dir_all(&saves_dir).map_err(|e| format!("Clear old saves: {e}"))?;
        }
        fs::rename(&staged_saves, &saves_dir).map_err(|e| format!("Move restored saves: {e}"))?;
    }
    let staged_storage = staging.join("storage");
    if staged_storage.is_dir() {
        let storage_dir = title_dir.join("storage");
        if storage_dir.exists() {
            let _ = fs::remove_dir_all(&storage_dir);
        }
        let _ = fs::rename(&staged_storage, &storage_dir);
    }
    let staged_ini = staging.join("settings.ini");
    if staged_ini.is_file() {
        let _ = fs::copy(&staged_ini, title_dir.join("settings.ini"));
    }
    let _ = fs::remove_dir_all(&staging);

    Ok(format!("Restored '{}'{}", backup.name, note))
}

pub fn delete_backup(cfg: &AppConfig, backup: &SaveBackup) -> Result<(), String> {
    let _ = fs::remove_file(&backup.zip_path);
    let _ = fs::remove_file(backups_dir(cfg).join(format!("{}.meta.json", backup.id)));
    Ok(())
}

pub fn export_backup(backup: &SaveBackup, dest: &Path) -> Result<(), String> {
    fs::copy(&backup.zip_path, dest).map_err(|e| format!("Export backup: {e}"))?;
    Ok(())
}

/// Imports an external `.zip` save archive into `<install_dir>/save-backups/`.
pub fn import_zip_backup(cfg: &AppConfig, src_zip: &Path, label: &str) -> Result<SaveBackup, String> {
    let title_id = discover_title_id(cfg).unwrap_or_else(|| "00000000".to_string());
    // Validate it's a real zip
    let f = fs::File::open(src_zip).map_err(|e| format!("Open zip: {e}"))?;
    let archive = zip::ZipArchive::new(f).map_err(|e| format!("Invalid zip archive: {e}"))?;
    let has_saves = (0..archive.len()).any(|i| {
        archive
            .name_for_index(i)
            .is_some_and(|n| n.starts_with("saves/") || n.contains("/saves/"))
    });
    if !has_saves {
        return Err("Zip does not contain a 'saves/' folder".to_string());
    }
    let bdir = backups_dir(cfg);
    fs::create_dir_all(&bdir).map_err(|e| format!("Create save-backups dir: {e}"))?;
    let stamp = Local::now().format("%Y%m%d-%H%M%S").to_string();
    let created_at = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    let clean_name = if label.trim().is_empty() {
        src_zip.file_stem().and_then(|s| s.to_str()).unwrap_or("Imported Save").to_string()
    } else {
        label.trim().to_string()
    };
    let id = format!("{stamp}-{}", sanitize_slug(&clean_name));
    let zip_path = bdir.join(format!("{id}.zip"));
    fs::copy(src_zip, &zip_path).map_err(|e| format!("Copy zip: {e}"))?;
    let size_bytes = fs::metadata(&zip_path).map_or(0, |m| m.len());
    let meta = SaveBackup {
        id: id.clone(),
        name: clean_name,
        notes: format!("Imported from {}", src_zip.display()),
        title_id,
        created_at,
        size_bytes,
        container_count: 0,
        includes_settings: false,
        zip_path,
    };
    let meta_path = bdir.join(format!("{id}.meta.json"));
    let json = serde_json::to_string_pretty(&meta).map_err(|e| e.to_string())?;
    fs::write(&meta_path, json).map_err(|e| e.to_string())?;
    Ok(meta)
}

/// Detects a standalone `larp\data\<title_id>\saves` folder (outside Infinite Launcher)
/// so users migrating from standalone runs can import their saves in one click.
pub fn detect_standalone_saves(cfg: &AppConfig) -> Option<(String, PathBuf)> {
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("larp").join("data"))
    } else {
        std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
            .map(|p| p.join("larp").join("data"))
    }?;
    if !base.is_dir() {
        return None;
    }
    if let Some(tid) = discover_title_id(cfg) {
        let candidate = base.join(&tid).join("saves");
        if candidate.is_dir() && dir_size(&candidate) > 0 {
            return Some((tid, candidate));
        }
    }
    for entry in fs::read_dir(&base).into_iter().flatten().flatten() {
        let p = entry.path();
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if is_title_id(name) && p.join("saves").is_dir() && dir_size(&p.join("saves")) > 0 {
            return Some((name.to_uppercase(), p.join("saves")));
        }
    }
    None
}

pub fn import_standalone_saves(cfg: &AppConfig, title_id: &str, src_saves: &Path) -> Result<SaveBackup, String> {
    let bdir = backups_dir(cfg);
    fs::create_dir_all(&bdir).map_err(|e| format!("Create save-backups dir: {e}"))?;
    let stamp = Local::now().format("%Y%m%d-%H%M%S").to_string();
    let created_at = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    let id = format!("{stamp}-standalone-import");
    let zip_path = bdir.join(format!("{id}.zip"));

    let file = fs::File::create(&zip_path).map_err(|e| format!("Create backup zip: {e}"))?;
    let mut zip = zip::ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    add_dir_to_zip(&mut zip, src_saves, "saves", opts)?;
    zip.finish().map_err(|e| format!("Finalize zip: {e}"))?;

    let size_bytes = fs::metadata(&zip_path).map_or(0, |m| m.len());
    let meta = SaveBackup {
        id: id.clone(),
        name: "Imported Standalone Saves".to_string(),
        notes: format!("From {}", src_saves.display()),
        title_id: title_id.to_string(),
        created_at,
        size_bytes,
        container_count: 0,
        includes_settings: false,
        zip_path,
    };
    let meta_path = bdir.join(format!("{id}.meta.json"));
    fs::write(&meta_path, serde_json::to_string_pretty(&meta).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    Ok(meta)
}

#[derive(Debug, Clone, Copy)]
pub struct PrebuiltSave {
    pub label: &'static str,
    pub category: &'static str,
    pub filename: &'static str,
}

/// Curated prebuilt test & story saves (community collection via isaac-btw/AmericasLauncher).
pub const PREBUILT_SAVES: &[PrebuiltSave] = &[
    PrebuiltSave { label: "Chapter 1 — Jason's House", category: "Chapter 1", filename: "Chapter 1 - Jason House.zip" },
    PrebuiltSave { label: "Chapter 1 — Missions 1–19", category: "Chapter 1", filename: "Chapter 1 - Missions 1-19.zip" },
    PrebuiltSave { label: "Chapter 2 — Both Characters Unlocked", category: "Chapter 2", filename: "Chapter 2 - Can control both characters.zip" },
    PrebuiltSave { label: "Chapter 2 — Missions 1–10", category: "Chapter 2", filename: "Chapter 2 - Missions 1-10.zip" },
    PrebuiltSave { label: "Chapter 3 — Start", category: "Chapter 3", filename: "Chapter 3 - Start.zip" },
    PrebuiltSave { label: "Chapter 3 — Missions 1–5", category: "Chapter 3", filename: "Chapter 3 - Missions 1-5.zip" },
    PrebuiltSave { label: "20% Story Progress", category: "Story %", filename: "%20 Story.zip" },
    PrebuiltSave { label: "50% Story Progress", category: "Story %", filename: "%50 Story.zip" },
    PrebuiltSave { label: "70% Story Progress", category: "Story %", filename: "%70 Story.zip" },
    PrebuiltSave { label: "100% Story Complete", category: "Story %", filename: "%100 Story.zip" },
    PrebuiltSave { label: "Modded Starter — Maxed Everything", category: "Sandbox / Test", filename: "Modded Starter - Maxed Everything!!!!.zip" },
];

pub fn prebuilt_cache_dir(cfg: &AppConfig) -> PathBuf {
    cfg.install_dir.join("prebuilt-saves")
}

fn url_encode_filename(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 16);
    for b in name.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Downloads (or uses cached) prebuilt save `.zip`, automatically backs up the user's current
/// live saves into `save-backups/`, and installs the prebuilt save cleanly.
pub fn install_prebuilt_save(cfg: &AppConfig, save: &PrebuiltSave) -> Result<(String, Option<PathBuf>), String> {
    let title_id = discover_title_id(cfg)
        .ok_or("No Title ID detected yet. Set your Game folder in Setup or launch the game once.")?;
    let title_dir = cfg.install_dir.join("data").join(&title_id);
    let saves_dir = title_dir.join("saves");

    // 1. Always create an automatic safety backup of current live saves before overwriting!
    let mut backup_zip: Option<PathBuf> = None;
    if saves_dir.is_dir() && dir_size(&saves_dir) > 0 {
        let safety = create_backup(
            cfg,
            &format!("Auto backup before {}", save.label),
            "Automatic safety backup before loading a prebuilt save",
            false,
        )?;
        backup_zip = Some(safety.zip_path);
    }

    // 2. Download into <install_dir>/prebuilt-saves/ if not already cached
    let cache_dir = prebuilt_cache_dir(cfg);
    fs::create_dir_all(&cache_dir).map_err(|e| format!("Create prebuilt-saves dir: {e}"))?;
    let zip_path = cache_dir.join(save.filename);
    if !zip_path.is_file() || fs::metadata(&zip_path).map_or(0, |m| m.len()) == 0 {
        let encoded = url_encode_filename(save.filename);
        let url = format!("https://raw.githubusercontent.com/isaac-btw/AmericasLauncher/main/saves/{encoded}");
        let resp = ureq::get(&url)
            .set("User-Agent", "InfiniteLauncher/0.4")
            .call()
            .map_err(|e| format!("Download '{}': {e}", save.label))?;
        let mut bytes = Vec::new();
        resp.into_reader()
            .read_to_end(&mut bytes)
            .map_err(|e| format!("Read download: {e}"))?;
        if bytes.len() < 64 {
            return Err("Downloaded save archive was unexpectedly empty.".to_string());
        }
        fs::write(&zip_path, &bytes).map_err(|e| format!("Save cached zip: {e}"))?;
    }

    // 3. Extract safely via staging directory
    let file = fs::File::open(&zip_path).map_err(|e| format!("Open save zip: {e}"))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("Invalid save zip: {e}"))?;
    let staging = title_dir.join(".prebuilt-staging");
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging).map_err(|e| format!("Create staging dir: {e}"))?;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = entry.enclosed_name().map(PathBuf::from) else {
            continue;
        };
        let out_path = staging.join(&rel);
        if entry.is_dir() {
            fs::create_dir_all(&out_path).map_err(|e| e.to_string())?;
        } else {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf).map_err(|e| e.to_string())?;
            fs::write(&out_path, buf).map_err(|e| e.to_string())?;
        }
    }

    // Support both `saves/...` and root-level `0009000000000001/...` zip layouts
    let src_saves = if staging.join("saves").is_dir() {
        staging.join("saves")
    } else {
        staging.clone()
    };

    fs::create_dir_all(&title_dir).map_err(|e| e.to_string())?;
    if saves_dir.exists() {
        fs::remove_dir_all(&saves_dir).map_err(|e| format!("Clear live saves: {e}"))?;
    }
    fs::rename(&src_saves, &saves_dir).map_err(|e| format!("Install prebuilt save: {e}"))?;
    let _ = fs::remove_dir_all(&staging);

    let msg = match &backup_zip {
        Some(p) => format!(
            "Loaded '{}'. Your previous save was auto-backed up to {}",
            save.label,
            p.file_name().and_then(|n| n.to_str()).unwrap_or("save-backups")
        ),
        None => format!("Loaded '{}' into Title {title_id}.", save.label),
    };
    Ok((msg, backup_zip))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_prebuilt_filenames() {
        assert_eq!(url_encode_filename("%100 Story.zip"), "%25100%20Story.zip");
        assert_eq!(
            url_encode_filename("Modded Starter - Maxed Everything!!!!.zip"),
            "Modded%20Starter%20-%20Maxed%20Everything%21%21%21%21.zip"
        );
    }

    #[test]
    fn parses_xgs_manifest() {
        let mut buf = Vec::new();
        for s in ["slot0", "AutoSave 1", "blob_a", "blob_b"] {
            buf.extend_from_slice(&(s.len() as u32).to_le_bytes());
            buf.extend_from_slice(s.as_bytes());
        }
        let (name, display, count) = parse_manifest(&buf).unwrap();
        assert_eq!(name, "slot0");
        assert_eq!(display, "AutoSave 1");
        assert_eq!(count, 2);
    }

    #[test]
    fn parses_title_id_xml() {
        let xml = r#"<Game><TitleId>4156091D</TitleId></Game>"#;
        assert_eq!(parse_title_id_from_xml(xml).as_deref(), Some("4156091D"));
    }
}
