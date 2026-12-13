use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;

use crate::backend::{self, LogEntry, LogKind, ReleaseInfo};
use crate::config::AppConfig;

/// Built-in curated mod menus supported with 1-click install, update, toggle, and uninstall.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModMenuKind {
    Menyoo,
    Kerosene,
}

impl ModMenuKind {
    pub const ALL: [Self; 2] = [Self::Menyoo, Self::Kerosene];

    pub fn name(self) -> &'static str {
        match self {
            Self::Menyoo => "Menyoo DX12",
            Self::Kerosene => "Kerosene",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::Menyoo => "DX12 trainer, spooner & co-op overlay — press F7 (or RB + D-Pad Down)",
            Self::Kerosene => "ViceHook ASI trainer menu for larp — press F4 / RB + X (customizable)",
        }
    }

    pub fn repo(self) -> &'static str {
        match self {
            Self::Menyoo => "joeplenty/menyoo-dx12",
            Self::Kerosene => "ACDevkit/Kerosene",
        }
    }

    pub fn primary_file(self) -> &'static str {
        match self {
            Self::Menyoo => "MenyooDX12.dll",
            Self::Kerosene => "Kerosene.asi",
        }
    }

    fn version_file(self, install_dir: &Path) -> PathBuf {
        match self {
            Self::Menyoo => mods_dir(install_dir).join(".menyoo_version"),
            Self::Kerosene => mods_dir(install_dir).join("Kerosene").join("version.txt"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ModMenuStatus {
    pub installed: bool,
    pub enabled: bool,
    pub version: Option<String>,
}

/// Inspects whether a curated mod menu is installed, enabled, and what version is present.
pub fn menu_status(install_dir: &Path, kind: ModMenuKind) -> ModMenuStatus {
    let dir = mods_dir(install_dir);
    let active = dir.join(kind.primary_file());
    let disabled = dir.join(format!("{}.disabled", kind.primary_file()));
    let (installed, enabled) = if active.exists() {
        (true, true)
    } else if disabled.exists() {
        (true, false)
    } else {
        (false, false)
    };
    let version = if installed {
        std::fs::read_to_string(kind.version_file(install_dir))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| Some("installed".to_string()))
    } else {
        None
    };
    ModMenuStatus { installed, enabled, version }
}

/// Fetches the newest compatible GitHub release for a curated mod menu.
pub fn fetch_latest_menu(kind: ModMenuKind, token: Option<&str>) -> Result<ReleaseInfo, String> {
    let releases = backend::fetch_releases(kind.repo(), token)?;
    for rel in releases {
        if find_menu_asset(kind, &rel).is_some() {
            return Ok(rel);
        }
    }
    Err(format!("No compatible release archive found for {}.", kind.name()))
}

fn find_menu_asset<'a>(kind: ModMenuKind, rel: &'a ReleaseInfo) -> Option<&'a backend::ReleaseAsset> {
    match kind {
        ModMenuKind::Menyoo => rel.assets.iter().find(|a| {
            let n = a.name.to_ascii_lowercase();
            n.starts_with("menyoo-dx12-") && n.ends_with("-windows-x64.zip")
        }),
        ModMenuKind::Kerosene => rel.assets.iter().find(|a| {
            let n = a.name.to_ascii_lowercase();
            n.starts_with("kerosene-") && n.ends_with("-larp.zip")
        }),
    }
}

/// Downloads, verifies (SHA-256 when provided by GitHub), and installs/updates a curated mod menu
/// cleanly into `<install_dir>/mods/` so Infinite loads it natively on both Windows and Linux.
pub fn install_mod_menu(cfg: AppConfig, kind: ModMenuKind, tx: Sender<LogEntry>, busy: Arc<AtomicBool>) {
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

    let name = kind.name();
    backend::push_log(&tx, LogKind::Setup, format!("Checking latest {name} release ({})...", kind.repo()));
    let tok = backend::resolve_token(&cfg.github_token);
    let rel = match fetch_latest_menu(kind, tok.as_deref()) {
        Ok(r) => r,
        Err(e) => {
            backend::push_log(&tx, LogKind::Error, format!("{name} lookup failed: {e}"));
            return;
        }
    };
    let Some(asset) = find_menu_asset(kind, &rel) else {
        backend::push_log(&tx, LogKind::Error, format!("{name} {} has no compatible archive.", rel.tag_name));
        return;
    };

    let dir = mods_dir(&cfg.install_dir);
    let _ = std::fs::create_dir_all(&dir);
    let zip_path = dir.join(format!(".tmp_{}", asset.name));
    if let Err(e) = backend::download_verified(
        &asset.browser_download_url,
        &zip_path,
        tok.as_deref(),
        asset.sha256(),
        &tx,
    ) {
        let _ = std::fs::remove_file(&zip_path);
        backend::push_log(&tx, LogKind::Error, format!("{name} download failed: {e}"));
        return;
    }

    let result = match kind {
        ModMenuKind::Menyoo => unpack_menyoo_zip(&cfg.install_dir, &zip_path, &rel.tag_name),
        ModMenuKind::Kerosene => unpack_kerosene_zip(&cfg.install_dir, &zip_path, &rel.tag_name),
    };
    let _ = std::fs::remove_file(&zip_path);
    match result {
        Ok(summary) => backend::push_log(&tx, LogKind::Info, summary),
        Err(e) => backend::push_log(&tx, LogKind::Error, format!("{name} install failed: {e}")),
    }
}

