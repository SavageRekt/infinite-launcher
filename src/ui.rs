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

use crate::backend::{self, LogEntry, LogKind, ReleaseInfo, RunningChild, Stats};
use crate::config::{
    AppConfig, FRAME_GEN_MODES, FRAME_RATES, Licenses, PerfPreset, Profile, REFLEX_MODES, RESOLUTIONS,
    TEXTURE_DETAILS, UPSCALER_SCALES, UPSCALERS,
};
use crate::saves::{self, LiveSaveSummary, SaveBackup};
use crate::system::{HardwareInfo, TelemetryTracker};
use crate::theme::{
    AccentPreset, GradientLevel, MonetFlavor, MonetSeed, Palette, ThemeSettings, WallpaperPreset, draw_outer_glow,
    gradient_h, lerp_color, load_wallpaper_and_seed, paint_wallpaper,
};

struct DiskStateSnapshot {
    game_found: bool,
    installed: bool,
    version: Option<String>,
    upscalers: [Option<String>; 3],
    buckets: Option<Vec<(&'static str, PathBuf, u64)>>,
    wine_ok: bool,
}

struct SavesSnapshot {
    live_saves: Option<LiveSaveSummary>,
    save_backups: Vec<SaveBackup>,
    standalone_saves: Option<(String, PathBuf)>,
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
    Saves,
    Controls,
    Logs,
    Settings,
}

const NAV: [Tab; 6] = [Tab::Play, Tab::Setup, Tab::Graphics, Tab::Saves, Tab::Controls, Tab::Logs];

impl Tab {
    fn label(self) -> &'static str {
        match self {
            Self::Play => "Play",
            Self::Setup => "Setup",
            Self::Graphics => "Graphics",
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
    pub stats: Stats,
    pub latest: Arc<Mutex<Option<ReleaseInfo>>>,
    pub launcher_latest: Arc<Mutex<Option<ReleaseInfo>>>,
    pub launcher_updating: Arc<AtomicBool>,
    pub launcher_checking: Arc<AtomicBool>,
    pub launcher_update_tx: Sender<Result<(String, PathBuf), String>>,
    pub launcher_update_rx: Receiver<Result<(String, PathBuf), String>>,
    pub launcher_update_status: String,
    pub launcher_restart_exe: Option<PathBuf>,
    pub upscaler_latest: Arc<Mutex<[Option<String>; 3]>>,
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
    pub hardware: HardwareInfo,
    pub telemetry: TelemetryTracker,
    pub auto_tune_msg: String,
    pub cached_game_found: bool,
    pub cached_installed: bool,
    pub cached_version: Option<String>,
    pub cached_upscalers: [Option<String>; 3],
    pub cached_buckets: Vec<(&'static str, PathBuf, u64)>,
    pub cached_cache_mb: u64,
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
    ui.painter().circle_filled(egui::pos2(cx, rect.center().y), 8.5, Color32::WHITE);
    changed
}

/// Renders a glowing neon FPS & frame-time sparkline chart.
fn fps_sparkline(ui: &mut Ui, telemetry: &TelemetryTracker, target_fps: u32, pal: &Palette) {
    let desired = Vec2::new(ui.available_width().min(310.0), 66.0);
    let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(14), with_alpha(pal.window, 175));
    p.rect_stroke(rect, CornerRadius::same(14), Stroke::new(1.0_f32, with_alpha(pal.accent_a, 75)), StrokeKind::Inside);

    if telemetry.samples.len() < 2 {
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Live FPS telemetry ready",
            FontId::proportional(12.0),
            pal.muted,
        );
        return;
    }

    let inner = rect.shrink2(Vec2::new(10.0, 10.0));
    let max_fps = (target_fps as f32 * 1.25).max(75.0);
    // Target FPS dashed reference line
    let target_y = inner.bottom() - ((target_fps as f32 / max_fps).clamp(0.0, 1.0) * inner.height());
    p.line_segment(
        [egui::pos2(inner.left(), target_y), egui::pos2(inner.right(), target_y)],
        Stroke::new(1.0_f32, with_alpha(pal.accent_b, 90)),
    );

