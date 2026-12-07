use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::theme::ThemeSettings;

pub const LAUNCHER_REPO: &str = "SavageRekt/infinite-launcher";
pub const RESOLUTIONS: [&str; 6] = ["default", "3840x2160", "2560x1440", "1920x1080", "1664x936", "1280x720"];
pub const FRAME_RATES: [u32; 3] = [30, 40, 60];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Profile {
    X,
    S,
}

impl Profile {
    pub fn label(self) -> &'static str {
        match self {
            Self::X => "Profile X",
            Self::S => "Profile S",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Licenses {
    None,
    All,
    Ultimate,
    Vcp,
}

impl Licenses {
    pub const ALL: [Self; 4] = [Self::All, Self::Ultimate, Self::Vcp, Self::None];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All add-ons",
            Self::Ultimate => "Pack 1",
            Self::Vcp => "Pack 2",
            Self::None => "None",
        }
    }

    pub fn ini(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Ultimate => "ultimate",
            Self::Vcp => "vcp",
            Self::None => "none",
        }
    }

    /// Store ids the game asks about.
    pub fn owned_ids(self) -> Vec<&'static str> {
        let ultimate = "9PN4LLBR8RCH";
        let vcp = "9PLVSSH8849X";
        match self {
            Self::All => vec![ultimate, vcp],
            Self::Ultimate => vec![ultimate],
            Self::Vcp => vec![vcp],
            Self::None => vec![],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LinuxConfig {
    pub wine_binary: String,
    pub wine_prefix: PathBuf,
    pub vkd3d_config: String,
    pub disable_reflex: bool,
}

impl Default for LinuxConfig {
    fn default() -> Self {
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
        let proton = PathBuf::from(&home).join(".local/share/Steam/steamapps/common/Proton - Experimental/files/bin/wine");
        let wine_binary = if proton.exists() { proton.to_string_lossy().into_owned() } else { "wine".to_string() };
        Self {
            wine_binary,
            wine_prefix: default_data_dir().join("winepfx"),
            vkd3d_config: "dxr,dxr11".to_string(),
            disable_reflex: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub game_dir: PathBuf,
    pub install_dir: PathBuf,
    pub release_repo: String,
    pub github_token: String,
    pub profile: Profile,
    pub frame_rate: u32,
    pub resolution: String,
    pub stream_budget: String,
    pub descriptor_stripes: u8,
    pub licenses: Licenses,
    pub intro: bool,
    pub mouse_keyboard: bool,
    pub auto_update: bool,
    pub theme: ThemeSettings,
    pub linux: LinuxConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            game_dir: PathBuf::new(),
            install_dir: default_data_dir().join("infinite"),
            release_repo: "SavageRekt/infinite".to_string(),
            github_token: String::new(),
            profile: Profile::X,
            frame_rate: 60,
            resolution: "default".to_string(),
            stream_budget: "default".to_string(),
            descriptor_stripes: 0,
            licenses: Licenses::All,
            intro: false,
            mouse_keyboard: true,
            auto_update: false,
            theme: ThemeSettings::default(),
            linux: LinuxConfig::default(),
        }
    }
}

pub fn default_config_path() -> PathBuf {
    directories::ProjectDirs::from("com", "SavageRekt", "InfiniteLauncher")
        .map_or_else(|| PathBuf::from("infinite-launcher.json"), |p| p.config_dir().join("config.json"))
}

pub fn default_data_dir() -> PathBuf {
    directories::ProjectDirs::from("com", "SavageRekt", "InfiniteLauncher")
        .map_or_else(|| PathBuf::from("infinite-launcher-data"), |p| p.data_local_dir().to_path_buf())
}

impl AppConfig {
    pub fn load() -> Self {
        std::fs::read_to_string(default_config_path())
            .ok()
            .and_then(|raw| serde_json::from_str::<Self>(&raw).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let path = default_config_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, json);
        }
    }

    pub fn game_exe(&self) -> PathBuf {
        if self.game_dir.as_os_str().is_empty() {
            return PathBuf::new();
        }
        if let Ok(rd) = std::fs::read_dir(&self.game_dir) {
            let best = rd
                .flatten()
                .filter_map(|e| {
                    let p = e.path();
                    let name = p.file_name()?.to_str()?;
                    if p.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
                        && !name.eq_ignore_ascii_case("larp.exe")
                    {
                        let len = e.metadata().map_or(0, |m| m.len());
                        Some((len, p))
                    } else {
                        None
                    }
                })
                .max_by_key(|(len, _)| *len);
            if let Some((_, p)) = best {
                return p;
            }
        }
        PathBuf::new()
    }

    pub fn game_found(&self) -> bool {
        let exe = self.game_exe();
        !exe.as_os_str().is_empty() && exe.exists()
    }

    pub fn larp_exe(&self) -> PathBuf {
        self.install_dir.join("bin").join("larp.exe")
    }

    pub fn installed(&self) -> bool {
        self.larp_exe().exists()
    }

    pub fn installed_version(&self) -> Option<String> {
        std::fs::read_to_string(self.install_dir.join("VERSION")).ok().map(|s| s.trim().to_string())
    }
}
