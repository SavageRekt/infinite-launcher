use egui::{Color32, ColorImage, CornerRadius, Margin, Mesh, Pos2, Rect, Shape, Stroke, TextureHandle, TextureOptions, Visuals};
use serde::{Deserialize, Serialize};

pub const WP_ROOFTOP: &[u8] = include_bytes!("../assets/wallpapers/rooftop.jpg");
pub const WP_LOCK_AND_LOAD: &[u8] = include_bytes!("../assets/wallpapers/lock_and_load.jpg");
pub const WP_ROBBERY: &[u8] = include_bytes!("../assets/wallpapers/robbery.jpg");
pub const WP_REAL_DIMEZ: &[u8] = include_bytes!("../assets/wallpapers/real_dimez.jpg");
pub const WP_KEY_ART_1: &[u8] = include_bytes!("../assets/wallpapers/key_art_1.jpg");
pub const WP_KEY_ART_2: &[u8] = include_bytes!("../assets/wallpapers/key_art_2.jpg");
pub const WP_VICE_BEACH: &[u8] = include_bytes!("../assets/wallpapers/vice_beach.jpg");
pub const WP_MOTEL: &[u8] = include_bytes!("../assets/wallpapers/motel.jpg");
pub const WP_BOOBIE_IKE: &[u8] = include_bytes!("../assets/wallpapers/boobie_ike.jpg");
pub const WP_DREQUAN_PRIEST: &[u8] = include_bytes!("../assets/wallpapers/drequan_priest.jpg");
pub const WP_VICE_CITY: &[u8] = include_bytes!("../assets/wallpapers/vice_city.jpg");
pub const WP_VICE_NIGHTS: &[u8] = include_bytes!("../assets/wallpapers/vice_nights.jpg");
pub const WP_LEONIDA_KEYS: &[u8] = include_bytes!("../assets/wallpapers/leonida_keys.jpg");
pub const WP_PORT_GELLHORN: &[u8] = include_bytes!("../assets/wallpapers/port_gellhorn.jpg");
pub const WP_NEON_CABARET: &[u8] = include_bytes!("../assets/wallpapers/neon_cabaret.jpg");
pub const WP_MOUNT_KALAGA: &[u8] = include_bytes!("../assets/wallpapers/mount_kalaga.jpg");
pub const WP_AMBROSIA: &[u8] = include_bytes!("../assets/wallpapers/ambrosia.jpg");
pub const WP_GRASSRIVERS: &[u8] = include_bytes!("../assets/wallpapers/grassrivers.jpg");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AccentPreset {
    ViceSunset,
    OceanDrive,
    GoldenCoast,
    FlamingoNeon,
    MidnightPalm,
    CoralHorizon,
    Synthwave84,
    TokyoRain,
    SunsetDusk,
    SolarOrchid,
    CyberPlum,
    Emerald,
    Oceanic,
    Crimson,
    Amethyst,
    AmberGold,
    NordFrost,
    Aurora,
    CyberLime,
    RoseGold,
    Oled,
    Graphite,
}

