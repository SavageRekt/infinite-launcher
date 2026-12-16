use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Rect, RichText, ScrollArea, Sense, Stroke,
    StrokeKind, Ui, Vec2,
};

use crate::backend::{self, CrashReport, LogEntry, LogKind, ReleaseInfo, RunningChild, Stats};
use crate::config::{
    ANISOTROPY_VALUES, AppConfig, AUTO_ON_OFF, DEFER_LIST_MODES, FP_FOV_VALUES, FRAME_GEN_MODES, FRAME_RATES,
    FRAME_WARP_REACHES, Licenses, NR_SCALES, PerfPreset, Profile, REFLEX_MODES, RESOLUTIONS, RT_HOLD_MODES,
    SUBRENDER_WORKERS, TEXTURE_DETAILS, UPSCALER_SCALES, UPSCALERS,
};
use crate::mods::{self, ModEntry, ModMenuKind, ModMenuStatus};
use crate::saves::{self, LiveSaveSummary, SaveBackup};
use crate::system::{HardwareInfo, TelemetryTracker};
use crate::theme::{
    AccentPreset, GradientLevel, MonetFlavor, MonetSeed, Palette, ThemeSettings, WallpaperPreset, draw_outer_glow,
    gradient_h, lerp_color, load_wallpaper_and_seed, paint_wallpaper,
};

struct DiskStateSnapshot {
    game_found: bool,
    installed: bool,
    shaders_ok: bool,
    version: Option<String>,
    rollback_ver: Option<String>,
    upscalers: [Option<String>; 7],
    buckets: Option<Vec<(&'static str, PathBuf, u64)>>,
    wine_ok: bool,
}

#[derive(Debug, Default, Clone)]
pub struct LaunchDirectives {
    pub initial_tab: Option<Tab>,
    pub auto_play: bool,
    pub exit_on_close: bool,
    pub profile_override: Option<Profile>,
}

struct SavesSnapshot {
    live_saves: Option<LiveSaveSummary>,
    save_backups: Vec<SaveBackup>,
    standalone_saves: Option<(String, PathBuf)>,
    has_deleted: bool,
    achievements: (usize, Vec<(u32, u8)>),
}

struct StartupSnapshot {
    hardware: HardwareInfo,
    telemetry: TelemetryTracker,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Play,
    Setup,
    Graphics,
    Mods,
    Saves,
    Controls,
    Logs,
    Settings,
}

const NAV: [Tab; 7] = [Tab::Play, Tab::Setup, Tab::Graphics, Tab::Mods, Tab::Saves, Tab::Controls, Tab::Logs];

impl Tab {
    fn label(self) -> &'static str {
        match self {
            Self::Play => "Play",
            Self::Setup => "Setup",
            Self::Graphics => "Graphics",
            Self::Mods => "Mods",
            Self::Saves => "Saves",
            Self::Controls => "Controls",
            Self::Logs => "Logs",
            Self::Settings => "Settings",
        }
    }
}

pub struct LauncherApp {
    pub config: AppConfig,
    pub tab: Tab,
    pub prev_tab: Tab,
    pub tab_switched_at: f64,
    pub wine_ok: bool,
    pub running: RunningChild,
    pub installing: Arc<AtomicBool>,
    pub log_tx: Sender<LogEntry>,
    pub log_rx: Receiver<LogEntry>,
    pub logs: VecDeque<LogEntry>,
    pub log_filter: Option<LogKind>,
    pub log_search: String,
    pub log_auto_scroll: bool,
    pub stats: Stats,
    pub latest: Arc<Mutex<Option<ReleaseInfo>>>,
    pub releases: Arc<Mutex<Vec<ReleaseInfo>>>,
    pub selected_notes_idx: usize,
    pub selected_install_tag: String,
    pub warming_shaders: Arc<AtomicBool>,
    pub mod_entries: Vec<ModEntry>,
    pub mod_menu_statuses: [ModMenuStatus; 2],
    pub mod_menu_latest: Arc<Mutex<[Option<String>; 2]>>,
    pub mod_busy: Arc<AtomicBool>,
    pub was_mod_busy: bool,
    pub mod_status: String,
    pub shortcut_status: String,
    pub exit_on_close: bool,
    pub pending_auto_play: bool,
    pub minimized_for_game: bool,
    pub cached_shaders_ok: bool,
    pub launcher_latest: Arc<Mutex<Option<ReleaseInfo>>>,
    pub launcher_updating: Arc<AtomicBool>,
    pub launcher_checking: Arc<AtomicBool>,
    pub launcher_update_tx: Sender<Result<(String, PathBuf), String>>,
    pub launcher_update_rx: Receiver<Result<(String, PathBuf), String>>,
    pub launcher_update_status: String,
    pub launcher_restart_exe: Option<PathBuf>,
    pub upscaler_latest: Arc<Mutex<[Option<String>; 7]>>,
    pub bindings_text: String,
    pub budget_text: String,
    pub card_budget_text: String,
    pub save_name: String,
    pub save_notes: String,
    pub save_include_settings: bool,
    pub save_status: String,
    pub live_saves: Option<LiveSaveSummary>,
    pub save_backups: Vec<SaveBackup>,
    pub standalone_saves: Option<(String, PathBuf)>,
    pub has_deleted_saves: bool,
    pub other_port_saves: Vec<(String, String, PathBuf)>,
    pub achievements: (usize, Vec<(u32, u8)>),
    pub hardware: HardwareInfo,
    pub telemetry: TelemetryTracker,
    pub auto_tune_msg: String,
    pub cached_game_found: bool,
    pub cached_installed: bool,
    pub cached_version: Option<String>,
    pub rollback_version: Option<String>,
    pub cached_upscalers: [Option<String>; 7],
    pub cached_buckets: Vec<(&'static str, PathBuf, u64)>,
    pub cached_cache_mb: u64,
    pub crash_tx: Sender<Option<CrashReport>>,
    pub crash_rx: Receiver<Option<CrashReport>>,
    pub last_crash: Option<CrashReport>,
    pub confirm_stop: bool,
    pub proton_tx: Sender<String>,
    pub proton_rx: Receiver<String>,
    pub was_installing: bool,
    pub wallpaper_tex: Option<(String, egui::TextureHandle, MonetSeed)>,
    pub selected_prebuilt: usize,
    pub prebuilt_busy: Arc<AtomicBool>,
    pub prebuilt_tx: Sender<Result<String, String>>,
    pub prebuilt_rx: Receiver<Result<String, String>>,
    pub preset_name_input: String,
    pub preset_panel_open: bool,
    pub preset_status: String,
    egui_ctx: egui::Context,
    disk_scan_busy: Arc<AtomicBool>,
    disk_tx: Sender<DiskStateSnapshot>,
    disk_rx: Receiver<DiskStateSnapshot>,
    cache_scan_busy: Arc<AtomicBool>,
    cache_tx: Sender<Vec<(&'static str, PathBuf, u64)>>,
    cache_rx: Receiver<Vec<(&'static str, PathBuf, u64)>>,
    last_cache_scan: Option<Instant>,
    saves_scan_busy: Arc<AtomicBool>,
    saves_tx: Sender<SavesSnapshot>,
    saves_rx: Receiver<SavesSnapshot>,
    startup_rx: Receiver<StartupSnapshot>,
    wallpaper_attempted_key: Option<String>,
    applied_theme: Option<(ThemeSettings, Option<MonetSeed>, Palette)>,
}

#[derive(Clone, Copy, PartialEq)]
enum Look {
    Primary,
    Soft,
    Danger,
    Choice(bool),
    Hero,
}

fn with_alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

fn contrast(c: Color32) -> Color32 {
    let l = 0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32;
    if l > 150.0 { Color32::from_rgb(16, 16, 20) } else { Color32::WHITE }
}

/// Soft outer neon glow + crisp luminous border that eases in while the pointer is over `rect`.
fn hover_outline(ui: &Ui, rect: Rect, radius: u8, pal: &Palette, id: impl std::hash::Hash) {
    let hovered = ui.rect_contains_pointer(rect);
    let hov = if ui.style().animation_time > 0.0 {
        ui.ctx().animate_bool_with_time(egui::Id::new(id), hovered, 0.16)
    } else if hovered {
        1.0
    } else {
        0.0
    };
    if hov > 0.01 {
        let c = lerp_color(pal.accent_a, pal.accent_b, 0.45);
        draw_outer_glow(ui.painter(), rect, radius, c, hov * 0.85 * pal.mix);
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(radius),
            Stroke::new(1.2_f32, with_alpha(c, (hov * 210.0) as u8)),
            StrokeKind::Inside,
        );
    }
}

/// Polished button with real smooth outer glow on hover and luminous rim.
fn button(ui: &mut Ui, text: &str, look: Look, size: f32, min_h: f32, radius: u8, min_w: f32, pal: &Palette) -> egui::Response {
    let enabled = ui.is_enabled();
    let galley = ui.painter().layout_no_wrap(text.to_owned(), FontId::proportional(size), Color32::WHITE);
    let desired = Vec2::new((galley.size().x + 36.0).max(min_w), min_h.max(galley.size().y + 16.0));
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    let hov = if ui.style().animation_time > 0.0 {
        ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered() && enabled, 0.14)
    } else if resp.hovered() && enabled {
        1.0
    } else {
        0.0
    };
    if resp.hovered() && enabled {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let accent = pal.accent_a;
    let glow_col = match look {
        Look::Danger => pal.danger,
        Look::Hero | Look::Primary => lerp_color(pal.accent_a, pal.accent_b, 0.35),
        _ => accent,
    };
    if enabled && hov > 0.01 {
        let glow_strength = match look {
            Look::Hero => hov * 0.85 * pal.mix,
            Look::Primary => hov * 0.75 * pal.mix,
            Look::Danger => hov * 0.75 * pal.mix,
            Look::Choice(_) | Look::Soft => hov * 0.60 * pal.mix,
        };
        draw_outer_glow(ui.painter(), rect, radius, glow_col, glow_strength);
    }
    let (mut fill, mut text_col) = match look {
        Look::Primary | Look::Hero => {
            let base = pal.primary_fill;
            let f = lerp_color(base, Color32::WHITE, hov * 0.08);
            (f, contrast(f))
        }
        Look::Soft | Look::Choice(false) => {
            // Keep soft button fills opaque enough on hover so the outer glow never bleeds behind the label.
            let tinted = lerp_color(pal.card_hi, accent, hov * 0.14);
            let f = if hov > 0.01 {
                Color32::from_rgba_unmultiplied(tinted.r(), tinted.g(), tinted.b(), tinted.a().max(235))
            } else {
                tinted
            };
            (f, contrast(f))
        }
        Look::Choice(true) => {
            let f = lerp_color(pal.primary_fill, accent, 0.5 + hov * 0.14);
            (f, contrast(f))
        }
        Look::Danger => (lerp_color(pal.danger, Color32::WHITE, hov * 0.08), Color32::WHITE),
    };
    if !enabled {
        fill = pal.card_hi.gamma_multiply(0.6);
        text_col = pal.muted.gamma_multiply(0.7);
    }
    ui.painter().rect_filled(rect, CornerRadius::same(radius), fill);
    if enabled {
        let border_col = match look {
            Look::Hero | Look::Primary => with_alpha(Color32::WHITE, (55.0 + hov * 90.0) as u8),
            Look::Danger => with_alpha(Color32::WHITE, (40.0 + hov * 80.0) as u8),
            _ => with_alpha(glow_col, (35.0 + hov * 165.0) as u8),
        };
        ui.painter().rect_stroke(rect, CornerRadius::same(radius), Stroke::new(1.0_f32, border_col), StrokeKind::Inside);
    }
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(size), text_col);
    resp
}

fn pill(ui: &mut Ui, text: &str, primary: bool, pal: &Palette) -> egui::Response {
    button(ui, text, if primary { Look::Primary } else { Look::Soft }, 14.0, 38.0, 20, 0.0, pal)
}

fn choice(ui: &mut Ui, text: &str, on: bool, pal: &Palette) -> egui::Response {
    button(ui, text, Look::Choice(on), 13.5, 34.0, 18, 0.0, pal)
}

/// Sleek pill toggle switch with smooth thumb animation.
fn toggle_switch(ui: &mut Ui, on: &mut bool, animated: bool, pal: &Palette) -> bool {
    let desired = Vec2::new(46.0, 24.0);
    let (rect, mut resp) = ui.allocate_exact_size(desired, Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let mut changed = false;
    if resp.clicked() {
        *on = !*on;
        changed = true;
        resp.mark_changed();
    }
    let t = if animated {
        ui.ctx().animate_bool_with_time(resp.id, *on, 0.14)
    } else if *on {
        1.0
    } else {
        0.0
    };
    let bg = lerp_color(pal.card_hi, pal.accent_a, t);
    ui.painter().rect_filled(rect, CornerRadius::same(12), bg);
    ui.painter().rect_stroke(rect, CornerRadius::same(12), Stroke::new(1.0_f32, lerp_color(pal.outline, pal.accent_b, t * 0.7)), StrokeKind::Inside);
    let cx = rect.left() + 12.0 + t * (rect.width() - 24.0);
    let thumb = lerp_color(contrast(pal.card_hi), contrast(pal.accent_a), t);
    ui.painter().circle_filled(egui::pos2(cx, rect.center().y), 8.5, thumb);
    changed
}

/// Renders a stacked color bar visualizing disk usage across cache buckets.
fn cache_visualizer(ui: &mut Ui, buckets: &[(&'static str, PathBuf, u64)], pal: &Palette) {
    let total: u64 = buckets.iter().map(|b| b.2).sum();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 12.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(6), pal.card_hi);
    if total == 0 {
        return;
    }
    let colors = [
        pal.accent_a,
        pal.accent_b,
        Color32::from_rgb(56, 189, 248),
        Color32::from_rgb(74, 222, 128),
        Color32::from_rgb(251, 191, 36),
    ];
    let mut x = rect.left();
    for (i, (_, _, bytes)) in buckets.iter().enumerate() {
        if *bytes == 0 {
            continue;
        }
        let w = ((*bytes as f32 / total as f32) * rect.width()).max(4.0).min(rect.right() - x);
        if w > 0.5 {
            let seg = Rect::from_min_max(egui::pos2(x, rect.top()), egui::pos2(x + w, rect.bottom()));
            p.rect_filled(seg, CornerRadius::same(4), colors[i % colors.len()]);
            x += w;
        }
    }
}

fn card() -> Frame {
    Frame::new().corner_radius(CornerRadius::same(22)).inner_margin(Margin::same(20))
}

fn heading(ui: &mut Ui, text: &str, sub: &str, pal: &Palette) {
    ui.label(RichText::new(text).size(24.0).color(pal.text));
    if !sub.is_empty() {
        ui.label(RichText::new(sub).size(13.0).color(pal.muted));
    }
    ui.add_space(10.0);
}

fn draw_icon(p: &egui::Painter, c: egui::Pos2, tab: Tab, col: Color32) {
    let s = Stroke::new(1.8_f32, col);
    match tab {
        Tab::Play => {
            p.add(egui::Shape::closed_line(
                vec![c + Vec2::new(-5.0, -8.0), c + Vec2::new(-5.0, 8.0), c + Vec2::new(8.0, 0.0)],
                s,
            ));
        }
        Tab::Setup => {
            p.rect_stroke(Rect::from_center_size(c + Vec2::new(0.0, 4.0), Vec2::new(18.0, 11.0)), CornerRadius::same(3), s, StrokeKind::Middle);
            p.line_segment([c + Vec2::new(0.0, -9.0), c + Vec2::new(0.0, 3.0)], s);
            p.line_segment([c + Vec2::new(-4.0, -1.0), c + Vec2::new(0.0, 3.0)], s);
            p.line_segment([c + Vec2::new(4.0, -1.0), c + Vec2::new(0.0, 3.0)], s);
        }
        Tab::Graphics => {
            p.rect_stroke(Rect::from_center_size(c - Vec2::new(0.0, 2.0), Vec2::new(20.0, 13.0)), CornerRadius::same(3), s, StrokeKind::Middle);
            p.line_segment([c + Vec2::new(-5.0, 9.0), c + Vec2::new(5.0, 9.0)], s);
        }
        Tab::Mods => {
            // Crisp modular 2x2 tile icon matching the minimalist rail stroke style.
            for (dx, dy) in [(-4.5, -4.5), (4.5, -4.5), (-4.5, 4.5), (4.5, 4.5)] {
                p.rect_stroke(
                    Rect::from_center_size(c + Vec2::new(dx, dy), Vec2::splat(6.5)),
                    CornerRadius::same(2),
                    s,
                    StrokeKind::Middle,
                );
            }
        }
        Tab::Saves => {
            p.rect_stroke(Rect::from_center_size(c, Vec2::new(16.0, 16.0)), CornerRadius::same(2), s, StrokeKind::Middle);
            p.rect_stroke(Rect::from_center_size(c + Vec2::new(0.0, -4.5), Vec2::new(8.0, 5.0)), CornerRadius::same(1), s, StrokeKind::Middle);
            p.rect_stroke(Rect::from_center_size(c + Vec2::new(0.0, 4.0), Vec2::new(10.0, 6.0)), CornerRadius::same(1), s, StrokeKind::Middle);
        }
        Tab::Controls => {
            p.rect_stroke(Rect::from_center_size(c, Vec2::new(22.0, 13.0)), CornerRadius::same(6), s, StrokeKind::Middle);
            p.line_segment([c + Vec2::new(-6.0, 0.0), c + Vec2::new(-2.0, 0.0)], s);
            p.line_segment([c + Vec2::new(-4.0, -2.0), c + Vec2::new(-4.0, 2.0)], s);
            p.circle_filled(c + Vec2::new(5.0, 0.0), 1.8, col);
        }
        Tab::Logs => {
            for dy in [-6.0, 0.0, 6.0] {
                p.line_segment([c + Vec2::new(-9.0, dy), c + Vec2::new(9.0, dy)], s);
            }
        }
        Tab::Settings => {
            p.circle_stroke(c, 8.0, s);
            p.circle_filled(c, 2.5, col);
        }
    }
}

/// The Infinite mark: two linked rings that respond gently on hover (0% idle CPU/GPU).
fn logo(ui: &mut Ui, pal: &Palette, animated: bool) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(54.0), Sense::hover());
    let c = rect.center();
    let hov = if animated {
        ui.ctx().animate_bool_with_time(egui::Id::new("logo_hov"), resp.hovered(), 0.22)
    } else {
        0.0
    };
    let t = hov * 1.4;
    let p = ui.painter();
    let (a, b) = (pal.accent_a, pal.accent_b);
    let spread = |x: Color32| x.r().max(x.g()).max(x.b()) - x.r().min(x.g()).min(x.b());
    let neutral = spread(a) < 24 && spread(b) < 24;
    let r = 27.0_f32;
    let ring_col;
    if neutral {
        p.circle_filled(c, r, pal.card);
        p.circle_stroke(c, r - 0.75, Stroke::new(1.5_f32, with_alpha(pal.text, 70)));
        ring_col = pal.text;
    } else {
        // Soft neon halo behind the Infinite emblem
        p.circle_filled(c, r + 5.0, with_alpha(a, (24.0 + hov * 24.0) as u8));
        let mut mesh = egui::Mesh::default();
        let segs = 36usize;
        mesh.colored_vertex(c, lerp_color(a, b, 0.5));
        for i in 0..=segs {
            let ang = (i as f32) * std::f32::consts::TAU / (segs as f32);
            let pos = c + Vec2::new(ang.cos() * r, ang.sin() * r);
            let mix = 0.5 + 0.5 * (ang - t * 0.7).sin();
            mesh.colored_vertex(pos, lerp_color(a, b, mix));
        }
        for i in 1..=segs {
            mesh.add_triangle(0, i as u32, (i + 1) as u32);
        }
        p.add(egui::Shape::mesh(mesh));
        ring_col = contrast(lerp_color(a, b, 0.5));
    }
    let sep = 6.5 + 0.8 * hov;
    let s = Stroke::new(2.6_f32, ring_col);
    p.circle_stroke(c - Vec2::new(sep, 0.0), 8.0, s);
    p.circle_stroke(c + Vec2::new(sep, 0.0), 8.0, s);
}

fn fmt_time(secs: u64) -> String {
    if secs >= 3600 { format!("{}h {}m", secs / 3600, (secs % 3600) / 60) } else { format!("{}m", secs / 60) }
}

/// Theme-accented live FPS / frame-time sparkline matching the launcher's card aesthetic.
fn telemetry_sparkline(ui: &mut Ui, tracker: &TelemetryTracker, pal: &Palette) {
    let h = 44.0;
    let w = ui.available_width().max(180.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(10), pal.card_hi);
    p.rect_stroke(rect, CornerRadius::same(10), Stroke::new(1.0_f32, with_alpha(pal.outline, 120)), StrokeKind::Inside);
    if tracker.samples.len() < 2 {
        return;
    }
    let inner = rect.shrink2(Vec2::new(8.0, 6.0));
    let max_fps = tracker.samples.iter().map(|s| s.fps).fold(60.0_f32, f32::max).max(60.0);
    // Reference 60 fps guide line
    let y60 = inner.bottom() - (60.0 / max_fps).clamp(0.0, 1.0) * inner.height();
    p.line_segment(
        [egui::pos2(inner.left(), y60), egui::pos2(inner.right(), y60)],
        Stroke::new(1.0_f32, with_alpha(pal.muted, 70)),
    );
    let n = tracker.samples.len();
    let step = inner.width() / (n - 1) as f32;
    let mut pts = Vec::with_capacity(n);
    for (i, s) in tracker.samples.iter().enumerate() {
        let x = inner.left() + i as f32 * step;
        let y = inner.bottom() - (s.fps / max_fps).clamp(0.0, 1.0) * inner.height();
        pts.push(egui::pos2(x, y));
    }
    let col = lerp_color(pal.accent_a, pal.accent_b, 0.45);
    p.add(egui::Shape::line(pts.clone(), Stroke::new(4.5_f32, with_alpha(col, 48))));
    for pair in pts.windows(2) {
        p.line_segment([pair[0], pair[1]], Stroke::new(2.0_f32, col));
    }
    if let Some(&last) = pts.last() {
        p.circle_filled(last, 3.0, pal.accent_b);
    }
}

impl LauncherApp {
    pub fn new(directives: LaunchDirectives, egui_ctx: egui::Context) -> Self {
        let mut config = AppConfig::load();
        if let Some(prof) = directives.profile_override {
            config.profile = prof;
        }
        let repaired_bin = backend::repair_nested_bin(&config.install_dir);
        let (log_tx, log_rx) = mpsc::channel();
        backend::push_log(&log_tx, LogKind::Info, format!("Ready on {} ({}).", std::env::consts::OS, std::env::consts::ARCH));
        if repaired_bin {
            backend::push_log(&log_tx, LogKind::Setup, "Repaired nested bin/bin/ runtime layout automatically.");
        }
        backend::cleanup_old_launcher_binary();
        let latest: Arc<Mutex<Option<ReleaseInfo>>> = Arc::new(Mutex::new(None));
        let releases: Arc<Mutex<Vec<ReleaseInfo>>> = Arc::new(Mutex::new(Vec::new()));
        let launcher_latest: Arc<Mutex<Option<ReleaseInfo>>> = Arc::new(Mutex::new(None));
        let launcher_updating = Arc::new(AtomicBool::new(false));
        let launcher_checking = Arc::new(AtomicBool::new(false));
        let (launcher_update_tx, launcher_update_rx) = mpsc::channel();
        let upscaler_latest: Arc<Mutex<[Option<String>; 7]>> = Arc::new(Mutex::new([None, None, None, None, None, None, None]));
        let mod_menu_latest: Arc<Mutex<[Option<String>; 2]>> = Arc::new(Mutex::new([None, None]));
        let installing = Arc::new(AtomicBool::new(false));
        let warming_shaders = Arc::new(AtomicBool::new(false));
        let mod_busy = Arc::new(AtomicBool::new(false));
        {
            let (cfg, slot, rels_slot, tx, busy, up_slot, menu_slot, ctx) = (
                config.clone(),
                latest.clone(),
                releases.clone(),
                log_tx.clone(),
                installing.clone(),
                upscaler_latest.clone(),
                mod_menu_latest.clone(),
                egui_ctx.clone(),
            );
            let launcher_slot = launcher_latest.clone();
            let l_updating = launcher_updating.clone();
            let l_tx = launcher_update_tx.clone();
            std::thread::spawn(move || {
                let tok = backend::resolve_token(&cfg.github_token);
                let l_rel = backend::latest_release(crate::config::LAUNCHER_REPO, tok.as_deref());
                let l_newer = l_rel
                    .as_ref()
                    .is_some_and(|r| backend::is_newer(&r.tag_name, env!("CARGO_PKG_VERSION")));
                *launcher_slot.lock().unwrap_or_else(|e| e.into_inner()) = l_rel.clone();
                ctx.request_repaint();
                if l_newer && cfg.auto_update_launcher {
                    if let Some(rel) = l_rel {
                        if !l_updating.swap(true, Ordering::AcqRel) {
                            let tag = rel.tag_name.clone();
                            let res = backend::update_launcher(&rel, tok.as_deref(), &tx)
                                .map(|exe| (tag, exe));
                            let _ = l_tx.send(res);
                            l_updating.store(false, Ordering::Release);
                            ctx.request_repaint();
                        }
                    }
                }
                let all_rels = backend::fetch_releases(&cfg.release_repo, tok.as_deref()).unwrap_or_default();
                let rel = all_rels.first().cloned();
                let newer = match (&rel, cfg.installed_version()) {
                    (Some(r), Some(have)) => backend::is_newer(&r.tag_name, &have),
                    _ => false,
                };
                *rels_slot.lock().unwrap_or_else(|e| e.into_inner()) = all_rels;
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = rel;
                ctx.request_repaint();
                if newer && cfg.auto_update {
                    backend::push_log(&tx, LogKind::Setup, "Auto update: installing newest release.");
                    backend::install_latest(cfg, tx, busy);
                    ctx.request_repaint();
                }
                for (i, kind) in backend::UpscalerKind::ALL.iter().enumerate() {
                    if kind.tracks_latest_release()
                        && let Some(r) = backend::latest_release(kind.repo(), tok.as_deref())
                    {
                        up_slot.lock().unwrap_or_else(|e| e.into_inner())[i] = Some(r.tag_name);
                        ctx.request_repaint();
                    }
                }
                for (i, mk) in ModMenuKind::ALL.iter().enumerate() {
                    if let Ok(r) = mods::fetch_latest_menu(*mk, tok.as_deref()) {
                        menu_slot.lock().unwrap_or_else(|e| e.into_inner())[i] = Some(r.tag_name);
                        ctx.request_repaint();
                    }
                }
            });
        }
        // Run slow startup probes (nvidia-smi, RAM/disk, play.log tail) off the UI thread so the window opens instantly.
        let (startup_tx, startup_rx) = mpsc::channel();
        {
            let install_dir = config.install_dir.clone();
            let play_log = config.install_dir.join("logs").join("play.log");
            let ctx = egui_ctx.clone();
            std::thread::spawn(move || {
                let hardware = HardwareInfo::detect(&install_dir);
                let mut telemetry = TelemetryTracker::default();
                telemetry.load_from_log(&play_log);
                let _ = startup_tx.send(StartupSnapshot { hardware, telemetry });
                ctx.request_repaint();
            });
        }
        let bindings_text = backend::read_bindings(&config);
        let budget_text = if config.stream_budget == "default" { String::new() } else { config.stream_budget.clone() };
        let card_budget_text = if config.card_budget_mb == "default" { String::new() } else { config.card_budget_mb.clone() };
        let (proton_tx, proton_rx) = mpsc::channel();
        let (prebuilt_tx, prebuilt_rx) = mpsc::channel();
        let (disk_tx, disk_rx) = mpsc::channel();
        let (cache_tx, cache_rx) = mpsc::channel();
        let (saves_tx, saves_rx) = mpsc::channel();
        let (crash_tx, crash_rx) = mpsc::channel();
        let cached_game_found = config.game_found();
        let cached_installed = config.installed();
        let cached_shaders_ok = config.shader_replace_present();
        let cached_version = config.installed_version();
        let rollback_version = backend::has_rollback(&config);
        let cached_upscalers = [
            backend::upscaler_version(&config, backend::UpscalerKind::Dlss),
            backend::upscaler_version(&config, backend::UpscalerKind::DlssRr),
            backend::upscaler_version(&config, backend::UpscalerKind::DlssLateWarp),
            backend::upscaler_version(&config, backend::UpscalerKind::Fsr),
            backend::upscaler_version(&config, backend::UpscalerKind::Streamline),
            backend::upscaler_version(&config, backend::UpscalerKind::DlssNrRtx50),
            backend::upscaler_version(&config, backend::UpscalerKind::DlssNrCompat),
        ];
        let mod_entries = mods::list_mods(&config.install_dir);
        let mod_menu_statuses = [
            mods::menu_status(&config.install_dir, ModMenuKind::Menyoo),
            mods::menu_status(&config.install_dir, ModMenuKind::Kerosene),
        ];
        let start_tab = directives.initial_tab.unwrap_or(Tab::Play);
        let mut app = Self {
            config,
            tab: start_tab,
            prev_tab: start_tab,
            tab_switched_at: -1.0,
            wine_ok: !cfg!(target_os = "linux"),
            running: Arc::new(Mutex::new(None)),
            installing,
            log_tx,
            log_rx,
            logs: VecDeque::new(),
            log_filter: None,
            log_search: String::new(),
            log_auto_scroll: true,
            stats: backend::load_stats(),
            latest,
            releases,
            selected_notes_idx: 0,
            selected_install_tag: String::new(),
            warming_shaders,
            mod_entries,
            mod_menu_statuses,
            mod_menu_latest,
            mod_busy,
            was_mod_busy: false,
            mod_status: String::new(),
            shortcut_status: String::new(),
            exit_on_close: directives.exit_on_close,
            pending_auto_play: directives.auto_play,
            minimized_for_game: false,
            cached_shaders_ok,
            launcher_latest,
            launcher_updating,
            launcher_checking,
            launcher_update_tx,
            launcher_update_rx,
            launcher_update_status: String::new(),
            launcher_restart_exe: None,
            upscaler_latest,
            bindings_text,
            budget_text,
            card_budget_text,
            save_name: String::new(),
            save_notes: String::new(),
            save_include_settings: true,
            save_status: String::new(),
            live_saves: None,
            save_backups: Vec::new(),
            standalone_saves: None,
            has_deleted_saves: false,
            other_port_saves: Vec::new(),
            achievements: (0, Vec::new()),
            hardware: HardwareInfo::placeholder(),
            telemetry: TelemetryTracker::default(),
            auto_tune_msg: String::new(),
            cached_game_found,
            cached_installed,
            cached_version,
            rollback_version,
            cached_upscalers,
            cached_buckets: Vec::new(),
            cached_cache_mb: 0,
            crash_tx,
            crash_rx,
            last_crash: None,
            confirm_stop: false,
            proton_tx,
            proton_rx,
            was_installing: false,
            wallpaper_tex: None,
            selected_prebuilt: 0,
            prebuilt_busy: Arc::new(AtomicBool::new(false)),
            prebuilt_tx,
            prebuilt_rx,
            preset_name_input: String::new(),
            preset_panel_open: false,
            preset_status: String::new(),
            egui_ctx,
            disk_scan_busy: Arc::new(AtomicBool::new(false)),
            disk_tx,
            disk_rx,
            cache_scan_busy: Arc::new(AtomicBool::new(false)),
            cache_tx,
            cache_rx,
            last_cache_scan: None,
            saves_scan_busy: Arc::new(AtomicBool::new(false)),
            saves_tx,
            saves_rx,
            startup_rx,
            wallpaper_attempted_key: None,
            applied_theme: None,
        };
        app.refresh_disk_state();
        if start_tab == Tab::Settings {
            app.refresh_cache_buckets();
        }
        app.refresh_saves();
        app
    }

