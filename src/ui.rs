use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Rect, RichText, ScrollArea, Sense, Stroke,
    StrokeKind, Ui, Vec2,
};

use crate::backend::{self, LogEntry, LogKind, ReleaseInfo, RunningChild, Stats};
use crate::config::{AppConfig, FRAME_RATES, Licenses, Profile, RESOLUTIONS};
use crate::theme::{AccentPreset, Palette, gradient_h, lerp_color};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Play,
    Setup,
    Graphics,
    Controls,
    Logs,
    Settings,
}

const NAV: [Tab; 5] = [Tab::Play, Tab::Setup, Tab::Graphics, Tab::Controls, Tab::Logs];

impl Tab {
    fn label(self) -> &'static str {
        match self {
            Self::Play => "Play",
            Self::Setup => "Setup",
            Self::Graphics => "Graphics",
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
    pub stats: Stats,
    pub latest: Arc<Mutex<Option<ReleaseInfo>>>,
    pub launcher_latest: Arc<Mutex<Option<String>>>,
    pub upscaler_latest: Arc<Mutex<[Option<String>; 3]>>,
    pub bindings_text: String,
    pub budget_text: String,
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

/// Accent outline that fades in while the pointer is over `rect`.
fn hover_outline(ui: &Ui, rect: Rect, radius: u8, pal: &Palette, id: impl std::hash::Hash) {
    let hov = ui.ctx().animate_bool_with_time(egui::Id::new(id), ui.rect_contains_pointer(rect), 0.18);
    if hov > 0.0 {
        let c = lerp_color(pal.accent_a, pal.accent_b, 0.5);
        ui.painter().rect_stroke(rect, CornerRadius::same(radius), Stroke::new(1.0_f32, with_alpha(c, (hov * 120.0) as u8)), StrokeKind::Inside);
    }
}

/// A flat button: the fill eases toward the accent on hover, nothing else moves.
fn button(ui: &mut Ui, text: &str, look: Look, size: f32, min_h: f32, radius: u8, min_w: f32, pal: &Palette) -> egui::Response {
    let enabled = ui.is_enabled();
    let galley = ui.painter().layout_no_wrap(text.to_owned(), FontId::proportional(size), Color32::WHITE);
    let desired = Vec2::new((galley.size().x + 36.0).max(min_w), min_h.max(galley.size().y + 16.0));
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered() && enabled, 0.12);
    if resp.hovered() && enabled {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let accent = pal.accent_a;
    let (mut fill, mut text_col) = match look {
        Look::Primary | Look::Hero => {
            let base = pal.primary_fill;
            let f = lerp_color(base, Color32::WHITE, hov * 0.12);
            (f, contrast(f))
        }
        Look::Soft | Look::Choice(false) => (lerp_color(pal.card_hi, accent, hov * 0.22), pal.text),
        Look::Choice(true) => {
            let f = lerp_color(pal.primary_fill, accent, 0.5 + hov * 0.2);
            (f, contrast(f))
        }
        Look::Danger => (lerp_color(pal.danger, Color32::WHITE, hov * 0.15), Color32::WHITE),
    };
    if !enabled {
        fill = pal.card_hi.gamma_multiply(0.6);
        text_col = pal.muted.gamma_multiply(0.7);
    }
    ui.painter().rect_filled(rect, CornerRadius::same(radius), fill);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(size), text_col);
    resp
}

fn pill(ui: &mut Ui, text: &str, primary: bool, pal: &Palette) -> egui::Response {
    button(ui, text, if primary { Look::Primary } else { Look::Soft }, 14.0, 38.0, 20, 0.0, pal)
}

fn choice(ui: &mut Ui, text: &str, on: bool, pal: &Palette) -> egui::Response {
    button(ui, text, Look::Choice(on), 13.5, 34.0, 18, 0.0, pal)
}

/// Slow drifting accent glow in the page background; kept clear of the panel's corners.
fn ambient_glow(ui: &Ui, pal: &Palette, t: f64, on: bool) {
    if !on {
        return;
    }
    let r = ui.max_rect();
    if r.width() < 500.0 || r.height() < 400.0 {
        return;
    }
    let t = t as f32;
    let p = ui.painter();
    let radius = (r.height() * 0.30).min(220.0);
    let orbs = [
        (0.30 + 0.10 * (t * 0.23).sin(), 0.34 + 0.08 * (t * 0.31).cos(), pal.accent_a),
        (0.70 + 0.08 * (t * 0.19).cos(), 0.66 + 0.08 * (t * 0.27).sin(), pal.accent_b),
    ];
    let layers = ((pal.mix * 60.0) as i32).clamp(6, 26);
    for (fx, fy, color) in orbs {
        let c = egui::pos2(r.left() + r.width() * fx, r.top() + r.height() * fy);
        for i in 0..layers {
            let k = i as f32 / layers as f32;
            p.circle_filled(c, radius * (1.0 - k * 0.97), with_alpha(color, 2));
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

/// The Infinite mark: two linked rings that breathe slowly. Colour accents get a gradient disc with
/// rings that contrast with it; neutral accents (OLED, Graphite) get a plain outlined mark.
fn logo(ui: &mut Ui, pal: &Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(54.0), Sense::hover());
    let c = rect.center();
    let t = ui.ctx().input(|i| i.time) as f32;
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
    let sep = 6.5 + 0.6 * (t * 1.1).sin();
    let s = Stroke::new(2.6_f32, ring_col);
    p.circle_stroke(c - Vec2::new(sep, 0.0), 8.0, s);
    p.circle_stroke(c + Vec2::new(sep, 0.0), 8.0, s);
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
}

fn fmt_time(secs: u64) -> String {
    if secs >= 3600 { format!("{}h {}m", secs / 3600, (secs % 3600) / 60) } else { format!("{}m", secs / 60) }
}

impl LauncherApp {
    pub fn new(initial_tab: Option<Tab>) -> Self {
        let config = AppConfig::load();
        let repaired_bin = backend::repair_nested_bin(&config.install_dir);
        let wine_ok = backend::wine_available(&config.linux.wine_binary);
        let (log_tx, log_rx) = mpsc::channel();
        backend::push_log(&log_tx, LogKind::Info, format!("Ready on {} ({}).", std::env::consts::OS, std::env::consts::ARCH));
        if repaired_bin {
            backend::push_log(&log_tx, LogKind::Setup, "Repaired nested bin/bin/ runtime layout automatically.");
        }
        let latest: Arc<Mutex<Option<ReleaseInfo>>> = Arc::new(Mutex::new(None));
        let launcher_latest = Arc::new(Mutex::new(None));
        let upscaler_latest: Arc<Mutex<[Option<String>; 3]>> = Arc::new(Mutex::new([None, None, None]));
        let installing = Arc::new(AtomicBool::new(false));
        {
            let (cfg, slot, tx, busy, up_slot) = (config.clone(), latest.clone(), log_tx.clone(), installing.clone(), upscaler_latest.clone());
            let launcher_slot = launcher_latest.clone();
            std::thread::spawn(move || {
                let tok = backend::resolve_token(&cfg.github_token);
                *launcher_slot.lock().unwrap_or_else(|e| e.into_inner()) =
                    backend::latest_release(crate::config::LAUNCHER_REPO, None).map(|r| r.tag_name);
                let rel = backend::latest_release(&cfg.release_repo, tok.as_deref());
                let newer = match (&rel, cfg.installed_version()) {
                    (Some(r), Some(have)) => backend::is_newer(&r.tag_name, &have),
                    _ => false,
                };
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = rel;
                if newer && cfg.auto_update {
                    backend::push_log(&tx, LogKind::Setup, "Auto update: installing newest release.");
                    backend::install_latest(cfg, tx, busy);
                }
                for (i, kind) in backend::UpscalerKind::ALL.iter().enumerate() {
                    if let Some(r) = backend::latest_release(kind.repo(), tok.as_deref()) {
                        up_slot.lock().unwrap_or_else(|e| e.into_inner())[i] = Some(r.tag_name);
                    }
                }
            });
        }
        let bindings_text = backend::read_bindings(&config);
        let budget_text = if config.stream_budget == "default" { String::new() } else { config.stream_budget.clone() };
        let start_tab = initial_tab.unwrap_or(Tab::Play);
        Self {
            config,
            tab: start_tab,
            prev_tab: start_tab,
            tab_switched_at: -1.0,
            wine_ok,
            running: Arc::new(Mutex::new(None)),
            installing,
            log_tx,
            log_rx,
            logs: VecDeque::new(),
            log_filter: None,
            stats: backend::load_stats(),
            latest,
            launcher_latest,
            upscaler_latest,
            bindings_text,
            budget_text,
        }
    }

    fn is_running(&self) -> bool {
        self.running.lock().unwrap_or_else(|e| e.into_inner()).is_some()
    }

    fn update_available(&self) -> Option<String> {
        let latest = self.latest.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.tag_name.clone();
        let have = self.config.installed_version()?;
        backend::is_newer(&latest, &have).then_some(latest)
    }

    fn launcher_update(&self) -> Option<String> {
        let tag = self.launcher_latest.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
        backend::is_newer(&tag, env!("CARGO_PKG_VERSION")).then_some(tag)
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
        ui.vertical_centered(|ui| {
            ui.add_space(16.0);
            logo(ui, pal);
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
        let sel_t = ui.ctx().animate_bool_with_time(egui::Id::new(("nav_sel", tab as u8)), selected, 0.16);
        let hov_t = ui.ctx().animate_bool_with_time(egui::Id::new(("nav_hov", tab as u8)), resp.hovered(), 0.12);
        let w = 44.0 + 16.0 * sel_t.max(hov_t * 0.6);
        let pr = Rect::from_center_size(rect.center_top() + Vec2::new(0.0, 17.0), Vec2::new(w, 32.0));
        let bg_alpha = (sel_t.max(hov_t * 0.55) * 255.0) as u8;
        if bg_alpha > 0 {
            let base = lerp_color(pal.card_hi, pal.accent_a, sel_t * 0.35);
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
        let ready = self.config.installed() && self.config.game_found();
        let (a, b) = (pal.accent_a, pal.accent_b);

        if let Some(tag) = self.launcher_update() {
            card().fill(pal.card).inner_margin(Margin::symmetric(18, 10)).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Launcher {tag} is available")).size(14.0).color(pal.warning));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if pill(ui, "Get it", false, pal).clicked() {
                            let _ = open::that(format!("https://github.com/{}/releases/latest", crate::config::LAUNCHER_REPO));
                        }
                    });
                });
            });
            ui.add_space(8.0);
        }

