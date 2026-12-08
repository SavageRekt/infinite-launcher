use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::theme::ThemeSettings;

pub const LAUNCHER_REPO: &str = "SavageRekt/infinite-launcher";
pub const RESOLUTIONS: [&str; 12] = [
    "default",
    "3840x2160",
    "2560x1440",
    "1920x1080",
    "3440x1440",
    "5120x1440",
    "5120x2160",
    "3840x2400",
    "2560x1600",
    "2880x1800",
    "1664x936",
    "1280x720",
];
pub const FRAME_RATES: [u32; 3] = [30, 40, 60];
pub const UPSCALERS: [&str; 4] = ["auto", "dlss", "fsr", "off"];
pub const UPSCALER_SCALES: [&str; 6] = [
    "default",
    "native",
    "quality",
    "balanced",
    "performance",
    "ultra_performance",
];
pub const FRAME_GEN_MODES: [&str; 4] = ["off", "2x", "3x", "4x"];
pub const REFLEX_MODES: [&str; 4] = ["default", "on", "boost", "off"];
pub const TEXTURE_DETAILS: [(&str, &str); 4] = [
    ("default", "Default (Full)"),
    ("0", "Full (0)"),
    ("1", "High (-1 mip)"),
    ("2", "Medium (-2 mips)"),
];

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
    pub upscaler: String,
    pub upscaler_scale: String,
    pub frame_generation: String,
    pub reflex: String,
    pub texture_detail: String,
    pub stream_budget: String,
    pub card_budget_mb: String,
    pub heap_ahead: bool,
    pub descriptor_stripes: u8,
    pub licenses: Licenses,
    pub intro: bool,
    pub mouse_keyboard: bool,
    pub auto_update: bool,
    pub custom_args: String,
    pub custom_env: String,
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
            upscaler: "auto".to_string(),
            upscaler_scale: "default".to_string(),
            frame_generation: "off".to_string(),
            reflex: "default".to_string(),
            texture_detail: "default".to_string(),
            stream_budget: "default".to_string(),
            card_budget_mb: "default".to_string(),
            heap_ahead: true,
            descriptor_stripes: 1,
            licenses: Licenses::All,
            intro: false,
            mouse_keyboard: true,
            auto_update: false,
            custom_args: String::new(),
            custom_env: String::new(),
            theme: ThemeSettings::default(),
            linux: LinuxConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PerfPreset {
    FourK60RtPerf,
    FourK60RtQuality,
    Qhd60Rt,
    LowVramSafe,
}

impl PerfPreset {
    pub const ALL: [Self; 4] = [
        Self::FourK60RtPerf,
        Self::FourK60RtQuality,
        Self::Qhd60Rt,
        Self::LowVramSafe,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::FourK60RtPerf => "4K 60fps RT (DLSS Perf + FG 2x)",
            Self::FourK60RtQuality => "4K 60fps Sharp (DLSS Quality + FG 2x)",
            Self::Qhd60Rt => "1440p 60fps RT (DLSS Quality)",
            Self::LowVramSafe => "Low-VRAM Safe Mode",
        }
    }
}

impl AppConfig {
    pub fn apply_preset(&mut self, preset: PerfPreset) {
        self.profile = Profile::X;
        self.frame_rate = 60;
        self.heap_ahead = true;
        self.descriptor_stripes = 1;
        match preset {
            PerfPreset::FourK60RtPerf => {
                self.resolution = "3840x2160".into();
                self.upscaler = "auto".into();
                self.upscaler_scale = "performance".into();
                self.frame_generation = "2x".into();
                self.reflex = "boost".into();
                self.texture_detail = "default".into();
                self.stream_budget = "default".into();
            }
            PerfPreset::FourK60RtQuality => {
                self.resolution = "3840x2160".into();
                self.upscaler = "auto".into();
                self.upscaler_scale = "quality".into();
                self.frame_generation = "2x".into();
                self.reflex = "boost".into();
                self.texture_detail = "default".into();
                self.stream_budget = "default".into();
            }
            PerfPreset::Qhd60Rt => {
                self.resolution = "2560x1440".into();
                self.upscaler = "auto".into();
                self.upscaler_scale = "quality".into();
                self.frame_generation = "off".into();
                self.reflex = "on".into();
                self.texture_detail = "default".into();
                self.stream_budget = "default".into();
            }
            PerfPreset::LowVramSafe => {
                self.resolution = "1920x1080".into();
                self.upscaler = "auto".into();
                self.upscaler_scale = "balanced".into();
                self.frame_generation = "off".into();
                self.reflex = "on".into();
                self.texture_detail = "1".into();
                self.stream_budget = "2000".into();
                self.heap_ahead = false;
            }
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