    fn ensure_wallpaper_texture(&mut self, ctx: &egui::Context) -> (Option<egui::TextureHandle>, Option<MonetSeed>) {
        // Master OLED Black turns off wallpaper completely (pure #000000).
        let show_wp = self.config.theme.wallpaper && !self.config.theme.oled;
        if !show_wp && !self.config.theme.monet_enabled {
            return (None, None);
        }
        let key = match self.config.theme.wallpaper_preset {
            WallpaperPreset::Custom => format!("custom:{}", self.config.theme.custom_wallpaper),
            p => format!("preset:{}", p.label()),
        };
        let needs_load = self.wallpaper_attempted_key.as_deref() != Some(key.as_str());
        if needs_load {
            self.wallpaper_attempted_key = Some(key.clone());
            let loaded = match self.config.theme.wallpaper_preset {
                WallpaperPreset::Custom => {
                    let p = PathBuf::from(&self.config.theme.custom_wallpaper);
                    if p.as_os_str().is_empty() {
                        None
                    } else {
                        std::fs::read(&p)
                            .ok()
                            .and_then(|bytes| load_wallpaper_and_seed(ctx, &key, &bytes))
                    }
                }
                preset => preset
                    .embedded_bytes()
                    .and_then(|bytes| load_wallpaper_and_seed(ctx, &key, bytes)),
            };
            self.wallpaper_tex = loaded.map(|(tex, seed)| (key, tex, seed));
        }
        match &self.wallpaper_tex {
            Some((_, tex, seed)) => (show_wp.then(|| tex.clone()), Some(*seed)),
            None => (None, None),
        }
    }

    /// Fast, non-blocking build/install/game/upscaler/wine status refresh.
    /// Never walks the multi-thousand-file shader/pipeline cache directory.
    fn refresh_disk_state(&mut self) {
        if self.disk_scan_busy.swap(true, Ordering::AcqRel) {
            return;
        }
        let cfg = self.config.clone();
        let tx = self.disk_tx.clone();
        let busy = self.disk_scan_busy.clone();
        let ctx = self.egui_ctx.clone();
        std::thread::spawn(move || {
            let snap = DiskStateSnapshot {
                game_found: cfg.game_found(),
                installed: cfg.installed(),
                shaders_ok: cfg.shader_replace_present(),
                version: cfg.installed_version(),
                rollback_ver: backend::has_rollback(&cfg),
                upscalers: [
                    backend::upscaler_version(&cfg, backend::UpscalerKind::Dlss),
                    backend::upscaler_version(&cfg, backend::UpscalerKind::DlssRr),
                    backend::upscaler_version(&cfg, backend::UpscalerKind::DlssLateWarp),
                    backend::upscaler_version(&cfg, backend::UpscalerKind::Fsr),
                    backend::upscaler_version(&cfg, backend::UpscalerKind::Streamline),
                    backend::upscaler_version(&cfg, backend::UpscalerKind::DlssNrRtx50),
                    backend::upscaler_version(&cfg, backend::UpscalerKind::DlssNrCompat),
                ],
                buckets: None,
                wine_ok: backend::wine_available(&cfg.linux.wine_binary),
            };
            let _ = tx.send(snap);
            busy.store(false, Ordering::Release);
            ctx.request_repaint();
        });
    }

    /// Walks `<install_dir>/cache/` on its own background thread (only needed on the Settings tab).
    fn refresh_cache_buckets(&mut self) {
        if self.cache_scan_busy.swap(true, Ordering::AcqRel) {
            return;
        }
        self.last_cache_scan = Some(Instant::now());
        let cfg = self.config.clone();
        let tx = self.cache_tx.clone();
        let busy = self.cache_scan_busy.clone();
        let ctx = self.egui_ctx.clone();
        std::thread::spawn(move || {
            let buckets = backend::cache_buckets(&cfg);
            let _ = tx.send(buckets);
            busy.store(false, Ordering::Release);
            ctx.request_repaint();
        });
    }

    fn start_proton_download(&mut self) {
        if self.installing.load(Ordering::Acquire) {
            return;
        }
        let cfg = self.config.clone();
        let tx = self.log_tx.clone();
        let busy = self.installing.clone();
        let done_tx = self.proton_tx.clone();
        std::thread::spawn(move || backend::download_ge_proton(cfg, tx, busy, done_tx));
        self.tab = Tab::Logs;
    }

    fn refresh_saves(&mut self) {
        if self.saves_scan_busy.swap(true, Ordering::AcqRel) {
            return;
        }
        let cfg = self.config.clone();
        let tx = self.saves_tx.clone();
        let busy = self.saves_scan_busy.clone();
        let ctx = self.egui_ctx.clone();
        std::thread::spawn(move || {
            let snap = SavesSnapshot {
                live_saves: saves::inspect_live_saves(&cfg),
                save_backups: saves::list_backups(&cfg),
                standalone_saves: saves::detect_standalone_saves(&cfg),
                has_deleted: saves::has_deleted_backups(&cfg),
                achievements: saves::load_achievements(&cfg),
            };
            let _ = tx.send(snap);
            busy.store(false, Ordering::Release);
            ctx.request_repaint();
        });
    }

    fn is_running(&self) -> bool {
        self.running.lock().unwrap_or_else(|e| e.into_inner()).is_some()
    }

    fn update_available(&self) -> Option<String> {
        let latest = self.latest.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.tag_name.clone();
        let have = self.cached_version.as_deref()?;
        backend::is_newer(&latest, have).then_some(latest)
    }

    fn launcher_update(&self) -> Option<ReleaseInfo> {
        let rel = self.launcher_latest.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
        backend::is_newer(&rel.tag_name, env!("CARGO_PKG_VERSION")).then_some(rel)
    }

    fn check_launcher_update(&mut self) {
        if self.launcher_checking.swap(true, Ordering::AcqRel) {
            return;
        }
        self.launcher_update_status = "Checking for launcher updates...".to_string();
        let tok = backend::resolve_token(&self.config.github_token);
        let slot = self.launcher_latest.clone();
        let busy = self.launcher_checking.clone();
        let ctx = self.egui_ctx.clone();
        std::thread::spawn(move || {
            let rel = backend::latest_release(crate::config::LAUNCHER_REPO, tok.as_deref());
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = rel;
            busy.store(false, Ordering::Release);
            ctx.request_repaint();
        });
    }

    fn start_launcher_update(&mut self, rel: ReleaseInfo) {
        if self.launcher_updating.swap(true, Ordering::AcqRel) {
            return;
        }
        self.launcher_update_status = format!("Downloading launcher {}...", rel.tag_name);
        let tok = backend::resolve_token(&self.config.github_token);
        let log_tx = self.log_tx.clone();
        let done_tx = self.launcher_update_tx.clone();
        let busy = self.launcher_updating.clone();
        let ctx = self.egui_ctx.clone();
        std::thread::spawn(move || {
            let tag = rel.tag_name.clone();
            let res = backend::update_launcher(&rel, tok.as_deref(), &log_tx).map(|exe| (tag, exe));
            let _ = done_tx.send(res);
            busy.store(false, Ordering::Release);
            ctx.request_repaint();
        });
    }

    fn refresh_mods(&mut self) {
        self.mod_entries = mods::list_mods(&self.config.install_dir);
        self.mod_menu_statuses = [
            mods::menu_status(&self.config.install_dir, ModMenuKind::Menyoo),
            mods::menu_status(&self.config.install_dir, ModMenuKind::Kerosene),
        ];
    }

    fn start_game(&mut self) {
        self.warming_shaders.store(false, Ordering::Release);
        self.confirm_stop = false;
        let cfg = self.config.clone();
        let (child, tx, crash_tx) = (self.running.clone(), self.log_tx.clone(), self.crash_tx.clone());
        std::thread::spawn(move || backend::launch_game(cfg, child, tx, crash_tx));
        if self.config.minimize_on_play && !self.exit_on_close {
            self.minimized_for_game = true;
            self.egui_ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
    }

    fn start_shader_warmup(&mut self) {
        if self.is_running() {
            return;
        }
        self.warming_shaders.store(true, Ordering::Release);
        let cfg = self.config.clone();
        let (child, tx, warming) = (self.running.clone(), self.log_tx.clone(), self.warming_shaders.clone());
        std::thread::spawn(move || {
            backend::prepare_shaders(cfg, child, tx);
            warming.store(false, Ordering::Release);
        });
        self.tab = Tab::Logs;
    }

    fn start_install(&mut self) {
        self.start_install_tag(None);
    }

    fn start_install_tag(&mut self, tag: Option<String>) {
        if self.installing.load(Ordering::Acquire) {
            return;
        }
        let cfg = self.config.clone();
        let tx = self.log_tx.clone();
        let busy = self.installing.clone();
        std::thread::spawn(move || backend::install_release(cfg, tag, tx, busy));
        self.tab = Tab::Logs;
    }

    fn sidebar(&mut self, ui: &mut Ui, pal: &Palette) {
        let animated = self.config.theme.animations;
        ui.vertical_centered(|ui| {
            ui.add_space(16.0);
            logo(ui, pal, animated);
            ui.add_space(14.0);
            for tab in NAV {
                self.nav_item(ui, tab, pal);
                ui.add_space(4.0);
            }
        });
        ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
            ui.add_space(14.0);
            self.nav_item(ui, Tab::Settings, pal);
        });
    }