impl AccentPreset {
    pub const ALL: [Self; 22] = [
        Self::ViceSunset,
        Self::OceanDrive,
        Self::GoldenCoast,
        Self::FlamingoNeon,
        Self::MidnightPalm,
        Self::CoralHorizon,
        Self::Synthwave84,
        Self::TokyoRain,
        Self::SunsetDusk,
        Self::SolarOrchid,
        Self::CyberPlum,
        Self::Emerald,
        Self::Oceanic,
        Self::Crimson,
        Self::Amethyst,
        Self::AmberGold,
        Self::NordFrost,
        Self::Aurora,
        Self::CyberLime,
        Self::RoseGold,
        Self::Oled,
        Self::Graphite,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::ViceSunset => "Vice Sunset",
            Self::OceanDrive => "Ocean Drive",
            Self::GoldenCoast => "Golden Coast",
            Self::FlamingoNeon => "Flamingo Neon",
            Self::MidnightPalm => "Midnight Palm",
            Self::CoralHorizon => "Coral Horizon",
            Self::Synthwave84 => "Synthwave '84",
            Self::TokyoRain => "Tokyo Rain",
            Self::SunsetDusk => "Sunset Dusk",
            Self::SolarOrchid => "Solar Orchid",
            Self::CyberPlum => "Cyber Plum",
            Self::Emerald => "Emerald",
            Self::Oceanic => "Oceanic",
            Self::Crimson => "Crimson",
            Self::Amethyst => "Amethyst",
            Self::AmberGold => "Amber Gold",
            Self::NordFrost => "Nord Frost",
            Self::Aurora => "Aurora",
            Self::CyberLime => "Cyber Lime",
            Self::RoseGold => "Rose Gold",
            Self::Oled => "OLED Monochrome",
            Self::Graphite => "Graphite",
        }
    }

    pub fn swatch(self) -> (Color32, Color32) {
        match self {
            Self::ViceSunset => (Color32::from_rgb(255, 77, 141), Color32::from_rgb(255, 154, 60)),
            Self::OceanDrive => (Color32::from_rgb(255, 46, 151), Color32::from_rgb(0, 229, 255)),
            Self::GoldenCoast => (Color32::from_rgb(255, 179, 71), Color32::from_rgb(168, 85, 247)),
            Self::FlamingoNeon => (Color32::from_rgb(255, 107, 157), Color32::from_rgb(45, 212, 191)),
            Self::MidnightPalm => (Color32::from_rgb(147, 51, 234), Color32::from_rgb(244, 63, 94)),
            Self::CoralHorizon => (Color32::from_rgb(255, 107, 107), Color32::from_rgb(251, 191, 36)),
            Self::Synthwave84 => (Color32::from_rgb(192, 38, 211), Color32::from_rgb(34, 211, 238)),
            Self::TokyoRain => (Color32::from_rgb(251, 113, 133), Color32::from_rgb(99, 102, 241)),
            Self::SunsetDusk => (Color32::from_rgb(255, 122, 47), Color32::from_rgb(155, 77, 255)),
            Self::SolarOrchid => (Color32::from_rgb(255, 152, 67), Color32::from_rgb(214, 93, 177)),
            Self::CyberPlum => (Color32::from_rgb(186, 104, 255), Color32::from_rgb(255, 138, 76)),
            Self::Emerald => (Color32::from_rgb(56, 211, 153), Color32::from_rgb(59, 130, 246)),
            Self::Oceanic => (Color32::from_rgb(56, 189, 248), Color32::from_rgb(129, 140, 248)),
            Self::Crimson => (Color32::from_rgb(239, 68, 68), Color32::from_rgb(249, 115, 22)),
            Self::Amethyst => (Color32::from_rgb(168, 85, 247), Color32::from_rgb(236, 72, 153)),
            Self::AmberGold => (Color32::from_rgb(245, 158, 11), Color32::from_rgb(251, 191, 36)),
            Self::NordFrost => (Color32::from_rgb(136, 192, 208), Color32::from_rgb(129, 161, 193)),
            Self::Aurora => (Color32::from_rgb(52, 211, 153), Color32::from_rgb(167, 139, 250)),
            Self::CyberLime => (Color32::from_rgb(190, 242, 100), Color32::from_rgb(34, 211, 238)),
            Self::RoseGold => (Color32::from_rgb(253, 164, 175), Color32::from_rgb(251, 191, 36)),
            Self::Oled => (Color32::from_rgb(255, 255, 255), Color32::from_rgb(190, 190, 200)),
            Self::Graphite => (Color32::from_rgb(170, 170, 178), Color32::from_rgb(110, 110, 120)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WallpaperPreset {
    Rooftop,
    LockAndLoad,
    Robbery,
    RealDimez,
    KeyArt1,
    KeyArt2,
    ViceBeach,
    Motel,
    BoobieIke,
    DreQuanPriest,
    ViceCity,
    ViceNights,
    LeonidaKeys,
    PortGellhorn,
    NeonCabaret,
    MountKalaga,
    Ambrosia,
    Grassrivers,
    Custom,
}

impl WallpaperPreset {
    pub const ALL: [Self; 19] = [
        Self::Rooftop,
        Self::KeyArt1,
        Self::KeyArt2,
        Self::ViceBeach,
        Self::Motel,
        Self::LockAndLoad,
        Self::Robbery,
        Self::RealDimez,
        Self::BoobieIke,
        Self::DreQuanPriest,
        Self::ViceCity,
        Self::ViceNights,
        Self::LeonidaKeys,
        Self::PortGellhorn,
        Self::NeonCabaret,
        Self::MountKalaga,
        Self::Ambrosia,
        Self::Grassrivers,
        Self::Custom,
    ];

    pub const BUILTIN: [Self; 18] = [
        Self::Rooftop,
        Self::KeyArt1,
        Self::KeyArt2,
        Self::ViceBeach,
        Self::Motel,
        Self::LockAndLoad,
        Self::Robbery,
        Self::RealDimez,
        Self::BoobieIke,
        Self::DreQuanPriest,
        Self::ViceCity,
        Self::ViceNights,
        Self::LeonidaKeys,
        Self::PortGellhorn,
        Self::NeonCabaret,
        Self::MountKalaga,
        Self::Ambrosia,
        Self::Grassrivers,
    ];

    pub fn next_builtin(self) -> Self {
        let idx = Self::BUILTIN.iter().position(|&p| p == self).map(|i| (i + 1) % Self::BUILTIN.len()).unwrap_or(0);
        Self::BUILTIN[idx]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Rooftop => "Rooftop Sunset",
            Self::KeyArt1 => "Vice Key Art",
            Self::KeyArt2 => "Harbor Action",
            Self::ViceBeach => "Vice Beach",
            Self::Motel => "Motel Dusk",
            Self::LockAndLoad => "Lock & Load",
            Self::Robbery => "Night Heist",
            Self::RealDimez => "Real Dimez",
            Self::BoobieIke => "Club Neon",
            Self::DreQuanPriest => "Jack of Hearts",
            Self::ViceCity => "Vice City Sign",
            Self::ViceNights => "Vice City Nights",
            Self::LeonidaKeys => "Leonida Keys",
            Self::PortGellhorn => "Starlet Motel",
            Self::NeonCabaret => "Port Gellhorn Neon",
            Self::MountKalaga => "Mount Kalaga",
            Self::Ambrosia => "Ambrosia Golden Hour",
            Self::Grassrivers => "Grassrivers",
            Self::Custom => "Custom Image...",
        }
    }

    pub fn embedded_bytes(self) -> Option<&'static [u8]> {
        match self {
            Self::Rooftop => Some(WP_ROOFTOP),
            Self::KeyArt1 => Some(WP_KEY_ART_1),
            Self::KeyArt2 => Some(WP_KEY_ART_2),
            Self::ViceBeach => Some(WP_VICE_BEACH),
            Self::Motel => Some(WP_MOTEL),
            Self::LockAndLoad => Some(WP_LOCK_AND_LOAD),
            Self::Robbery => Some(WP_ROBBERY),
            Self::RealDimez => Some(WP_REAL_DIMEZ),
            Self::BoobieIke => Some(WP_BOOBIE_IKE),
            Self::DreQuanPriest => Some(WP_DREQUAN_PRIEST),
            Self::ViceCity => Some(WP_VICE_CITY),
            Self::ViceNights => Some(WP_VICE_NIGHTS),
            Self::LeonidaKeys => Some(WP_LEONIDA_KEYS),
            Self::PortGellhorn => Some(WP_PORT_GELLHORN),
            Self::NeonCabaret => Some(WP_NEON_CABARET),
            Self::MountKalaga => Some(WP_MOUNT_KALAGA),
            Self::Ambrosia => Some(WP_AMBROSIA),
            Self::Grassrivers => Some(WP_GRASSRIVERS),
            Self::Custom => None,
        }
    }

    /// Exact subject focal point `(fx, fy)` in normalized `[0, 1]` image coordinates
    /// so the people are always centered in the viewport and never cut off at any window size.
    pub fn focal_point(self) -> (f32, f32) {
        match self {
            Self::Rooftop => (0.64, 0.36),
            Self::KeyArt1 => (0.52, 0.34),
            Self::KeyArt2 => (0.50, 0.35),
            Self::ViceBeach => (0.66, 0.38),
            Self::Motel => (0.36, 0.38),
            Self::LockAndLoad => (0.35, 0.38),
            Self::Robbery => (0.60, 0.38),
            Self::RealDimez => (0.50, 0.38),
            Self::BoobieIke => (0.48, 0.34),
            Self::DreQuanPriest => (0.52, 0.34),
            Self::ViceCity => (0.50, 0.50),
            Self::ViceNights => (0.50, 0.45),
            Self::LeonidaKeys => (0.50, 0.50),
            Self::PortGellhorn => (0.32, 0.45),
            Self::NeonCabaret => (0.55, 0.45),
            Self::MountKalaga => (0.50, 0.50),
            Self::Ambrosia => (0.40, 0.45),
            Self::Grassrivers => (0.50, 0.50),
            Self::Custom => (0.50, 0.38),
        }
    }
}

/// Material You / Monet dynamic color generation flavor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MonetFlavor {
    Expressive,
    Vibrant,
    TonalSpot,
    Fidelity,
    FruitSalad,
    Neutral,
}