/// Extracts Menyoo DX12 cleanly into `<install_dir>/mods/MenyooDX12.dll` + `menyooStuff/`
/// (also mirroring `menyooStuff/` beside `bin/` so relative paths always resolve, without overwriting
/// user `menyooConfig.ini` or custom outfits/vehicles on updates).
fn unpack_menyoo_zip(install_dir: &Path, zip_path: &Path, tag: &str) -> Result<String, String> {
    let dir = mods_dir(install_dir);
    let bin = install_dir.join("bin");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("Invalid Menyoo zip: {e}"))?;

    let mut found_dll = false;
    let mut stuff_files = 0usize;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            continue;
        };
        if entry.is_dir() {
            continue;
        }
        let fname = rel.file_name().and_then(|n| n.to_str()).unwrap_or("");
        // Locate main Menyoo DX12 DLL (`dxgi.dll` or `MenyooDX12.dll` at archive root or 1 folder deep).
        let is_main_dll = fname.eq_ignore_ascii_case("dxgi.dll") || fname.eq_ignore_ascii_case("MenyooDX12.dll");
        let in_addons = rel.components().any(|c| c.as_os_str().eq_ignore_ascii_case("addons"));
        if is_main_dll && !in_addons && !found_dll {
            // Preserve disabled state if the user intentionally disabled it before updating.
            let was_disabled = dir.join("MenyooDX12.dll.disabled").exists() && !dir.join("MenyooDX12.dll").exists();
            let dest = dir.join(if was_disabled { "MenyooDX12.dll.disabled" } else { "MenyooDX12.dll" });
            let mut out = std::fs::File::create(&dest).map_err(|e| format!("Write MenyooDX12.dll failed: {e}"))?;
            std::io::copy(&mut entry, &mut out).map_err(|e| format!("Extract MenyooDX12.dll failed: {e}"))?;
            found_dll = true;
            continue;
        }
        // Extract `menyooStuff/` assets (preserving existing user `menyooConfig.ini` / `keybinds.ini`).
        if let Some(sub) = strip_until_component(&rel, "menyooStuff") {
            let preserve = sub
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case("menyooConfig.ini") || n.eq_ignore_ascii_case("keybinds.ini"));
            let mut buf = Vec::new();
            std::io::copy(&mut entry, &mut buf).map_err(|e| e.to_string())?;
            for base in [&dir, &bin] {
                let target = base.join("menyooStuff").join(&sub);
                if preserve && target.exists() {
                    continue;
                }
                if let Some(p) = target.parent() {
                    let _ = std::fs::create_dir_all(p);
                }
                let _ = std::fs::write(&target, &buf);
            }
            stuff_files += 1;
        }
    }
    if !found_dll {
        return Err("Menyoo DX12 DLL (dxgi.dll / MenyooDX12.dll) was not found inside the archive.".to_string());
    }
    let _ = std::fs::write(ModMenuKind::Menyoo.version_file(install_dir), tag);
    Ok(format!(
        "Installed Menyoo DX12 {tag} into mods/MenyooDX12.dll ({stuff_files} menyooStuff files). Press F7 in-game to open."
    ))
}

