//! The window: search the detectable list, pick an executable, run stand-ins.

use crate::catalog::{self, Catalog, Game};
use crate::spoof::{self, Running};
use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

// YoRHa palette (desktop-environment/native Palette.swift, light mode).
const FIELD: Color32 = Color32::from_rgb(0xCA, 0xC5, 0xB0);
const TEXT: Color32 = Color32::from_rgb(0x4A, 0x47, 0x41);
const PANEL: Color32 = Color32::from_rgb(0xD6, 0xD2, 0xC1);
const ACCENT: Color32 = Color32::from_rgb(0xBC, 0x9A, 0x5A);
const ALERT: Color32 = Color32::from_rgb(0xBB, 0x3B, 0x36);

pub fn run() -> Result<(), String> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("YoRHa Spoofer")
            .with_inner_size([980.0, 620.0])
            .with_min_inner_size([760.0, 440.0]),
        ..Default::default()
    };
    eframe::run_native("YoRHa Spoofer", options, Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx)))))
        .map_err(|e| e.to_string())
}

struct App {
    loading: Option<Receiver<Result<Catalog, String>>>,
    games: Vec<Game>,
    filtered: Vec<usize>,
    search: String,
    selected: Option<usize>,
    chosen_exe: Option<usize>,
    running: Vec<Running>,
    show_window: bool,
    log: Vec<String>,
    show_log: bool,
}

fn theme(ctx: &egui::Context) {
    let mut v = egui::Visuals::light();
    v.panel_fill = FIELD;
    v.window_fill = FIELD;
    v.extreme_bg_color = PANEL;
    v.faint_bg_color = PANEL;
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = TEXT;
    v.selection.stroke = Stroke::new(1.0, FIELD);
    v.hyperlink_color = ACCENT;
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = CornerRadius::ZERO;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, TEXT.gamma_multiply(0.35));
    v.widgets.inactive.bg_fill = PANEL;
    v.widgets.inactive.weak_bg_fill = PANEL;
    v.widgets.hovered.bg_fill = TEXT.gamma_multiply(0.25);
    v.widgets.hovered.weak_bg_fill = TEXT.gamma_multiply(0.25);
    v.widgets.active.bg_fill = TEXT;
    v.widgets.active.weak_bg_fill = TEXT;
    v.window_corner_radius = CornerRadius::ZERO;
    v.menu_corner_radius = CornerRadius::ZERO;
    // Pin light mode so eframe does not swap in its own dark visuals.
    ctx.set_theme(egui::Theme::Light);
    ctx.set_visuals_of(egui::Theme::Light, v);
}

fn heading(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text.to_uppercase()).strong().size(13.0).extra_letter_spacing(2.0));
    ui.separator();
}

fn now() -> String {
    let t = unsafe { libc::time(std::ptr::null_mut()) };
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&t, &mut tm) };
    format!("{:02}:{:02}:{:02}", tm.tm_hour, tm.tm_min, tm.tm_sec)
}