impl MonetFlavor {
    pub const ALL: [Self; 6] = [
        Self::Expressive,
        Self::Vibrant,
        Self::TonalSpot,
        Self::Fidelity,
        Self::FruitSalad,
        Self::Neutral,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Expressive => "Expressive (Material 3)",
            Self::Vibrant => "Vibrant",
            Self::TonalSpot => "Tonal Spot (Classic)",
            Self::Fidelity => "Fidelity (True Wallpaper)",
            Self::FruitSalad => "Fruit Salad (Playful)",
            Self::Neutral => "Neutral (Refined)",
        }
    }
}

/// Extracted dominant wallpaper seed `(primary_hue, primary_sat, secondary_hue)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonetSeed {
    pub primary_hue: f32,
    pub primary_sat: f32,
    pub secondary_hue: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GradientLevel {
    Subtle,
    Balanced,
    Vivid,
}

impl GradientLevel {
    pub const ALL: [Self; 3] = [Self::Subtle, Self::Balanced, Self::Vivid];

    pub fn label(self) -> &'static str {
        match self {
            Self::Subtle => "Subtle",
            Self::Balanced => "Balanced",
            Self::Vivid => "Vivid",
        }
    }

    pub fn mix(self) -> f32 {
        match self {
            Self::Subtle => 0.65,
            Self::Balanced => 1.0,
            Self::Vivid => 1.45,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeSettings {
    pub preset: AccentPreset,
    pub dark_mode: bool,
    pub oled: bool,
    pub wallpaper_preset: WallpaperPreset,
    pub custom_wallpaper: String,
    pub wallpaper_dim: f32,
    pub gradient_level: GradientLevel,
    /// Toggle wallpaper image on/off (off = pure color theme).
    pub wallpaper: bool,
    /// Toggle Material You / Monet dynamic colors extracted from the active wallpaper.
    pub monet_enabled: bool,
    pub monet_flavor: MonetFlavor,
    /// Use user-picked primary & secondary RGB accent colors (works in OLED, Dark Glass, and Light).
    pub custom_accent: bool,
    pub custom_accent_primary: [u8; 3],
    pub custom_accent_secondary: [u8; 3],
    /// Toggle UI animations on/off.
    pub animations: bool,
}

impl Default for ThemeSettings {
    fn default() -> Self {
        Self {
            preset: AccentPreset::ViceSunset,
            dark_mode: true,
            oled: false,
            wallpaper_preset: WallpaperPreset::Rooftop,
            custom_wallpaper: String::new(),
            wallpaper_dim: 0.56,
            gradient_level: GradientLevel::Balanced,
            wallpaper: true,
            monet_enabled: true,
            monet_flavor: MonetFlavor::Expressive,
            custom_accent: false,
            custom_accent_primary: [255, 77, 141],
            custom_accent_secondary: [0, 229, 255],
            animations: true,
        }
    }
}

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub struct Palette {
    pub window: Color32,
    pub panel: Color32,
    pub card: Color32,
    pub card_hi: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub outline: Color32,
    pub accent_a: Color32,
    pub accent_b: Color32,
    pub mix: f32,
    pub primary_fill: Color32,
    pub primary_text: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
}

fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let rf = r as f32 / 255.0;
    let gf = g as f32 / 255.0;
    let bf = b as f32 / 255.0;
    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let l = (max + min) * 0.5;
    let d = max - min;
    if d < 1e-5 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-5);
    let mut h = if (max - rf).abs() < 1e-5 {
        ((gf - bf) / d) % 6.0
    } else if (max - gf).abs() < 1e-5 {
        (bf - rf) / d + 2.0
    } else {
        (rf - gf) / d + 4.0
    };
    h *= 60.0;
    if h < 0.0 {
        h += 360.0;
    }
    (h, s.clamp(0.0, 1.0), l.clamp(0.0, 1.0))
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> Color32 {
    let h = ((h % 360.0) + 360.0) % 360.0;
    let s = s.clamp(0.0, 1.0);
    let l = l.clamp(0.0, 1.0);
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c * 0.5;
    let (r, g, b) = match h as u32 {
        0..=59 => (c, x, 0.0),
        60..=119 => (x, c, 0.0),
        120..=179 => (0.0, c, x),
        180..=239 => (0.0, x, c),
        240..=299 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    Color32::from_rgb(
        ((r + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    )
}

/// Extracts dominant primary & secondary hues from RGBA pixel data (Material You / Monet scorer).
pub fn extract_monet_seed_rgba(rgba: &[u8], width: usize, height: usize) -> MonetSeed {
    let mut bins = [0.0_f32; 36];
    let mut sat_sum = [0.0_f32; 36];
    let total_px = width * height;
    let step = (total_px / 2400).max(1);

    let mut idx = 0;
    while idx < total_px {
        let base = idx * 4;
        if base + 2 < rgba.len() {
            let (h, s, l) = rgb_to_hsl(rgba[base], rgba[base + 1], rgba[base + 2]);
            if s > 0.18 && (0.14..=0.86).contains(&l) {
                let lum_weight = 1.0 - (2.0 * l - 1.0).powi(2);
                let score = s.powf(1.5) * lum_weight;
                let bin = ((h / 10.0) as usize).min(35);
                bins[bin] += score;
                sat_sum[bin] += s * score;
            }
        }
        idx += step;
    }

    // Smooth adjacent bins slightly so peak hue is stable
    let mut smoothed = [0.0_f32; 36];
    for i in 0..36 {
        let prev = (i + 35) % 36;
        let next = (i + 1) % 36;
        smoothed[i] = bins[prev] * 0.25 + bins[i] * 0.5 + bins[next] * 0.25;
    }

    let primary_bin = smoothed
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map_or(33, |(i, _)| i);
    let primary_hue = primary_bin as f32 * 10.0 + 5.0;
    let primary_sat = if bins[primary_bin] > 0.01 {
        (sat_sum[primary_bin] / bins[primary_bin]).clamp(0.35, 0.95)
    } else {
        0.78
    };

    // Pick a secondary hue at least 50 degrees away from primary
    let secondary_bin = smoothed
        .iter()
        .enumerate()
        .filter(|(i, _)| {
            let dist = ((*i as isize - primary_bin as isize).abs()).min(36 - (*i as isize - primary_bin as isize).abs());
            dist >= 5
        })
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map_or((primary_bin + 12) % 36, |(i, _)| i);
    let secondary_hue = secondary_bin as f32 * 10.0 + 5.0;

    MonetSeed { primary_hue, primary_sat, secondary_hue }
}

/// Generates `(accent_a, accent_b, surface_tint)` from a `MonetSeed` according to the chosen `MonetFlavor`.
pub fn monet_colors(seed: MonetSeed, flavor: MonetFlavor, dark: bool) -> (Color32, Color32, Color32) {
    let h1 = seed.primary_hue;
    let h2 = seed.secondary_hue;
    let l_hi = if dark { 0.64 } else { 0.44 };
    let l_sec = if dark { 0.62 } else { 0.46 };

    match flavor {
        MonetFlavor::Expressive => {
            // Material 3 Expressive: high chroma primary + bold hue-shifted triadic secondary
            let a = hsl_to_rgb((h1 + 8.0) % 360.0, 0.90, l_hi);
            let b = hsl_to_rgb((h2 + 30.0) % 360.0, 0.88, l_sec);
            let surf = hsl_to_rgb((h1 + 18.0) % 360.0, 0.48, if dark { 0.24 } else { 0.82 });
            (a, b, surf)
        }
        MonetFlavor::Vibrant => {
            let a = hsl_to_rgb(h1, 0.95, l_hi);
            let b = hsl_to_rgb((h1 + 150.0) % 360.0, 0.90, l_sec);
            let surf = hsl_to_rgb(h1, 0.40, if dark { 0.22 } else { 0.84 });
            (a, b, surf)
        }
        MonetFlavor::TonalSpot => {
            let a = hsl_to_rgb(h1, 0.72, l_hi);
            let b = hsl_to_rgb((h1 + 42.0) % 360.0, 0.64, l_sec);
            let surf = hsl_to_rgb(h1, 0.26, if dark { 0.20 } else { 0.86 });
            (a, b, surf)
        }
        MonetFlavor::Fidelity => {
            let a = hsl_to_rgb(h1, seed.primary_sat, l_hi);
            let b = hsl_to_rgb(h2, seed.primary_sat.max(0.55), l_sec);
            let surf = hsl_to_rgb(h1, (seed.primary_sat * 0.45).clamp(0.18, 0.45), if dark { 0.22 } else { 0.85 });
            (a, b, surf)
        }
        MonetFlavor::FruitSalad => {
            let a = hsl_to_rgb((h1 + 50.0) % 360.0, 0.88, l_hi);
            let b = hsl_to_rgb((h1 + 310.0) % 360.0, 0.84, l_sec);
            let surf = hsl_to_rgb((h1 + 25.0) % 360.0, 0.36, if dark { 0.22 } else { 0.85 });
            (a, b, surf)
        }
        MonetFlavor::Neutral => {
            let a = hsl_to_rgb(h1, 0.28, if dark { 0.72 } else { 0.38 });
            let b = hsl_to_rgb(h2, 0.24, if dark { 0.66 } else { 0.42 });
            let surf = hsl_to_rgb(h1, 0.12, if dark { 0.18 } else { 0.88 });
            (a, b, surf)
        }
    }
}

impl Palette {
    pub fn from_settings(s: &ThemeSettings, monet: Option<MonetSeed>) -> Self {
        let use_monet = !s.custom_accent && !s.oled && s.monet_enabled && monet.is_some();
        let (accent_a, accent_b, surface_tint) = if s.custom_accent {
            let [r1, g1, b1] = s.custom_accent_primary;
            let [r2, g2, b2] = s.custom_accent_secondary;
            let a = Color32::from_rgb(r1, g1, b1);
            let b = Color32::from_rgb(r2, g2, b2);
            (a, b, lerp_color(a, b, 0.35))
        } else if let Some(seed) = monet.filter(|_| use_monet) {
            monet_colors(seed, s.monet_flavor, s.dark_mode)
        } else {
            let (a, b) = s.preset.swatch();
            (a, b, lerp_color(a, b, 0.35))
        };
        let mix = s.gradient_level.mix();
        let neutral = !s.custom_accent && !use_monet && matches!(s.preset, AccentPreset::Graphite | AccentPreset::Oled);
        let luminance = |c: Color32| 0.299 * (c.r() as f32) + 0.587 * (c.g() as f32) + 0.114 * (c.b() as f32);
        let glass = s.dark_mode && s.wallpaper && !s.oled;
        // Richer color-only surfaces when wallpaper is off
        let tint_boost = if s.wallpaper { 1.0 } else { 1.8 };

        if s.oled {
            // Master OLED Black: true #000000 background, zero wallpaper/haze, ultra-clean dark cards.
            let primary_fill = if neutral { Color32::from_rgb(245, 245, 248) } else { accent_a };
            let primary_text = if luminance(primary_fill) > 155.0 {
                Color32::from_rgb(12, 12, 16)
            } else {
                Color32::WHITE
            };
            return Self {
                window: Color32::BLACK,
                panel: Color32::BLACK,
                card: Color32::from_rgb(9, 9, 12),
                card_hi: Color32::from_rgb(18, 18, 22),
                text: Color32::from_rgb(248, 248, 252),
                muted: Color32::from_rgb(148, 148, 160),
                outline: if neutral {
                    Color32::from_rgb(38, 38, 44)
                } else {
                    lerp_color(Color32::from_rgb(34, 34, 40), accent_a, 0.28)
                },
                accent_a,
                accent_b,
                mix: 0.55,
                primary_fill,
                primary_text,
                success: Color32::from_rgb(74, 222, 128),
                warning: Color32::from_rgb(251, 191, 36),
                danger: Color32::from_rgb(248, 113, 113),
            };
        }

        if s.dark_mode {
            let (window, panel, mut card, mut card_hi, outline, muted, primary_fill) = if neutral {
                (
                    Color32::from_rgb(18, 18, 22),
                    Color32::from_rgb(12, 12, 15),
                    Color32::from_rgb(24, 24, 28),
                    Color32::from_rgb(40, 40, 46),
                    Color32::from_rgb(66, 66, 74),
                    Color32::from_rgb(168, 168, 174),
                    Color32::from_rgb(245, 245, 248),
                )
            } else {
                (
                    lerp_color(Color32::from_rgb(12, 11, 18), surface_tint, 0.12 * tint_boost),
                    lerp_color(Color32::from_rgb(10, 9, 16), surface_tint, 0.09 * tint_boost),
                    lerp_color(Color32::from_rgb(20, 18, 28), surface_tint, 0.12 * tint_boost),
                    lerp_color(Color32::from_rgb(34, 30, 46), surface_tint, 0.16 * tint_boost),
                    lerp_color(Color32::from_rgb(56, 52, 72), accent_a, 0.36),
                    lerp_color(Color32::from_rgb(176, 172, 192), accent_b, 0.14),
                    accent_a,
                )
            };
            if glass {
                card = Color32::from_rgba_unmultiplied(card.r(), card.g(), card.b(), 196);
                card_hi = Color32::from_rgba_unmultiplied(card_hi.r(), card_hi.g(), card_hi.b(), 212);
            }
            let primary_text = if luminance(primary_fill) > 155.0 {
                Color32::from_rgb(16, 16, 20)
            } else {
                Color32::WHITE
            };
            Self {
                window,
                panel,
                card,
                card_hi,
                text: Color32::from_rgb(248, 247, 252),
                muted,
                outline,
                accent_a,
                accent_b,
                mix,
                primary_fill,
                primary_text,
                success: Color32::from_rgb(74, 222, 128),
                warning: Color32::from_rgb(251, 191, 36),
                danger: Color32::from_rgb(248, 113, 113),
            }
        } else {
            let (window, panel, mut card, mut card_hi, outline, muted, primary_fill) = if neutral {
                (
                    Color32::from_rgb(232, 232, 234),
                    Color32::from_rgb(248, 248, 249),
                    Color32::from_rgb(236, 236, 238),
                    Color32::from_rgb(218, 218, 222),
                    Color32::from_rgb(204, 204, 210),
                    Color32::from_rgb(98, 98, 106),
                    Color32::from_rgb(28, 28, 30),
                )
            } else {
                (
                    lerp_color(Color32::from_rgb(232, 230, 238), surface_tint, 0.18 * tint_boost),
                    lerp_color(Color32::from_rgb(249, 248, 252), surface_tint, 0.10 * tint_boost),
                    lerp_color(Color32::from_rgb(244, 242, 248), surface_tint, 0.12 * tint_boost),
                    lerp_color(Color32::from_rgb(226, 222, 236), surface_tint, 0.18 * tint_boost),
                    lerp_color(Color32::from_rgb(200, 196, 214), accent_a, 0.30),
                    lerp_color(Color32::from_rgb(86, 84, 100), accent_b, 0.14),
                    lerp_color(accent_a, Color32::from_rgb(20, 20, 24), 0.16),
                )
            };
            if s.wallpaper {
                card = Color32::from_rgba_unmultiplied(card.r(), card.g(), card.b(), 224);
                card_hi = Color32::from_rgba_unmultiplied(card_hi.r(), card_hi.g(), card_hi.b(), 234);
            }
            let primary_text = if luminance(primary_fill) > 165.0 {
                Color32::from_rgb(18, 18, 22)
            } else {
                Color32::WHITE
            };
            Self {
                window,
                panel,
                card,
                card_hi,
                text: Color32::from_rgb(20, 18, 26),
                muted,
                outline,
                accent_a,
                accent_b,
                mix,
                primary_fill,
                primary_text,
                success: Color32::from_rgb(22, 163, 74),
                warning: Color32::from_rgb(217, 119, 6),
                danger: Color32::from_rgb(220, 38, 38),
            }
        }
    }

    pub fn apply(&self, ctx: &egui::Context, dark: bool, animations: bool) {
        let mut v = if dark { Visuals::dark() } else { Visuals::light() };
        v.panel_fill = self.window;
        v.window_fill = self.panel;
        v.faint_bg_color = self.card;
        v.extreme_bg_color = if dark { Color32::from_rgb(10, 9, 16) } else { Color32::WHITE };
        v.override_text_color = Some(self.text);
        v.window_corner_radius = CornerRadius::same(16);
        v.menu_corner_radius = CornerRadius::same(14);
        v.selection.bg_fill = Color32::from_rgba_unmultiplied(self.accent_a.r(), self.accent_a.g(), self.accent_a.b(), 64);
        v.selection.stroke = Stroke::new(1.0_f32, self.accent_a);
        v.widgets.noninteractive.bg_fill = self.card;
        v.widgets.noninteractive.weak_bg_fill = self.card;
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, self.outline);
        v.widgets.noninteractive.corner_radius = CornerRadius::same(12);
        v.widgets.inactive.bg_fill = self.card_hi;
        v.widgets.inactive.weak_bg_fill = self.card_hi;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, self.outline);
        v.widgets.inactive.corner_radius = CornerRadius::same(12);
        v.widgets.hovered.bg_fill = lerp_color(self.card_hi, self.accent_a, 0.24);
        v.widgets.hovered.weak_bg_fill = lerp_color(self.card_hi, self.accent_a, 0.24);
        v.widgets.hovered.bg_stroke = Stroke::new(1.2_f32, self.accent_a);
        v.widgets.hovered.corner_radius = CornerRadius::same(12);
        v.widgets.active.bg_fill = lerp_color(self.card_hi, self.accent_a, 0.36);
        v.widgets.active.bg_stroke = Stroke::new(1.5_f32, self.accent_a);
        v.widgets.active.corner_radius = CornerRadius::same(12);
        v.widgets.open.bg_fill = self.card_hi;
        v.widgets.open.bg_stroke = Stroke::new(1.2_f32, self.accent_a);
        v.widgets.open.corner_radius = CornerRadius::same(12);
        ctx.set_visuals(v);

        let mut s = (*ctx.style()).clone();
        s.spacing.item_spacing = egui::vec2(10.0, 10.0);
        s.spacing.button_padding = egui::vec2(14.0, 8.0);
        s.spacing.window_margin = Margin::same(14);
        s.spacing.combo_width = 210.0;
        s.animation_time = if animations { 0.14 } else { 0.0 };
        ctx.set_style(s);
    }
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgb(
        (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t) as u8,
        (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t) as u8,
        (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t) as u8,
    )
}

pub fn gradient_h(painter: &egui::Painter, rect: Rect, left: Color32, right: Color32) {
    let mut mesh = Mesh::default();
    let white = egui::epaint::WHITE_UV;
    mesh.colored_vertex(rect.left_top(), left);
    mesh.colored_vertex(rect.right_top(), right);
    mesh.colored_vertex(rect.right_bottom(), right);
    mesh.colored_vertex(rect.left_bottom(), left);
    for v in &mut mesh.vertices {
        v.uv = white;
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(Shape::mesh(mesh));
}

pub fn gradient_v(painter: &egui::Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = Mesh::default();
    let white = egui::epaint::WHITE_UV;
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    for v in &mut mesh.vertices {
        v.uv = white;
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(Shape::mesh(mesh));
}

/// Lightweight outer glow halo (avoids `egui::epaint::Shadow` blur tessellation lag on Windows).
pub fn draw_outer_glow(painter: &egui::Painter, rect: Rect, radius: u8, col: Color32, strength: f32) {
    if strength <= 0.01 {
        return;
    }
    let outer_a = (strength * 34.0).clamp(0.0, 56.0) as u8;
    let inner_a = (strength * 68.0).clamp(0.0, 100.0) as u8;
    if outer_a > 0 {
        painter.rect_filled(
            rect.expand(4.0),
            CornerRadius::same(radius.saturating_add(4)),
            Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), outer_a),
        );
    }
    if inner_a > 0 {
        painter.rect_filled(
            rect.expand(1.5),
            CornerRadius::same(radius.saturating_add(2)),
            Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), inner_a),
        );
    }
}

