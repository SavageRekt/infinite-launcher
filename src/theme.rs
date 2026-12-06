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
}

impl AccentPreset {
    pub const ALL: [Self; 6] = [
        Self::SunsetDusk,
        Self::SolarOrchid,
        Self::CyberPlum,
        Self::Emerald,
        Self::Oceanic,
        Self::Graphite,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::SunsetDusk => "Sunset Dusk",
            Self::SolarOrchid => "Solar Orchid",
            Self::CyberPlum => "Cyber Plum",
            Self::Emerald => "Emerald",
            Self::Oceanic => "Oceanic",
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
pub struct ThemeSettings {
    pub preset: AccentPreset,
    pub dark_mode: bool,
    pub gradient_level: GradientLevel,
}

impl Default for ThemeSettings {
    fn default() -> Self {
        Self {
            preset: AccentPreset::SunsetDusk,
            dark_mode: true,
            gradient_level: GradientLevel::Subtle,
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
        if s.dark_mode {
            Self {
                window: Color32::from_rgb(31, 31, 31),
                panel: Color32::from_rgb(22, 22, 22),
                card: Color32::from_rgb(40, 40, 40),
                card_hi: Color32::from_rgb(58, 58, 58),
                text: Color32::from_rgb(240, 240, 240),
                muted: Color32::from_rgb(170, 170, 170),
                outline: Color32::from_rgb(62, 62, 62),
                accent_a,
                accent_b,
                mix,
                primary_fill: Color32::from_rgb(250, 250, 250),
                primary_text: Color32::from_rgb(20, 20, 20),
                success: Color32::from_rgb(74, 222, 128),
                warning: Color32::from_rgb(251, 191, 36),
                danger: Color32::from_rgb(248, 113, 113),
            }
        } else {
            Self {
                window: Color32::from_rgb(232, 232, 234),
                panel: Color32::from_rgb(248, 248, 249),
                card: Color32::from_rgb(236, 236, 238),
                card_hi: Color32::from_rgb(218, 218, 222),
                text: Color32::from_rgb(24, 24, 26),
                muted: Color32::from_rgb(98, 98, 106),
                outline: Color32::from_rgb(208, 208, 214),
                accent_a,
                accent_b,
                mix,
                primary_fill: Color32::from_rgb(28, 28, 30),
                primary_text: Color32::WHITE,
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