    fn nav_item(&mut self, ui: &mut Ui, tab: Tab, pal: &Palette) {
        let selected = self.tab == tab;
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(76.0, 62.0), Sense::click());
        let animated = ui.style().animation_time > 0.0;
        let sel_t = if animated {
            ui.ctx().animate_bool_with_time(egui::Id::new(("nav_sel", tab as u8)), selected, 0.16)
        } else if selected {
            1.0
        } else {
            0.0
        };
        let hov_t = if animated {
            ui.ctx().animate_bool_with_time(egui::Id::new(("nav_hov", tab as u8)), resp.hovered(), 0.12)
        } else if resp.hovered() {
            1.0
        } else {
            0.0
        };
        let w = 44.0 + 16.0 * sel_t.max(hov_t * 0.6);
        let pr = Rect::from_center_size(rect.center_top() + Vec2::new(0.0, 17.0), Vec2::new(w, 32.0));
        let bg_alpha = (sel_t.max(hov_t * 0.55) * 255.0) as u8;
        if bg_alpha > 0 {
            if hov_t > 0.01 {
                let glow = hov_t * 0.95 * pal.mix;
                draw_outer_glow(ui.painter(), pr, 16, lerp_color(pal.accent_a, pal.accent_b, 0.3), glow);
            }
            let base = lerp_color(pal.card_hi, pal.accent_a, sel_t * 0.38);
            let fill = Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), bg_alpha);
            ui.painter().rect_filled(pr, CornerRadius::same(16), fill);
        }
        if sel_t > 0.01 {
            let h = 26.0 * sel_t;
            let bar = Rect::from_center_size(egui::pos2(rect.left() + 3.0, pr.center().y), Vec2::new(4.0, h));
            ui.painter().rect_filled(bar, CornerRadius::same(3), lerp_color(pal.accent_a, pal.accent_b, 0.5));
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let fg = lerp_color(pal.muted, pal.text, sel_t.max(hov_t * 0.65));
        draw_icon(ui.painter(), pr.center(), tab, fg);
        ui.painter().text(
            rect.center_bottom() - Vec2::new(0.0, 10.0),
            Align2::CENTER_CENTER,
            tab.label(),
            FontId::proportional(11.5),
            fg,
        );
        if resp.clicked() {
            self.tab = tab;
        }
    }

    fn play_page(&mut self, ui: &mut Ui, pal: &Palette) {
        let running = self.is_running();
        let ready = self.cached_installed && self.cached_game_found;
        let (a, b) = (pal.accent_a, pal.accent_b);

        if let Some(exe) = self.launcher_restart_exe.clone() {
            card().fill(pal.card).inner_margin(Margin::symmetric(18, 10)).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Launcher update installed — restart to apply").size(14.0).color(pal.success));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if pill(ui, "Restart now", true, pal).clicked() {
                            if let Err(e) = backend::restart_launcher(&exe) {
                                self.launcher_update_status = e;
                            }
                        }
                    });
                });
            });
            ui.add_space(8.0);
        } else if let Some(rel) = self.launcher_update() {
            let updating = self.launcher_updating.load(Ordering::Acquire);
            card().fill(pal.card).inner_margin(Margin::symmetric(18, 10)).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Launcher {} is available", rel.tag_name)).size(14.0).color(pal.warning));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let label = if updating { "Updating..." } else { "Update now" };
                        if ui.add_enabled(!updating, |ui: &mut Ui| pill(ui, label, true, pal)).clicked() {
                            self.start_launcher_update(rel.clone());
                        }
                    });
                });
            });
            ui.add_space(8.0);
        }

        // Port-Gellhorn style Post-Crash / Stall Self-Healing Banner
        if let Some(report) = self.last_crash.clone() {
            card()
                .fill(pal.card)
                .stroke(Stroke::new(1.5_f32, pal.warning))
                .inner_margin(Margin::symmetric(18, 12))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    let tdr_tag = if report.world_entry_tdr { " [World-Entry TDR]" } else { "" };
                    ui.label(RichText::new(format!("Last session issue{tdr_tag}: {}", report.headline)).size(14.5).color(pal.warning));
                    ui.label(RichText::new(&report.detail).size(12.5).color(pal.muted));
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        if self.config.safe_mode < report.suggest_safe_mode
                            && pill(ui, "Apply Safe Mode", true, pal)
                                .on_hover_text("Disables experimental flags, trims kept mips to 256 MB, and sets AMD RT hold to 300 frames.")
                                .clicked()
                        {
                            self.config.safe_mode = report.suggest_safe_mode.max(1);
                            self.config.submit_ahead = "off".into();
                            self.config.hybrid_mem = "off".into();
                            self.config.driver_bg_low = false;
                            self.config.async_alloc_reset = false;
                            self.config.save();
                            backend::push_log(&self.log_tx, LogKind::Setup, "Safe Mode enabled.");
                        }
                        if self.config.safe_mode < 2
                            && pill(ui, "Max Compat (RT Off + DRED)", false, pal)
                                .on_hover_text("Also disables ray tracing and enables DRED crash telemetry.")
                                .clicked()
                        {
                            self.config.safe_mode = 2;
                            self.config.save();
                            backend::push_log(&self.log_tx, LogKind::Setup, "Max Compatibility Mode enabled (RT Off + DRED).");
                        }
                        if pill(ui, "Export Scrubbed Report", false, pal).clicked()
                            && let Some(dest) = rfd::FileDialog::new()
                                .set_file_name("infinite-diagnostics.zip")
                                .add_filter("Zip archive", &["zip"])
                                .save_file()
                        {
                            match backend::export_diagnostic_bundle(&self.config, &self.hardware, Some(&report), &dest) {
                                Ok(n) => backend::push_log(&self.log_tx, LogKind::Info, format!("Exported {n} scrubbed diagnostic files to {}", dest.display())),
                                Err(e) => backend::push_log(&self.log_tx, LogKind::Error, format!("Diagnostic export failed: {e}")),
                            }
                        }
                        if pill(ui, "Dismiss", false, pal).clicked() {
                            self.last_crash = None;
                        }
                    });
                });
            ui.add_space(8.0);
        } else if self.config.safe_mode > 0 {
            card()
                .fill(pal.card)
                .stroke(Stroke::new(1.0_f32, pal.warning))
                .inner_margin(Margin::symmetric(18, 10))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let lbl = if self.config.safe_mode >= 2 {
                            "Max Compatibility Mode active (RT Off + DRED, experimental flags off)"
                        } else {
                            "Safe Mode active (experimental flags off, RT hold 300, kept mips 256 MB)"
                        };
                        ui.label(RichText::new(lbl).size(13.0).color(pal.warning));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if pill(ui, "Back to Fast Mode", true, pal).clicked() {
                                self.config.safe_mode = 0;
                                self.config.save();
                                backend::push_log(&self.log_tx, LogKind::Setup, "Returned to normal Fast Mode.");
                            }
                        });
                    });
                });
            ui.add_space(8.0);
        }

        let hero = card()
            .fill(pal.card)
            .stroke(Stroke::new(1.0_f32, with_alpha(a, 70)))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.set_min_height(172.0);
                ui.label(
                    RichText::new(if ready { "INFINITE RUNNER  •  READY" } else { "INFINITE RUNNER  •  SETUP NEEDED" })
                        .size(11.5)
                        .color(lerp_color(a, b, 0.35)),
                );
                ui.add_space(4.0);
                ui.label(RichText::new("Play").size(38.0).color(pal.text));
                let ver = self.cached_version.clone().unwrap_or_else(|| "not installed".to_string());
                let res_label = if self.config.resolution == "default" { "Default res" } else { &self.config.resolution };
                ui.label(
                    RichText::new(format!(
                        "{ver}  \u{b7}  {}  \u{b7}  {res_label} @ {} fps",
                        self.config.profile.label(),
                        self.config.frame_rate
                    ))
                    .size(13.5)
                    .color(pal.muted),
                );
                ui.add_space(16.0);
                ui.horizontal_wrapped(|ui| {
                    if running {
                        let stop_lbl = if self.warming_shaders.load(Ordering::Acquire) { "Stop Warm-Up" } else { "Stop" };
                        if self.confirm_stop {
                            if button(ui, "End game now", Look::Danger, 14.0, 44.0, 22, 134.0, pal).clicked() {
                                self.confirm_stop = false;
                                backend::stop_game(&self.running, &self.log_tx);
                            }
                            if pill(ui, "Keep playing", false, pal).clicked() {
                                self.confirm_stop = false;
                            }
                        } else if button(ui, stop_lbl, Look::Danger, 15.0, 44.0, 22, 134.0, pal)
                            .on_hover_text("Stop the running process.")
                            .clicked()
                        {
                            if self.warming_shaders.load(Ordering::Acquire) {
                                backend::stop_game(&self.running, &self.log_tx);
                            } else {
                                self.confirm_stop = true;
                            }
                        }
                    } else {
                        let clicked = ui
                            .add_enabled_ui(ready, |ui| {
                                button(ui, "Play", Look::Hero, 16.0, 44.0, 22, 134.0, pal)
                                    .on_hover_text("Launch the game with your current settings.")
                            })
                            .inner
                            .clicked();
                        if clicked {
                            self.start_game();
                            self.tab = Tab::Logs;
                        }
                        if ready
                            && pill(ui, "Warm Up Shaders", false, pal)
                                .on_hover_text("Pre-compile gameplay shaders ahead of time (larp prepare-shaders) to eliminate first-run stutter.")
                                .clicked()
                        {
                            self.start_shader_warmup();
                        }
                    }
                    egui::ComboBox::from_id_salt("play_profile_combo")
                        .selected_text(self.config.profile.label())
                        .width(120.0)
                        .show_ui(ui, |ui| {
                            for p in [Profile::X, Profile::S] {
                                if ui.selectable_label(self.config.profile == p, p.label()).clicked() {
                                    self.config.profile = p;
                                    self.config.save();
                                }
                            }
                        })
                        .response
                        .on_hover_text("Profile X = higher visual targets; Profile S = lighter targets for lower VRAM.");
                    egui::ComboBox::from_id_salt("play_preset_combo")
                        .selected_text("Presets...")
                        .width(200.0)
                        .show_ui(ui, |ui| {
                            if !self.config.custom_presets.is_empty() {
                                ui.label(RichText::new("Saved").size(11.5).color(pal.muted));
                                let saved = self.config.custom_presets.clone();
                                for cp in &saved {
                                    if ui.selectable_label(false, format!("★  {}", cp.name)).clicked() {
                                        self.config.apply_custom_preset(cp);
                                        self.budget_text = if self.config.stream_budget == "default" { String::new() } else { self.config.stream_budget.clone() };
                                        self.card_budget_text = if self.config.card_budget_mb == "default" { String::new() } else { self.config.card_budget_mb.clone() };
                                        backend::write_options(&self.config);
                                        self.config.save();
                                        self.preset_status = format!("Loaded preset \"{}\".", cp.name);
                                        backend::push_log(&self.log_tx, LogKind::Info, self.preset_status.clone());
                                    }
                                }
                                ui.separator();
                            }
                            for preset in PerfPreset::ALL {
                                if ui.selectable_label(false, preset.label()).clicked() {
                                    self.config.apply_preset(preset);
                                    self.budget_text = if self.config.stream_budget == "default" { String::new() } else { self.config.stream_budget.clone() };
                                    self.card_budget_text = if self.config.card_budget_mb == "default" { String::new() } else { self.config.card_budget_mb.clone() };
                                    backend::write_options(&self.config);
                                    self.config.save();
                                    self.preset_status = format!("Applied preset: {}", preset.label());
                                    backend::push_log(&self.log_tx, LogKind::Info, self.preset_status.clone());
                                }
                            }
                            ui.separator();
                            if ui.selectable_label(false, "Custom (Browse file...)").clicked()
                                && let Some(path) = rfd::FileDialog::new().add_filter("Preset JSON", &["json"]).pick_file()
                            {
                                match std::fs::read_to_string(&path)
                                    .map_err(|e| e.to_string())
                                    .and_then(|s| serde_json::from_str::<crate::config::CustomPreset>(&s).map_err(|e| e.to_string()))
                                {
                                    Ok(cp) => {
                                        let name = cp.name.clone();
                                        self.config.apply_custom_preset(&cp);
                                        self.config.save_custom_preset(name.clone());
                                        self.budget_text = if self.config.stream_budget == "default" { String::new() } else { self.config.stream_budget.clone() };
                                        self.card_budget_text = if self.config.card_budget_mb == "default" { String::new() } else { self.config.card_budget_mb.clone() };
                                        backend::write_options(&self.config);
                                        self.config.save();
                                        self.preset_status = format!("Loaded custom preset \"{name}\".");
                                        backend::push_log(&self.log_tx, LogKind::Info, self.preset_status.clone());
                                    }
                                    Err(e) => {
                                        self.preset_status = format!("Load failed: {e}");
                                        backend::push_log(&self.log_tx, LogKind::Error, self.preset_status.clone());
                                    }
                                }
                            }
                        })
                        .response
                        .on_hover_text("Pick a preset or browse for a saved .json preset file.");
                    if pill(ui, if self.preset_panel_open { "Hide Presets" } else { "Save / Load Preset" }, false, pal)
                        .on_hover_text("Save, load, delete, or import/export custom graphics presets.")
                        .clicked()
                    {
                        self.preset_panel_open = !self.preset_panel_open;
                    }
                    if !ready {
                        ui.add_space(6.0);
                        if pill(ui, "Finish setup", false, pal).clicked() {
                            self.tab = Tab::Setup;
                        }
                    }
                });
                if !self.preset_status.is_empty() {
                    ui.add_space(6.0);
                    ui.label(RichText::new(&self.preset_status).size(12.0).color(pal.success));
                }
                if self.preset_panel_open {
                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.preset_name_input)
                                .hint_text("Preset name (e.g. 4K Couch 60)...")
                                .desired_width(240.0),
                        )
                        .on_hover_text("Name for your saved preset.");
                        if pill(ui, "Save Current", true, pal)
                            .on_hover_text("Save your current resolution, upscaler, FG, and VRAM settings.")
                            .clicked()
                        {
                            let name = if self.preset_name_input.trim().is_empty() {
                                format!(
                                    "{} {}fps",
                                    if self.config.resolution == "default" { "Default" } else { &self.config.resolution },
                                    self.config.frame_rate
                                )
                            } else {
                                self.preset_name_input.trim().to_string()
                            };
                            self.config.save_custom_preset(name.clone());
                            self.config.save();
                            self.preset_name_input.clear();
                            self.preset_status = format!("Saved preset \"{name}\".");
                            backend::push_log(&self.log_tx, LogKind::Info, self.preset_status.clone());
                        }
                        if pill(ui, "Import .json", false, pal)
                            .on_hover_text("Load and save a preset from a .json file.")
                            .clicked()
                            && let Some(path) = rfd::FileDialog::new().add_filter("Preset JSON", &["json"]).pick_file()
                        {
                            match std::fs::read_to_string(&path)
                                .map_err(|e| e.to_string())
                                .and_then(|s| serde_json::from_str::<crate::config::CustomPreset>(&s).map_err(|e| e.to_string()))
                            {
                                Ok(cp) => {
                                    let name = cp.name.clone();
                                    self.config.apply_custom_preset(&cp);
                                    self.config.save_custom_preset(name.clone());
                                    self.budget_text = if self.config.stream_budget == "default" { String::new() } else { self.config.stream_budget.clone() };
                                    self.card_budget_text = if self.config.card_budget_mb == "default" { String::new() } else { self.config.card_budget_mb.clone() };
                                    backend::write_options(&self.config);
                                    self.config.save();
                                    self.preset_status = format!("Imported & loaded preset \"{name}\".");
                                    backend::push_log(&self.log_tx, LogKind::Info, self.preset_status.clone());
                                }
                                Err(e) => {
                                    self.preset_status = format!("Import failed: {e}");
                                    backend::push_log(&self.log_tx, LogKind::Error, self.preset_status.clone());
                                }
                            }
                        }
                        if pill(ui, "Export .json", false, pal)
                            .on_hover_text("Export your current settings as a shareable .json preset file.")
                            .clicked()
                            && let Some(dest) = rfd::FileDialog::new()
                                .set_file_name("infinite-preset.json")
                                .add_filter("Preset JSON", &["json"])
                                .save_file()
                        {
                            let name = if self.preset_name_input.trim().is_empty() {
                                dest.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Custom Preset".into())
                            } else {
                                self.preset_name_input.trim().to_string()
                            };
                            let snap = self.config.snapshot_custom_preset(name.clone());
                            match serde_json::to_string_pretty(&snap).map_err(|e| e.to_string()).and_then(|j| std::fs::write(&dest, j).map_err(|e| e.to_string())) {
                                Ok(()) => {
                                    self.preset_status = format!("Exported preset \"{name}\" to {}.", dest.display());
                                    backend::push_log(&self.log_tx, LogKind::Info, self.preset_status.clone());
                                }
                                Err(e) => {
                                    self.preset_status = format!("Export failed: {e}");
                                    backend::push_log(&self.log_tx, LogKind::Error, self.preset_status.clone());
                                }
                            }
                        }
                    });
                    if !self.config.custom_presets.is_empty() {
                        ui.add_space(6.0);
                        let mut load_idx: Option<usize> = None;
                        let mut del_idx: Option<usize> = None;
                        ui.horizontal_wrapped(|ui| {
                            for (i, cp) in self.config.custom_presets.iter().enumerate() {
                                let tip = format!(
                                    "{} · {} @ {} fps · {} ({}) · FG {}",
                                    cp.profile.label(),
                                    cp.resolution,
                                    cp.frame_rate,
                                    cp.upscaler.to_uppercase(),
                                    cp.upscaler_scale,
                                    cp.frame_generation
                                );
                                if choice(ui, &cp.name, false, pal).on_hover_text(tip).clicked() {
                                    load_idx = Some(i);
                                }
                                if ui.small_button("×").on_hover_text("Delete this saved preset.").clicked() {
                                    del_idx = Some(i);
                                }
                                ui.add_space(4.0);
                            }
                        });
                        if let Some(i) = load_idx {
                            let cp = self.config.custom_presets[i].clone();
                            self.config.apply_custom_preset(&cp);
                            self.budget_text = if self.config.stream_budget == "default" { String::new() } else { self.config.stream_budget.clone() };
                            self.card_budget_text = if self.config.card_budget_mb == "default" { String::new() } else { self.config.card_budget_mb.clone() };
                            backend::write_options(&self.config);
                            self.config.save();
                            self.preset_status = format!("Loaded preset \"{}\".", cp.name);
                            backend::push_log(&self.log_tx, LogKind::Info, self.preset_status.clone());
                        }
                        if let Some(i) = del_idx {
                            let removed = self.config.custom_presets.remove(i);
                            self.config.save();
                            self.preset_status = format!("Deleted preset \"{}\".", removed.name);
                        }
                    }
                }
            });
        let hr = hero.response.rect;
        let line = Rect::from_min_max(egui::pos2(hr.left() + 26.0, hr.bottom() - 4.0), egui::pos2(hr.right() - 26.0, hr.bottom() - 2.0));
        let t_line = if self.config.theme.animations { ui.ctx().input(|i| i.time) as f32 } else { 0.0 };
        let mid = lerp_color(a, b, 0.5 + 0.5 * (t_line * 0.5).sin());
        let clear = with_alpha(mid, 0);
        let (l, r) = (Rect::from_min_max(line.min, egui::pos2(line.center().x, line.max.y)), Rect::from_min_max(egui::pos2(line.center().x, line.min.y), line.max));
        gradient_h(ui.painter(), l, clear, mid);
        gradient_h(ui.painter(), r, mid, clear);

        // 4K 60fps RT Hardware Readiness Advisor Card
        ui.add_space(12.0);
        card()
            .fill(pal.card)
            .stroke(Stroke::new(1.0_f32, with_alpha(pal.outline, 130)))
            .inner_margin(Margin::symmetric(18, 14))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        let tier = self.hardware.readiness();
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("4K RT Rig Advisor").size(15.0).color(pal.text));
                            ui.label(RichText::new(format!("•  {}", tier.label())).size(13.0).color(pal.accent_b));
                        });
                        let vram_txt = if self.hardware.vram_mb > 0 {
                            format!("{:.1} GB VRAM", self.hardware.vram_mb as f32 / 1024.0)
                        } else {
                            "Auto VRAM".to_string()
                        };
                        let disk_txt = self
                            .hardware
                            .disk_free_gb
                            .map(|g| format!("  •  {g} GB free"))
                            .unwrap_or_default();
                        let drv_txt = if self.hardware.gpu_driver.is_empty() {
                            String::new()
                        } else {
                            format!(", drv {}", self.hardware.gpu_driver)
                        };
                        let laptop_txt = if self.hardware.is_laptop_gpu { " [Laptop]" } else { "" };
                        let gver_txt = self
                            .config
                            .game_version()
                            .map(|v| format!("  •  Game v{v}"))
                            .unwrap_or_default();
                        ui.label(
                            RichText::new(format!(
                                "{}{laptop_txt} ({vram_txt}{drv_txt})  •  {} ({} threads)  •  {} GB RAM ({} GB free){disk_txt}{gver_txt}",
                                self.hardware.gpu_name,
                                self.hardware.cpu_name,
                                self.hardware.cpu_threads,
                                self.hardware.ram_gb,
                                self.hardware.free_ram_gb
                            ))
                            .size(12.0)
                            .color(pal.muted),
                        );
                        if !self.hardware.avx2 {
                            ui.label(
                                RichText::new("Warning: AVX2 CPU instructions not detected — Infinite requires an AVX2-capable x86-64 CPU.")
                                    .size(11.5)
                                    .color(pal.danger),
                            );
                        }
                        if self.hardware.free_ram_gb > 0 && self.hardware.free_ram_gb < 12 && !self.hardware.top_ram_hogs.is_empty() {
                            let hogs: Vec<String> = self
                                .hardware
                                .top_ram_hogs
                                .iter()
                                .map(|(n, mb)| format!("{n} {:.1} GB", *mb as f32 / 1024.0))
                                .collect();
                            ui.label(
                                RichText::new(format!(
                                    "Low free RAM ({} GB free) — heavy apps: {}",
                                    self.hardware.free_ram_gb,
                                    hogs.join(", ")
                                ))
                                .size(11.5)
                                .color(pal.warning),
                            );
                        } else if self.hardware.ram_gb <= 16 && self.hardware.pagefile_total_gb > 0 && self.hardware.pagefile_total_gb < 16 {
                            ui.label(
                                RichText::new(format!(
                                    "Tip: 16 GB RAM detected with {} GB pagefile — a 16–32 GB pagefile prevents loading crashes.",
                                    self.hardware.pagefile_total_gb
                                ))
                                .size(11.5)
                                .color(pal.warning),
                            );
                        } else if self.hardware.disk_free_gb.is_some_and(|g| g < 10) {
                            ui.label(
                                RichText::new("Tip: Less than 10 GB free on the cache drive — shader warm-up needs headroom.")
                                    .size(11.5)
                                    .color(pal.warning),
                            );
                        }
                        if !self.achievements.1.is_empty() {
                            ui.label(
                                RichText::new(format!(
                                    "Offline Achievements: {} unlocked ({} tracked)",
                                    self.achievements.0,
                                    self.achievements.1.len()
                                ))
                                .size(11.5)
                                .color(pal.success),
                            );
                        }
                        if !self.telemetry.samples.is_empty() {
                            ui.label(
                                RichText::new(format!(
                                    "Last session telemetry: {:.1} avg FPS  •  {:.1} 1% low  •  ({} samples)",
                                    self.telemetry.avg_fps(),
                                    self.telemetry.one_percent_low(),
                                    self.telemetry.samples.len()
                                ))
                                .size(11.5)
                                .color(pal.accent_a),
                            );
                        }
                        if !self.auto_tune_msg.is_empty() {
                            ui.label(RichText::new(&self.auto_tune_msg).size(12.0).color(pal.success));
                        }
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if pill(ui, "Auto-Tune for My PC", true, pal)
                            .on_hover_text("Picks the best resolution, upscaler, and VRAM settings for your GPU.")
                            .clicked()
                        {
                            let msg = self.hardware.apply_auto_tune(&mut self.config);
                            self.budget_text = if self.config.stream_budget == "default" {
                                String::new()
                            } else {
                                self.config.stream_budget.clone()
                            };
                            backend::write_options(&self.config);
                            self.config.save();
                            backend::push_log(&self.log_tx, LogKind::Info, msg.clone());
                            self.auto_tune_msg = msg;
                        }
                    });
                });
            });

        ui.add_space(14.0);
        let stats = [
            (fmt_time(self.stats.play_secs), "Play time"),
            (self.stats.launches.to_string(), "Launches"),
            (self.stats.last_played.clone().unwrap_or_else(|| "Never".into()), "Last played"),
            (format!("{} fps", self.config.frame_rate), "Target"),
        ];
        ui.columns(4, |cols| {
            for (i, (value, label)) in stats.iter().enumerate() {
                let stat = card().fill(pal.card).inner_margin(Margin::same(16)).show(&mut cols[i], |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
                        ui.painter().circle_filled(r.center(), 22.0, pal.card_hi);
                        ui.painter().circle_filled(r.center(), 6.0, lerp_color(a, b, i as f32 / 3.0));
                        ui.vertical(|ui| {
                            ui.label(RichText::new(value).size(17.0).color(pal.text));
                            ui.label(RichText::new(*label).size(12.5).color(pal.muted));
                        });
                    });
                });
                hover_outline(&cols[i], stat.response.rect, 22, pal, ("stat", i));
            }
        });

        ui.add_space(14.0);
        ui.label(RichText::new("Checklist").size(20.0).color(pal.text));
        ui.add_space(6.0);
        let upd = self.update_available();
        let is_installing = self.installing.load(Ordering::Acquire);
        let mut rows: Vec<(String, bool, Tab, bool)> = vec![
            ("Game folder configured".to_string(), self.cached_game_found, Tab::Setup, false),
            (
                if self.cached_installed && !self.cached_shaders_ok {
                    "Runtime installed (missing shader-replace/ — reinstall or repair)".to_string()
                } else {
                    "Runtime & compiled shaders installed".to_string()
                },
                self.cached_installed && self.cached_shaders_ok,
                Tab::Setup,
                false,
            ),
            (match &upd { Some(t) => format!("Up to date (update {t} available)"), None => "Up to date".into() }, upd.is_none() && self.cached_installed, Tab::Setup, false),
        ];
        if cfg!(target_os = "linux") {
            rows.push(("Wine / Proton found".to_string(), self.wine_ok, Tab::Settings, true));
        }
        for (row_i, (text, ok, target, is_wine)) in rows.into_iter().enumerate() {
            let row = card().fill(pal.card).inner_margin(Margin::symmetric(18, 12)).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 6.0, if ok { pal.success } else { pal.warning });
                    ui.label(RichText::new(text).size(14.0).color(pal.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if !ok {
                            if is_wine && cfg!(target_os = "linux") {
                                if ui.add_enabled_ui(!is_installing, |ui| pill(ui, "Download GE-Proton", true, pal)).inner.clicked() {
                                    self.start_proton_download();
                                }
                            }
                            if pill(ui, "Fix", false, pal).clicked() {
                                self.tab = target;
                            }
                        }
                    });
                });
            });
            hover_outline(ui, row.response.rect, 22, pal, ("row", row_i));
            ui.add_space(2.0);
        }
        ui.add_space(14.0);
        let all_rels = self.releases.lock().unwrap_or_else(|e| e.into_inner()).clone();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Release notes").size(20.0).color(pal.text));
            if all_rels.len() > 1 {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let idx = self.selected_notes_idx.min(all_rels.len().saturating_sub(1));
                    let sel_tag = all_rels.get(idx).map(|r| r.tag_name.as_str()).unwrap_or("Latest");
                    egui::ComboBox::from_id_salt("play_notes_ver")
                        .selected_text(sel_tag)
                        .width(120.0)
                        .show_ui(ui, |ui| {
                            for (i, rel) in all_rels.iter().take(12).enumerate() {
                                if ui.selectable_label(idx == i, &rel.tag_name).clicked() {
                                    self.selected_notes_idx = i;
                                }
                            }
                        });
                });
            }
        });
        ui.add_space(6.0);
        let shown_rel = all_rels
            .get(self.selected_notes_idx)
            .cloned()
            .or_else(|| self.latest.lock().unwrap_or_else(|e| e.into_inner()).clone());
        card().fill(pal.card).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            match shown_rel {
                Some(r) => {
                    ui.label(RichText::new(&r.tag_name).size(15.0).color(pal.text));
                    ui.label(RichText::new(r.body.unwrap_or_default().trim()).size(13.0).color(pal.muted));
                }
                None => {
                    ui.label(RichText::new("No release information yet (offline?).").size(13.0).color(pal.muted));
                }
            }
        });
        ui.add_space(8.0);
        ui.label(RichText::new("In game: F9 performance panel \u{b7} F10 settings menu (upscaler, frame generation, Reflex)").size(12.5).color(pal.muted));
    }

    fn setup_page(&mut self, ui: &mut Ui, pal: &Palette) {
        heading(ui, "Setup", "Three steps and you are in the game.", pal);
        let mut changed = false;

        card().fill(pal.card).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new("1  Game folder").size(16.0).color(pal.text));
            ui.label(RichText::new("Select the folder that contains your unpacked game files.").size(13.0).color(pal.muted));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let mut s = self.config.game_dir.to_string_lossy().into_owned();
                if ui.add(egui::TextEdit::singleline(&mut s).desired_width(480.0)).changed() {
                    self.config.game_dir = PathBuf::from(s);
                    changed = true;
                }
                if pill(ui, "Browse", false, pal).clicked()
                    && let Some(d) = rfd::FileDialog::new().pick_folder()
                {
                    self.config.game_dir = d;
                    changed = true;
                }
            });
            let (t, c) = if self.cached_game_found { ("Game found", pal.success) } else { ("Not found yet", pal.warning) };
            ui.label(RichText::new(t).size(13.0).color(c));
        });
        ui.add_space(12.0);

        let upd = self.update_available();
        let is_installing = self.installing.load(Ordering::Acquire);
        card().fill(pal.card).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new("2  Install runtime").size(16.0).color(pal.text));
            let ver = self.cached_version.clone();
            ui.label(
                RichText::new(match (&ver, &upd) {
                    (Some(v), Some(n)) => format!("Installed {v}; {n} is available."),
                    (Some(v), None) => format!("Installed {v}; you have the latest."),
                    (None, _) => "Downloads the newest release from GitHub.".to_string(),
                })
                .size(13.0)
                .color(pal.muted),
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                let label = if is_installing {
                    "Installing..."
                } else {
                    match (&ver, &upd) {
                        (None, _) => "Install",
                        (Some(_), Some(_)) => "Update",
                        (Some(_), None) => "Reinstall",
                    }
                };
                if ui.add_enabled_ui(!is_installing, |ui| pill(ui, label, true, pal).on_hover_text("Download and install the latest Infinite runtime release.")).inner.clicked() {
                    self.start_install();
                }
                let all_rels = self.releases.lock().unwrap_or_else(|e| e.into_inner()).clone();
                if !all_rels.is_empty() {
                    let sel = if self.selected_install_tag.is_empty() {
                        "Pick version...".to_string()
                    } else {
                        self.selected_install_tag.clone()
                    };
                    egui::ComboBox::from_id_salt("setup_ver_picker")
                        .selected_text(sel)
                        .width(135.0)
                        .show_ui(ui, |ui| {
                            for rel in all_rels.iter().take(12) {
                                if ui.selectable_label(self.selected_install_tag == rel.tag_name, &rel.tag_name).clicked() {
                                    self.selected_install_tag = rel.tag_name.clone();
                                }
                            }
                        })
                        .response
                        .on_hover_text("Select any release to install or roll back to.");
                    if !self.selected_install_tag.is_empty()
                        && ui.add_enabled_ui(!is_installing, |ui| pill(ui, "Install selected", false, pal)).inner.clicked()
                    {
                        let tag = self.selected_install_tag.clone();
                        self.start_install_tag(Some(tag));
                    }
                }
                if ui.add_enabled_ui(!is_installing, |ui| pill(ui, "Install from .zip", false, pal).on_hover_text("Install a local Infinite runtime .zip archive.")).inner.clicked()
                    && let Some(zip) = rfd::FileDialog::new().add_filter("Zip archive", &["zip"]).pick_file()
                {
                    let cfg = self.config.clone();
                    let tx = self.log_tx.clone();
                    let busy = self.installing.clone();
                    std::thread::spawn(move || backend::install_from_zip(cfg, zip, tx, busy));
                    self.tab = Tab::Logs;
                }
                if self.cached_installed
                    && self.cached_game_found
                    && !self.is_running()
                    && pill(ui, "Warm Up Shaders", false, pal)
                        .on_hover_text("Pre-compile gameplay shaders before playing (larp prepare-shaders).")
                        .clicked()
                {
                    self.start_shader_warmup();
                }
                if let Some(prev_ver) = self.rollback_version.clone()
                    && ui.add_enabled_ui(!is_installing, |ui| pill(ui, &format!("Roll back ({prev_ver})"), false, pal).on_hover_text("Instantly restore the previous Infinite runner & shader pack backed up before your last update.")).inner.clicked()
                {
                    match backend::rollback_engine(&self.config, &self.log_tx) {
                        Ok(_) => self.refresh_disk_state(),
                        Err(e) => backend::push_log(&self.log_tx, LogKind::Error, e),
                    }
                }
                let local_exe = PathBuf::from("/home/lemniscate/Work/infinite/target/x86_64-pc-windows-msvc/release/larp.exe");
                let local_sr = PathBuf::from("/home/lemniscate/Work/infinite/target/shader-replace");
                if local_exe.is_file()
                    && ui.add_enabled_ui(!is_installing, |ui| pill(ui, "Install Local Build (v1.2.0)", false, pal).on_hover_text("Copy your locally compiled Infinite v1.2.0 runner and promoted shaders directly into bin/.")).inner.clicked()
                {
                    match backend::install_local_build(&self.config, &local_exe, &local_sr, "v1.2.0-local", &self.log_tx) {
                        Ok(()) => self.refresh_disk_state(),
                        Err(e) => backend::push_log(&self.log_tx, LogKind::Error, e),
                    }
                }
                if pill(ui, "Open folder", false, pal).on_hover_text("Open the Infinite runtime install folder.").clicked() {
                    let _ = std::fs::create_dir_all(&self.config.install_dir);
                    let _ = open::that(&self.config.install_dir);
                }
            });
        });
        ui.add_space(12.0);

        card().fill(pal.card).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let is_win = cfg!(target_os = "windows");
            ui.label(RichText::new("3  Upscaler & Runtime Libraries").size(16.0).color(pal.text));
            let os_name = if is_win { "Windows" } else { "Linux / Proton" };
            ui.label(
                RichText::new(format!(
                    "Hardware-checked for {} ({os_name}). Incompatible runtimes are locked to keep bin/ clean and stable.",
                    self.hardware.gpu_name
                ))
                .size(13.0)
                .color(pal.muted),
            );
            ui.add_space(8.0);
            let latest_up = self.upscaler_latest.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let mut recommended_action = Vec::new();
            for (i, kind) in backend::UpscalerKind::ALL.iter().enumerate() {
                let suit = self.hardware.runtime_suitability(*kind, &self.config, is_win);
                let installed_ver = self.cached_upscalers[i].clone();
                let upstream = latest_up[i].as_deref();
                let has_update = suit.is_compatible()
                    && match (&installed_ver, upstream) {
                        (Some(have), Some(lat)) => have == "installed" || backend::is_newer(lat, have),
                        _ => false,
                    };
                if suit.is_recommended() && (installed_ver.is_none() || has_update) {
                    recommended_action.push(*kind);
                }
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                    let dot = if !suit.is_compatible() {
                        if installed_ver.is_some() { pal.warning } else { with_alpha(pal.muted, 110) }
                    } else {
                        match (&installed_ver, has_update) {
                            (None, _) if suit.is_recommended() => pal.accent_a,
                            (None, _) => pal.muted,
                            (Some(_), true) => pal.warning,
                            (Some(_), false) => pal.success,
                        }
                    };
                    ui.painter().circle_filled(r.center(), 5.0, dot);
                    let label_color = if suit.is_compatible() { pal.text } else { pal.muted };
                    ui.label(RichText::new(kind.label()).size(13.5).color(label_color));
                    let (badge_col, badge_bg) = match suit {
                        crate::system::RuntimeSuitability::Recommended(_) => (pal.success, with_alpha(pal.success, 26)),
                        crate::system::RuntimeSuitability::Optional(_) => (pal.muted, with_alpha(pal.muted, 24)),
                        crate::system::RuntimeSuitability::Incompatible(_) => (pal.warning, with_alpha(pal.warning, 24)),
                    };
                    Frame::NONE
                        .fill(badge_bg)
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(6, 2))
                        .show(ui, |ui| {
                            ui.label(RichText::new(suit.reason()).size(11.0).color(badge_col));
                        });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if !suit.is_compatible() {
                            if installed_ver.is_some() {
                                if ui
                                    .add_enabled_ui(!is_installing, |ui| {
                                        pill(ui, "Remove", false, pal)
                                            .on_hover_text("Remove this incompatible runtime DLL from bin/ to keep your install clean.")
                                    })
                                    .inner
                                    .clicked()
                                {
                                    backend::remove_upscaler(&self.config, *kind, &self.log_tx);
                                    self.refresh_disk_state();
                                }
                            } else {
                                ui.add_enabled_ui(false, |ui| {
                                    pill(ui, "Locked", false, pal)
                                        .on_disabled_hover_text(format!("Not supported on this system: {}", suit.reason()))
                                });
                            }
                        } else {
                            let btn_text = match (&installed_ver, has_update) {
                                (None, _) => "Download",
                                (Some(_), true) => "Update",
                                (Some(_), false) => "Reinstall",
                            };
                            if ui.add_enabled_ui(!is_installing, |ui| pill(ui, btn_text, false, pal)).inner.clicked() {
                                let cfg = self.config.clone();
                                let tx = self.log_tx.clone();
                                let busy = self.installing.clone();
                                let k = *kind;
                                std::thread::spawn(move || backend::download_upscalers(cfg, vec![k], tx, busy));
                                self.tab = Tab::Logs;
                            }
                        }
                        if let Some(have) = &installed_ver {
                            let status = if let Some(lat) = upstream && has_update {
                                format!("{have} -> {lat}")
                            } else {
                                have.clone()
                            };
                            let col = if !suit.is_compatible() || has_update { pal.warning } else { pal.success };
                            ui.label(RichText::new(status).size(12.5).color(col));
                        }
                    });
                });
                ui.add_space(4.0);
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if !recommended_action.is_empty()
                    && ui
                        .add_enabled_ui(!is_installing, |ui| {
                            pill(ui, "Download / Update Recommended", true, pal)
                                .on_hover_text("Installs only the recommended runtimes verified for your GPU and OS.")
                        })
                        .inner
                        .clicked()
                {
                    let cfg = self.config.clone();
                    let tx = self.log_tx.clone();
                    let busy = self.installing.clone();
                    std::thread::spawn(move || backend::download_upscalers(cfg, recommended_action, tx, busy));
                    self.tab = Tab::Logs;
                }
                if pill(ui, "Check updates", false, pal).clicked() {
                    let tok_cfg = self.config.github_token.clone();
                    let up_slot = self.upscaler_latest.clone();
                    let tx = self.log_tx.clone();
                    std::thread::spawn(move || {
                        let tok = backend::resolve_token(&tok_cfg);
                        for (i, kind) in backend::UpscalerKind::ALL.iter().enumerate() {
                            if kind.tracks_latest_release()
                                && let Some(r) = backend::latest_release(kind.repo(), tok.as_deref())
                            {
                                up_slot.lock().unwrap_or_else(|e| e.into_inner())[i] = Some(r.tag_name.clone());
                                backend::push_log(&tx, LogKind::Info, format!("{} latest: {}", kind.label(), r.tag_name));
                            }
                        }
                    });
                }
                if pill(ui, "Open bin folder", false, pal).clicked() {
                    let bin = self.config.install_dir.join("bin");
                    let _ = std::fs::create_dir_all(&bin);
                    let _ = open::that(bin);
                }
            });
        });
        if cfg!(target_os = "linux") {
            ui.add_space(12.0);
            card().fill(pal.card).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(RichText::new("4  Wine / GE-Proton (Linux)").size(16.0).color(pal.text));
                let status = if self.wine_ok {
                    format!("Detected: {}", self.config.linux.wine_binary)
                } else {
                    "Not detected — download the latest GE-Proton automatically in one click.".to_string()
                };
                ui.label(RichText::new(status).size(13.0).color(if self.wine_ok { pal.success } else { pal.warning }));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let lbl = if is_installing { "Downloading..." } else if self.wine_ok { "Download / Update GE-Proton" } else { "Download GE-Proton" };
                    if ui.add_enabled_ui(!is_installing, |ui| pill(ui, lbl, !self.wine_ok, pal)).inner.clicked() {
                        self.start_proton_download();
                    }
                });
            });
        }
        ui.add_space(12.0);
        card().fill(pal.card).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new("Quick Folders").size(16.0).color(pal.text));
            ui.label(RichText::new("Jump straight to any game, runtime, mod, save, or cache folder.").size(12.5).color(pal.muted));
            ui.add_space(8.0);
            let folders: [(&str, PathBuf); 6] = [
                ("Game", self.config.game_dir.clone()),
                ("Install", self.config.install_dir.clone()),
                ("Mods", mods::mods_dir(&self.config.install_dir)),
                ("Saves / Data", self.config.install_dir.join("data")),
                ("Shader Cache", self.config.install_dir.join("cache")),
                ("Logs", self.config.install_dir.join("logs")),
            ];
            ui.horizontal_wrapped(|ui| {
                for (lbl, path) in folders {
                    if !path.as_os_str().is_empty() && choice(ui, lbl, false, pal).on_hover_text(path.to_string_lossy()).clicked() {
                        let _ = std::fs::create_dir_all(&path);
                        let _ = open::that(&path);
                    }
                }
            });
        });
        if changed {
            backend::write_options(&self.config);
            self.config.save();
            self.refresh_disk_state();
        }
    }

    fn graphics_page(&mut self, ui: &mut Ui, pal: &Palette) {
        heading(ui, "Graphics & 4K RT Tuning", "Clean dropdown controls and 1-click presets applied at every launch.", pal);
        let mut changed = false;
        let animated = self.config.theme.animations;

        card().fill(pal.card).stroke(Stroke::new(1.0_f32, with_alpha(pal.outline, 130))).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Presets & Auto-Tune").size(16.0).color(pal.text));
                    ui.label(RichText::new("Apply a curated 4K RT preset or auto-tune directly for your detected hardware.").size(12.5).color(pal.muted));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if pill(ui, "Auto-Tune for My PC", true, pal)
                        .on_hover_text("Automatically configures settings for your detected GPU and VRAM.")
                        .clicked()
                    {
                        let msg = self.hardware.apply_auto_tune(&mut self.config);
                        self.budget_text = if self.config.stream_budget == "default" { String::new() } else { self.config.stream_budget.clone() };
                        self.auto_tune_msg = msg.clone();
                        backend::push_log(&self.log_tx, LogKind::Info, msg);
                        changed = true;
                    }
                    egui::ComboBox::from_id_salt("gfx_preset_combo")
                        .selected_text("Presets...")
                        .width(200.0)
                        .show_ui(ui, |ui| {
                            for preset in PerfPreset::ALL {
                                if ui.selectable_label(false, preset.label()).clicked() {
                                    self.config.apply_preset(preset);
                                    self.budget_text = if self.config.stream_budget == "default" { String::new() } else { self.config.stream_budget.clone() };
                                    self.card_budget_text = if self.config.card_budget_mb == "default" { String::new() } else { self.config.card_budget_mb.clone() };
                                    backend::push_log(&self.log_tx, LogKind::Info, format!("Applied preset: {}", preset.label()));
                                    changed = true;
                                }
                            }
                            ui.separator();
                            if ui.selectable_label(false, "Custom (Browse file...)").clicked()
                                && let Some(path) = rfd::FileDialog::new().add_filter("Preset JSON", &["json"]).pick_file()
                            {
                                match std::fs::read_to_string(&path)
                                    .map_err(|e| e.to_string())
                                    .and_then(|s| serde_json::from_str::<crate::config::CustomPreset>(&s).map_err(|e| e.to_string()))
                                {
                                    Ok(cp) => {
                                        let name = cp.name.clone();
                                        self.config.apply_custom_preset(&cp);
                                        self.config.save_custom_preset(name.clone());
                                        self.budget_text = if self.config.stream_budget == "default" { String::new() } else { self.config.stream_budget.clone() };
                                        self.card_budget_text = if self.config.card_budget_mb == "default" { String::new() } else { self.config.card_budget_mb.clone() };
                                        backend::push_log(&self.log_tx, LogKind::Info, format!("Loaded custom preset \"{name}\"."));
                                        changed = true;
                                    }
                                    Err(e) => {
                                        backend::push_log(&self.log_tx, LogKind::Error, format!("Load preset failed: {e}"));
                                    }
                                }
                            }
                        })
                        .response
                        .on_hover_text("Pick a preset or browse for a saved .json preset file.");
                });
            });
        });
        ui.add_space(12.0);

        card().fill(pal.card).stroke(Stroke::new(1.0_f32, with_alpha(pal.outline, 130))).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new("Display, Upscaling & Frame Generation").size(16.0).color(pal.text));
            ui.add_space(8.0);
            egui::Grid::new("gfx_grid").num_columns(4).spacing([18.0, 12.0]).show(ui, |ui| {
                ui.label(RichText::new("Frame rate target").color(pal.muted))
                    .on_hover_text("Target FPS cap (30/40/60). Lower caps steady frame pacing.");
                egui::ComboBox::from_id_salt("gfx_fps")
                    .selected_text(format!("{} fps", self.config.frame_rate))
                    .width(180.0)
                    .show_ui(ui, |ui| {
                        for f in FRAME_RATES {
                            if ui.selectable_label(self.config.frame_rate == f, format!("{f} fps")).clicked() {
                                self.config.frame_rate = f;
                                changed = true;
                            }
                        }
                    })
                    .response
                    .on_hover_text("Target FPS cap (30/40/60). Lower caps steady frame pacing.");

                ui.label(RichText::new("Output resolution").color(pal.muted))
                    .on_hover_text("Display resolution the game window renders to.");
                let res_txt = if self.config.resolution == "default" { "Game default" } else { &self.config.resolution };
                egui::ComboBox::from_id_salt("gfx_res")
                    .selected_text(res_txt)
                    .width(180.0)
                    .show_ui(ui, |ui| {
                        for r in RESOLUTIONS {
                            let label = if r == "default" { "Game default" } else { r };
                            if ui.selectable_label(self.config.resolution == r, label).clicked() {
                                self.config.resolution = r.to_string();
                                changed = true;
                            }
                        }
                    })
                    .response
                    .on_hover_text("Display resolution the game window renders to.");
                ui.end_row();

                ui.label(RichText::new("Upscaler").color(pal.muted))
                    .on_hover_text("DLSS (NVIDIA), FSR (AMD/any GPU), or Off (game's built-in TAA).");
                egui::ComboBox::from_id_salt("gfx_upscaler")
                    .selected_text(self.config.upscaler.to_uppercase())
                    .width(180.0)
                    .show_ui(ui, |ui| {
                        for u in UPSCALERS {
                            if ui.selectable_label(self.config.upscaler == u, u.to_uppercase()).clicked() {
                                self.config.upscaler = u.to_string();
                                changed = true;
                            }
                        }
                    })
                    .response
                    .on_hover_text("DLSS (NVIDIA), FSR (AMD/any GPU), or Off (game's built-in TAA).");

                ui.label(RichText::new("Upscaler quality").color(pal.muted))
                    .on_hover_text("Internal render scale before upscaling. Lower = higher FPS.");
                fn scale_label(s: &str) -> &str {
                    match s {
                        "default" => "Default",
                        "native" => "Native",
                        "quality" => "Quality",
                        "balanced" => "Balanced",
                        "performance" => "Performance",
                        "ultra_performance" => "Ultra Performance",
                        _ => s,
                    }
                }
                egui::ComboBox::from_id_salt("gfx_scale")
                    .selected_text(scale_label(&self.config.upscaler_scale))
                    .width(180.0)
                    .show_ui(ui, |ui| {
                        for s in UPSCALER_SCALES {
                            if ui.selectable_label(self.config.upscaler_scale == s, scale_label(s)).clicked() {
                                self.config.upscaler_scale = s.to_string();
                                changed = true;
                            }
                        }
                    })
                    .response
                    .on_hover_text("Internal render scale before upscaling. Lower = higher FPS.");
                ui.end_row();

                ui.label(RichText::new("Frame generation").color(pal.muted))
                    .on_hover_text("Adds generated frames (2x-4x) for smoother motion. Needs DLSS or FSR.");
                let fg_txt = if self.config.frame_generation == "off" { "Off" } else { &self.config.frame_generation };
                egui::ComboBox::from_id_salt("gfx_fg")
                    .selected_text(fg_txt)
                    .width(180.0)
                    .show_ui(ui, |ui| {
                        for fg in FRAME_GEN_MODES {
                            let label = if fg == "off" { "Off" } else { fg };
                            if ui.selectable_label(self.config.frame_generation == fg, label).clicked() {
                                self.config.frame_generation = fg.to_string();
                                changed = true;
                            }
                        }
                    })
                    .response
                    .on_hover_text("Adds generated frames (2x-4x) for smoother motion. Needs DLSS or FSR.");

                ui.label(RichText::new("NVIDIA Reflex").color(pal.muted))
                    .on_hover_text("Cuts input lag on NVIDIA GPUs. Boost also keeps GPU clocks high.");
                fn rf_label(s: &str) -> &str {
                    match s {
                        "default" => "Default",
                        "on" => "On",
                        "boost" => "On + Boost",
                        "off" => "Off",
                        _ => s,
                    }
                }
                egui::ComboBox::from_id_salt("gfx_reflex")
                    .selected_text(rf_label(&self.config.reflex))
                    .width(180.0)
                    .show_ui(ui, |ui| {
                        for rf in REFLEX_MODES {
                            if ui.selectable_label(self.config.reflex == rf, rf_label(rf)).clicked() {
                                self.config.reflex = rf.to_string();
                                changed = true;
                            }
                        }
                    })
                    .response
                    .on_hover_text("Cuts input lag on NVIDIA GPUs. Boost also keeps GPU clocks high.");
                ui.end_row();

                ui.label(RichText::new("Texture detail").color(pal.muted))
                    .on_hover_text("Lowers streamed texture resolution to save VRAM on 8-12GB GPUs.");
                let tex_txt = TEXTURE_DETAILS
                    .iter()
                    .find(|(v, _)| *v == self.config.texture_detail)
                    .map_or("Default (Full)", |(_, l)| *l);
                egui::ComboBox::from_id_salt("gfx_tex")
                    .selected_text(tex_txt)
                    .width(180.0)
                    .show_ui(ui, |ui| {
                        for (val, label) in TEXTURE_DETAILS {
                            if ui.selectable_label(self.config.texture_detail == val, label).clicked() {
                                self.config.texture_detail = val.to_string();
                                changed = true;
                            }
                        }
                    })
                    .response
                    .on_hover_text("Lowers streamed texture resolution to save VRAM on 8-12GB GPUs.");

                ui.label(RichText::new("Descriptor stripes").color(pal.muted))
                    .on_hover_text("Parallelizes descriptor heap locks to cut CPU stutter. Keep at 1024 hashed.");
                let stripe_label = |m: u8| match m {
                    0 => "Legacy (64)",
                    1 => "1024 hashed (Recommended)",
                    _ => "16384 hashed",
                };
                egui::ComboBox::from_id_salt("gfx_stripes")
                    .selected_text(stripe_label(self.config.descriptor_stripes))
                    .width(180.0)
                    .show_ui(ui, |ui| {
                        for m in [0u8, 1, 2] {
                            if ui.selectable_label(self.config.descriptor_stripes == m, stripe_label(m)).clicked() {
                                self.config.descriptor_stripes = m;
                                changed = true;
                            }
                        }
                    })
                    .response
                    .on_hover_text("Parallelizes descriptor heap locks to cut CPU stutter. Keep at 1024 hashed.");
                ui.end_row();

                ui.label(RichText::new("Owned add-ons").color(pal.muted))
                    .on_hover_text("Select which DLC / expansion packs you own.");
                egui::ComboBox::from_id_salt("gfx_addons")
                    .selected_text(self.config.licenses.label())
                    .width(180.0)
                    .show_ui(ui, |ui| {
                        for l in Licenses::ALL {
                            if ui.selectable_label(self.config.licenses == l, l.label()).clicked() {
                                self.config.licenses = l;
                                changed = true;
                            }
                        }
                    })
                    .response
                    .on_hover_text("Select which DLC / expansion packs you own.");

                ui.label(RichText::new("Stream / Card MB").color(pal.muted))
                    .on_hover_text("Optional VRAM caps (MB) for asset streaming and total GPU memory. Leave blank for auto.");
                ui.horizontal(|ui| {
                    if ui
                        .add(egui::TextEdit::singleline(&mut self.budget_text).hint_text("stream").desired_width(82.0))
                        .on_hover_text("Streaming texture budget in MB (blank = auto).")
                        .changed()
                    {
                        let t = self.budget_text.trim();
                        self.config.stream_budget = if t.is_empty() || t.parse::<u32>().is_err() { "default".into() } else { t.to_string() };
                        changed = true;
                    }
                    if ui
                        .add(egui::TextEdit::singleline(&mut self.card_budget_text).hint_text("card").desired_width(82.0))
                        .on_hover_text("Total GPU VRAM budget cap in MB (blank = auto).")
                        .changed()
                    {
                        let t = self.card_budget_text.trim();
                        self.config.card_budget_mb = if t.is_empty() || t.parse::<u32>().is_err() { "default".into() } else { t.to_string() };
                        changed = true;
                    }
                });
                ui.end_row();

                ui.label(RichText::new("DLSS Preset").color(pal.muted))
                    .on_hover_text("DLSS Transformer preset (Auto routes K for DLAA/Quality/Balanced and M for Performance).");
                let preset_label = crate::config::DLSS_PRESETS
                    .iter()
                    .find(|(k, _)| *k == self.config.dlss_preset)
                    .map(|(_, l)| *l)
                    .unwrap_or(&self.config.dlss_preset);
                egui::ComboBox::from_id_salt("gfx_dlss_preset")
                    .selected_text(preset_label)
                    .width(180.0)
                    .show_ui(ui, |ui| {
                        for (k, label) in crate::config::DLSS_PRESETS {
                            if ui.selectable_label(self.config.dlss_preset == k, label).clicked() {
                                self.config.dlss_preset = k.to_string();
                                changed = true;
                            }
                        }
                    })
                    .response
                    .on_hover_text("Sets LARP_DLSS_PRESET (Auto = NVIDIA recommended K/M routing).");

                ui.label(RichText::new("DLSS Reactive").color(pal.muted))
                    .on_hover_text("Optional FSR reactive mask forwarding to DLSS (off by default to prevent Transformer K/M halos).");
                ui.horizontal(|ui| {
                    changed |= toggle_switch(ui, &mut self.config.dlss_reactive, animated, pal);
                    ui.label(RichText::new(if self.config.dlss_reactive { "On" } else { "Off (Recommended)" }).size(12.5).color(pal.muted));
                });
                ui.end_row();

                ui.label(RichText::new("First-Person FOV").color(pal.muted))
                    .on_hover_text("Horizontal first-person FOV at 16:9 (LARP_FP_FOV). Default keeps console FOV.");
                let fov_txt = if self.config.first_person_fov == "default" {
                    "Default".to_string()
                } else {
                    format!("{}°", self.config.first_person_fov)
                };
                egui::ComboBox::from_id_salt("gfx_fp_fov")
                    .selected_text(fov_txt)
                    .width(180.0)
                    .show_ui(ui, |ui| {
                        for v in FP_FOV_VALUES {
                            let lbl = if v == "default" { "Default".to_string() } else { format!("{v}°") };
                            if ui.selectable_label(self.config.first_person_fov == v, lbl).clicked() {
                                self.config.first_person_fov = v.to_string();
                                changed = true;
                            }
                        }
                    });

                let is_win = cfg!(target_os = "windows");
                let rr_ok = self.hardware.runtime_suitability(backend::UpscalerKind::DlssRr, &self.config, is_win).is_compatible();
                let nr_ok = self.hardware.runtime_suitability(backend::UpscalerKind::DlssNrRtx50, &self.config, is_win).is_compatible()
                    || self.hardware.runtime_suitability(backend::UpscalerKind::DlssNrCompat, &self.config, is_win).is_compatible();
                let fw_ok = self.hardware.runtime_suitability(backend::UpscalerKind::DlssLateWarp, &self.config, is_win).is_compatible();

                ui.label(RichText::new("HDR / DLSS RR").color(pal.muted))
                    .on_hover_text("Enable HDR output (LARP_HDR) or NVIDIA DLSS Ray Reconstruction (LARP_RR, requires nvngx_dlssd.dll).");
                ui.horizontal(|ui| {
                    changed |= toggle_switch(ui, &mut self.config.hdr, animated, pal);
                    ui.label(RichText::new("HDR").size(12.5).color(pal.text));
                    ui.add_space(8.0);
                    ui.add_enabled_ui(rr_ok, |ui| {
                        changed |= toggle_switch(ui, &mut self.config.dlss_rr, animated, pal);
                        ui.label(RichText::new("DLSS RR").size(12.5).color(if rr_ok { pal.text } else { pal.muted }));
                    });
                });
                ui.end_row();

                ui.label(RichText::new("DLSS 5 Neural Rendering").color(pal.muted))
                    .on_hover_text("Experimental VODKA v0.7.5 DLSS 5 Neural Rendering (LARP_NEURAL_RENDERING). Native Windows + RTX 20/30/40/50 & workstation RTX. Includes 25% scale.");
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(nr_ok, |ui| {
                        changed |= toggle_switch(ui, &mut self.config.dlss_nr, animated, pal);
                        egui::ComboBox::from_id_salt("gfx_dlss_nr_scale")
                            .selected_text(&self.config.dlss_nr_scale)
                            .width(74.0)
                            .show_ui(ui, |ui| {
                                for s in NR_SCALES {
                                    if ui.selectable_label(self.config.dlss_nr_scale == s, s).clicked() {
                                        self.config.dlss_nr_scale = s.to_string();
                                        changed = true;
                                    }
                                }
                            });
                    });
                    if !nr_ok {
                        ui.label(RichText::new(if !is_win { "Win only" } else { "RTX only" }).size(11.0).color(pal.warning));
                    }
                });

                ui.label(RichText::new("Reflex 2 Frame Warp").color(pal.muted))
                    .on_hover_text("Experimental VODKA v0.7.5 Reflex 2 Frame Warp (LARP_FRAME_WARP) + reach (LARP_FRAME_WARP_MAX_DEG). Native Windows + RTX + nvngx_latewarp.dll + upscaler. Works with DLSS FG (not FSR/XeSS FG).");
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(fw_ok, |ui| {
                        changed |= toggle_switch(ui, &mut self.config.frame_warp, animated, pal);
                        let reach_lbl = format!("{}°", self.config.frame_warp_reach);
                        egui::ComboBox::from_id_salt("gfx_frame_warp_reach")
                            .selected_text(reach_lbl)
                            .width(74.0)
                            .show_ui(ui, |ui| {
                                for r in FRAME_WARP_REACHES {
                                    if ui.selectable_label(self.config.frame_warp_reach == r, format!("{r}°")).clicked() {
                                        self.config.frame_warp_reach = r.to_string();
                                        changed = true;
                                    }
                                }
                            });
                    });
                    if !fw_ok {
                        ui.label(RichText::new(if !is_win { "Win only" } else { "RTX only" }).size(11.0).color(pal.warning));
                    }
                });
                ui.end_row();

                ui.label(RichText::new("Anisotropy Floor").color(pal.muted))
                    .on_hover_text("Minimum anisotropic texture filtering floor (LARP_ANISOTROPY, SHADDER v10.0).");
                let aniso_lbl = ANISOTROPY_VALUES
                    .iter()
                    .find(|(k, _)| *k == self.config.anisotropy)
                    .map_or("Default", |(_, l)| *l);
                egui::ComboBox::from_id_salt("gfx_aniso")
                    .selected_text(aniso_lbl)
                    .width(180.0)
                    .show_ui(ui, |ui| {
                        for (k, l) in ANISOTROPY_VALUES {
                            if ui.selectable_label(self.config.anisotropy == k, l).clicked() {
                                self.config.anisotropy = k.to_string();
                                changed = true;
                            }
                        }
                    });

                ui.label(RichText::new("Free-Roam Rain Fix").color(pal.muted))
                    .on_hover_text("Opt-in VODKA v0.7.4 Rain Fix (LARP_RAIN_FIX): restores free-roam rainfall with zero-syscall MappedCache while preserving scripted mission/cutscene weather. Also live in F10.");
                ui.horizontal(|ui| {
                    changed |= toggle_switch(ui, &mut self.config.rain_fix, animated, pal);
                    ui.label(RichText::new(if self.config.rain_fix { "On (Free-Roam)" } else { "Off (Stock)" }).size(12.5).color(pal.muted));
                });
                ui.end_row();
            });

            ui.add_space(14.0);
            ui.horizontal(|ui| {
                changed |= toggle_switch(ui, &mut self.config.heap_ahead, animated, pal);
                ui.label(RichText::new("Pre-warm VRAM & upload heaps ahead of world load (LARP_HEAP_AHEAD)").size(13.5).color(pal.text))
                    .on_hover_text("Pre-allocates GPU heaps in the background to eliminate world-loading hitches.");
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                changed |= toggle_switch(ui, &mut self.config.intro, animated, pal);
                ui.label(RichText::new("Play intro video on startup").size(13.5).color(pal.text))
                    .on_hover_text("Off skips intro logos straight to the main menu.");
            });
        });

        ui.add_space(12.0);
        card().fill(pal.card).stroke(Stroke::new(1.0_f32, with_alpha(pal.outline, 130))).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new("Infinite v1.2.0 Engine & Pipeline Tuning").size(16.0).color(pal.text));
            ui.label(RichText::new("VODKA v0.7.5 + SHADDER v10.0 + Port-Gellhorn optimizations. Experimental flags stay Off by default to prevent relay stalls.").size(12.5).color(pal.muted));
            ui.add_space(8.0);
            egui::Grid::new("gfx_engine_grid").num_columns(4).spacing([18.0, 12.0]).show(ui, |ui| {
                ui.label(RichText::new("Deferred thin lists").color(pal.muted))
                    .on_hover_text("Parallelizes D3D12 command list translation with demand-driven priority (LARP_DEFER_LISTS).");
                let defer_lbl = DEFER_LIST_MODES.iter().find(|(k, _)| *k == self.config.defer_lists).map_or("On", |(_, l)| *l);
                egui::ComboBox::from_id_salt("gfx_defer")
                    .selected_text(defer_lbl)
                    .width(190.0)
                    .show_ui(ui, |ui| {
                        for (k, l) in DEFER_LIST_MODES {
                            if ui.selectable_label(self.config.defer_lists == k, l).clicked() {
                                self.config.defer_lists = k.to_string();
                                changed = true;
                            }
                        }
                    });

                ui.label(RichText::new("Async compute queue").color(pal.muted))
                    .on_hover_text("Runs console compute work on a dedicated D3D12 COMPUTE queue (LARP_ASYNC_COMPUTE).");
                ui.horizontal(|ui| {
                    changed |= toggle_switch(ui, &mut self.config.async_compute, animated, pal);
                    ui.label(RichText::new(if self.config.async_compute { "On (Recommended)" } else { "Off" }).size(12.5).color(pal.muted));
                });
                ui.end_row();

                ui.label(RichText::new("AMD RT world-entry hold").color(pal.muted))
                    .on_hover_text("Port-Gellhorn TDR guard: holds RT dispatches after load gaps on Radeon (LARP_RT_HOLD_FRAMES).");
                let rth_lbl = RT_HOLD_MODES.iter().find(|(k, _)| *k == self.config.rt_hold_frames).map_or("Auto", |(_, l)| *l);
                egui::ComboBox::from_id_salt("gfx_rt_hold")
                    .selected_text(rth_lbl)
                    .width(190.0)
                    .show_ui(ui, |ui| {
                        for (k, l) in RT_HOLD_MODES {
                            if ui.selectable_label(self.config.rt_hold_frames == k, l).clicked() {
                                self.config.rt_hold_frames = k.to_string();
                                changed = true;
                            }
                        }
                    });

                ui.label(RichText::new("Submit-ahead (Exp)").color(pal.muted))
                    .on_hover_text("Experimental: offloads queue submissions onto a worker thread (Off recommended to avoid GPU relay stalls).");
                let sa_lbl = AUTO_ON_OFF.iter().find(|(k, _)| *k == self.config.submit_ahead).map_or("Off", |(_, l)| *l);
                egui::ComboBox::from_id_salt("gfx_submit_ahead")
                    .selected_text(sa_lbl)
                    .width(180.0)
                    .show_ui(ui, |ui| {
                        for (k, l) in AUTO_ON_OFF {
                            if ui.selectable_label(self.config.submit_ahead == k, l).clicked() {
                                self.config.submit_ahead = k.to_string();
                                changed = true;
                            }
                        }
                    });
                ui.end_row();

                ui.label(RichText::new("Direct ReBAR writes (Exp)").color(pal.muted))
                    .on_hover_text("Experimental: writes fed heaps directly to ReBAR VRAM (Off recommended to avoid PCIe WC BAR stalls).");
                let hm_lbl = AUTO_ON_OFF.iter().find(|(k, _)| *k == self.config.hybrid_mem).map_or("Off", |(_, l)| *l);
                egui::ComboBox::from_id_salt("gfx_hybrid_mem")
                    .selected_text(hm_lbl)
                    .width(190.0)
                    .show_ui(ui, |ui| {
                        for (k, l) in AUTO_ON_OFF {
                            if ui.selectable_label(self.config.hybrid_mem == k, l).clicked() {
                                self.config.hybrid_mem = k.to_string();
                                changed = true;
                            }
                        }
                    });

                ui.label(RichText::new("WDDM Residency Priority").color(pal.muted))
                    .on_hover_text("Port-Gellhorn 4-tier WDDM residency priorities keeping RTs/depth resident over cold textures.");
                ui.horizontal(|ui| {
                    changed |= toggle_switch(ui, &mut self.config.residency_priority, animated, pal);
                    ui.label(RichText::new(if self.config.residency_priority { "On (Recommended)" } else { "Off" }).size(12.5).color(pal.muted));
                });
                ui.end_row();

                ui.label(RichText::new("Subrender workers").color(pal.muted))
                    .on_hover_text("Recording thread count (LARP_SUBRENDER_WORKERS). Auto scales cleanly to your CPU threads (6 on <=12T, 7 on 14T, 8 on >=16T).");
                let sw_lbl = SUBRENDER_WORKERS
                    .iter()
                    .find(|(k, _)| *k == self.config.subrender_workers)
                    .map_or("Auto (CPU-aware)", |(_, l)| *l);
                egui::ComboBox::from_id_salt("gfx_subrender_workers")
                    .selected_text(sw_lbl)
                    .width(190.0)
                    .show_ui(ui, |ui| {
                        for (k, l) in SUBRENDER_WORKERS {
                            if ui.selectable_label(self.config.subrender_workers == k, l).clicked() {
                                self.config.subrender_workers = k;
                                changed = true;
                            }
                        }
                    });
                ui.label("");
                ui.label("");
                ui.end_row();
            });
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                changed |= toggle_switch(ui, &mut self.config.record_order, animated, pal);
                ui.label(RichText::new("Dynamic LPT + 4-way Lighting & P11 split (LARP_SUBRENDER_LPT)").size(13.0).color(pal.text));
                ui.add_space(14.0);
                changed |= toggle_switch(ui, &mut self.config.hair_tile_shadows, animated, pal);
                ui.label(RichText::new("Sunlit hair tile shadows (LARP_HAIR_TILE_SHADOWS)").size(13.0).color(pal.text));
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                changed |= toggle_switch(ui, &mut self.config.adaptive_mip_limits, animated, pal);
                ui.label(RichText::new("Adaptive mip limits (LARP_ADAPTIVE_MIP_LIMITS)").size(13.0).color(pal.text));
                ui.add_space(14.0);
                changed |= toggle_switch(ui, &mut self.config.scoped_barriers, animated, pal);
                ui.label(RichText::new("Scoped barriers (Exp)").size(13.0).color(pal.muted));
                ui.add_space(14.0);
                changed |= toggle_switch(ui, &mut self.config.batch_detile, animated, pal);
                ui.label(RichText::new("Batch GPU detile (Exp)").size(13.0).color(pal.muted));
            });
        });
        ui.add_space(10.0);
        ui.label(RichText::new("Tip: Press F10 in-game for live INFINITE SETTINGS and F9 for the performance overlay.").size(12.5).color(pal.muted));
        if changed {
            backend::write_options(&self.config);
            self.config.save();
        }
    }

    fn mods_page(&mut self, ui: &mut Ui, pal: &Palette) {
        heading(
            ui,
            "Mods",
            "1-click Menyoo DX12, Kerosene, and custom .asi / .dll plugins — loaded natively via Infinite's mods loader on Windows & Linux.",
            pal,
        );
        let animated = self.config.theme.animations;
        let mod_busy = self.mod_busy.load(Ordering::Acquire);
        let mut changed_cfg = false;

        card().fill(pal.card).stroke(Stroke::new(1.0_f32, with_alpha(pal.outline, 130))).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                changed_cfg |= toggle_switch(ui, &mut self.config.mods_enabled, animated, pal);
                ui.label(
                    RichText::new(if self.config.mods_enabled {
                        "Load mods on launch (On)"
                    } else {
                        "Load mods on launch (Disabled — LARP_NO_MODS=1)"
                    })
                    .size(14.0)
                    .color(if self.config.mods_enabled { pal.text } else { pal.warning }),
                )
                .on_hover_text("Master switch for all installed mods and .asi/.dll plugins.");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if pill(ui, "Open mods folder", false, pal).clicked() {
                        let d = mods::mods_dir(&self.config.install_dir);
                        let _ = std::fs::create_dir_all(&d);
                        let _ = open::that(d);
                    }
                    if pill(ui, "Refresh", false, pal).clicked() {
                        self.refresh_mods();
                    }
                    if ui
                        .add_enabled_ui(!mod_busy, |ui| {
                            pill(ui, "Install Mod (.zip / .asi / .dll)", true, pal)
                                .on_hover_text("Install any mod archive (.zip — auto-detects Menyoo & Kerosene) or .asi/.dll plugin.")
                        })
                        .inner
                        .clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .add_filter("Mods", &["zip", "asi", "dll", "rpf"])
                            .pick_file()
                    {
                        match mods::install_mod(&self.config.install_dir, &path) {
                            Ok(msg) => {
                                self.mod_status = msg.clone();
                                backend::push_log(&self.log_tx, LogKind::Info, msg);
                                self.refresh_mods();
                            }
                            Err(e) => {
                                self.mod_status = format!("Install failed: {e}");
                                backend::push_log(&self.log_tx, LogKind::Error, self.mod_status.clone());
                            }
                        }
                    }
                });
            });
            if !self.mod_status.is_empty() {
                ui.add_space(6.0);
                let col = if self.mod_status.contains("failed") || self.mod_status.contains("Failed") {
                    pal.danger
                } else {
                    pal.success
                };
                ui.label(RichText::new(&self.mod_status).size(12.5).color(col));
            }
        });

        ui.add_space(12.0);
        card().fill(pal.card).stroke(Stroke::new(1.0_f32, with_alpha(pal.outline, 130))).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new("Featured Mods").size(16.0).color(pal.text));
            ui.label(
                RichText::new("Installed cleanly into mods/ without replacing dxgi.dll or xinput1_4.dll — Menyoo DX12 and Kerosene can even run side by side.")
                    .size(12.5)
                    .color(pal.muted),
            );
            ui.add_space(10.0);
            let upstream = self.mod_menu_latest.lock().unwrap_or_else(|e| e.into_inner()).clone();
            for (i, kind) in ModMenuKind::ALL.iter().enumerate() {
                let st = self.mod_menu_statuses[i].clone();
                let lat = upstream[i].as_deref();
                let has_update = match (st.version.as_deref(), lat) {
                    (Some(have), Some(newest)) => have == "installed" || have == "local" || backend::is_newer(newest, have),
                    _ => false,
                };
                let row = Frame::new()
                    .fill(pal.card_hi)
                    .corner_radius(CornerRadius::same(16))
                    .inner_margin(Margin::symmetric(14, 12))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            let (r, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                            let dot = if !st.installed {
                                pal.muted
                            } else if !st.enabled {
                                pal.warning
                            } else {
                                pal.success
                            };
                            ui.painter().circle_filled(r.center(), 5.0, dot);
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(kind.name()).size(15.0).color(pal.text));
                                    let badge = match (&st.version, st.enabled, lat, has_update) {
                                        (Some(v), true, Some(n), true) => format!("{v} -> {n} available"),
                                        (Some(v), true, _, _) => format!("{v}  •  Active"),
                                        (Some(v), false, _, _) => format!("{v}  •  Disabled"),
                                        (None, _, Some(n), _) => format!("Latest {n}"),
                                        (None, _, None, _) => "Not installed".to_string(),
                                    };
                                    let bcol = if !st.installed {
                                        pal.muted
                                    } else if !st.enabled || has_update {
                                        pal.warning
                                    } else {
                                        pal.success
                                    };
                                    ui.label(RichText::new(badge).size(12.0).color(bcol));
                                });
                                ui.label(RichText::new(kind.subtitle()).size(12.0).color(pal.muted));
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if pill(ui, "GitHub", false, pal)
                                    .on_hover_text(format!("Open https://github.com/{}", kind.repo()))
                                    .clicked()
                                {
                                    let _ = open::that(format!("https://github.com/{}", kind.repo()));
                                }
                                if st.installed
                                    && ui.add_enabled_ui(!mod_busy, |ui| pill(ui, "Uninstall", false, pal)).inner.clicked()
                                {
                                    match mods::uninstall_mod_menu(&self.config.install_dir, *kind) {
                                        Ok(msg) => {
                                            self.mod_status = msg.clone();
                                            backend::push_log(&self.log_tx, LogKind::Info, msg);
                                            self.refresh_mods();
                                        }
                                        Err(e) => self.mod_status = e,
                                    }
                                }
                                if st.installed {
                                    let tgl_lbl = if st.enabled { "Disable" } else { "Enable" };
                                    if ui.add_enabled_ui(!mod_busy, |ui| pill(ui, tgl_lbl, false, pal)).inner.clicked() {
                                        match mods::toggle_mod_menu(&self.config.install_dir, *kind) {
                                            Ok(msg) => {
                                                self.mod_status = msg.clone();
                                                backend::push_log(&self.log_tx, LogKind::Info, msg);
                                                self.refresh_mods();
                                            }
                                            Err(e) => self.mod_status = e,
                                        }
                                    }
                                }
                                let action_lbl = if mod_busy {
                                    "Working..."
                                } else if !st.installed {
                                    "Install"
                                } else if has_update {
                                    "Update"
                                } else {
                                    "Reinstall"
                                };
                                if ui
                                    .add_enabled_ui(!mod_busy, |ui| pill(ui, action_lbl, !st.installed || has_update, pal))
                                    .inner
                                    .clicked()
                                {
                                    let cfg = self.config.clone();
                                    let tx = self.log_tx.clone();
                                    let busy = self.mod_busy.clone();
                                    let k = *kind;
                                    self.mod_status = format!("Downloading {}...", k.name());
                                    std::thread::spawn(move || mods::install_mod_menu(cfg, k, tx, busy));
                                    self.tab = Tab::Logs;
                                }
                            });
                        });
                    });
                hover_outline(ui, row.response.rect, 16, pal, ("mod_menu", i));
                if i + 1 < ModMenuKind::ALL.len() {
                    ui.add_space(8.0);
                }
            }
        });

        ui.add_space(12.0);
        card().fill(pal.card).stroke(Stroke::new(1.0_f32, with_alpha(pal.outline, 130))).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let enabled_cnt = self.mod_entries.iter().filter(|m| m.enabled && !m.is_dir).count();
            ui.label(
                RichText::new(format!(
                    "Installed Files in mods/ ({} total, {} active plugins)",
                    self.mod_entries.len(),
                    enabled_cnt
                ))
                .size(16.0)
                .color(pal.text),
            );
            ui.add_space(6.0);
            if self.mod_entries.is_empty() {
                ui.label(
                    RichText::new("No mods installed yet. Install Menyoo DX12 or Kerosene above, or drop .asi / .dll plugins into mods/.")
                        .size(13.0)
                        .color(pal.muted),
                );
            } else {
                let items = self.mod_entries.clone();
                let mut need_refresh = false;
                for (i, item) in items.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                        ui.painter().circle_filled(r.center(), 4.5, if item.enabled { pal.success } else { pal.muted });
                        ui.label(RichText::new(&item.name).size(13.5).color(if item.enabled { pal.text } else { pal.muted }));
                        ui.label(
                            RichText::new(format!("{}  •  {}", item.kind, mods::fmt_size(item.size_bytes)))
                                .size(12.0)
                                .color(pal.muted),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button("Delete").on_hover_text("Permanently remove this mod file or folder.").clicked() {
                                match mods::delete_mod(item) {
                                    Ok(msg) => {
                                        self.mod_status = msg.clone();
                                        backend::push_log(&self.log_tx, LogKind::Info, msg);
                                        need_refresh = true;
                                    }
                                    Err(e) => self.mod_status = e,
                                }
                            }
                            if !item.is_dir {
                                let lbl = if item.enabled { "Disable" } else { "Enable" };
                                if choice(ui, lbl, item.enabled, pal).clicked() {
                                    match mods::toggle_mod(item) {
                                        Ok(msg) => {
                                            self.mod_status = msg.clone();
                                            backend::push_log(&self.log_tx, LogKind::Info, msg);
                                            need_refresh = true;
                                        }
                                        Err(e) => self.mod_status = e,
                                    }
                                }
                            }
                        });
                    });
                    if i + 1 < items.len() {
                        ui.add_space(4.0);
                    }
                }
                if need_refresh {
                    self.refresh_mods();
                }
            }
        });
        if changed_cfg {
            self.config.save();
        }
    }

    fn saves_page(&mut self, ui: &mut Ui, pal: &Palette) {
        let running = self.is_running();
        let prebuilt_loading = self.prebuilt_busy.load(Ordering::Acquire);
        heading(
            ui,
            "Save Manager",
            "Quick backups, prebuilt story & test saves (auto-backed up before loading), and direct folder links.",
            pal,
        );

        if running {
            card().fill(pal.card).stroke(Stroke::new(1.0_f32, pal.warning)).inner_margin(Margin::symmetric(16, 10)).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    RichText::new("Game is running — Load, Restore, and Delete are locked to prevent save corruption.")
                        .size(13.0)
                        .color(pal.warning),
                );
            });
            ui.add_space(10.0);
        }

        // 1. Live Saves & Clickable Folder Links
        let backups_path = saves::backups_dir(&self.config);
        let live_path = self
            .live_saves
            .as_ref()
            .map(|s| s.saves_dir.clone())
            .unwrap_or_else(|| self.config.install_dir.join("data"));

        card().fill(pal.card).stroke(Stroke::new(1.0_f32, with_alpha(pal.outline, 130))).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new("Live Saves").size(16.0).color(pal.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if pill(ui, "Refresh", false, pal).clicked() {
                        self.refresh_saves();
                    }
                    if pill(ui, "Quick Backup Now", true, pal).clicked() {
                        match saves::create_backup(&self.config, "", "Quick backup", true) {
                            Ok(b) => {
                                self.save_status = format!("Backed up '{}' ({:.1} KB).", b.name, b.size_bytes as f64 / 1024.0);
                                backend::push_log(&self.log_tx, LogKind::Info, self.save_status.clone());
                                self.refresh_saves();
                            }
                            Err(e) => {
                                self.save_status = format!("Backup failed: {e}");
                                backend::push_log(&self.log_tx, LogKind::Error, self.save_status.clone());
                            }
                        }
                    }
                });
            });
            ui.add_space(6.0);
            if let Some(live) = &self.live_saves {
                ui.label(
                    RichText::new(format!(
                        "Title ID: {}  •  {} container(s)  •  {:.1} KB",
                        live.title_id,
                        live.containers.len(),
                        live.total_bytes as f64 / 1024.0
                    ))
                    .size(13.0)
                    .color(pal.muted),
                );
            } else {
                ui.label(
                    RichText::new("No Title ID detected yet. Set your Game folder in Setup or launch the game once.")
                        .size(13.0)
                        .color(pal.muted),
                );
            }
            ui.add_space(8.0);
            // Clickable folder path links
            egui::Grid::new("save_links_grid").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                ui.label(RichText::new("Live folder:").size(12.5).color(pal.muted));
                if ui.link(RichText::new(live_path.display().to_string()).monospace().size(12.0).color(pal.accent_b)).clicked() {
                    let _ = std::fs::create_dir_all(&live_path);
                    let _ = open::that(&live_path);
                }
                ui.end_row();
                ui.label(RichText::new("Backups folder:").size(12.5).color(pal.muted));
                if ui.link(RichText::new(backups_path.display().to_string()).monospace().size(12.0).color(pal.accent_b)).clicked() {
                    let _ = std::fs::create_dir_all(&backups_path);
                    let _ = open::that(&backups_path);
                }
                ui.end_row();
            });

            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if ui.checkbox(&mut self.config.auto_backup_saves, "Auto-backup saves before Play (SHA-256 deduplicated, keeps last 10)").changed() {
                    self.config.save();
                }
                if self.has_deleted_saves
                    && pill(ui, "Undo Last Delete", false, pal)
                        .on_hover_text("Restore the most recently deleted save backup.")
                        .clicked()
                {
                    match saves::undo_last_delete(&self.config) {
                        Ok(m) => {
                            self.save_status = m;
                            self.refresh_saves();
                        }
                        Err(e) => self.save_status = e,
                    }
                }
                if pill(ui, "Scan Other Ports for Saves", false, pal)
                    .on_hover_text("Search common folders for saves from VODKA, Port Gellhorn, LarpCity, CNF, or VIctory.")
                    .clicked()
                {
                    self.other_port_saves = saves::scan_other_ports(&self.config);
                    if self.other_port_saves.is_empty() {
                        self.save_status = "No external port saves found.".to_string();
                    } else {
                        self.save_status = format!("Found {} external port save folder(s).", self.other_port_saves.len());
                    }
                }
            });
            if !self.other_port_saves.is_empty() {
                ui.add_space(6.0);
                let found = self.other_port_saves.clone();
                for (label, tid, src) in found {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("{label} ({tid}): {}", src.display())).size(12.0).color(pal.accent_a));
                        if pill(ui, "Import", false, pal).clicked() {
                            match saves::import_standalone_saves(&self.config, &tid, &src) {
                                Ok(b) => {
                                    self.save_status = format!("Imported {label} saves as '{}'.", b.name);
                                    self.refresh_saves();
                                }
                                Err(e) => self.save_status = format!("Import failed: {e}"),
                            }
                        }
                    });
                }
            }
            if let Some((tid, src)) = self.standalone_saves.clone() {
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Found standalone saves for {tid}")).size(12.5).color(pal.accent_a));
                    if pill(ui, "Import standalone saves", false, pal).clicked() {
                        match saves::import_standalone_saves(&self.config, &tid, &src) {
                            Ok(b) => {
                                self.save_status = format!("Imported standalone saves as '{}'. Click Restore below to activate.", b.name);
                                backend::push_log(&self.log_tx, LogKind::Info, self.save_status.clone());
                                self.refresh_saves();
                            }
                            Err(e) => {
                                self.save_status = format!("Import failed: {e}");
                                backend::push_log(&self.log_tx, LogKind::Error, self.save_status.clone());
                            }
                        }
                    }
                });
            }
        });
        ui.add_space(12.0);

        // 2. Prebuilt Saves (with Automatic Safety Backup)
        card().fill(pal.card).stroke(Stroke::new(1.0_f32, with_alpha(pal.outline, 130))).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new("Prebuilt Saves").size(16.0).color(pal.text));
            ui.label(
                RichText::new("Load a prebuilt story or test save in one click — your current live save is automatically backed up first.")
                    .size(12.5)
                    .color(pal.muted),
            );
            ui.add_space(8.0);
            let current_pb = &saves::PREBUILT_SAVES[self.selected_prebuilt.min(saves::PREBUILT_SAVES.len() - 1)];
            ui.horizontal_wrapped(|ui| {
                egui::ComboBox::from_id_salt("prebuilt_save_combo")
                    .selected_text(format!("[{}] {}", current_pb.category, current_pb.label))
                    .width(340.0)
                    .show_ui(ui, |ui| {
                        for (i, pb) in saves::PREBUILT_SAVES.iter().enumerate() {
                            let txt = format!("[{}] {}", pb.category, pb.label);
                            if ui.selectable_label(self.selected_prebuilt == i, txt).clicked() {
                                self.selected_prebuilt = i;
                            }
                        }
                    });
                let btn_lbl = if prebuilt_loading { "Loading..." } else { "Load Save (Auto-Backup)" };
                if ui
                    .add_enabled_ui(!running && !prebuilt_loading, |ui| pill(ui, btn_lbl, true, pal))
                    .inner
                    .clicked()
                {
                    let cfg = self.config.clone();
                    let pb = *current_pb;
                    let busy = self.prebuilt_busy.clone();
                    let tx = self.prebuilt_tx.clone();
                    let log_tx = self.log_tx.clone();
                    busy.store(true, Ordering::Release);
                    self.save_status = format!("Backing up current save & loading '{}'...", pb.label);
                    std::thread::spawn(move || {
                        let res = saves::install_prebuilt_save(&cfg, &pb).map(|(msg, _)| msg);
                        match &res {
                            Ok(m) => backend::push_log(&log_tx, LogKind::Info, m.clone()),
                            Err(e) => backend::push_log(&log_tx, LogKind::Error, format!("Prebuilt save failed: {e}")),
                        }
                        busy.store(false, Ordering::Release);
                        let _ = tx.send(res);
                    });
                }
            });
            if !self.save_status.is_empty() {
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(&self.save_status).size(12.5).color(pal.accent_a));
                    if ui.link(RichText::new("Open backups folder").size(12.5).color(pal.accent_b)).clicked() {
                        let _ = std::fs::create_dir_all(&backups_path);
                        let _ = open::that(&backups_path);
                    }
                });
            }
        });
        ui.add_space(12.0);

        // 3. Custom Backups & Snapshots
        card().fill(pal.card).stroke(Stroke::new(1.0_f32, with_alpha(pal.outline, 130))).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("Your Backups ({})", self.save_backups.len())).size(16.0).color(pal.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if pill(ui, "Import .zip", false, pal).clicked()
                        && let Some(zip) = rfd::FileDialog::new().add_filter("Save Zip", &["zip"]).pick_file()
                    {
                        match saves::import_zip_backup(&self.config, &zip, &self.save_name) {
                            Ok(b) => {
                                self.save_status = format!("Imported '{}' into Save Manager.", b.name);
                                backend::push_log(&self.log_tx, LogKind::Info, self.save_status.clone());
                                self.refresh_saves();
                            }
                            Err(e) => {
                                self.save_status = format!("Import failed: {e}");
                                backend::push_log(&self.log_tx, LogKind::Error, self.save_status.clone());
                            }
                        }
                    }
                });
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.save_name)
                        .hint_text("Snapshot name (e.g. Downtown RT Test)")
                        .desired_width(250.0),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut self.save_notes)
                        .hint_text("Optional note")
                        .desired_width(180.0),
                );
                ui.checkbox(&mut self.save_include_settings, "+settings");
                if pill(ui, "Save Snapshot", true, pal).clicked() {
                    match saves::create_backup(
                        &self.config,
                        &self.save_name,
                        &self.save_notes,
                        self.save_include_settings,
                    ) {
                        Ok(b) => {
                            self.save_status = format!("Saved snapshot '{}' ({:.1} KB).", b.name, b.size_bytes as f64 / 1024.0);
                            backend::push_log(&self.log_tx, LogKind::Info, self.save_status.clone());
                            self.save_name.clear();
                            self.save_notes.clear();
                            self.refresh_saves();
                        }
                        Err(e) => {
                            self.save_status = format!("Snapshot failed: {e}");
                            backend::push_log(&self.log_tx, LogKind::Error, self.save_status.clone());
                        }
                    }
                }
            });
            ui.add_space(10.0);
            if self.save_backups.is_empty() {
                ui.label(RichText::new("No backups yet. Click 'Quick Backup Now' or create a named snapshot above.").size(13.0).color(pal.muted));
            } else {
                let backups = self.save_backups.clone();
                for b in &backups {
                    Frame::new()
                        .fill(pal.card_hi)
                        .corner_radius(CornerRadius::same(14))
                        .inner_margin(Margin::same(12))
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(&b.name).size(14.0).color(pal.text));
                                    let mut meta = format!(
                                        "{}  •  Title {}  •  {:.1} KB",
                                        b.created_at,
                                        b.title_id,
                                        b.size_bytes as f64 / 1024.0
                                    );
                                    if b.includes_settings {
                                        meta.push_str("  •  +settings");
                                    }
                                    ui.label(RichText::new(meta).size(12.0).color(pal.muted));
                                    if !b.notes.is_empty() {
                                        ui.label(RichText::new(&b.notes).size(11.5).color(pal.muted));
                                    }
                                    if ui
                                        .link(
                                            RichText::new(format!("Folder: {}", b.zip_path.display()))
                                                .monospace()
                                                .size(11.0)
                                                .color(pal.accent_b),
                                        )
                                        .clicked()
                                        && let Some(parent) = b.zip_path.parent()
                                    {
                                        let _ = open::that(parent);
                                    }
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui
                                        .add_enabled_ui(!running, |ui| button(ui, "Delete", Look::Danger, 12.5, 30.0, 15, 0.0, pal))
                                        .inner
                                        .clicked()
                                    {
                                        let _ = saves::delete_backup(&self.config, b);
                                        self.save_status = format!("Deleted '{}'.", b.name);
                                        self.refresh_saves();
                                    }
                                    if pill(ui, "Export", false, pal).clicked()
                                        && let Some(dest) = rfd::FileDialog::new()
                                            .set_file_name(format!("{}.zip", b.id))
                                            .add_filter("Save Zip", &["zip"])
                                            .save_file()
                                    {
                                        match saves::export_backup(b, &dest) {
                                            Ok(()) => self.save_status = format!("Exported to {}", dest.display()),
                                            Err(e) => self.save_status = format!("Export failed: {e}"),
                                        }
                                    }
                                    if ui
                                        .add_enabled_ui(!running, |ui| pill(ui, "Restore", true, pal))
                                        .inner
                                        .clicked()
                                    {
                                        match saves::restore_backup(&self.config, b) {
                                            Ok(msg) => {
                                                self.save_status = msg.clone();
                                                backend::push_log(&self.log_tx, LogKind::Info, msg);
                                                self.refresh_saves();
                                            }
                                            Err(e) => {
                                                self.save_status = format!("Restore failed: {e}");
                                                backend::push_log(&self.log_tx, LogKind::Error, self.save_status.clone());
                                            }
                                        }
                                    }
                                });
                            });
                        });
                    ui.add_space(6.0);
                }
            }
        });
    }

    fn controls_page(&mut self, ui: &mut Ui, pal: &Palette) {
        heading(ui, "Controls", "Gamepads work out of the box. Mouse and keyboard play through bindings.ini.", pal);
        card().fill(pal.card).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            if ui
                .checkbox(&mut self.config.mouse_keyboard, "Enable mouse and keyboard")
                .on_hover_text("Enables native mouse & keyboard gameplay using bindings.ini.")
                .changed()
            {
                self.config.save();
            }
            ui.add_space(6.0);
            ui.add(egui::TextEdit::multiline(&mut self.bindings_text).desired_rows(18).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if pill(ui, "Save", true, pal).on_hover_text("Write your edited keybindings to bindings.ini.").clicked() {
                    match backend::write_bindings(&self.config, &self.bindings_text) {
                        Ok(()) => backend::push_log(&self.log_tx, LogKind::Info, "bindings.ini saved."),
                        Err(e) => backend::push_log(&self.log_tx, LogKind::Error, format!("Save failed: {e}")),
                    }
                }
                if pill(ui, "Reset to defaults", false, pal).on_hover_text("Restore stock mouse & keyboard bindings.").clicked() {
                    self.bindings_text = backend::default_bindings().to_string();
                }
            });
        });
    }

    fn logs_page(&mut self, ui: &mut Ui, pal: &Palette) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Logs & Diagnostics").size(24.0).color(pal.text));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if pill(ui, "Clear", false, pal).on_hover_text("Clear the live log view.").clicked() {
                    self.logs.clear();
                }
                if pill(ui, "Export Bundle", true, pal)
                    .on_hover_text("Save a redacted .zip with logs and config for bug reports.")
                    .clicked()
                    && let Some(dest) = rfd::FileDialog::new()
                        .set_file_name("infinite-diagnostics.zip")
                        .add_filter("Zip archive", &["zip"])
                        .save_file()
                {
                    match backend::export_diagnostic_bundle(&self.config, &self.hardware, self.last_crash.as_ref(), &dest) {
                        Ok(n) => backend::push_log(&self.log_tx, LogKind::Info, format!("Exported {n} scrubbed diagnostic files to {}", dest.display())),
                        Err(e) => backend::push_log(&self.log_tx, LogKind::Error, format!("Diagnostic export failed: {e}")),
                    }
                }
                if pill(ui, "Copy", false, pal).on_hover_text("Copy all visible log lines to clipboard.").clicked() {
                    let text: String = self
                        .logs
                        .iter()
                        .map(|e| format!("[{}] {}", e.timestamp, e.message))
                        .collect::<Vec<_>>()
                        .join("\n");
                    ui.ctx().copy_text(text);
                }
                let err_cnt = self.logs.iter().filter(|e| e.kind == LogKind::Error).count();
                let err_lbl = if err_cnt > 0 { format!("Errors ({err_cnt})") } else { "Errors".to_string() };
                for (k, l) in [
                    (Some(LogKind::Error), err_lbl.as_str()),
                    (Some(LogKind::Game), "Game"),
                    (Some(LogKind::Setup), "Setup"),
                    (None, "All"),
                ] {
                    if choice(ui, l, self.log_filter == k, pal).clicked() {
                        self.log_filter = k;
                    }
                }
            });
        });
        if !self.telemetry.samples.is_empty() {
            ui.add_space(6.0);
            card().fill(pal.card).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Live Telemetry").size(13.5).color(pal.text));
                    if let Some(cur) = self.telemetry.current() {
                        ui.label(
                            RichText::new(format!(
                                "Now {:.0} fps ({:.1} ms)  •  Avg {:.1} fps  •  1% Low {:.1} fps",
                                cur.fps,
                                cur.ms,
                                self.telemetry.avg_fps(),
                                self.telemetry.one_percent_low()
                            ))
                            .size(12.5)
                            .color(pal.accent_b),
                        );
                    }
                });
                ui.add_space(4.0);
                telemetry_sparkline(ui, &self.telemetry, pal);
            });
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.log_search).hint_text("Search logs...").desired_width(320.0));
            ui.checkbox(&mut self.log_auto_scroll, "Auto-scroll");
            let stalls = self.config.install_dir.join("data").join("stalls.log");
            if stalls.is_file() && pill(ui, "Open stalls.log", false, pal).clicked() {
                let _ = open::that(stalls);
            }
        });
        ui.add_space(6.0);
        let needle = self.log_search.trim().to_ascii_lowercase();
        let filtered: Vec<&LogEntry> = self
            .logs
            .iter()
            .filter(|e| self.log_filter.is_none_or(|f| e.kind == f))
            .filter(|e| needle.is_empty() || e.message.to_ascii_lowercase().contains(&needle))
            .collect();
        Frame::new().fill(pal.card).corner_radius(CornerRadius::same(18)).inner_margin(Margin::same(14)).show(ui, |ui| {
            ScrollArea::vertical()
                .stick_to_bottom(self.log_auto_scroll)
                .auto_shrink([false, false])
                .show_rows(ui, 16.0, filtered.len(), |ui, range| {
                    for e in &filtered[range] {
                        let c = match e.kind {
                            LogKind::Info => pal.text,
                            LogKind::Setup => pal.accent_a,
                            LogKind::Game => pal.success,
                            LogKind::Error => pal.danger,
                        };
                        ui.label(RichText::new(format!("[{}] {}", e.timestamp, e.message)).monospace().size(12.0).color(c));
                    }
                });
        });
    }

    fn settings_page(&mut self, ui: &mut Ui, pal: &Palette) {
        heading(ui, "Settings", "", pal);
        ScrollArea::vertical().show(ui, |ui| {
            let mut changed = false;
            let animated = self.config.theme.animations;
            card().fill(pal.card).stroke(Stroke::new(1.0_f32, with_alpha(pal.outline, 130))).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(RichText::new("Launcher Updates").size(16.0).color(pal.text));
                ui.add_space(4.0);
                let current_ver = format!("v{}", env!("CARGO_PKG_VERSION"));
                let latest_rel = self.launcher_latest.lock().unwrap_or_else(|e| e.into_inner()).clone();
                let update_rel = self.launcher_update();
                let checking = self.launcher_checking.load(Ordering::Acquire);
                let updating = self.launcher_updating.load(Ordering::Acquire);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("Current: {current_ver}")).size(13.5).color(pal.text));
                    ui.label(RichText::new("  \u{b7}  ").color(pal.muted));
                    match (&update_rel, &latest_rel) {
                        (Some(rel), _) => {
                            ui.label(RichText::new(format!("Update available: {}", rel.tag_name)).size(13.5).color(pal.warning));
                        }
                        (None, Some(rel)) => {
                            ui.label(RichText::new(format!("Up to date ({})", rel.tag_name)).size(13.5).color(pal.success));
                        }
                        (None, None) => {
                            ui.label(RichText::new(if checking { "Checking..." } else { "Latest: unknown" }).size(13.5).color(pal.muted));
                        }
                    }
                });
                ui.add_space(4.0);
                changed |= ui
                    .checkbox(&mut self.config.auto_update_launcher, "Auto update launcher when opened")
                    .on_hover_text("Automatically download and stage new launcher versions on startup.")
                    .changed();
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if let Some(exe) = self.launcher_restart_exe.clone() {
                        if pill(ui, "Restart now to apply", true, pal).clicked() {
                            if let Err(e) = backend::restart_launcher(&exe) {
                                self.launcher_update_status = e;
                            }
                        }
                    } else if let Some(rel) = update_rel.clone() {
                        let label = if updating {
                            format!("Updating to {}...", rel.tag_name)
                        } else {
                            format!("Download & Update to {}", rel.tag_name)
                        };
                        if ui.add_enabled(!updating, |ui: &mut Ui| pill(ui, &label, true, pal)).clicked() {
                            self.start_launcher_update(rel);
                        }
                    }
                    let check_label = if checking { "Checking..." } else { "Check for updates" };
                    if ui.add_enabled(!checking && !updating, |ui: &mut Ui| pill(ui, check_label, false, pal)).clicked() {
                        self.check_launcher_update();
                    }
                    if pill(ui, "Releases page", false, pal).clicked() {
                        let _ = open::that(format!("https://github.com/{}/releases", crate::config::LAUNCHER_REPO));
                    }
                });
                if !self.launcher_update_status.is_empty() {
                    ui.add_space(4.0);
                    let col = if self.launcher_update_status.starts_with("Update failed") || self.launcher_update_status.starts_with("Failed") || self.launcher_update_status.starts_with("Cannot") {
                        pal.danger
                    } else if self.launcher_restart_exe.is_some() {
                        pal.success
                    } else {
                        pal.muted
                    };
                    ui.label(RichText::new(&self.launcher_update_status).size(12.5).color(col));
                }
            });
            ui.add_space(12.0);
            card().fill(pal.card).stroke(Stroke::new(1.0_f32, with_alpha(pal.outline, 130))).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(RichText::new("Appearance").size(17.0).color(pal.text));
                ui.label(RichText::new("Wallpaper framing, Dynamic Material You (Monet) color extraction, and surface controls.").size(12.5).color(pal.muted));
                ui.add_space(12.0);

                // --- 0. Master OLED Black Switch ---
                ui.horizontal(|ui| {
                    if toggle_switch(ui, &mut self.config.theme.oled, animated, pal) {
                        if self.config.theme.oled {
                            self.config.theme.dark_mode = true;
                        }
                        changed = true;
                    }
                    ui.label(RichText::new("Master OLED Black").size(14.5).color(pal.text))
                        .on_hover_text("Pure #000000 background with no wallpaper for OLED screens.");
                    ui.label(RichText::new("(true #000000 background, no wallpaper or haze)").size(12.0).color(pal.muted));
                });

                if !self.config.theme.oled {
                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(10.0);

                    // --- 1. Wallpaper ---
                    ui.horizontal(|ui| {
                        changed |= toggle_switch(ui, &mut self.config.theme.wallpaper, animated, pal);
                        ui.label(RichText::new("Wallpaper").size(14.0).color(pal.text));
                        ui.label(RichText::new("(turn off for pure color theme)").size(12.0).color(pal.muted));
                    });
                    if self.config.theme.wallpaper {
                        ui.add_space(6.0);
                        egui::Grid::new("wp_grid").num_columns(4).spacing([16.0, 10.0]).show(ui, |ui| {
                            ui.label(RichText::new("Image").color(pal.muted));
                            ui.horizontal(|ui| {
                                egui::ComboBox::from_id_salt("theme_wp_combo")
                                    .selected_text(self.config.theme.wallpaper_preset.label())
                                    .width(195.0)
                                    .show_ui(ui, |ui| {
                                        for wp in WallpaperPreset::ALL {
                                            if ui.selectable_label(self.config.theme.wallpaper_preset == wp, wp.label()).clicked() {
                                                self.config.theme.wallpaper_preset = wp;
                                                changed = true;
                                            }
                                        }
                                    });
                                if pill(ui, "Next", false, pal)
                                    .on_hover_text("Cycle through all 18 built-in Rockstar wallpapers.")
                                    .clicked()
                                {
                                    self.config.theme.wallpaper_preset = self.config.theme.wallpaper_preset.next_builtin();
                                    changed = true;
                                }
                                if self.config.theme.wallpaper_preset == WallpaperPreset::Custom
                                    && pill(ui, "Choose Image...", false, pal).clicked()
                                    && let Some(p) = rfd::FileDialog::new()
                                        .add_filter("Image", &["jpg", "jpeg", "png"])
                                        .pick_file()
                                {
                                    self.config.theme.custom_wallpaper = p.to_string_lossy().into_owned();
                                    changed = true;
                                }
                            });
                            ui.label(RichText::new("Dim").color(pal.muted));
                            changed |= ui.add(egui::Slider::new(&mut self.config.theme.wallpaper_dim, 0.20..=0.85).show_value(false)).changed();
                            ui.end_row();
                        });
                    }
                }

                ui.add_space(10.0);
                ui.separator();
                ui.add_space(10.0);

                // --- 2. Color Theme Source (Color Theme / Custom Color / Material You) ---
                let monet_available = !self.config.theme.oled && self.config.theme.wallpaper;
                let is_custom = self.config.theme.custom_accent;
                let is_monet = !is_custom && monet_available && self.config.theme.monet_enabled;
                let is_preset = !is_custom && !is_monet;

                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Color source").size(14.0).color(pal.muted));
                    if choice(ui, "Color Theme", is_preset, pal)
                        .on_hover_text("Pick any of the 22 curated color themes — works with wallpapers and OLED Black.")
                        .clicked()
                    {
                        self.config.theme.monet_enabled = false;
                        self.config.theme.custom_accent = false;
                        changed = true;
                    }
                    if choice(ui, "Custom Color", is_custom, pal)
                        .on_hover_text("Pick any custom RGB / hex primary and secondary accent colors.")
                        .clicked()
                    {
                        if !self.config.theme.custom_accent {
                            self.config.theme.custom_accent_primary = [pal.accent_a.r(), pal.accent_a.g(), pal.accent_a.b()];
                            self.config.theme.custom_accent_secondary = [pal.accent_b.r(), pal.accent_b.g(), pal.accent_b.b()];
                        }
                        self.config.theme.custom_accent = true;
                        self.config.theme.monet_enabled = false;
                        changed = true;
                    }
                    if monet_available
                        && choice(ui, "Material You (Auto)", is_monet, pal)
                            .on_hover_text("Automatically extract accent colors from the active wallpaper.")
                            .clicked()
                    {
                        self.config.theme.monet_enabled = true;
                        self.config.theme.custom_accent = false;
                        changed = true;
                    }
                });
                ui.add_space(10.0);

                egui::Grid::new("color_grid").num_columns(4).spacing([16.0, 10.0]).show(ui, |ui| {
                    if is_custom {
                        ui.label(RichText::new("Primary accent").color(pal.muted));
                        ui.horizontal(|ui| {
                            if ui.color_edit_button_srgb(&mut self.config.theme.custom_accent_primary).changed() {
                                changed = true;
                            }
                            let [r, g, b] = self.config.theme.custom_accent_primary;
                            ui.label(RichText::new(format!("#{r:02X}{g:02X}{b:02X}")).monospace().size(12.0).color(pal.muted));
                        });
                        ui.label(RichText::new("Secondary accent").color(pal.muted));
                        ui.horizontal(|ui| {
                            if ui.color_edit_button_srgb(&mut self.config.theme.custom_accent_secondary).changed() {
                                changed = true;
                            }
                            let [r, g, b] = self.config.theme.custom_accent_secondary;
                            ui.label(RichText::new(format!("#{r:02X}{g:02X}{b:02X}")).monospace().size(12.0).color(pal.muted));
                            let (sr, _) = ui.allocate_exact_size(Vec2::new(42.0, 16.0), Sense::hover());
                            gradient_h(ui.painter(), sr, pal.accent_a, pal.accent_b);
                        });
                    } else if is_monet {
                        ui.label(RichText::new("Material You flavor").color(pal.muted));
                        egui::ComboBox::from_id_salt("monet_flavor_combo")
                            .selected_text(self.config.theme.monet_flavor.label())
                            .width(205.0)
                            .show_ui(ui, |ui| {
                                for f in MonetFlavor::ALL {
                                    if ui.selectable_label(self.config.theme.monet_flavor == f, f.label()).clicked() {
                                        self.config.theme.monet_flavor = f;
                                        changed = true;
                                    }
                                }
                            });
                        ui.label(RichText::new("Generated palette").color(pal.muted));
                        ui.horizontal(|ui| {
                            for c in [pal.accent_a, pal.accent_b, pal.card_hi, pal.outline] {
                                let (r, _) = ui.allocate_exact_size(Vec2::new(22.0, 18.0), Sense::hover());
                                ui.painter().rect_filled(r, CornerRadius::same(6), c);
                                ui.painter().rect_stroke(r, CornerRadius::same(6), Stroke::new(1.0_f32, with_alpha(Color32::WHITE, 45)), StrokeKind::Inside);
                            }
                        });
                    } else {
                        ui.label(RichText::new("Accent theme").color(pal.muted));
                        ui.horizontal(|ui| {
                            egui::ComboBox::from_id_salt("theme_accent_combo")
                                .selected_text(self.config.theme.preset.label())
                                .width(205.0)
                                .show_ui(ui, |ui| {
                                    for p in AccentPreset::ALL {
                                        if ui.selectable_label(self.config.theme.preset == p, p.label()).clicked() {
                                            self.config.theme.preset = p;
                                            changed = true;
                                        }
                                    }
                                });
                            let (c1, c2) = self.config.theme.preset.swatch();
                            let (sr, _) = ui.allocate_exact_size(Vec2::new(42.0, 16.0), Sense::hover());
                            gradient_h(ui.painter(), sr, c1, c2);
                        });
                        ui.label("");
                        ui.label("");
                    }
                    ui.end_row();
                });

                ui.add_space(10.0);
                ui.separator();
                ui.add_space(10.0);

                // --- 3. Surface & Motion ---
                egui::Grid::new("surface_grid").num_columns(4).spacing([16.0, 10.0]).show(ui, |ui| {
                    ui.label(RichText::new("Surface mode").color(pal.muted));
                    let mode_txt = match (self.config.theme.dark_mode, self.config.theme.oled) {
                        (true, true) => "OLED Black",
                        (true, false) => "Dark Glass",
                        (false, _) => "Light",
                    };
                    egui::ComboBox::from_id_salt("theme_mode_combo")
                        .selected_text(mode_txt)
                        .width(180.0)
                        .show_ui(ui, |ui| {
                            for (label, dark, oled) in [("Dark Glass", true, false), ("OLED Black", true, true), ("Light", false, false)] {
                                let on = self.config.theme.dark_mode == dark && self.config.theme.oled == oled;
                                if ui.selectable_label(on, label).clicked() {
                                    self.config.theme.dark_mode = dark;
                                    self.config.theme.oled = oled;
                                    changed = true;
                                }
                            }
                        });

                    ui.label(RichText::new("Glow intensity").color(pal.muted));
                    egui::ComboBox::from_id_salt("theme_glow_combo")
                        .selected_text(self.config.theme.gradient_level.label())
                        .width(180.0)
                        .show_ui(ui, |ui| {
                            for g in GradientLevel::ALL {
                                if ui.selectable_label(self.config.theme.gradient_level == g, g.label()).clicked() {
                                    self.config.theme.gradient_level = g;
                                    changed = true;
                                }
                            }
                        });
                    ui.end_row();
                });

                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    changed |= toggle_switch(ui, &mut self.config.theme.animations, animated, pal);
                    ui.label(RichText::new("Launcher animations").size(13.5).color(pal.text))
                        .on_hover_text("Smooth hover glows and transitions. Turn off for 0% idle GPU usage.");
                    ui.label(RichText::new("(off = 0% idle GPU)").size(12.0).color(pal.muted));
                });
            });
            ui.add_space(12.0);
            card().fill(pal.card).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(RichText::new("Install").size(16.0).color(pal.text));
                ui.add_space(4.0);
                egui::Grid::new("inst").num_columns(2).spacing([14.0, 10.0]).show(ui, |ui| {
                    ui.label("Install folder");
                    ui.horizontal(|ui| {
                        let mut s = self.config.install_dir.to_string_lossy().into_owned();
                        if ui.add(egui::TextEdit::singleline(&mut s).desired_width(420.0)).changed() {
                            self.config.install_dir = PathBuf::from(s);
                            changed = true;
                            self.refresh_disk_state();
                            self.refresh_cache_buckets();
                        }
                        if pill(ui, "Browse", false, pal).clicked()
                            && let Some(d) = rfd::FileDialog::new().pick_folder()
                        {
                            self.config.install_dir = d;
                            changed = true;
                            self.refresh_disk_state();
                            self.refresh_cache_buckets();
                        }
                    });
                    ui.end_row();
                    ui.label("Shader cache folder").on_hover_text("Optional custom LARP_CACHE_DIR (e.g. move cache to another drive or reuse an existing cache). Blank = default.");
                    ui.horizontal(|ui| {
                        let mut cs = self.config.cache_dir.to_string_lossy().into_owned();
                        if ui.add(egui::TextEdit::singleline(&mut cs).hint_text("default (<install>/cache)").desired_width(350.0)).changed() {
                            self.config.cache_dir = PathBuf::from(cs);
                            changed = true;
                            self.refresh_cache_buckets();
                        }
                        if pill(ui, "Browse", false, pal).clicked()
                            && let Some(d) = rfd::FileDialog::new().pick_folder()
                        {
                            self.config.cache_dir = d;
                            changed = true;
                            self.refresh_cache_buckets();
                        }
                        if !self.config.cache_dir.as_os_str().is_empty() && pill(ui, "Default", false, pal).clicked() {
                            self.config.cache_dir = PathBuf::new();
                            changed = true;
                            self.refresh_cache_buckets();
                        }
                    });
                    ui.end_row();
                    ui.label("Release source");
                    changed |= ui.text_edit_singleline(&mut self.config.release_repo).changed();
                    ui.end_row();
                    ui.label("GitHub token");
                    changed |= ui.add(egui::TextEdit::singleline(&mut self.config.github_token).password(true).hint_text("optional (for private repos)")).changed();
                    ui.end_row();
                });
                ui.add_space(4.0);
                changed |= ui.checkbox(&mut self.config.auto_update, "Auto update runtime when the launcher opens").changed();
                changed |= ui
                    .checkbox(&mut self.config.minimize_on_play, "Minimize & rest launcher during gameplay (0% CPU/GPU)")
                    .on_hover_text("Automatically minimizes the launcher when Play starts and restores it when the game exits.")
                    .changed();
                ui.add_space(6.0);
                let cache_mb = self.cached_cache_mb;
                ui.horizontal_wrapped(|ui| {
                    if pill(ui, "Repair install", true, pal)
                        .on_hover_text("Repairs nested bin layout, verifies shaders, cleans temp files, and reapplies NVIDIA profile. Never touches saves.")
                        .clicked()
                    {
                        let cfg = self.config.clone();
                        let tx = self.log_tx.clone();
                        std::thread::spawn(move || backend::repair_install(cfg, tx));
                        self.tab = Tab::Logs;
                    }
                    if pill(ui, "Prune Stale Caches", false, pal)
                        .on_hover_text("Deletes superseded driver pipeline blob folders while keeping your active shader cache intact.")
                        .clicked()
                    {
                        match backend::prune_stale_caches(&self.config) {
                            Ok((0, _)) => {
                                self.shortcut_status = "No stale driver caches found.".to_string();
                            }
                            Ok((n, bytes)) => {
                                let mb = bytes / (1024 * 1024);
                                self.shortcut_status = format!("Pruned {n} stale cache folder(s) ({mb} MB freed).");
                                backend::push_log(&self.log_tx, LogKind::Info, self.shortcut_status.clone());
                                self.refresh_cache_buckets();
                            }
                            Err(e) => backend::push_log(&self.log_tx, LogKind::Error, e),
                        }
                    }
                    if pill(ui, &format!("Clear all caches ({cache_mb} MB)"), false, pal)
                        .on_hover_text("Delete shader, pipeline, and driver caches to fix visual glitches.")
                        .clicked()
                    {
                        backend::clear_shader_cache(&self.config, &self.log_tx);
                        self.refresh_cache_buckets();
                    }
                    if pill(ui, "Apply NVIDIA profile", false, pal)
                        .on_hover_text("Applies recommended NVIDIA driver settings (1 GiB shader heap + 10 GB DXCache cap).")
                        .clicked()
                    {
                        let cfg = self.config.clone();
                        let tx = self.log_tx.clone();
                        std::thread::spawn(move || backend::run_nvprofile(cfg, tx));
                        self.tab = Tab::Logs;
                    }
                    if pill(ui, "Create Desktop Shortcut", false, pal)
                        .on_hover_text("Creates a 1-click Play shortcut on your desktop (--play --exit-on-close).")
                        .clicked()
                    {
                        match backend::create_desktop_shortcut(&self.config) {
                            Ok(p) => {
                                self.shortcut_status = format!("Shortcut created: {}", p.display());
                                backend::push_log(&self.log_tx, LogKind::Info, self.shortcut_status.clone());
                            }
                            Err(e) => self.shortcut_status = e,
                        }
                    }
                    if pill(ui, "Copy Steam Command", false, pal)
                        .on_hover_text("Copies direct-launch command for Steam's 'Add a Non-Steam Game' or desktop launchers.")
                        .clicked()
                    {
                        let cmd = backend::shortcut_command(&self.config);
                        ui.ctx().copy_text(cmd);
                        self.shortcut_status = "Copied direct-launch command to clipboard.".to_string();
                    }
                    if pill(ui, "Open game log", false, pal).on_hover_text("Open the game logs folder.").clicked() {
                        let _ = open::that(self.config.install_dir.join("logs"));
                    }
                    if pill(ui, "Open data folder", false, pal).on_hover_text("Open the saves and runtime data folder.").clicked() {
                        let d = self.config.install_dir.join("data");
                        let _ = std::fs::create_dir_all(&d);
                        let _ = open::that(d);
                    }
                });
                if !self.shortcut_status.is_empty() {
                    ui.add_space(4.0);
                    ui.label(RichText::new(&self.shortcut_status).size(12.0).color(pal.success));
                }
                ui.add_space(8.0);
                ui.label(RichText::new("Interactive cache visualizer (click any bucket to clear)").size(13.5).color(pal.muted));
                let buckets = self.cached_buckets.clone();
                cache_visualizer(ui, &buckets, pal);
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for (label, path, bytes) in buckets {
                        let mb = bytes / (1024 * 1024);
                        if choice(ui, &format!("{label} ({mb} MB)"), false, pal).clicked() {
                            match backend::clear_cache_bucket(&path) {
                                Ok(()) => {
                                    backend::push_log(&self.log_tx, LogKind::Info, format!("Cleared {label}."));
                                    self.refresh_cache_buckets();
                                }
                                Err(e) => backend::push_log(&self.log_tx, LogKind::Error, e),
                            }
                        }
                    }
                });
            });
            ui.add_space(12.0);
            card().fill(pal.card).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(RichText::new("Advanced launch overrides").size(16.0).color(pal.text));
                ui.label(RichText::new("Optional extra title args and KEY=VALUE environment overrides (one per line).").size(12.5).color(pal.muted));
                ui.add_space(6.0);
                ui.label(RichText::new("Extra title arguments").size(13.0).color(pal.muted));
                changed |= ui.add(egui::TextEdit::singleline(&mut self.config.custom_args).hint_text("e.g. -windowed").desired_width(f32::INFINITY)).changed();
                ui.add_space(6.0);
                ui.label(RichText::new("Custom environment variables").size(13.0).color(pal.muted));
                changed |= ui.add(egui::TextEdit::multiline(&mut self.config.custom_env).desired_rows(3).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace).hint_text("LARP_GPU_TIMING=1")).changed();
            });
            if cfg!(target_os = "linux") {
                ui.add_space(12.0);
                card().fill(pal.card).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(RichText::new("Wine / VKD3D-Proton").size(16.0).color(pal.text));
                    ui.add_space(4.0);
                    egui::Grid::new("lin").num_columns(2).spacing([14.0, 10.0]).show(ui, |ui| {
                        ui.label("Wine binary").on_hover_text("Path to Proton or Wine executable used to run Infinite.");
                        if ui.text_edit_singleline(&mut self.config.linux.wine_binary).changed() {
                            self.wine_ok = backend::wine_available(&self.config.linux.wine_binary);
                            changed = true;
                        }
                        ui.end_row();
                        ui.label("WINEPREFIX").on_hover_text("Isolated Wine prefix folder for Infinite.");
                        let mut s = self.config.linux.wine_prefix.to_string_lossy().into_owned();
                        if ui.text_edit_singleline(&mut s).changed() {
                            self.config.linux.wine_prefix = PathBuf::from(s);
                            changed = true;
                        }
                        ui.end_row();
                        ui.label("VKD3D_CONFIG").on_hover_text("VKD3D-Proton flags (dxr,dxr11 enables ray tracing on Linux).");
                        changed |= ui.text_edit_singleline(&mut self.config.linux.vkd3d_config).changed();
                        ui.end_row();
                        ui.label("Reflex").on_hover_text("Disables Reflex under Wine to prevent ~45ms Vulkan sync stalls.");
                        changed |= ui.checkbox(&mut self.config.linux.disable_reflex, "Off under Wine (avoids latency stalls)").changed();
                        ui.end_row();
                        ui.label("DXIL Loop Shape").on_hover_text("Structurizes multi-exit DXIL loops for vkd3d-proton dxil-spirv stability (LARP_LOOP_SHAPE).");
                        let ls_lbl = AUTO_ON_OFF.iter().find(|(k, _)| *k == self.config.linux.loop_shape).map_or("Auto", |(_, l)| *l);
                        egui::ComboBox::from_id_salt("lin_loop_shape")
                            .selected_text(ls_lbl)
                            .width(180.0)
                            .show_ui(ui, |ui| {
                                for (k, l) in AUTO_ON_OFF {
                                    if ui.selectable_label(self.config.linux.loop_shape == k, l).clicked() {
                                        self.config.linux.loop_shape = k.to_string();
                                        changed = true;
                                    }
                                }
                            });
                        ui.end_row();
                    });
                    ui.add_space(8.0);
                    let is_installing = self.installing.load(Ordering::Acquire);
                    if ui.add_enabled_ui(!is_installing, |ui| pill(ui, if is_installing { "Downloading GE-Proton..." } else { "Download latest GE-Proton" }, !self.wine_ok, pal)).inner.clicked() {
                        self.start_proton_download();
                    }
                });
            }
            if changed {
                self.config.save();
            }
        });
    }
}