/// Decodes JPEG/PNG bytes into a GPU-resident `egui::TextureHandle` AND extracts its Material You `MonetSeed`.
/// Oversized custom wallpapers (>1920x1080) are downscaled before upload to keep GPU texture memory and fill-rate fast.
pub fn load_wallpaper_and_seed(ctx: &egui::Context, key: &str, bytes: &[u8]) -> Option<(TextureHandle, MonetSeed)> {
    let mut dyn_img = image::load_from_memory(bytes).ok()?;
    if dyn_img.width() > 1920 || dyn_img.height() > 1080 {
        dyn_img = dyn_img.resize(1920, 1080, image::imageops::FilterType::Triangle);
    }
    let img = dyn_img.to_rgba8();
    let (w, h) = (img.width() as usize, img.height() as usize);
    let raw = img.as_raw();
    let seed = extract_monet_seed_rgba(raw, w, h);
    let color_img = ColorImage::from_rgba_unmultiplied([w, h], raw);
    let tex = ctx.load_texture(key, color_img, TextureOptions::LINEAR);
    Some((tex, seed))
}

/// Draws a full-bleed aspect-fill (`cover`) wallpaper across the entire window `rect`,
/// anchored to the wallpaper's subject `focal_point` `(fx, fy)` so the people are centered
/// in the app and NEVER cut off at any window aspect ratio.
pub fn paint_wallpaper(p: &egui::Painter, rect: Rect, tex: &TextureHandle, settings: &ThemeSettings) {
    let tex_size = tex.size_vec2();
    if tex_size.x <= 1.0 || tex_size.y <= 1.0 || rect.width() <= 1.0 || rect.height() <= 1.0 {
        return;
    }
    let (fx, fy) = settings.wallpaper_preset.focal_point();
    let rect_aspect = rect.width() / rect.height();
    let tex_aspect = tex_size.x / tex_size.y;
    let uv = if rect_aspect > tex_aspect {
        // Window is wider than 16:9: center visible vertical slice on `fy` (clamped inside image)
        let visible_h = tex_aspect / rect_aspect;
        let top = (fy - visible_h * 0.5).clamp(0.0, 1.0 - visible_h);
        Rect::from_min_max(Pos2::new(0.0, top), Pos2::new(1.0, top + visible_h))
    } else {
        // Window is taller/narrower than 16:9: center visible horizontal slice on `fx` (clamped inside image)
        let visible_w = rect_aspect / tex_aspect;
        let left = (fx - visible_w * 0.5).clamp(0.0, 1.0 - visible_w);
        Rect::from_min_max(Pos2::new(left, 0.0), Pos2::new(left + visible_w, 1.0))
    };

    p.image(tex.id(), rect, uv, Color32::WHITE);

    // Smooth vertical cinematic scrim so text/cards pop cleanly without muddying the art
    let dim = settings.wallpaper_dim.clamp(0.20, 0.88);
    if settings.dark_mode {
        let top_a = ((dim * 0.55) * 255.0) as u8;
        let bot_a = ((dim * 1.10).min(0.88) * 255.0) as u8;
        gradient_v(
            p,
            rect,
            Color32::from_rgba_unmultiplied(8, 7, 14, top_a),
            Color32::from_rgba_unmultiplied(8, 7, 14, bot_a),
        );
    } else {
        let top_a = ((dim * 0.58) * 255.0) as u8;
        let bot_a = ((dim * 1.00).min(0.85) * 255.0) as u8;
        gradient_v(
            p,
            rect,
            Color32::from_rgba_unmultiplied(248, 247, 252, top_a),
            Color32::from_rgba_unmultiplied(245, 244, 250, bot_a),
        );
    }
}