impl App {
    fn new(ctx: &egui::Context) -> Self {
        theme(ctx);
        let (tx, rx) = channel();
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(catalog::load(false));
            ctx2.request_repaint();
        });
        let mut app = Self {
            loading: Some(rx),
            games: Vec::new(),
            filtered: Vec::new(),
            search: String::new(),
            selected: None,
            chosen_exe: None,
            running: Vec::new(),
            show_window: true,
            log: Vec::new(),
            show_log: false,
        };
        app.log("Loading Discord's detectable games…");
        app
    }

    fn log(&mut self, msg: impl Into<String>) {
        self.log.push(format!("[{}] {}", now(), msg.into()));
    }

    fn refilter(&mut self) {
        let q = self.search.trim().to_lowercase();
        self.filtered = self
            .games
            .iter()
            .enumerate()
            .filter(|(_, g)| {
                q.is_empty()
                    || g.name.to_lowercase().contains(&q)
                    || g.aliases.iter().any(|a| a.to_lowercase().contains(&q))
            })
            .map(|(i, _)| i)
            .collect();
    }

    fn poll(&mut self) {
        if let Some(rx) = &self.loading
            && let Ok(result) = rx.try_recv()
        {
            self.loading = None;
            match result {
                Ok(cat) => {
                    self.log(format!("Loaded {} detectable games from {}.", cat.games.len(), cat.source));
                    self.games = cat.games;
                    self.refilter();
                }
                Err(e) => self.log(format!("Failed to load games: {e}")),
            }
        }
        let mut exited = Vec::new();
        self.running.retain_mut(|r| match r.exited() {
            Some(status) => {
                exited.push(format!("Stand-in for {} exited ({status}).", r.plan.game_name));
                false
            }
            None => true,
        });
        for m in exited {
            self.log(m);
        }
    }

    fn start_selected(&mut self) {
        let Some(game) = self.selected.map(|i| &self.games[i]) else { return };
        if self.running.iter().any(|r| r.plan.game_id == game.id) {
            let msg = format!("{} is already running.", game.name);
            self.log(msg);
            return;
        }
        let Some(index) = self.chosen_exe.or_else(|| spoof::auto_pick(game)) else {
            let msg = format!("No usable executable entry for {}.", game.name);
            self.log(msg);
            return;
        };
        let result = spoof::plan(game, index).and_then(|plan| spoof::start(plan, self.show_window));
        match result {
            Ok(r) => {
                let msg = format!("Started {} as {} (pid {}).", r.plan.game_name, r.plan.exe_path.display(), r.pid());
                self.running.push(r);
                self.log(msg);
            }
            Err(e) => self.log(format!("Could not start: {e}")),
        }
    }

    fn games_panel(&mut self, ui: &mut egui::Ui) {
        heading(ui, "Detectable games");
        let resp =
            ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Search…").desired_width(f32::INFINITY));
        if resp.changed() {
            self.refilter();
        }
        ui.add_space(4.0);
        if self.loading.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Loading list…");
            });
            return;
        }
        let row_h = ui.text_style_height(&egui::TextStyle::Body) + 4.0;
        let mut clicked = None;
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, row_h, self.filtered.len(), |ui, range| {
            for &gi in &self.filtered[range] {
                let sel = self.selected == Some(gi);
                // An empty right_text pushes a growing spacer, so the name sits left.
                let label = egui::Button::selectable(sel, self.games[gi].name.as_str())
                    .truncate()
                    .right_text("")
                    .min_size(egui::vec2(ui.available_width(), row_h - 2.0));
                if ui.add(label).clicked() {
                    clicked = Some(gi);
                }
            }
        });
        if let Some(gi) = clicked {
            self.selected = Some(gi);
            self.chosen_exe = None;
            let name = self.games[gi].name.clone();
            self.log(format!("Selected {name}."));
        }
    }

    fn details_panel(&mut self, ui: &mut egui::Ui) {
        heading(ui, "Details");
        let Some(gi) = self.selected else {
            ui.label("Pick a game on the left. The list covers every game Discord can detect.");
            return;
        };
        let game = self.games[gi].clone();
        ui.label(RichText::new(&game.name).size(18.0).strong());
        ui.label(RichText::new(format!("application id {}", game.id)).small());
        ui.add_space(8.0);
        ui.label("Executable entries — the stand-in runs from a path ending in the chosen one:");
        let auto = spoof::auto_pick(&game);
        let current = self.chosen_exe.or(auto);
        egui::ScrollArea::vertical().max_height(220.0).id_salt("exes").show(ui, |ui| {
            for (i, exe) in game.executables.iter().enumerate() {
                let ok = spoof::plan(&game, i);
                let mut text = format!("[{}] {}", exe.os, exe.name);
                if let Some(a) = &exe.arguments {
                    text += &format!("   args: {a}");
                }
                if exe.is_launcher {
                    text += "   (launcher)";
                }
                if Some(i) == auto {
                    text += "   ← auto";
                }
                let mut rich = RichText::new(text).monospace();
                if ok.is_err() {
                    rich = rich.strikethrough().color(ALERT);
                }
                let r = ui.add_enabled(ok.is_ok(), egui::Button::selectable(current == Some(i), rich));
                if let Err(e) = &ok {
                    r.on_disabled_hover_text(e.as_str());
                } else if r.clicked() {
                    self.chosen_exe = Some(i);
                }
            }
        });
        ui.add_space(8.0);
        if let Some(Ok(plan)) = current.map(|i| spoof::plan(&game, i)) {
            ui.label(RichText::new(plan.exe_path.display().to_string()).small().monospace());
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let busy = self.running.iter().any(|r| r.plan.game_id == game.id);
            let start =
                ui.add_enabled(!busy && current.is_some(), egui::Button::new(RichText::new("  START  ").strong()));
            if start.clicked() {
                self.start_selected();
            }
            ui.checkbox(&mut self.show_window, "Show stand-in window");
        });
    }

    fn running_panel(&mut self, ui: &mut egui::Ui) {
        heading(ui, "Running");
        if self.running.is_empty() {
            ui.label("Nothing running.");
            return;
        }
        let mut stop = None;
        egui::Grid::new("running").num_columns(3).spacing([16.0, 6.0]).show(ui, |ui| {
            for (i, r) in self.running.iter().enumerate() {
                ui.label(&r.plan.game_name);
                ui.label(RichText::new(spoof::fmt_elapsed(r.started.elapsed().as_secs())).monospace().color(ACCENT));
                if ui.button("STOP").clicked() {
                    stop = Some(i);
                }
                ui.end_row();
            }
        });
        if let Some(i) = stop {
            let r = self.running.remove(i);
            let name = r.plan.game_name.clone();
            r.stop();
            self.log(format!("Stopped {name}."));
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll();

        egui::Panel::left("games").resizable(true).default_size(320.0).min_size(220.0).show(ui, |ui| {
            ui.add_space(6.0);
            self.games_panel(ui);
        });

        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{} games · {} running", self.games.len(), self.running.len())).small());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button(if self.show_log { "Hide log" } else { "Show log" }).clicked() {
                        self.show_log = !self.show_log;
                    }
                });
            });
            if self.show_log {
                egui::ScrollArea::vertical().max_height(140.0).stick_to_bottom(true).auto_shrink(false).show(
                    ui,
                    |ui| {
                        for line in &self.log {
                            ui.label(RichText::new(line).monospace().small());
                        }
                    },
                );
            }
        });

        egui::CentralPanel::default().show(ui, |ui| {
            ui.add_space(6.0);
            self.details_panel(ui);
            ui.add_space(16.0);
            self.running_panel(ui);
        });

        if !self.running.is_empty() {
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        for r in self.running.drain(..) {
            r.stop();
        }
    }
}
