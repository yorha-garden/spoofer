//! The window: search the detectable list, pick an executable, run stand-ins.

mod deco;
mod list;
mod radar;
mod theme;

use crate::catalog::{self, Catalog, Game};
use crate::spoof::{self, Running};
use eframe::egui::{self, RichText};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;
use theme::{ALERT, AMBER};

pub fn run() -> Result<(), String> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("YoRHa Spoofer")
            .with_inner_size([1200.0, 780.0])
            .with_min_inner_size([900.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native("YoRHa Spoofer", options, Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx)))))
        .map_err(|e| e.to_string())
}

struct App {
    loading: Option<Receiver<Result<Catalog, String>>>,
    source: String,
    games: Vec<Game>,
    filtered: Vec<usize>,
    search: String,
    selected: Option<usize>,
    chosen_exe: Option<usize>,
    running: Vec<Running>,
    beacon: Option<egui::TextureHandle>,
    show_window: bool,
    log: Vec<String>,
    show_log: bool,
}

/// The empty-state line art: a white alpha mask, tinted when drawn.
fn load_beacon(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let img = image::load_from_memory(include_bytes!("../../assets/beacon.png")).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture("beacon", color, egui::TextureOptions::LINEAR))
}

fn now() -> String {
    let t = unsafe { libc::time(std::ptr::null_mut()) };
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&t, &mut tm) };
    format!("{:02}:{:02}:{:02}", tm.tm_hour, tm.tm_min, tm.tm_sec)
}

impl App {
    fn new(ctx: &egui::Context) -> Self {
        theme::apply(ctx);
        let (tx, rx) = channel();
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(catalog::load(false));
            ctx2.request_repaint();
        });
        let mut app = Self {
            loading: Some(rx),
            source: String::new(),
            games: Vec::new(),
            filtered: Vec::new(),
            search: String::new(),
            selected: None,
            chosen_exe: None,
            running: Vec::new(),
            beacon: load_beacon(ctx),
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
                    self.source = cat.source;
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
        deco::framed_title(ui, "Detectable games");
        ui.add_space(8.0);
        if list::search(ui, &mut self.search).changed() {
            self.refilter();
        }
        ui.add_space(8.0);
        if self.loading.is_some() {
            let dots = ".".repeat(1 + (ui.input(|i| i.time) * 3.0) as usize % 3);
            ui.label(theme::caps(&format!("Establishing link{dots}"), 11.0).color(AMBER));
            ui.label("Downloading Discord's list of detectable games.");
            return;
        }
        // Up/Down walk the filtered list and keep the selection in view.
        let step = ui.input_mut(|i| {
            if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                1
            } else if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                -1
            } else {
                0
            }
        });
        let mut picked = None;
        let mut scroll_to = None;
        if step != 0 && !self.filtered.is_empty() {
            let pos = self.selected.and_then(|gi| self.filtered.iter().position(|&x| x == gi));
            let next = match pos {
                Some(p) => (p as i64 + step).clamp(0, self.filtered.len() as i64 - 1) as usize,
                None => 0,
            };
            picked = Some(self.filtered[next]);
            scroll_to = Some(next);
        }

        let row_h = list::ROW_HEIGHT;
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut area = egui::ScrollArea::vertical().auto_shrink(false);
        if let Some(i) = scroll_to {
            let view = ui.available_height();
            area = area.vertical_scroll_offset((i as f32 * row_h - view / 2.0 + row_h / 2.0).max(0.0));
        }
        area.show_rows(ui, row_h, self.filtered.len(), |ui, range| {
            for &gi in &self.filtered[range] {
                let game = &self.games[gi];
                if list::row(ui, &game.id, &game.name, self.selected == Some(gi)).clicked() {
                    picked = Some(gi);
                }
            }
        });
        if let Some(gi) = picked
            && self.selected != Some(gi)
        {
            self.selected = Some(gi);
            self.chosen_exe = None;
            let name = self.games[gi].name.clone();
            self.log(format!("Selected {name}."));
        }
    }

    fn details_panel(&mut self, ui: &mut egui::Ui) {
        deco::section(ui, "Details");
        let Some(gi) = self.selected else {
            self.empty_state(ui);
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

    fn empty_state(&self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space(8.0);
            if let Some(tex) = &self.beacon {
                let side = ui.available_width().min(220.0);
                ui.add(
                    egui::Image::new(tex)
                        .fit_to_exact_size(egui::vec2(side, side))
                        .tint(theme::INK.gamma_multiply(0.7)),
                );
            }
            ui.add_space(6.0);
            ui.label(theme::caps("No target selected", 13.0));
            ui.add_space(2.0);
            ui.label(
                RichText::new("Pick a game on the left. The list covers every game Discord can detect.")
                    .color(theme::hairline(0.8)),
            );
        });
    }

    fn radar(&self, ui: &mut egui::Ui) {
        let status = if self.loading.is_some() {
            radar::Status::Linking
        } else if self.running.is_empty() {
            radar::Status::Idle
        } else {
            radar::Status::Active
        };
        let info = radar::Radar {
            status,
            blips: self.running.iter().map(|r| radar::Blip { id: &r.plan.game_id, name: &r.plan.game_name }).collect(),
            catalog: self.games.len(),
            source: &self.source,
            uptime: self.running.iter().map(|r| r.started.elapsed().as_secs()).max(),
        };
        radar::show(ui, &info, 200.0);
    }

    fn running_panel(&mut self, ui: &mut egui::Ui) {
        deco::section(ui, "Running");
        if self.running.is_empty() {
            ui.label("Nothing running.");
            return;
        }
        let mut stop = None;
        egui::Grid::new("running").num_columns(3).spacing([16.0, 6.0]).show(ui, |ui| {
            for (i, r) in self.running.iter().enumerate() {
                ui.label(&r.plan.game_name);
                ui.label(theme::mono(spoof::fmt_elapsed(r.started.elapsed().as_secs()), 13.0).color(AMBER));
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

        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                let counts = format!("{} games · {} running", deco::count(self.games.len()), self.running.len());
                ui.label(theme::caps(&counts, 11.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    deco::switch(ui, &mut self.show_log);
                    ui.label(theme::caps("Show log", 11.0));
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

        egui::Panel::left("games").resizable(true).default_size(320.0).min_size(220.0).show(ui, |ui| {
            deco::hex_grid(ui.painter(), ui.clip_rect(), 18.0);
            ui.add_space(10.0);
            self.games_panel(ui);
        });

        egui::CentralPanel::default().show(ui, |ui| {
            deco::hex_grid(ui.painter(), ui.clip_rect(), 18.0);
            ui.add_space(10.0);
            self.radar(ui);
            ui.add_space(14.0);
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                self.details_panel(ui);
                ui.add_space(16.0);
                self.running_panel(ui);
            });
        });

        // Animate only while something moves and the window is in front; otherwise
        // tick once a second for the timers, or not at all.
        let moving = self.loading.is_some() || !self.running.is_empty();
        if moving && ui.input(|i| i.focused) {
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        } else if !self.running.is_empty() {
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        for r in self.running.drain(..) {
            r.stop();
        }
    }
}