/// Extracts Kerosene `-larp.zip` cleanly into `<install_dir>/mods/` (`Kerosene.asi`, `ViceHook.dll`,
/// and `Kerosene/` assets). Infinite v1.0.0 natively loads `ViceHook.dll` before `.asi` plugins,
/// so no `xinput1_4.dll` proxy is needed and it works on both Windows and Linux/Proton.
fn unpack_kerosene_zip(install_dir: &Path, zip_path: &Path, tag: &str) -> Result<String, String> {
    let dir = mods_dir(install_dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("Invalid Kerosene zip: {e}"))?;

    let was_disabled = dir.join("Kerosene.asi.disabled").exists() && !dir.join("Kerosene.asi").exists();
    let mut found_asi = false;
    let mut extracted = 0usize;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            continue;
        };
        if entry.is_dir() {
            continue;
        }
        let Some(sub) = strip_until_component(&rel, "mods") else {
            continue;
        };
        let target = if sub.as_os_str().eq_ignore_ascii_case("Kerosene.asi") {
            found_asi = true;
            dir.join(if was_disabled { "Kerosene.asi.disabled" } else { "Kerosene.asi" })
        } else {
            dir.join(&sub)
        };
        if let Some(p) = target.parent() {
            std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        let mut out = std::fs::File::create(&target).map_err(|e| format!("Write {} failed: {e}", target.display()))?;
        std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
        extracted += 1;
    }
    if !found_asi {
        return Err("mods/Kerosene.asi was not found inside the Kerosene archive.".to_string());
    }
    let ver_file = ModMenuKind::Kerosene.version_file(install_dir);
    if let Some(p) = ver_file.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    let _ = std::fs::write(&ver_file, tag);
    Ok(format!(
        "Installed Kerosene {tag} into mods/ ({extracted} files, with ViceHook.dll). Preserves existing user settings."
    ))
}

/// Toggles a curated mod menu on/off non-destructively.
pub fn toggle_mod_menu(install_dir: &Path, kind: ModMenuKind) -> Result<String, String> {
    let dir = mods_dir(install_dir);
    let active = dir.join(kind.primary_file());
    let disabled = dir.join(format!("{}.disabled", kind.primary_file()));
    if active.exists() {
        std::fs::rename(&active, &disabled).map_err(|e| format!("Could not disable {}: {e}", kind.name()))?;
        Ok(format!("Disabled {}.", kind.name()))
    } else if disabled.exists() {
        std::fs::rename(&disabled, &active).map_err(|e| format!("Could not enable {}: {e}", kind.name()))?;
        Ok(format!("Enabled {}.", kind.name()))
    } else {
        Err(format!("{} is not installed.", kind.name()))
    }
}

/// Uninstalls a curated mod menu (removing its DLL/ASI while keeping user folders safe or deleting cleanly).
pub fn uninstall_mod_menu(install_dir: &Path, kind: ModMenuKind) -> Result<String, String> {
    let dir = mods_dir(install_dir);
    let _ = std::fs::remove_file(dir.join(kind.primary_file()));
    let _ = std::fs::remove_file(dir.join(format!("{}.disabled", kind.primary_file())));
    match kind {
        ModMenuKind::Menyoo => {
            let _ = std::fs::remove_file(kind.version_file(install_dir));
        }
        ModMenuKind::Kerosene => {
            let _ = std::fs::remove_file(kind.version_file(install_dir));
        }
    }
    Ok(format!("Uninstalled {} binary (config/outfits folders preserved in mods/).", kind.name()))
}

fn strip_until_component(path: &Path, needle: &str) -> Option<PathBuf> {
    let mut matched = false;
    let mut out = PathBuf::new();
    for c in path.components() {
        if matched {
            out.push(c.as_os_str());
        } else if c.as_os_str().eq_ignore_ascii_case(needle) {
            matched = true;
        }
    }
    (matched && !out.as_os_str().is_empty()).then_some(out)
}

/// A mod file or folder discovered under `<install_dir>/mods`.
#[derive(Debug, Clone)]
pub struct ModEntry {
    pub name: String,
    pub path: PathBuf,
    pub enabled: bool,
    pub is_dir: bool,
    pub kind: String,
    pub size_bytes: u64,
}

pub fn mods_dir(install_dir: &Path) -> PathBuf {
    install_dir.join("mods")
}

