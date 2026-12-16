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
pub const UPSCALERS: [&str; 5] = ["auto", "dlss", "fsr", "xess", "off"];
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
pub const DEFER_LIST_MODES: [(&str, &str); 3] = [
    ("on", "On (Parallel — Recommended)"),
    ("auto", "Auto (Adaptive)"),
    ("off", "Off (Single-thread)"),
];
pub const AUTO_ON_OFF: [(&str, &str); 3] = [
    ("off", "Off (Recommended)"),
    ("auto", "Auto (Safe Off)"),
    ("on", "Force On (Experimental)"),
];
pub const NR_SCALES: [&str; 4] = ["100%", "75%", "50%", "25%"];
pub const FRAME_WARP_REACHES: [&str; 6] = ["1.0", "1.5", "1.9", "2.5", "3.0", "4.0"];
pub const SUBRENDER_WORKERS: [(u8, &str); 5] = [
    (0, "Auto (CPU-aware)"),
    (5, "5 (Stock)"),
    (6, "6 threads"),
    (7, "7 threads"),
    (8, "8 threads"),
];
pub const ANISOTROPY_VALUES: [(&str, &str); 4] = [
    ("default", "Default (Game)"),
    ("4", "4x Floor"),
    ("8", "8x Floor"),
    ("16", "16x Floor"),
];
pub const RT_HOLD_MODES: [(&str, &str); 4] = [
    ("auto", "Auto (60 on AMD, 0 on NV)"),
    ("0", "Off (0 frames)"),
    ("60", "60 frames"),
    ("300", "300 frames (AMD Safe)"),
];
pub const FP_FOV_VALUES: [&str; 10] = [
    "default", "70", "75", "80", "85", "90", "95", "100", "105", "110",
];
pub const TEXTURE_DETAILS: [(&str, &str); 4] = [
    ("default", "Default (Full)"),
    ("0", "Full (0)"),
    ("1", "High (-1 mip)"),
    ("2", "Medium (-2 mips)"),
];
pub const DLSS_PRESETS: [(&str, &str); 5] = [
    ("default", "Auto (K/M)"),
    ("K", "Preset K (Transformer)"),
    ("M", "Preset M (Perf Transformer)"),
    ("J", "Preset J"),
    ("E", "Preset E (CNN)"),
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
    pub loop_shape: String,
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
            loop_shape: "auto".to_string(),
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
    pub dlss_preset: String,
    pub dlss_reactive: bool,
    pub dlss_rr: bool,
    pub dlss_nr: bool,
    pub dlss_nr_scale: String,
    pub frame_warp: bool,
    pub frame_warp_reach: String,
    pub rain_fix: bool,
    pub subrender_workers: u8,
    pub hdr: bool,
    pub first_person_fov: String,
    pub frame_generation: String,
    pub reflex: String,
    pub texture_detail: String,
    pub anisotropy: String,
    pub stream_budget: String,
    pub card_budget_mb: String,
    pub heap_ahead: bool,
    pub descriptor_stripes: u8,
    pub defer_lists: String,
    pub async_compute: bool,
    pub submit_ahead: String,
    pub hybrid_mem: String,
    pub async_alloc_reset: bool,
    pub driver_bg_low: bool,
    pub adaptive_mip_limits: bool,
    pub scoped_barriers: bool,
    pub batch_detile: bool,
    pub residency_priority: bool,
    pub record_order: bool,
    pub hair_tile_shadows: bool,
    pub rt_hold_frames: String,
    pub safe_mode: u8,
    pub cache_dir: PathBuf,
    pub auto_backup_saves: bool,
    pub minimize_on_play: bool,
    pub mods_enabled: bool,
    pub licenses: Licenses,
    pub intro: bool,
    pub mouse_keyboard: bool,
    pub auto_update: bool,
    pub auto_update_launcher: bool,
    pub custom_args: String,
    pub custom_env: String,
    pub custom_presets: Vec<CustomPreset>,
    pub theme: ThemeSettings,
    pub linux: LinuxConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomPreset {
    pub name: String,
    pub profile: Profile,
    pub frame_rate: u32,
    pub resolution: String,
    pub upscaler: String,
    pub upscaler_scale: String,
    pub dlss_preset: String,
    pub dlss_reactive: bool,
    pub frame_generation: String,
    pub reflex: String,
    pub texture_detail: String,
    pub stream_budget: String,
    pub card_budget_mb: String,
    pub heap_ahead: bool,
    pub descriptor_stripes: u8,
}

impl Default for CustomPreset {
    fn default() -> Self {
        Self {
            name: "My Preset".to_string(),
            profile: Profile::X,
            frame_rate: 60,
            resolution: "default".to_string(),
            upscaler: "auto".to_string(),
            upscaler_scale: "default".to_string(),
            dlss_preset: "default".to_string(),
            dlss_reactive: false,
            frame_generation: "off".to_string(),
            reflex: "default".to_string(),
            texture_detail: "default".to_string(),
            stream_budget: "default".to_string(),
            card_budget_mb: "default".to_string(),
            heap_ahead: true,
            descriptor_stripes: 1,
        }
    }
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
            dlss_preset: "default".to_string(),
            dlss_reactive: false,
            dlss_rr: false,
            dlss_nr: false,
            dlss_nr_scale: "100%".to_string(),
            frame_warp: false,
            frame_warp_reach: "1.9".to_string(),
            rain_fix: false,
            subrender_workers: 0,
            hdr: false,
            first_person_fov: "default".to_string(),
            frame_generation: "off".to_string(),
            reflex: "default".to_string(),
            texture_detail: "default".to_string(),
            anisotropy: "default".to_string(),
            stream_budget: "default".to_string(),
            card_budget_mb: "default".to_string(),
            heap_ahead: true,
            descriptor_stripes: 1,
            defer_lists: "on".to_string(),
            async_compute: true,
            submit_ahead: "off".to_string(),
            hybrid_mem: "off".to_string(),
            async_alloc_reset: false,
            driver_bg_low: false,
            adaptive_mip_limits: false,
            scoped_barriers: false,
            batch_detile: false,
            residency_priority: true,
            record_order: true,
            hair_tile_shadows: true,
            rt_hold_frames: "auto".to_string(),
            safe_mode: 0,
            cache_dir: PathBuf::new(),
            auto_backup_saves: true,
            minimize_on_play: true,
            mods_enabled: true,
            licenses: Licenses::All,
            intro: false,
            mouse_keyboard: true,
            auto_update: false,
            auto_update_launcher: false,
            custom_args: String::new(),
            custom_env: String::new(),
            custom_presets: Vec::new(),
            theme: ThemeSettings::default(),
            linux: LinuxConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PerfPreset {
    Native4k60,
    FourKQuality,
    FourKPerformance,
    Ultrawide1440,
    QhdBalanced,
    FhdHighFps,
    LowVramSafe,
}

impl PerfPreset {
    pub const ALL: [Self; 7] = [
        Self::Native4k60,
        Self::FourKQuality,
        Self::FourKPerformance,
        Self::Ultrawide1440,
        Self::QhdBalanced,
        Self::FhdHighFps,
        Self::LowVramSafe,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Native4k60 => "Native 4K 60fps (No DLSS / FG)",
            Self::FourKQuality => "4K Quality",
            Self::FourKPerformance => "4K Performance",
            Self::Ultrawide1440 => "Ultrawide 1440p",
            Self::QhdBalanced => "1440p Balanced",
            Self::FhdHighFps => "1080p High FPS",
            Self::LowVramSafe => "Low VRAM Safe",
        }
    }
}

impl AppConfig {
    pub fn apply_preset(&mut self, preset: PerfPreset) {
        self.profile = Profile::X;
        self.frame_rate = 60;
        self.heap_ahead = true;
        self.descriptor_stripes = 1;
        self.defer_lists = "on".into();
        self.async_compute = true;
        self.submit_ahead = "off".into();
        self.hybrid_mem = "off".into();
        self.async_alloc_reset = false;
        self.driver_bg_low = false;
        self.residency_priority = true;
        self.record_order = true;
        self.hair_tile_shadows = true;
        self.card_budget_mb = "default".into();
        match preset {
            PerfPreset::Native4k60 => {
                self.resolution = "3840x2160".into();
                self.upscaler = "off".into();
                self.upscaler_scale = "native".into();
                self.frame_generation = "off".into();
                self.reflex = "boost".into();
                self.texture_detail = "default".into();
                self.stream_budget = "default".into();
            }
            PerfPreset::FourKQuality => {
                self.resolution = "3840x2160".into();
                self.upscaler = "auto".into();
                self.upscaler_scale = "quality".into();
                self.frame_generation = "2x".into();
                self.reflex = "boost".into();
                self.texture_detail = "default".into();
                self.stream_budget = "default".into();
            }
            PerfPreset::FourKPerformance => {
                self.resolution = "3840x2160".into();
                self.upscaler = "auto".into();
                self.upscaler_scale = "performance".into();
                self.frame_generation = "2x".into();
                self.reflex = "boost".into();
                self.texture_detail = "default".into();
                self.stream_budget = "default".into();
            }
            PerfPreset::Ultrawide1440 => {
                self.resolution = "3440x1440".into();
                self.upscaler = "auto".into();
                self.upscaler_scale = "quality".into();
                self.frame_generation = "2x".into();
                self.reflex = "boost".into();
                self.texture_detail = "default".into();
                self.stream_budget = "default".into();
            }
            PerfPreset::QhdBalanced => {
                self.resolution = "2560x1440".into();
                self.upscaler = "auto".into();
                self.upscaler_scale = "quality".into();
                self.frame_generation = "off".into();
                self.reflex = "on".into();
                self.texture_detail = "default".into();
                self.stream_budget = "default".into();
            }
            PerfPreset::FhdHighFps => {
                self.resolution = "1920x1080".into();
                self.upscaler = "auto".into();
                self.upscaler_scale = "native".into();
                self.frame_generation = "off".into();
                self.reflex = "boost".into();
                self.texture_detail = "default".into();
                self.stream_budget = "default".into();
            }
            PerfPreset::LowVramSafe => {
                self.profile = Profile::S;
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

    pub fn snapshot_custom_preset(&self, name: String) -> CustomPreset {
        CustomPreset {
            name,
            profile: self.profile,
            frame_rate: self.frame_rate,
            resolution: self.resolution.clone(),
            upscaler: self.upscaler.clone(),
            upscaler_scale: self.upscaler_scale.clone(),
            dlss_preset: self.dlss_preset.clone(),
            dlss_reactive: self.dlss_reactive,
            frame_generation: self.frame_generation.clone(),
            reflex: self.reflex.clone(),
            texture_detail: self.texture_detail.clone(),
            stream_budget: self.stream_budget.clone(),
            card_budget_mb: self.card_budget_mb.clone(),
            heap_ahead: self.heap_ahead,
            descriptor_stripes: self.descriptor_stripes,
        }
    }

    pub fn save_custom_preset(&mut self, name: String) {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return;
        }
        let snap = self.snapshot_custom_preset(trimmed.to_string());
        if let Some(existing) = self.custom_presets.iter_mut().find(|p| p.name.eq_ignore_ascii_case(trimmed)) {
            *existing = snap;
        } else {
            self.custom_presets.push(snap);
        }
    }

    pub fn apply_custom_preset(&mut self, preset: &CustomPreset) {
        self.profile = preset.profile;
        self.frame_rate = preset.frame_rate;
        self.resolution = preset.resolution.clone();
        self.upscaler = preset.upscaler.clone();
        self.upscaler_scale = preset.upscaler_scale.clone();
        self.dlss_preset = preset.dlss_preset.clone();
        self.dlss_reactive = preset.dlss_reactive;
        self.frame_generation = preset.frame_generation.clone();
        self.reflex = preset.reflex.clone();
        self.texture_detail = preset.texture_detail.clone();
        self.stream_budget = preset.stream_budget.clone();
        self.card_budget_mb = preset.card_budget_mb.clone();
        self.heap_ahead = preset.heap_ahead;
        self.descriptor_stripes = preset.descriptor_stripes;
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
            let _ = crate::backend::atomic_write_retry(&path, json.as_bytes());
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

    pub fn shader_replace_present(&self) -> bool {
        let dir = self.install_dir.join("bin").join("shader-replace");
        std::fs::read_dir(dir)
            .ok()
            .is_some_and(|mut rd| rd.any(|e| e.ok().is_some_and(|f| f.path().extension().is_some_and(|x| x == "dxil"))))
    }

    pub fn installed_version(&self) -> Option<String> {
        std::fs::read_to_string(self.install_dir.join("VERSION")).ok().map(|s| s.trim().to_string())
    }

    /// Active shader/pipeline cache directory (custom override if set, else `<install_dir>/cache`).
    pub fn effective_cache_dir(&self) -> PathBuf {
        if !self.cache_dir.as_os_str().is_empty() {
            self.cache_dir.clone()
        } else {
            self.install_dir.join("cache")
        }
    }

    /// Reads `<Identity ... Version="...">` from `MicrosoftGame.Config` in `game_dir` (Port-Gellhorn check).
    pub fn game_version(&self) -> Option<String> {
        if self.game_dir.as_os_str().is_empty() {
            return None;
        }
        let raw = std::fs::read_to_string(self.game_dir.join("MicrosoftGame.Config")).ok()?;
        let id_pos = raw.find("<Identity")?;
        let slice = &raw[id_pos..];
        let end = slice.find('>')?;
        let tag = &slice[..end];
        let vpos = tag.find("Version=\"")?;
        let rest = &tag[vpos + 9..];
        let vend = rest.find('"')?;
        Some(rest[..vend].to_string())
    }
}