    let n = telemetry.samples.len();
    let mut pts = Vec::with_capacity(n);
    for (i, s) in telemetry.samples.iter().enumerate() {
        let x = inner.left() + (i as f32 / (n - 1).max(1) as f32) * inner.width();
        let y = inner.bottom() - (s.fps / max_fps).clamp(0.0, 1.0) * inner.height();
        pts.push(egui::pos2(x, y));
    }
    // Soft neon glow stroke behind the crisp foreground curve
    p.add(egui::Shape::line(pts.clone(), Stroke::new(4.5_f32, with_alpha(pal.accent_a, 48))));
    p.add(egui::Shape::line(pts, Stroke::new(2.0_f32, pal.accent_a)));

    if let Some(cur) = telemetry.current() {
        let label = format!("{:.0} fps  •  1% {:.0}  •  {:.1} ms", cur.fps, telemetry.one_percent_low(), cur.ms);
        p.text(
            egui::pos2(rect.left() + 10.0, rect.top() + 8.0),
            Align2::LEFT_TOP,
            label,
            FontId::monospace(10.5),
            pal.text,
        );
    }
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

impl LauncherApp {
    pub fn new(initial_tab: Option<Tab>, egui_ctx: egui::Context) -> Self {
        let config = AppConfig::load();
        let repaired_bin = backend::repair_nested_bin(&config.install_dir);
        let (log_tx, log_rx) = mpsc::channel();
        backend::push_log(&log_tx, LogKind::Info, format!("Ready on {} ({}).", std::env::consts::OS, std::env::consts::ARCH));
        if repaired_bin {
            backend::push_log(&log_tx, LogKind::Setup, "Repaired nested bin/bin/ runtime layout automatically.");
        }
        backend::cleanup_old_launcher_binary();
        let latest: Arc<Mutex<Option<ReleaseInfo>>> = Arc::new(Mutex::new(None));
        let launcher_latest: Arc<Mutex<Option<ReleaseInfo>>> = Arc::new(Mutex::new(None));
        let launcher_updating = Arc::new(AtomicBool::new(false));
        let launcher_checking = Arc::new(AtomicBool::new(false));
        let (launcher_update_tx, launcher_update_rx) = mpsc::channel();
        let upscaler_latest: Arc<Mutex<[Option<String>; 3]>> = Arc::new(Mutex::new([None, None, None]));
        let installing = Arc::new(AtomicBool::new(false));
        {
            let (cfg, slot, tx, busy, up_slot, ctx) = (
                config.clone(),
                latest.clone(),
                log_tx.clone(),
                installing.clone(),
                upscaler_latest.clone(),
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
                let rel = backend::latest_release(&cfg.release_repo, tok.as_deref());
                let newer = match (&rel, cfg.installed_version()) {
                    (Some(r), Some(have)) => backend::is_newer(&r.tag_name, &have),
                    _ => false,
                };
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = rel;
                ctx.request_repaint();
                if newer && cfg.auto_update {
                    backend::push_log(&tx, LogKind::Setup, "Auto update: installing newest release.");
                    backend::install_latest(cfg, tx, busy);
                    ctx.request_repaint();
                }
                for (i, kind) in backend::UpscalerKind::ALL.iter().enumerate() {
                    if let Some(r) = backend::latest_release(kind.repo(), tok.as_deref()) {
                        up_slot.lock().unwrap_or_else(|e| e.into_inner())[i] = Some(r.tag_name);
                        ctx.request_repaint();
                    }
                }
            });
        }
        // Run slow startup probes (nvidia-smi, play.log tail) off the UI thread so the window opens instantly.
        let (startup_tx, startup_rx) = mpsc::channel();
        {
            let play_log = config.install_dir.join("logs").join("play.log");
            let ctx = egui_ctx.clone();
            std::thread::spawn(move || {
                let hardware = HardwareInfo::detect();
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
        // Fast build/install/upscaler probes take <1 ms; run immediately so Play shows READY on frame 1
        // instead of waiting behind a multi-second Windows recursive shader/pipeline cache walk.
        let cached_game_found = config.game_found();
        let cached_installed = config.installed();
        let cached_version = config.installed_version();
        let cached_upscalers = [
            backend::upscaler_version(&config, backend::UpscalerKind::Dlss),
            backend::upscaler_version(&config, backend::UpscalerKind::Fsr),
            backend::upscaler_version(&config, backend::UpscalerKind::Streamline),
        ];
        let start_tab = initial_tab.unwrap_or(Tab::Play);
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
            stats: backend::load_stats(),
            latest,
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
            hardware: HardwareInfo::placeholder(),
            telemetry: TelemetryTracker::default(),
            auto_tune_msg: String::new(),
            cached_game_found,
            cached_installed,
            cached_version,
            cached_upscalers,
            cached_buckets: Vec::new(),
            cached_cache_mb: 0,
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
                version: cfg.installed_version(),
                upscalers: [
                    backend::upscaler_version(&cfg, backend::UpscalerKind::Dlss),
                    backend::upscaler_version(&cfg, backend::UpscalerKind::Fsr),
                    backend::upscaler_version(&cfg, backend::UpscalerKind::Streamline),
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

    fn start_game(&mut self) {
        let cfg = self.config.clone();
        let (child, tx) = (self.running.clone(), self.log_tx.clone());
        std::thread::spawn(move || backend::launch_game(cfg, child, tx));
    }

    fn start_install(&mut self) {
        if self.installing.load(Ordering::Acquire) {
            return;
        }
        let cfg = self.config.clone();
        let tx = self.log_tx.clone();
        let busy = self.installing.clone();
        std::thread::spawn(move || backend::install_latest(cfg, tx, busy));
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
                        if button(ui, "Stop", Look::Danger, 15.0, 44.0, 22, 120.0, pal)
                            .on_hover_text("Stop the running game process.")
                            .clicked()
                        {
                            backend::stop_game(&self.running, &self.log_tx);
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
                        ui.label(
                            RichText::new(format!(
                                "{} ({vram_txt})  •  {} ({} threads)  •  {} GB RAM",
                                self.hardware.gpu_name, self.hardware.cpu_name, self.hardware.cpu_threads, self.hardware.ram_gb
                            ))
                            .size(12.0)
                            .color(pal.muted),
                        );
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
        let rows: Vec<(String, bool, Tab, bool)> = vec![
            ("Game folder configured".to_string(), self.cached_game_found, Tab::Setup, false),
            ("Runtime installed".to_string(), self.cached_installed, Tab::Setup, false),
            (match &upd { Some(t) => format!("Up to date (update {t} available)"), None => "Up to date".into() }, upd.is_none() && self.cached_installed, Tab::Setup, false),
            ("Wine / Proton found".to_string(), self.wine_ok, Tab::Settings, true),
        ];
        let rows = if cfg!(target_os = "linux") { rows } else { rows.into_iter().take(3).collect() };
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
        ui.label(RichText::new("Release notes").size(20.0).color(pal.text));
        ui.add_space(6.0);
        let notes = self.latest.lock().unwrap_or_else(|e| e.into_inner()).clone();
        card().fill(pal.card).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            match notes {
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
            ui.horizontal(|ui| {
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
                if ui.add_enabled_ui(!is_installing, |ui| pill(ui, "Install from .zip", false, pal).on_hover_text("Install a local Infinite runtime .zip archive.")).inner.clicked()
                    && let Some(zip) = rfd::FileDialog::new().add_filter("Zip archive", &["zip"]).pick_file()
                {
                    let cfg = self.config.clone();
                    let tx = self.log_tx.clone();
                    let busy = self.installing.clone();
                    std::thread::spawn(move || backend::install_from_zip(cfg, zip, tx, busy));
                    self.tab = Tab::Logs;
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
            ui.label(RichText::new("3  Upscaler libraries (optional)").size(16.0).color(pal.text));
            ui.label(RichText::new("Fetches and updates official NVIDIA DLSS, Streamline, and AMD FSR DLLs directly into bin/.").size(13.0).color(pal.muted));
            ui.add_space(8.0);
            let latest_up = self.upscaler_latest.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let mut need_action = Vec::new();
            for (i, kind) in backend::UpscalerKind::ALL.iter().enumerate() {
                let installed_ver = self.cached_upscalers[i].clone();
                let upstream = latest_up[i].as_deref();
                let has_update = match (&installed_ver, upstream) {
                    (Some(have), Some(lat)) => have == "installed" || backend::is_newer(lat, have),
                    _ => false,
                };
                if installed_ver.is_none() || has_update {
                    need_action.push(*kind);
                }
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                    let dot = match (&installed_ver, has_update) {
                        (None, _) => pal.muted,
                        (Some(_), true) => pal.warning,
                        (Some(_), false) => pal.success,
                    };
                    ui.painter().circle_filled(r.center(), 5.0, dot);
                    ui.label(RichText::new(kind.label()).size(13.5).color(pal.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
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
                        if let Some(have) = &installed_ver {
                            let status = if let Some(lat) = upstream && has_update {
                                format!("{have} -> {lat}")
                            } else {
                                have.clone()
                            };
                            ui.label(RichText::new(status).size(12.5).color(if has_update { pal.warning } else { pal.success }));
                        }
                    });
                });
                ui.add_space(4.0);
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if !need_action.is_empty()
                    && ui.add_enabled_ui(!is_installing, |ui| pill(ui, "Download / Update all", true, pal)).inner.clicked()
                {
                    let cfg = self.config.clone();
                    let tx = self.log_tx.clone();
                    let busy = self.installing.clone();
                    std::thread::spawn(move || backend::download_upscalers(cfg, need_action, tx, busy));
                    self.tab = Tab::Logs;
                }
                if pill(ui, "Check updates", false, pal).clicked() {
                    let tok_cfg = self.config.github_token.clone();
                    let up_slot = self.upscaler_latest.clone();
                    let tx = self.log_tx.clone();
                    std::thread::spawn(move || {
                        let tok = backend::resolve_token(&tok_cfg);
                        for (i, kind) in backend::UpscalerKind::ALL.iter().enumerate() {
                            if let Some(r) = backend::latest_release(kind.repo(), tok.as_deref()) {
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
        ui.add_space(10.0);
        ui.label(RichText::new("Tip: Press F10 in-game for live INFINITE SETTINGS and F9 for the performance overlay.").size(12.5).color(pal.muted));
        if changed {
            backend::write_options(&self.config);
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
                    match backend::export_diagnostic_bundle(&self.config, &dest) {
                        Ok(n) => backend::push_log(&self.log_tx, LogKind::Info, format!("Exported {n} diagnostic files to {}", dest.display())),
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
                for (k, l) in [(Some(LogKind::Error), "Errors"), (Some(LogKind::Game), "Game"), (Some(LogKind::Setup), "Setup"), (None, "All")] {
                    if choice(ui, l, self.log_filter == k, pal).clicked() {
                        self.log_filter = k;
                    }
                }
            });
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.log_search).hint_text("Search logs...").desired_width(320.0));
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
                .stick_to_bottom(true)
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
                                    .width(180.0)
                                    .show_ui(ui, |ui| {
                                        for wp in WallpaperPreset::ALL {
                                            if ui.selectable_label(self.config.theme.wallpaper_preset == wp, wp.label()).clicked() {
                                                self.config.theme.wallpaper_preset = wp;
                                                changed = true;
                                            }
                                        }
                                    });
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

                // --- 2. Dynamic Material You (Monet) / Accent Theme ---
                ui.horizontal(|ui| {
                    changed |= toggle_switch(ui, &mut self.config.theme.monet_enabled, animated, pal);
                    ui.label(RichText::new("Dynamic Material You (Monet)").size(14.0).color(pal.text))
                        .on_hover_text("Automatically matches launcher accent colors to your wallpaper.");
                    ui.label(RichText::new("(auto-extracts colors from any wallpaper)").size(12.0).color(pal.muted));
                });
                ui.add_space(8.0);
                egui::Grid::new("color_grid").num_columns(4).spacing([16.0, 10.0]).show(ui, |ui| {
                    if self.config.theme.monet_enabled {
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
                    ui.label("Release source");
                    changed |= ui.text_edit_singleline(&mut self.config.release_repo).changed();
                    ui.end_row();
                    ui.label("GitHub token");
                    changed |= ui.add(egui::TextEdit::singleline(&mut self.config.github_token).password(true).hint_text("optional (for private repos)")).changed();
                    ui.end_row();
                });
                ui.add_space(4.0);
                changed |= ui.checkbox(&mut self.config.auto_update, "Auto update runtime when the launcher opens").changed();
                ui.add_space(6.0);
                let cache_mb = self.cached_cache_mb;
                ui.horizontal_wrapped(|ui| {
                    if pill(ui, &format!("Clear all caches ({cache_mb} MB)"), false, pal)
                        .on_hover_text("Delete shader, pipeline, and driver caches to fix visual glitches.")
                        .clicked()
                    {
                        backend::clear_shader_cache(&self.config, &self.log_tx);
                        self.refresh_cache_buckets();
                    }
                    if pill(ui, "Apply NVIDIA profile", false, pal)
                        .on_hover_text("Applies recommended NVIDIA driver settings for Infinite.")
                        .clicked()
                    {
                        let cfg = self.config.clone();
                        let tx = self.log_tx.clone();
                        std::thread::spawn(move || backend::run_nvprofile(cfg, tx));
                        self.tab = Tab::Logs;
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
            self.cached_version = snap.version;
            self.cached_upscalers = snap.upscalers;
            if let Some(buckets) = snap.buckets {
                self.cached_cache_mb = buckets.iter().map(|b| b.2).sum::<u64>() / (1024 * 1024);
                self.cached_buckets = buckets;
            }
            self.wine_ok = snap.wine_ok;
        }
        while let Ok(buckets) = self.cache_rx.try_recv() {
            self.cached_cache_mb = buckets.iter().map(|b| b.2).sum::<u64>() / (1024 * 1024);
            self.cached_buckets = buckets;
        }
        while let Ok(snap) = self.saves_rx.try_recv() {
            self.live_saves = snap.live_saves;
            self.save_backups = snap.save_backups;
            self.standalone_saves = snap.standalone_saves;
        }
        let now_installing = self.installing.load(Ordering::Acquire);
        if self.was_installing && !now_installing {
            self.refresh_disk_state();
        }
        self.was_installing = now_installing;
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
                        Tab::Saves => self.saves_page(ui, &pal),
                        Tab::Controls => self.controls_page(ui, &pal),
                        Tab::Logs => self.logs_page(ui, &pal),
                        Tab::Settings => self.settings_page(ui, &pal),
                    });
                });
            });

        if was_running && !self.is_running() {
            self.stats = backend::load_stats();
        }
        if self.is_running()
            || now_installing
            || self.disk_scan_busy.load(Ordering::Acquire)
            || self.cache_scan_busy.load(Ordering::Acquire)
            || self.launcher_updating.load(Ordering::Acquire)
            || self.launcher_checking.load(Ordering::Acquire)
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
    }
}