        let hero = card().fill(pal.card).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.set_min_height(170.0);
            ui.label(RichText::new(if ready { "Ready to play" } else { "Setup needed" }).size(13.0).color(pal.muted));
            ui.add_space(4.0);
            ui.label(RichText::new("Play").size(38.0).color(pal.text));
            let ver = self.config.installed_version().unwrap_or_else(|| "not installed".to_string());
            ui.label(RichText::new(format!("{ver} \u{b7} {}", self.config.profile.label())).size(14.0).color(pal.muted));
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                if running {
                    if button(ui, "Stop", Look::Danger, 15.0, 44.0, 22, 120.0, pal).clicked() {
                        backend::stop_game(&self.running, &self.log_tx);
                    }
                } else {
                    let clicked = ui.add_enabled_ui(ready, |ui| button(ui, "Play", Look::Hero, 16.0, 44.0, 22, 128.0, pal)).inner.clicked();
                    if clicked {
                        self.start_game();
                        self.tab = Tab::Logs;
                    }
                }
                for p in [Profile::X, Profile::S] {
                    if choice(ui, p.label(), self.config.profile == p, pal).clicked() {
                        self.config.profile = p;
                        self.config.save();
                    }
                }
                if !ready {
                    ui.add_space(6.0);
                    if pill(ui, "Finish setup", false, pal).clicked() {
                        self.tab = Tab::Setup;
                    }
                }
            });
        });
        let hr = hero.response.rect;
        let line = Rect::from_min_max(egui::pos2(hr.left() + 26.0, hr.bottom() - 4.0), egui::pos2(hr.right() - 26.0, hr.bottom() - 2.0));
        let mid = lerp_color(a, b, 0.5 + 0.5 * ((ui.ctx().input(|i| i.time) as f32) * 0.5).sin());
        let clear = with_alpha(mid, 0);
        let (l, r) = (Rect::from_min_max(line.min, egui::pos2(line.center().x, line.max.y)), Rect::from_min_max(egui::pos2(line.center().x, line.min.y), line.max));
        gradient_h(ui.painter(), l, clear, mid);
        gradient_h(ui.painter(), r, mid, clear);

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
        let rows: Vec<(String, bool, Tab)> = vec![
            ("Game folder configured".to_string(), self.config.game_found(), Tab::Setup),
            ("Runtime installed".to_string(), self.config.installed(), Tab::Setup),
            (match &upd { Some(t) => format!("Up to date (update {t} available)"), None => "Up to date".into() }, upd.is_none() && self.config.installed(), Tab::Setup),
            ("Wine / Proton found".to_string(), self.wine_ok, Tab::Settings),
        ];
        let rows = if cfg!(target_os = "linux") { rows } else { rows.into_iter().take(3).collect() };
        for (row_i, (text, ok, target)) in rows.into_iter().enumerate() {
            let row = card().fill(pal.card).inner_margin(Margin::symmetric(18, 12)).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 6.0, if ok { pal.success } else { pal.warning });
                    ui.label(RichText::new(text).size(14.0).color(pal.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if !ok && pill(ui, "Fix", false, pal).clicked() {
                            self.tab = target;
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
            let (t, c) = if self.config.game_found() { ("Game found", pal.success) } else { (" Not found yet", pal.warning) };
            ui.label(RichText::new(t.trim()).size(13.0).color(c));
        });
        ui.add_space(12.0);

        let upd = self.update_available();
        let is_installing = self.installing.load(Ordering::Acquire);
        card().fill(pal.card).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new("2  Install runtime").size(16.0).color(pal.text));
            let ver = self.config.installed_version();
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
                if ui.add_enabled_ui(!is_installing, |ui| pill(ui, label, true, pal)).inner.clicked() {
                    self.start_install();
                }
                if ui.add_enabled_ui(!is_installing, |ui| pill(ui, "Install from .zip", false, pal)).inner.clicked()
                    && let Some(zip) = rfd::FileDialog::new().add_filter("Zip archive", &["zip"]).pick_file()
                {
                    let cfg = self.config.clone();
                    let tx = self.log_tx.clone();
                    let busy = self.installing.clone();
                    std::thread::spawn(move || backend::install_from_zip(cfg, zip, tx, busy));
                    self.tab = Tab::Logs;
                }
                if pill(ui, "Open folder", false, pal).clicked() {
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
                let installed_ver = backend::upscaler_version(&self.config, *kind);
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
        if changed {
            backend::write_options(&self.config);
            self.config.save();
        }
    }

    fn graphics_page(&mut self, ui: &mut Ui, pal: &Palette) {
        heading(ui, "Graphics", "Saved to options.ini and applied at each launch.", pal);
        let mut changed = false;
        card().fill(pal.card).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new("Frame rate target").size(15.0).color(pal.text));
            ui.horizontal(|ui| {
                for f in FRAME_RATES {
                    if choice(ui, &format!("{f} fps"), self.config.frame_rate == f, pal).clicked() {
                        self.config.frame_rate = f;
                        changed = true;
                    }
                }
            });
            ui.add_space(12.0);
            ui.label(RichText::new("Output size").size(15.0).color(pal.text));
            ui.horizontal_wrapped(|ui| {
                for r in RESOLUTIONS {
                    if choice(ui, if r == "default" { "Game default" } else { r }, self.config.resolution == r, pal).clicked() {
                        self.config.resolution = r.to_string();
                        changed = true;
                    }
                }
            });
            ui.add_space(12.0);
            ui.label(RichText::new("Add-ons you own").size(15.0).color(pal.text));
            ui.horizontal(|ui| {
                for l in Licenses::ALL {
                    if choice(ui, l.label(), self.config.licenses == l, pal).clicked() {
                        self.config.licenses = l;
                        changed = true;
                    }
                }
            });
            ui.add_space(12.0);
            ui.label(RichText::new("Streaming budget (MB)").size(15.0).color(pal.text));
            ui.label(RichText::new("Lower it if your card's memory fills. Leave empty for the game's own.").size(12.5).color(pal.muted));
            ui.horizontal(|ui| {
                if ui.add(egui::TextEdit::singleline(&mut self.budget_text).hint_text("default").desired_width(120.0)).changed() {
                    let t = self.budget_text.trim();
                    self.config.stream_budget = if t.is_empty() || t.parse::<u32>().is_err() { "default".into() } else { t.to_string() };
                    changed = true;
                }
                for v in ["2000", "3000", "4000"] {
                    if choice(ui, v, self.config.stream_budget == v, pal).clicked() {
                        self.config.stream_budget = v.to_string();
                        self.budget_text = v.to_string();
                        changed = true;
                    }
                }
            });
            ui.add_space(12.0);
            ui.label(RichText::new("Descriptor locking (v0.5.0+)").size(15.0).color(pal.text));
            ui.label(RichText::new("Spreads descriptor-heap locking across stripes to reduce contention in busy scenes.").size(12.5).color(pal.muted));
            ui.horizontal(|ui| {
                for (mode, label) in [(0u8, "Default"), (1, "1024 stripes"), (2, "16384 stripes")] {
                    if choice(ui, label, self.config.descriptor_stripes == mode, pal).clicked() {
                        self.config.descriptor_stripes = mode;
                        changed = true;
                    }
                }
            });
            ui.add_space(12.0);
            changed |= ui.checkbox(&mut self.config.intro, "Play the intro video").changed();
        });
        ui.add_space(10.0);
        ui.label(RichText::new("The upscaler, frame generation and Reflex are set in game with F10.").size(12.5).color(pal.muted));
        if changed {
            backend::write_options(&self.config);
            self.config.save();
        }
    }

    fn controls_page(&mut self, ui: &mut Ui, pal: &Palette) {
        heading(ui, "Controls", "Gamepads work out of the box. Mouse and keyboard play through bindings.ini.", pal);
        card().fill(pal.card).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            if ui.checkbox(&mut self.config.mouse_keyboard, "Enable mouse and keyboard").changed() {
                self.config.save();
            }
            ui.add_space(6.0);
            ui.add(egui::TextEdit::multiline(&mut self.bindings_text).desired_rows(18).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if pill(ui, "Save", true, pal).clicked() {
                    match backend::write_bindings(&self.config, &self.bindings_text) {
                        Ok(()) => backend::push_log(&self.log_tx, LogKind::Info, "bindings.ini saved."),
                        Err(e) => backend::push_log(&self.log_tx, LogKind::Error, format!("Save failed: {e}")),
                    }
                }
                if pill(ui, "Reset to defaults", false, pal).clicked() {
                    self.bindings_text = backend::default_bindings().to_string();
                }
            });
        });
    }

    fn logs_page(&mut self, ui: &mut Ui, pal: &Palette) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Logs").size(24.0).color(pal.text));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if pill(ui, "Clear", false, pal).clicked() {
                    self.logs.clear();
                }
                for (k, l) in [(Some(LogKind::Error), "Errors"), (Some(LogKind::Game), "Game"), (Some(LogKind::Setup), "Setup"), (None, "All")] {
                    if choice(ui, l, self.log_filter == k, pal).clicked() {
                        self.log_filter = k;
                    }
                }
            });
        });
        ui.add_space(6.0);
        let filtered: Vec<&LogEntry> = self
            .logs
            .iter()
            .filter(|e| self.log_filter.is_none_or(|f| e.kind == f))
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
            card().fill(pal.card).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(RichText::new("Appearance").size(16.0).color(pal.text));
                ui.add_space(4.0);
                ui.label(RichText::new("Mode").size(13.0).color(pal.muted));
                ui.horizontal(|ui| {
                    for (label, dark, oled) in [("Dark", true, false), ("OLED black", true, true), ("Light", false, false)] {
                        let on = self.config.theme.dark_mode == dark && self.config.theme.oled == oled;
                        if choice(ui, label, on, pal).clicked() {
                            self.config.theme.dark_mode = dark;
                            self.config.theme.oled = oled;
                            changed = true;
                        }
                    }
                });
                ui.add_space(6.0);
                ui.label(RichText::new("Accent").size(13.0).color(pal.muted));
                ui.horizontal_wrapped(|ui| {
                    for p in AccentPreset::ALL {
                        let (c1, c2) = p.swatch();
                        let (rect, resp) = ui.allocate_exact_size(Vec2::new(108.0, 42.0), Sense::click());
                        ui.painter().rect_filled(rect, CornerRadius::same(21), pal.card_hi);
                        let bar = Rect::from_min_max(rect.left_bottom() + Vec2::new(20.0, -9.0), rect.right_bottom() - Vec2::new(20.0, 5.0));
                        gradient_h(ui.painter(), bar, c1, c2);
                        ui.painter().text(rect.center() - Vec2::new(0.0, 4.0), Align2::CENTER_CENTER, p.label(), FontId::proportional(12.5), pal.text);
                        if self.config.theme.preset == p {
                            ui.painter().rect_stroke(rect, CornerRadius::same(21), Stroke::new(2.0_f32, c1), StrokeKind::Inside);
                        }
                        if resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            ui.painter().rect_stroke(rect, CornerRadius::same(21), Stroke::new(1.5_f32, with_alpha(c2, 200)), StrokeKind::Inside);
                        }
                        if resp.clicked() {
                            self.config.theme.preset = p;
                            changed = true;
                        }
                    }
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
                        }
                        if pill(ui, "Browse", false, pal).clicked()
                            && let Some(d) = rfd::FileDialog::new().pick_folder()
                        {
                            self.config.install_dir = d;
                            changed = true;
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
                let cache_mb = backend::dir_size_mb(&self.config.install_dir.join("cache"));
                ui.horizontal(|ui| {
                    if pill(ui, &format!("Clear shader cache ({cache_mb} MB)"), false, pal).clicked() {
                        backend::clear_shader_cache(&self.config, &self.log_tx);
                    }
                    if pill(ui, "Open game log", false, pal).clicked() {
                        let _ = open::that(self.config.install_dir.join("logs"));
                    }
                    if pill(ui, "Open data folder", false, pal).clicked() {
                        let d = self.config.install_dir.join("data");
                        let _ = std::fs::create_dir_all(&d);
                        let _ = open::that(d);
                    }
                });
            });
            if cfg!(target_os = "linux") {
                ui.add_space(12.0);
                card().fill(pal.card).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(RichText::new("Wine / VKD3D-Proton").size(16.0).color(pal.text));
                    ui.add_space(4.0);
                    egui::Grid::new("lin").num_columns(2).spacing([14.0, 10.0]).show(ui, |ui| {
                        ui.label("Wine binary");
                        if ui.text_edit_singleline(&mut self.config.linux.wine_binary).changed() {
                            self.wine_ok = backend::wine_available(&self.config.linux.wine_binary);
                            changed = true;
                        }
                        ui.end_row();
                        ui.label("WINEPREFIX");
                        let mut s = self.config.linux.wine_prefix.to_string_lossy().into_owned();
                        if ui.text_edit_singleline(&mut s).changed() {
                            self.config.linux.wine_prefix = PathBuf::from(s);
                            changed = true;
                        }
                        ui.end_row();
                        ui.label("VKD3D_CONFIG");
                        changed |= ui.text_edit_singleline(&mut self.config.linux.vkd3d_config).changed();
                        ui.end_row();
                        ui.label("Reflex");
                        changed |= ui.checkbox(&mut self.config.linux.disable_reflex, "Off under Wine (avoids latency stalls)").changed();
                        ui.end_row();
                    });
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
            self.logs.push_back(e);
            if self.logs.len() > 3000 {
                self.logs.pop_front();
            }
        }
        let was_running = self.is_running();
        let pal = Palette::from_settings(&self.config.theme);
        pal.apply(ctx, self.config.theme.dark_mode);

        let now = ctx.input(|i| i.time);
        if self.tab != self.prev_tab {
            self.prev_tab = self.tab;
            self.tab_switched_at = now;
        }
        let raw = if self.tab_switched_at < 0.0 {
            1.0_f32
        } else {
            ((now - self.tab_switched_at).max(0.0) / 0.18).min(1.0) as f32
        };
        let ease = raw * raw * (3.0 - 2.0 * raw);
        if raw < 1.0 {
            ctx.request_repaint();
        }

        egui::SidePanel::left("nav").exact_width(100.0).resizable(false).frame(Frame::new().fill(pal.window)).show(ctx, |ui| self.sidebar(ui, &pal));

        egui::CentralPanel::default()
            .frame(Frame::new().fill(pal.window).inner_margin(Margin { left: 0, right: 12, top: 12, bottom: 12 }))
            .show(ctx, |ui| {
                Frame::new()
                    .fill(pal.panel)
                    .stroke(Stroke::new(1.0_f32, pal.outline))
                    .corner_radius(CornerRadius::same(26))
                    .inner_margin(Margin::same(18))
                    .show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    ambient_glow(ui, &pal, now, self.config.theme.ambient);
                    ui.multiply_opacity(ease);
                    ui.add_space((1.0 - ease) * 8.0);
                    ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match self.tab {
                        Tab::Play => self.play_page(ui, &pal),
                        Tab::Setup => self.setup_page(ui, &pal),
                        Tab::Graphics => self.graphics_page(ui, &pal),
                        Tab::Controls => self.controls_page(ui, &pal),
                        Tab::Logs => self.logs_page(ui, &pal),
                        Tab::Settings => self.settings_page(ui, &pal),
                    });
                });
            });

        if was_running && !self.is_running() {
            self.stats = backend::load_stats();
        }
        if self.is_running() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
    }
}