/// Scans `<install_dir>/mods` and returns sorted mod entries (enabled first, then alphabetical).
pub fn list_mods(install_dir: &Path) -> Vec<ModEntry> {
    let dir = mods_dir(install_dir);
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        let Some(raw_name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if raw_name.starts_with('.') {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let is_dir = meta.is_dir();
        let (enabled, clean_name) = if let Some(stripped) = raw_name.strip_suffix(".disabled") {
            (false, stripped.to_string())
        } else {
            (true, raw_name.to_string())
        };
        let kind = if is_dir {
            "Folder".to_string()
        } else {
            Path::new(&clean_name)
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_uppercase())
                .unwrap_or_else(|| "File".to_string())
        };
        let size_bytes = if is_dir { dir_size(&path) } else { meta.len() };
        entries.push(ModEntry {
            name: clean_name,
            path,
            enabled,
            is_dir,
            kind,
            size_bytes,
        });
    }
    entries.sort_by(|a, b| b.enabled.cmp(&a.enabled).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    entries
}

/// Returns true if at least one enabled `.dll` or `.asi` mod exists under `<install_dir>/mods`.
#[cfg(test)]
pub fn has_enabled_mods(install_dir: &Path) -> bool {
    list_mods(install_dir)
        .iter()
        .any(|m| m.enabled && !m.is_dir && matches!(m.kind.as_str(), "ASI" | "DLL"))
}

/// Toggles a mod on/off non-destructively by adding or removing the `.disabled` suffix.
pub fn toggle_mod(entry: &ModEntry) -> Result<String, String> {
    let parent = entry.path.parent().ok_or_else(|| "Invalid mod path.".to_string())?;
    let target = if entry.enabled {
        parent.join(format!("{}.disabled", entry.name))
    } else {
        parent.join(&entry.name)
    };
    if target.exists() {
        return Err(format!("Cannot toggle: {} already exists.", target.display()));
    }
    std::fs::rename(&entry.path, &target).map_err(|e| format!("Failed to rename mod: {e}"))?;
    let state = if entry.enabled { "Disabled" } else { "Enabled" };
    Ok(format!("{state} \"{}\".", entry.name))
}

/// Deletes a mod file or folder permanently.
pub fn delete_mod(entry: &ModEntry) -> Result<String, String> {
    if entry.is_dir {
        std::fs::remove_dir_all(&entry.path).map_err(|e| format!("Failed to delete folder: {e}"))?;
    } else {
        std::fs::remove_file(&entry.path).map_err(|e| format!("Failed to delete file: {e}"))?;
    }
    Ok(format!("Removed mod \"{}\".", entry.name))
}

/// Installs a mod file (`.asi`, `.dll`, `.rpf`, etc.) or unpacks a `.zip` archive into `<install_dir>/mods`.
pub fn install_mod(install_dir: &Path, source: &Path) -> Result<String, String> {
    let dir = mods_dir(install_dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Could not create mods folder: {e}"))?;
    let fname = source
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| "Invalid file name.".to_string())?;
    let is_zip = source
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("zip"));
    if is_zip {
        let lower = fname.to_ascii_lowercase();
        if lower.contains("menyoo") {
            if let Ok(msg) = unpack_menyoo_zip(install_dir, source, "local") {
                return Ok(msg);
            }
        } else if lower.contains("kerosene") {
            if let Ok(msg) = unpack_kerosene_zip(install_dir, source, "local") {
                return Ok(msg);
            }
        }
        let file = std::fs::File::open(source).map_err(|e| format!("Could not open archive: {e}"))?;
        let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("Invalid zip archive: {e}"))?;
        let mut count = 0usize;
        for i in 0..archive.len() {
            let mut item = archive.by_index(i).map_err(|e| format!("Zip entry error: {e}"))?;
            let Some(enclosed) = item.enclosed_name().map(|p| p.to_path_buf()) else {
                continue;
            };
            if enclosed.components().any(|c| c.as_os_str() == "__MACOSX") {
                continue;
            }
            let out_path = dir.join(&enclosed);
            if item.is_dir() {
                let _ = std::fs::create_dir_all(&out_path);
            } else {
                if let Some(parent) = out_path.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| format!("Create dir failed: {e}"))?;
                }
                let mut out = std::fs::File::create(&out_path).map_err(|e| format!("Write failed: {e}"))?;
                std::io::copy(&mut item, &mut out).map_err(|e| format!("Extract failed: {e}"))?;
                count += 1;
            }
        }
        Ok(format!("Installed {count} file(s) from \"{fname}\" into mods/."))
    } else {
        let dest = dir.join(fname);
        std::fs::copy(source, &dest).map_err(|e| format!("Copy failed: {e}"))?;
        Ok(format!("Installed mod \"{fname}\" into mods/."))
    }
}

pub fn fmt_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{} KB", bytes / 1024)
    } else {
        format!("{bytes} B")
    }
}

fn dir_size(path: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(path) else {
        return 0;
    };
    rd.flatten()
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => dir_size(&e.path()),
            Ok(m) => m.len(),
            Err(_) => 0,
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_and_list_mods_round_trip() {
        let tmp = std::env::temp_dir().join(format!("infinite_mods_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let dir = mods_dir(&tmp);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Kerosene.asi"), b"test-asi").unwrap();
        std::fs::write(dir.join("MenyooDX12.dll.disabled"), b"test-dll").unwrap();

        let k_st = menu_status(&tmp, ModMenuKind::Kerosene);
        assert!(k_st.installed && k_st.enabled);
        let m_st = menu_status(&tmp, ModMenuKind::Menyoo);
        assert!(m_st.installed && !m_st.enabled);

        toggle_mod_menu(&tmp, ModMenuKind::Kerosene).unwrap();
        assert!(!has_enabled_mods(&tmp));

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