impl eframe::App for LauncherApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        for _ in 0..512 {
            let Ok(e) = self.log_rx.try_recv() else { break };
            if e.kind == LogKind::Game {
                self.telemetry.ingest_line(&e.message);
            }
            self.logs.push_back(e);
            if self.logs.len() > 3000 {
                self.logs.pop_front();
            }
        }
        while let Ok(new_wine) = self.proton_rx.try_recv() {
            self.config.linux.wine_binary = new_wine;
            self.config.save();
            self.refresh_disk_state();
        }
        while let Ok(res) = self.prebuilt_rx.try_recv() {
            match res {
                Ok(msg) => self.save_status = msg,
                Err(e) => self.save_status = format!("Prebuilt save error: {e}"),
            }
            self.refresh_saves();
        }
        while let Ok(snap) = self.startup_rx.try_recv() {
            self.hardware = snap.hardware;
            if self.telemetry.samples.is_empty() {
                self.telemetry = snap.telemetry;
            }
        }
        while let Ok(res) = self.launcher_update_rx.try_recv() {
            match res {
                Ok((tag, exe)) => {
                    self.launcher_update_status = format!("Launcher {tag} installed — click Restart now to apply.");
                    self.launcher_restart_exe = Some(exe);
                }
                Err(e) => {
                    self.launcher_update_status = format!("Update failed: {e}");
                }
            }
        }
        while let Ok(snap) = self.disk_rx.try_recv() {
            self.cached_game_found = snap.game_found;
            self.cached_installed = snap.installed;
            self.cached_shaders_ok = snap.shaders_ok;
            self.cached_version = snap.version;
            self.rollback_version = snap.rollback_ver;
            self.cached_upscalers = snap.upscalers;
            if let Some(buckets) = snap.buckets {
                self.cached_cache_mb = buckets.iter().map(|b| b.2).sum::<u64>() / (1024 * 1024);
                self.cached_buckets = buckets;
            }
            self.wine_ok = snap.wine_ok;
        }
        while let Ok(report) = self.crash_rx.try_recv() {
            self.last_crash = report;
            self.confirm_stop = false;
            self.refresh_saves();
        }
        while let Ok(buckets) = self.cache_rx.try_recv() {
            self.cached_cache_mb = buckets.iter().map(|b| b.2).sum::<u64>() / (1024 * 1024);
            self.cached_buckets = buckets;
        }
        while let Ok(snap) = self.saves_rx.try_recv() {
            self.live_saves = snap.live_saves;
            self.save_backups = snap.save_backups;
            self.standalone_saves = snap.standalone_saves;
            self.has_deleted_saves = snap.has_deleted;
            self.achievements = snap.achievements;
        }
        let now_installing = self.installing.load(Ordering::Acquire);
        if self.was_installing && !now_installing {
            self.refresh_disk_state();
        }
        self.was_installing = now_installing;
        let now_mod_busy = self.mod_busy.load(Ordering::Acquire);
        if self.was_mod_busy && !now_mod_busy {
            self.refresh_mods();
            if self.mod_status.starts_with("Downloading ") {
                self.mod_status = "Mod operation finished (see Logs for details).".to_string();
            }
        }
        self.was_mod_busy = now_mod_busy;
        if self.pending_auto_play && self.cached_installed && self.cached_game_found && !self.is_running() {
            self.pending_auto_play = false;
            self.start_game();
            self.tab = Tab::Logs;
        }
        // Keyboard navigation shortcuts (Kelvaroq-style ergonomics)
        ctx.input(|i| {
            if i.modifiers.command {
                if i.key_pressed(egui::Key::Num1) { self.tab = Tab::Play; }
                else if i.key_pressed(egui::Key::Num2) { self.tab = Tab::Setup; }
                else if i.key_pressed(egui::Key::Num3) { self.tab = Tab::Graphics; }
                else if i.key_pressed(egui::Key::Num4) { self.tab = Tab::Mods; }
                else if i.key_pressed(egui::Key::Num5) { self.tab = Tab::Saves; }
                else if i.key_pressed(egui::Key::Num6) { self.tab = Tab::Controls; }
                else if i.key_pressed(egui::Key::Num7) { self.tab = Tab::Logs; }
                else if i.key_pressed(egui::Key::Comma) { self.tab = Tab::Settings; }
            }
            if i.key_pressed(egui::Key::Escape) {
                self.preset_panel_open = false;
            }
        });
        let (wp_tex, monet_seed) = self.ensure_wallpaper_texture(ctx);
        let has_wp = wp_tex.is_some();
        let was_running = self.is_running();
        let needs_theme_apply = self
            .applied_theme
            .as_ref()
            .is_none_or(|(t, s, _)| t != &self.config.theme || *s != monet_seed);
        if needs_theme_apply {
            let pal = Palette::from_settings(&self.config.theme, monet_seed);
            pal.apply(ctx, self.config.theme.dark_mode, self.config.theme.animations);
            self.applied_theme = Some((self.config.theme.clone(), monet_seed, pal));
        }
        let pal = self.applied_theme.as_ref().unwrap().2;

        let animated = self.config.theme.animations;
        let now = ctx.input(|i| i.time);
        if self.tab != self.prev_tab {
            self.prev_tab = self.tab;
            self.tab_switched_at = now;
            self.refresh_disk_state();
            if self.tab == Tab::Settings {
                let cache_stale = self
                    .last_cache_scan
                    .is_none_or(|t| t.elapsed() >= Duration::from_secs(30));
                if cache_stale {
                    self.refresh_cache_buckets();
                }
            }
            if self.tab == Tab::Saves {
                self.refresh_saves();
            }
            if self.tab == Tab::Mods {
                self.refresh_mods();
            }
        }
        let raw = if !animated || self.tab_switched_at < 0.0 {
            1.0_f32
        } else {
            ((now - self.tab_switched_at).max(0.0) / 0.18).min(1.0) as f32
        };
        let ease = raw * raw * (3.0 - 2.0 * raw);
        if animated && raw < 1.0 {
            ctx.request_repaint();
        }

        // Paint full-bleed wallpaper across the ENTIRE app window (behind sidebar + main panel).
        if let Some(tex) = &wp_tex {
            let bg_painter = ctx.layer_painter(egui::LayerId::background());
            paint_wallpaper(&bg_painter, ctx.screen_rect(), tex, &self.config.theme);
        }

        let nav_fill = if has_wp {
            with_alpha(pal.window, if self.config.theme.dark_mode { 145 } else { 175 })
        } else {
            pal.window
        };
        let outer_fill = if has_wp { Color32::TRANSPARENT } else { pal.window };
        let inner_panel_fill = if has_wp {
            with_alpha(pal.panel, if self.config.theme.dark_mode { 72 } else { 115 })
        } else {
            pal.panel
        };

        egui::SidePanel::left("nav")
            .exact_width(100.0)
            .resizable(false)
            .frame(Frame::new().fill(nav_fill))
            .show(ctx, |ui| self.sidebar(ui, &pal));

        egui::CentralPanel::default()
            .frame(Frame::new().fill(outer_fill).inner_margin(Margin { left: 10, right: 12, top: 12, bottom: 12 }))
            .show(ctx, |ui| {
                Frame::new()
                    .fill(inner_panel_fill)
                    .stroke(Stroke::new(1.0_f32, with_alpha(pal.outline, if has_wp { 120 } else { 255 })))
                    .corner_radius(CornerRadius::same(26))
                    .inner_margin(Margin::same(18))
                    .show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    ui.multiply_opacity(ease);
                    ui.add_space((1.0 - ease) * 8.0);
                    ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match self.tab {
                        Tab::Play => self.play_page(ui, &pal),
                        Tab::Setup => self.setup_page(ui, &pal),
                        Tab::Graphics => self.graphics_page(ui, &pal),
                        Tab::Mods => self.mods_page(ui, &pal),
                        Tab::Saves => self.saves_page(ui, &pal),
                        Tab::Controls => self.controls_page(ui, &pal),
                        Tab::Logs => self.logs_page(ui, &pal),
                        Tab::Settings => self.settings_page(ui, &pal),
                    });
                });
            });

        if was_running && !self.is_running() {
            self.stats = backend::load_stats();
            if self.minimized_for_game {
                self.minimized_for_game = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            }
            if self.exit_on_close {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        if self.is_running()
            || now_installing
            || now_mod_busy
            || self.disk_scan_busy.load(Ordering::Acquire)
            || self.cache_scan_busy.load(Ordering::Acquire)
            || self.launcher_updating.load(Ordering::Acquire)
            || self.launcher_checking.load(Ordering::Acquire)
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
    }
}
