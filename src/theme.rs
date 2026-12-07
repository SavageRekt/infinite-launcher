use egui::{Color32, CornerRadius, Margin, Mesh, Pos2, Rect, Shape, Stroke, Visuals};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AccentPreset {
    SunsetDusk,
    SolarOrchid,
    CyberPlum,
    Emerald,
    Oceanic,
    Graphite,
    Crimson,
    Amethyst,
    AmberGold,
    NordFrost,
    Aurora,
    CyberLime,
    RoseGold,
    Oled,
}

impl AccentPreset {
    pub const ALL: [Self; 14] = [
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
            Self::Oled => "OLED",
            Self::Graphite => "Graphite",
        }
    }

    pub fn swatch(self) -> (Color32, Color32) {
        match self {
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
            Self::Subtle => 0.10,
            Self::Balanced => 0.22,
            Self::Vivid => 0.38,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeSettings {
    pub preset: AccentPreset,
    pub dark_mode: bool,
    /// Pure-black surfaces for OLED panels (dark mode only).
    pub oled: bool,
    pub gradient_level: GradientLevel,
    /// Slow drifting accent glow behind the pages.
    pub ambient: bool,
}

impl Default for ThemeSettings {
    fn default() -> Self {
        Self {
            preset: AccentPreset::SunsetDusk,
            dark_mode: true,
            oled: false,
            gradient_level: GradientLevel::Subtle,
            ambient: false,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    /// Outer window / sidebar background.
    pub window: Color32,
    /// Rounded main content panel.
    pub panel: Color32,
    /// Cards on the panel.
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

impl Palette {
    pub fn from_settings(s: &ThemeSettings) -> Self {
        let (accent_a, accent_b) = s.preset.swatch();
        let mix = s.gradient_level.mix();
        let neutral = matches!(s.preset, AccentPreset::Graphite | AccentPreset::Oled);
        let surface_tint = lerp_color(accent_a, accent_b, 0.35);
        let luminance = |c: Color32| 0.299 * (c.r() as f32) + 0.587 * (c.g() as f32) + 0.114 * (c.b() as f32);

        if s.dark_mode {
            let (window, panel, card, card_hi, outline, muted, primary_fill) = if s.oled {
                let tint = if neutral { Color32::from_rgb(120, 120, 128) } else { surface_tint };
                (
                    Color32::BLACK,
                    lerp_color(Color32::from_rgb(4, 4, 5), tint, 0.04),
                    lerp_color(Color32::from_rgb(13, 13, 15), tint, 0.08),
                    lerp_color(Color32::from_rgb(28, 28, 32), tint, 0.14),
                    lerp_color(Color32::from_rgb(38, 38, 44), accent_a, if neutral { 0.0 } else { 0.28 }),
                    Color32::from_rgb(152, 152, 160),
                    if neutral { Color32::from_rgb(245, 245, 248) } else { accent_a },
                )
            } else if neutral {
                (
                    Color32::from_rgb(28, 28, 30),
                    Color32::from_rgb(20, 20, 22),
                    Color32::from_rgb(38, 38, 41),
                    Color32::from_rgb(56, 56, 60),
                    Color32::from_rgb(72, 72, 78),
                    Color32::from_rgb(168, 168, 174),
                    Color32::from_rgb(245, 245, 248),
                )
            } else {
                (
                    lerp_color(Color32::from_rgb(20, 20, 24), surface_tint, 0.05),
                    lerp_color(Color32::from_rgb(14, 14, 18), surface_tint, 0.03),
                    lerp_color(Color32::from_rgb(28, 28, 34), surface_tint, 0.06),
                    lerp_color(Color32::from_rgb(44, 44, 52), surface_tint, 0.09),
                    lerp_color(Color32::from_rgb(60, 60, 68), accent_a, 0.32),
                    lerp_color(Color32::from_rgb(166, 166, 176), accent_b, 0.18),
                    accent_a,
                )
            };
            let primary_text = if luminance(primary_fill) > 155.0 {
                Color32::from_rgb(18, 18, 22)
            } else {
                Color32::WHITE
            };
            Self {
                window,
                panel,
                card,
                card_hi,
                text: Color32::from_rgb(244, 244, 248),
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
            let (window, panel, card, card_hi, outline, muted, primary_fill) = if neutral {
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
                    lerp_color(Color32::from_rgb(230, 232, 236), surface_tint, 0.18),
                    lerp_color(Color32::from_rgb(248, 249, 251), surface_tint, 0.08),
                    lerp_color(Color32::from_rgb(236, 238, 242), surface_tint, 0.14),
                    lerp_color(Color32::from_rgb(218, 222, 228), surface_tint, 0.20),
                    lerp_color(Color32::from_rgb(200, 204, 212), accent_a, 0.30),
                    lerp_color(Color32::from_rgb(92, 94, 104), accent_b, 0.16),
                    lerp_color(accent_a, Color32::from_rgb(20, 20, 24), 0.18),
                )
            };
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
                text: Color32::from_rgb(22, 22, 26),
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

    pub fn apply(&self, ctx: &egui::Context, dark: bool) {
        let mut v = if dark { Visuals::dark() } else { Visuals::light() };
        v.panel_fill = self.panel;
        v.window_fill = self.panel;
        v.extreme_bg_color = self.panel;
        v.faint_bg_color = self.card;
        v.widgets.noninteractive.bg_fill = self.card;
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, self.text);
        v.widgets.noninteractive.bg_stroke = Stroke::NONE;
        v.widgets.inactive.bg_fill = self.card_hi;
        v.widgets.inactive.weak_bg_fill = self.card_hi;
        v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, self.text);
        v.widgets.inactive.bg_stroke = Stroke::NONE;
        v.widgets.hovered.bg_fill = lerp_color(self.card_hi, self.accent_a, 0.18);
        v.widgets.hovered.weak_bg_fill = lerp_color(self.card_hi, self.accent_a, 0.18);
        v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, self.text);
        v.widgets.hovered.bg_stroke = Stroke::NONE;
        v.widgets.active.bg_fill = lerp_color(self.card_hi, self.accent_a, 0.3);
        v.widgets.active.weak_bg_fill = lerp_color(self.card_hi, self.accent_a, 0.3);
        v.widgets.active.fg_stroke = Stroke::new(1.0_f32, self.text);
        v.selection.bg_fill = lerp_color(self.card_hi, self.accent_a, 0.45);
        v.selection.stroke = Stroke::new(1.0_f32, self.text);
        v.window_corner_radius = CornerRadius::same(20);
        for w in [
            &mut v.widgets.noninteractive,
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
        ] {
            w.corner_radius = CornerRadius::same(18);
        }
        ctx.set_visuals(v);

        let mut style = (*ctx.style()).clone();
        style.spacing.item_spacing = egui::vec2(10.0, 10.0);
        style.spacing.button_padding = egui::vec2(18.0, 8.0);
        style.spacing.window_margin = Margin::same(16);
        ctx.set_style(style);
    }
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgba_unmultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

/// Horizontal gradient strip.
pub fn gradient_h(painter: &egui::Painter, rect: Rect, left: Color32, right: Color32) {
    let mut mesh = Mesh::default();
    let steps = 24;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let x = rect.left() + rect.width() * t;
        let c = lerp_color(left, right, t);
        mesh.colored_vertex(Pos2::new(x, rect.top()), c);
        mesh.colored_vertex(Pos2::new(x, rect.bottom()), c);
    }
    for i in 0..steps {
        let k = (i * 2) as u32;
        mesh.add_triangle(k, k + 1, k + 2);
        mesh.add_triangle(k + 1, k + 3, k + 2);
    }
    painter.add(Shape::mesh(mesh));
}

/// Vertical gradient block.
pub fn gradient_v(painter: &egui::Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    painter.add(Shape::mesh(mesh));
}
