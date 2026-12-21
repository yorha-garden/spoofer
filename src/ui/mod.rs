//! The window: search the detectable list, pick an executable, run stand-ins.

mod deco;
mod list;
mod radar;
mod theme;
mod widgets;

use crate::catalog::{self, Catalog, Game, Route};
use crate::registered;
use crate::spoof::{self, Plan, Running};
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
    /// Adding a game to Discord's Registered Games, which restarts Discord.
    registering: Option<Receiver<Result<(Plan, bool), String>>>,
    /// Whether the selected game (by id) is already in Registered Games.
    registered: Option<(String, bool)>,
    beacon: Option<egui::TextureHandle>,
    copied_at: Option<f64>,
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
            registering: None,
            registered: None,
            beacon: load_beacon(ctx),
            copied_at: None,
            show_window: true,
            log: Vec::new(),
            show_log: false,
        };
        app.log("Loading Discord's game catalog…");
        app
    }

    fn log(&mut self, msg: impl Into<String>) {
        self.log.push(format!("[{}] {}", now(), msg.into()));
    }

    fn refilter(&mut self) {
        let q = self.search.trim().to_lowercase();
        self.filtered.clear();
        self.filtered.extend(self.games.iter().enumerate().filter_map(|(i, g)| g.matches(&q).then_some(i)));
        if self.selected.is_some_and(|i| !self.filtered.contains(&i)) {
            self.selected = None;
            self.chosen_exe = None;
        }
    }

    fn poll(&mut self) {
        if let Some(rx) = &self.loading
            && let Ok(result) = rx.try_recv()
        {
            self.loading = None;
            match result {
                Ok(cat) => {
                    self.log(format!("Loaded {} games from {}.", cat.games.len(), cat.source));
                    self.source = cat.source;
                    self.games = cat.games;
                    self.refilter();
                }
                Err(e) => self.log(format!("Failed to load games: {e}")),
            }
        }
        if let Some(rx) = &self.registering
            && let Ok(result) = rx.try_recv()
        {
            self.registering = None;
            self.registered = None;
            match result {
                Ok((plan, restarted)) => {
                    let how = if restarted { "Discord restarted." } else { "Open Discord to load it." };
                    self.log(format!("Added {} to Discord's Registered Games. {how}", plan.game_name));
                    self.start_plan(plan);
                }
                Err(e) => {
                    self.show_log = true;
                    self.log(format!("Could not register: {e}"));
                }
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

    /// Whether game `gi` is a Registered Games listing that Discord already has.
    fn is_registered(&mut self, gi: usize) -> bool {
        let game = &self.games[gi];
        if let Some((id, known)) = &self.registered
            && *id == game.id
        {
            return *known;
        }
        let known = game.route() == Route::Registered
            && spoof::selected_plan(game, None)
                .ok()
                .and_then(|p| p.bundle)
                .is_some_and(|b| registered::is_registered(&b, &game.id));
        self.registered = Some((game.id.clone(), known));
        known
    }

    fn start_selected(&mut self, ctx: &egui::Context) {
        let Some(gi) = self.selected else { return };
        let game = &self.games[gi];
        if self.running.iter().any(|r| r.plan.game_id == game.id) {
            let msg = format!("{} is already running.", game.name);
            self.log(msg);
            return;
        }
        let plan = match spoof::selected_plan(game, self.chosen_exe) {
            Ok(plan) => plan,
            Err(e) => {
                self.show_log = true;
                self.log(format!("Could not start: {e}"));
                return;
            }
        };
        if plan.route != Route::Registered || self.is_registered(gi) {
            self.start_plan(plan);
            return;
        }
        // Quitting Discord can take seconds, so register off the UI thread.
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        self.log(format!("Adding {} to Discord's Registered Games. Discord quits and reopens once.", plan.game_name));
        std::thread::spawn(move || {
            let bundle = plan.bundle.clone().expect("Registered Games plans have a bundle");
            let _ = tx.send(registered::register(&bundle, &plan.game_id, &plan.game_name).map(|r| (plan, r)));
            ctx.request_repaint();
        });
        self.registering = Some(rx);
    }

    fn start_plan(&mut self, plan: Plan) {
        match spoof::start(plan, self.show_window) {
            Ok(r) => {
                let msg = format!("Started {} as {} (pid {}).", r.plan.game_name, r.plan.exe_path.display(), r.pid());
                self.running.push(r);
                self.log(msg);
            }
            Err(e) => {
                self.show_log = true;
                self.log(format!("Could not start: {e}"));
            }
        }
    }

    fn games_panel(&mut self, ui: &mut egui::Ui) {
        deco::framed_title(ui, "Game catalog");
        ui.add_space(8.0);
        if list::search(ui, &mut self.search).changed() {
            self.refilter();
        }
        ui.add_space(8.0);
        if self.loading.is_some() {
            let dots = ".".repeat(1 + (ui.input(|i| i.time) * 3.0) as usize % 3);
            ui.label(theme::caps(&format!("Establishing link{dots}"), 11.0).color(AMBER));
            ui.label("Downloading Discord's game catalog.");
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
                if list::row(ui, game, self.selected == Some(gi)).clicked() {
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
        let registered = self.is_registered(gi);
        let game = &self.games[gi];
        let busy = self.running.iter().any(|r| r.plan.game_id == game.id);

        ui.horizontal(|ui| {
            widgets::title_diamond(ui, 11.0, if busy { AMBER } else { egui::Color32::TRANSPARENT });
            ui.vertical(|ui| {
                let width = ui.available_width();
                let title =
                    list::single_line(ui, &game.name.to_uppercase(), theme::display(22.0), theme::INK, 3.0, width);
                ui.label(title);
                ui.label(theme::mono(format!("APP ID  {}", game.id), 12.0).color(theme::hairline(0.75)));
            });
            if let Some(r) = self.running.iter().find(|r| r.plan.game_id == game.id) {
                widgets::stamp(ui, r.started.elapsed().as_secs_f32());
            }
        });
        ui.add_space(12.0);

        if !game.stores.xbox.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label(theme::caps("Xbox IDs", 11.0));
                for id in &game.stores.xbox {
                    ui.label(theme::mono(id, 12.0));
                }
            });
            ui.add_space(8.0);
        }
        match game.route() {
            Route::Desktop => {}
            Route::SteamId(id) => {
                ui.label(theme::caps(&format!("Steam ID  {id}"), 12.0));
                ui.label(
                    "Uses temporary library files for Discord’s desktop detector. Keep Steam closed until you stop.",
                );
                ui.label("YoRHa won’t modify an existing Steam folder. Only one Steam ID can run at a time.");
                self.start_controls(ui, busy, true, "USE STEAM ID");
                return;
            }
            Route::Registered if registered => {
                ui.label(theme::caps("Registered Games", 12.0));
                ui.label("Added to Discord’s Registered Games on this Mac. Starts like any other game.");
                self.start_controls(ui, busy, true, "START");
                return;
            }
            Route::Registered => {
                ui.label(theme::caps("Registered Games", 12.0));
                ui.label("No desktop executable or Steam ID. YoRHa adds a stand-in to Discord’s Registered Games.");
                ui.label("Discord quits and reopens once to load it, which ends any call you’re in.");
                self.start_controls(ui, busy, true, "REGISTER");
                return;
            }
        }

        let auto = spoof::auto_pick(game);
        let current = self.chosen_exe.or(auto);
        let label = |ui: &mut egui::Ui, text: &str| {
            ui.add_sized([120.0, 20.0], egui::Label::new(theme::caps(text, 11.0).color(theme::hairline(0.8))));
        };
        ui.horizontal_top(|ui| {
            label(ui, "Executable");
            egui::Frame::new()
                .fill(theme::BONE_RAISED.gamma_multiply(0.6))
                .stroke(egui::Stroke::new(1.0, theme::hairline(0.4)))
                .inner_margin(4)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical().max_height(180.0).id_salt("exes").show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for (i, exe) in game.executables.iter().enumerate() {
                            let ok = spoof::plan(game, i);
                            let mut text = format!("[{}] {}", exe.os, exe.name);
                            if let Some(a) = &exe.arguments {
                                text += &format!("  {a}");
                            }
                            let tag = if ok.is_err() {
                                Some(("UNUSABLE", ALERT))
                            } else if Some(i) == auto {
                                Some(("AUTO", AMBER))
                            } else if exe.is_launcher {
                                Some(("LAUNCHER", theme::hairline(0.7)))
                            } else {
                                None
                            };
                            let r = widgets::radio_row(ui, current == Some(i), ok.is_ok(), &text, tag);
                            if let Err(e) = &ok {
                                r.on_hover_text(e.as_str());
                            } else if r.clicked() {
                                self.chosen_exe = Some(i);
                            }
                        }
                    });
                });
        });
        ui.add_space(8.0);
        if let Some(Ok(plan)) = current.map(|i| spoof::plan(game, i)) {
            ui.horizontal(|ui| {
                label(ui, "Path preview");
                let path = plan.exe_path.display().to_string();
                let now = ui.input(|i| i.time);
                let copied = self.copied_at.is_some_and(|t| now - t < 1.5);
                if widgets::path_box(ui, &path, copied) {
                    ui.ctx().copy_text(path);
                    self.copied_at = Some(now);
                    self.log("Copied the stand-in path.");
                }
                if copied {
                    ui.ctx().request_repaint_after(Duration::from_millis(250));
                }
            });
        }
        self.start_controls(ui, busy, current.is_some(), "START");
    }

    fn start_controls(&mut self, ui: &mut egui::Ui, busy: bool, available: bool, action: &str) {
        ui.add_space(14.0);
        let registering = self.registering.is_some();
        ui.horizontal(|ui| {
            let label = if busy {
                "RUNNING"
            } else if registering {
                "RESTARTING"
            } else {
                action
            };
            let enabled = !busy && !registering && available;
            let start = widgets::bracket_button(ui, label, widgets::Tone::Primary, egui::vec2(240.0, 50.0), enabled);
            if start.clicked() {
                self.start_selected(ui.ctx());
            }
            ui.add_space(12.0);
            ui.separator();
            ui.add_space(8.0);
            ui.checkbox(&mut self.show_window, theme::caps("Show stand-in window", 11.0));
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
                RichText::new("Search by name or Xbox ID. Pick a game to see its detection options.")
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
            ui.label(theme::caps("No active links", 11.0).color(theme::hairline(0.75)));
            ui.label(RichText::new("Started stand-ins appear here with their uptime.").color(theme::hairline(0.75)));
            return;
        }
        let mut stop = None;
        for (i, r) in self.running.iter().enumerate() {
            let exe = r.plan.exe_path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
            let card = widgets::Card {
                name: &r.plan.game_name,
                id: &r.plan.game_id,
                pid: r.pid(),
                exe: &exe,
                secs: r.started.elapsed().as_secs(),
            };
            if widgets::running_card(ui, &card) {
                stop = Some(i);
            }
            ui.add_space(10.0);
        }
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
                egui::Frame::new()
                    .fill(theme::BONE_RECESSED.gamma_multiply(0.45))
                    .stroke(egui::Stroke::new(1.0, theme::hairline(0.35)))
                    .inner_margin(8)
                    .outer_margin(egui::Margin { top: 4, bottom: 6, ..Default::default() })
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical().max_height(140.0).stick_to_bottom(true).auto_shrink(false).show(
                            ui,
                            |ui| {
                                ui.spacing_mut().item_spacing.y = 3.0;
                                for line in &self.log {
                                    // Lines look like "[12:34:56] message": time in amber, message in ink.
                                    let (time, msg) = line.split_once("] ").unwrap_or(("", line));
                                    ui.horizontal(|ui| {
                                        if !time.is_empty() {
                                            ui.label(theme::mono(format!("{time}]"), 11.0).color(AMBER));
                                        }
                                        ui.label(theme::mono(msg, 11.0));
                                    });
                                }
                            },
                        );
                    });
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
        let moving = self.loading.is_some() || self.registering.is_some() || !self.running.is_empty();
        if moving && ui.input(|i| i.focused) {
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        } else if !self.running.is_empty() {
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // Let a registration finish, so Discord is reopened rather than left quit.
        if let Some(rx) = self.registering.take() {
            let _ = rx.recv();
        }
        for r in self.running.drain(..) {
            r.stop();
        }
    }
}
