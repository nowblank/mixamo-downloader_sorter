//! Draws the window. A press is only noted here, and `App::press` does the rest.

use crate::app::{App, CREDIT, Dialog, Filter, Kind, Login, NO_BROWSER, PROBLEMS, PROJECT, Press, Tab, Tone, count};
use crate::login::Way;
use crate::look::{self, ACCENT, BACK, BAD, GOOD, INK, LINE, Look, PANEL, PICKED, RAISED, SOFT, WARN, button, button_wide, choose, link, note, number, part, small, small_in, soft, title};
use crate::settings::{RIGS, ZOOMS};
use eframe::egui::{self, Align, CentralPanel, CollapsingHeader, Color32, Frame, Id, Key, Layout, Margin, Modal, Modifiers, Panel, RichText, ScrollArea, Sense, Stroke, TextEdit, Ui, vec2};
use mds_core::library::{Item, State};

/// Below this width everything is in tabs, and nothing beside each other.
const NARROW: f32 = 860.0;
const ROW: f32 = 58.0;

pub fn megabytes(n: u64) -> String {
    let n = n as f64;
    if n >= 1_073_741_824.0 { format!("{:.2} GB", n / 1_073_741_824.0) } else { format!("{:.*} MB", usize::from(n < 10_485_760.0), n / 1_048_576.0) }
}

impl App {
    pub fn draw(&mut self, ui: &mut Ui) {
        let mut presses = vec![];
        self.zoom_keys(ui);
        let blocked = self.dialog.is_some() || self.picking;
        let narrow = ui.available_width() < NARROW;
        if !narrow && self.tab == Tab::Setup {
            self.tab = Tab::Activity;
        }
        ui.add_enabled_ui(!blocked, |ui| {
            Panel::top("top").exact_size(44.0).frame(Frame::new().fill(PANEL).inner_margin(Margin::symmetric(14, 0))).show(ui, |ui| self.draw_top(ui, &mut presses));
            if !narrow {
                Panel::right("side")
                    .resizable(true)
                    .default_size(390.0)
                    .size_range(330.0..=ui.available_width() * 0.6)
                    .frame(Frame::new().fill(PANEL))
                    .show(ui, |ui| self.draw_side(ui, &mut presses));
            }
            CentralPanel::no_frame().frame(Frame::new().fill(BACK)).show(ui, |ui| {
                self.draw_tabs(ui, narrow, &mut presses);
                match self.tab {
                    Tab::Setup => self.draw_side(ui, &mut presses),
                    Tab::Activity => self.draw_activity(ui, &mut presses),
                    Tab::Library => self.draw_library(ui, &mut presses),
                }
            });
        });
        self.draw_dialog(ui, &mut presses);
        for p in presses {
            self.press(p);
        }
    }

    /// Ctrl and + or -, Ctrl 0, and Ctrl with the wheel change the size of everything.
    fn zoom_keys(&mut self, ui: &mut Ui) {
        let mut go = 0;
        ui.input_mut(|i| {
            for (key, step) in [(Key::Plus, 1), (Key::Equals, 1), (Key::Minus, -1), (Key::Num0, 0)] {
                if i.consume_key(Modifiers::COMMAND, key) || (key == Key::Plus && i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, key)) {
                    go = if step == 0 { 9 } else { step };
                }
            }
            for e in &i.events {
                if let egui::Event::MouseWheel { delta, modifiers, .. } = e
                    && modifiers.command
                    && delta.y != 0.0
                {
                    go = if delta.y > 0.0 { 1 } else { -1 };
                }
            }
        });
        match go {
            0 => {}
            9 => self.press(Press::Zoom(1.0)),
            step => self.zoom_by(step),
        }
    }

    fn draw_top(&mut self, ui: &mut Ui, presses: &mut Vec<Press>) {
        let roomy = ui.available_width() > 680.0;
        ui.horizontal_centered(|ui| {
            if roomy {
                ui.label(RichText::new("Mixamo Downloader Sorter").family(look::bold()).size(14.5).color(ACCENT));
                ui.add_space(6.0);
            }
            let (color, text) = self.status();
            let (r, _) = ui.allocate_exact_size(vec2(9.0, 9.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 4.5, color);
            ui.label(text);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if button(ui, "About", Look::Plain, true).clicked() {
                    presses.push(Press::About);
                }
                let all: Vec<(f32, String)> = ZOOMS.iter().map(|z| (*z, format!("{}%", z * 100.0))).collect();
                let mut zoom = self.settings.zoom;
                if choose(ui, "Interface size", &mut zoom, &all, 64.0, true) {
                    presses.push(Press::Zoom(zoom));
                }
                if roomy {
                    ui.label(RichText::new("Interface size").small().color(SOFT));
                }
            });
        });
    }

    fn status(&self) -> (Color32, &'static str) {
        if let Some(j) = &self.job {
            return match j.kind {
                _ if j.stopping => (WARN, "Stopping"),
                _ if j.needs_login => (WARN, "Waiting for you to log in again"),
                Kind::Download => (WARN, "Downloading"),
                Kind::Gifs => (WARN, "Fixing previews"),
                Kind::Sort => (WARN, "Sorting"),
                Kind::Undo => (WARN, "Undoing the sorting"),
            };
        }
        match self.login.state {
            Login::In => (GOOD, "Logged in"),
            Login::Looking => (WARN, "Checking the login"),
            Login::Opening => (WARN, "Opening the browser"),
            Login::Waiting => (WARN, "Waiting for you to log in"),
            Login::Out => (BAD, "Not logged in"),
        }
    }

    fn draw_tabs(&mut self, ui: &mut Ui, narrow: bool, presses: &mut Vec<Press>) {
        Frame::new().fill(PANEL).inner_margin(Margin { left: 8, right: 8, top: 5, bottom: 0 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let mut all = vec![(Tab::Activity, "Activity"), (Tab::Library, "My library")];
                if narrow {
                    all.insert(0, (Tab::Setup, "Download"));
                }
                for (tab, text) in all {
                    let on = self.tab == tab;
                    let r = ui.scope(|ui| {
                        let w = &mut ui.visuals_mut().widgets;
                        for s in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.noninteractive] {
                            s.weak_bg_fill = if on { BACK } else { Color32::TRANSPARENT };
                            s.bg_stroke = Stroke::NONE;
                            s.corner_radius = egui::CornerRadius { nw: 6, ne: 6, sw: 0, se: 0 };
                        }
                        ui.add(egui::Button::new(RichText::new(text).color(if on { INK } else { SOFT })).min_size(vec2(0.0, 30.0)))
                    });
                    r.inner.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, text));
                    if on {
                        let b = r.inner.rect;
                        ui.painter().hline(b.x_range(), b.top() + 1.0, Stroke::new(2.0, ACCENT));
                    }
                    if r.inner.clicked() {
                        presses.push(Press::Tab(tab));
                    }
                }
            });
        });
    }

    // ---- Login, settings and buttons ----

    fn draw_side(&mut self, ui: &mut Ui, presses: &mut Vec<Press>) {
        ScrollArea::vertical().id_salt("side").auto_shrink(false).show(ui, |ui| {
            Frame::new().inner_margin(Margin::symmetric(16, 14)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.draw_login(ui, presses);
                divide(ui);
                self.draw_settings(ui, presses);
                divide(ui);
                self.draw_download(ui, presses);
                divide(ui);
                self.draw_folder_tools(ui, presses);
            });
        });
    }

    fn draw_login(&mut self, ui: &mut Ui, presses: &mut Vec<Press>) {
        part(ui, "Mixamo login");
        let (state, window, name) = (self.login.state, self.login.window, self.browser_name());
        let wide = ui.available_width();
        if self.job.as_ref().is_some_and(|j| j.needs_login) {
            note(ui, WARN, |ui| {
                ui.label(RichText::new("Your Mixamo login ran out.").family(look::bold()));
                small_in(ui, "Log in again in the browser window. The download waits, and carries on by itself once you're logged in.", INK);
            });
        }
        match state {
            Login::Out if self.browsers.is_empty() => note(ui, WARN, |ui| small_in(ui, NO_BROWSER, INK)),
            Login::Out => {
                small(ui, "Opens Mixamo in a browser window of its own. Log in there as usual, and the app sees it. Your password stays between you and Adobe.");
                if button_wide(ui, &format!("Log in to Mixamo with {name}"), Look::Main, true, wide).clicked() {
                    presses.push(Press::LogIn(if self.settings.plain_login { Way::Plain } else { Way::Window }));
                }
            }
            Login::Looking => small(ui, "Looking whether you're still logged in. This takes a few seconds."),
            Login::Opening => small(ui, format!("Opening {name}.")),
            Login::Waiting if self.login.way == Way::Plain => {
                small(ui, "Log in to Mixamo in the browser window. When you see the animations, come back here and press the button.");
                if button_wide(ui, "I've logged in", Look::Main, true, wide).clicked() {
                    presses.push(Press::LoginDone);
                }
            }
            Login::Waiting => small(ui, "Log in to Mixamo in the browser window. The app sees by itself when you're done."),
            Login::In if window => {
                small(ui, "You're logged in. Click any animation in the browser window to pick the character it shows. You can also close that window now.");
                if button(ui, "Close the browser window", Look::Plain, true).clicked() {
                    presses.push(Press::LoginDone);
                }
            }
            Login::In => small(ui, "You're logged in."),
        }
        if let Some(p) = &self.login.problem {
            note(ui, BAD, |ui| small_in(ui, p, INK));
        }
        if matches!(state, Login::Looking | Login::Opening) || (state == Login::In && (window || self.job.is_some())) {
            return; // Nothing more to choose now.
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            if self.browsers.len() > 1 && state != Login::Waiting && self.job.is_none() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(RichText::new("Browser").small().color(SOFT));
                    let all: Vec<(String, String)> = self.browsers.iter().map(|b| (b.name.clone(), b.name.clone())).collect();
                    let mut now = name.clone();
                    if choose(ui, "Browser for the login", &mut now, &all, 90.0, true) {
                        presses.push(Press::Browser(now));
                    }
                });
            }
            if matches!(state, Login::Out | Login::Waiting) {
                let (text, way, hint) = if self.login.way == Way::Plain || (state == Login::Out && self.settings.plain_login) {
                    ("Use the usual window instead", Way::Window, "The app sees by itself when you've logged in.")
                } else {
                    ("Doesn't the login page let you in?", Way::Plain, "Some login pages, such as Google's, refuse a browser that an app is connected to. This opens an ordinary window instead, and the app looks at it after you've logged in.")
                };
                if !self.browsers.is_empty() && link(ui, text).on_hover_text(hint).clicked() {
                    presses.push(Press::LogIn(way));
                }
            }
            if state == Login::In {
                if link(ui, "Open Mixamo").on_hover_text("To pick another character").clicked() {
                    presses.push(Press::LogIn(Way::Window));
                }
                if link(ui, "Forget this login").clicked() {
                    presses.push(Press::AskForget);
                }
            }
        });
    }

    fn draw_settings(&mut self, ui: &mut Ui, presses: &mut Vec<Press>) {
        let free = self.job.is_none();
        part(ui, "Settings");
        field(ui, "Character ID");
        let fits = self.character_fits();
        let edge = if fits { LINE } else { BAD };
        let r = ui
            .scope(|ui| {
                let w = &mut ui.visuals_mut().widgets;
                for s in [&mut w.inactive, &mut w.hovered, &mut w.noninteractive] {
                    s.bg_stroke = Stroke::new(1.0, edge);
                }
                let ink = if free { INK } else { SOFT };
                let edit = TextEdit::singleline(&mut self.settings.character).font(egui::TextStyle::Monospace).text_color(ink).hint_text("Found by itself").desired_width(f32::INFINITY).margin(Margin::symmetric(9, 6));
                ui.add_enabled(free, edit)
            })
            .inner;
        if r.changed() {
            self.character_was_typed();
        }
        if !fits {
            small_in(ui, "This isn't a character ID. Fix it, or leave it empty.", BAD);
        } else if self.character_found {
            small_in(ui, "Found from the character in your Mixamo.", GOOD);
        } else {
            small(ui, "Click any animation in the Mixamo window and your character is found. Empty means the main character of your account.");
        }

        ui.add_space(4.0);
        field(ui, "Rig type");
        ui.horizontal(|ui| {
            let mut all: Vec<(u32, String)> = RIGS.iter().map(|(r, n)| (*r, (*n).to_owned())).collect();
            all.push((0, "Another number of bones".into()));
            let mut now = if self.settings.own_rig { 0 } else { self.settings.rig };
            let width = ui.available_width() - if self.settings.own_rig { 92.0 } else { 0.0 } - 2.0;
            if choose(ui, "Rig type", &mut now, &all, width, free) {
                self.settings.own_rig = now == 0;
                if now > 0 {
                    self.settings.rig = now;
                }
            }
            if self.settings.own_rig {
                ui.add_enabled(free, egui::DragValue::new(&mut self.settings.rig).range(1..=999).speed(0.2)).on_hover_text("How many bones the character has");
            }
        });

        ui.add_space(4.0);
        field(ui, "Animations folder");
        let mut shown = self.folder().display().to_string();
        ui.add(TextEdit::singleline(&mut shown).interactive(false).text_color(INK).desired_width(f32::INFINITY).margin(Margin::symmetric(9, 6))).on_hover_text(&shown);
        ui.horizontal(|ui| {
            if button(ui, "Choose", Look::Plain, free).clicked() {
                presses.push(Press::ChooseFolder);
            }
            if button(ui, "Open", Look::Plain, true).clicked() {
                presses.push(Press::OpenFolder);
            }
        });
        small(ui, "Pick the folder that holds rig_65 and _GIF. Animations you already have are found and skipped.");

        ui.add_space(4.0);
        ui.add_enabled_ui(free, |ui| {
            let text = RichText::new("Save into category folders, such as Weapons/Rifle/Reload").color(if free { INK } else { SOFT });
            ui.checkbox(&mut self.settings.into_categories, text).on_hover_text("Packs always stay in _Packs.");
        });
    }

    fn draw_download(&mut self, ui: &mut Ui, presses: &mut Vec<Press>) {
        part(ui, "Download");
        let wide = ui.available_width();
        let ready = self.logged_in() && self.character_fits();
        match &self.job {
            Some(j) => {
                let text = if j.stopping { "Stopping" } else { "Stop" };
                if button_wide(ui, text, Look::Danger, !j.stopping, wide).clicked() {
                    presses.push(Press::Stop);
                }
            }
            None => {
                if button_wide(ui, "Download all animations", Look::Main, ready, wide).clicked() {
                    presses.push(Press::Start(Kind::Download));
                }
            }
        }
        let free = self.job.is_none();
        ui.horizontal(|ui| {
            let half = (wide - 8.0) / 2.0;
            if button_wide(ui, "Refresh list", Look::Plain, free, half).on_hover_text("The next download fetches Mixamo's animation list again. Without this, it's kept for a day.").clicked() {
                presses.push(Press::RefreshList);
            }
            if button_wide(ui, "Fix GIF previews", Look::Plain, free && ready, half).on_hover_text("Downloads missing previews and gives every animation in a pack its own. FBX files aren't touched.").clicked() {
                presses.push(Press::Start(Kind::Gifs));
            }
        });
        if free && !ready && !self.shown.any {
            small(ui, if self.logged_in() { "Fix the character ID first." } else { "Log in first." });
        }
        if self.shown.any {
            self.draw_progress(ui);
        }
        if !self.shown.problems.is_empty() {
            let many = self.shown.problems.len();
            CollapsingHeader::new(RichText::new(format!("Problems ({many})")).color(BAD)).id_salt("problems").show(ui, |ui| {
                ScrollArea::vertical().id_salt("problem list").max_height(150.0).auto_shrink([false, true]).show(ui, |ui| {
                    self.shown.problems.iter().take(500).for_each(|p| small_in(ui, p, INK));
                });
                small(ui, "Press Download all animations to try these again. What you already have is skipped.");
            });
        }
    }

    fn draw_progress(&self, ui: &mut Ui) {
        ui.add_space(4.0);
        let s = &self.shown;
        small_in(ui, &s.phase, INK);
        look::bar(ui, s.part);
        if !s.current.is_empty() {
            ui.add(egui::Label::new(RichText::new(&s.current).small().color(SOFT)).truncate());
        }
        let sorting = s.stats == Default::default() && self.job.as_ref().is_none_or(|j| matches!(j.kind, Kind::Sort | Kind::Undo));
        if !sorting {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let quarter = (ui.available_width() - 18.0) / 4.0;
                for (n, word) in [(s.stats.downloaded, "Downloaded"), (s.stats.had, "Already had"), (s.stats.sorted, "Sorted"), (s.stats.failed, "Errors")] {
                    number(ui, &n.to_string(), word, quarter);
                }
            });
        }
    }

    fn draw_folder_tools(&mut self, ui: &mut Ui, presses: &mut Vec<Press>) {
        CollapsingHeader::new(RichText::new("Folder tools").color(SOFT)).id_salt("tools").show(ui, |ui| {
            small(ui, "For a folder that was downloaded without category folders. Packs are never moved, and the library file is backed up first.");
            let (wide, free) = (ui.available_width(), self.job.is_none());
            for (kind, text) in [(Kind::Sort, "Sort this folder into categories"), (Kind::Undo, "Undo sorting (back into one folder)")] {
                if button_wide(ui, text, Look::Plain, free, wide).clicked() {
                    presses.push(Press::AskSort(kind));
                }
            }
        });
    }

    // ---- Activity ----

    fn draw_activity(&mut self, ui: &mut Ui, presses: &mut Vec<Press>) {
        Frame::new().inner_margin(Margin::symmetric(16, 12)).show(ui, |ui| {
            if self.log.is_empty() {
                return draw_first_steps(ui);
            }
            ui.horizontal(|ui| {
                part(ui, "What happened");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if link(ui, "Open full log").clicked() {
                        presses.push(Press::OpenLog);
                    }
                });
            });
            ScrollArea::vertical().id_salt("log").auto_shrink(false).stick_to_bottom(true).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                for l in &self.log {
                    let color = match l.tone {
                        Tone::Plain => SOFT,
                        Tone::Good => GOOD,
                        Tone::Warn => WARN,
                        Tone::Bad => BAD,
                    };
                    ui.add(egui::Label::new(RichText::new(&l.text).size(12.5).color(color)).wrap().selectable(true));
                }
            });
        });
    }

    // ---- My library ----

    fn draw_library(&mut self, ui: &mut Ui, presses: &mut Vec<Press>) {
        Frame::new().inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
            self.draw_library_tools(ui, presses);
            if let Some(s) = &self.library.scanning {
                let part = if s.total == 0 { 0.0 } else { s.done as f32 / s.total as f32 };
                small(ui, format!("{}: {} of {}", if s.open { "Checking every file" } else { "Reading the library" }, s.done, s.total));
                look::bar(ui, part);
            }
            if let Some(p) = &self.library.problem {
                return note(ui, BAD, |ui| soft(ui, p));
            }
            match &self.library.found {
                None => return,
                Some(f) if f.rigs.is_empty() => {
                    ui.add_space(20.0);
                    return soft(ui, "This folder has no animation library yet. Choose your animations folder, the one with rig_65 and _GIF in it, or download some animations first.");
                }
                Some(_) => {}
            }
            self.draw_summary(ui, presses);
            ui.add_space(4.0);
            Panel::left("groups").resizable(true).default_size(200.0).size_range(130.0..=ui.available_width() * 0.5).frame(Frame::new().inner_margin(Margin { right: 8, ..Margin::ZERO })).show(ui, |ui| self.draw_groups(ui));
            let picked = self.library.picked.as_ref().and_then(|id| self.library.found.as_ref()?.items.iter().find(|i| &i.id == id)).cloned();
            // In a low window there's no room for the list and the details, so the details take the place of the list.
            let low = ui.available_height() < 340.0;
            if let Some(i) = picked.as_ref().filter(|_| low) {
                CentralPanel::no_frame().frame(Frame::new().fill(PANEL).corner_radius(6).inner_margin(10)).show(ui, |ui| {
                    ScrollArea::vertical().id_salt("details").auto_shrink(false).show(ui, |ui| self.draw_picked(ui, i, presses));
                });
                return;
            }
            if let Some(i) = picked {
                Panel::bottom("picked").resizable(false).frame(Frame::new().fill(PANEL).stroke(Stroke::new(1.0, LINE)).corner_radius(6).inner_margin(12)).show(ui, |ui| self.draw_picked(ui, &i, presses));
            }
            CentralPanel::no_frame().frame(Frame::new().inner_margin(Margin { left: 8, ..Margin::ZERO })).show(ui, |ui| self.draw_rows(ui));
        });
    }

    fn draw_library_tools(&mut self, ui: &mut Ui, presses: &mut Vec<Press>) {
        let idle = self.library.scanning.is_none();
        ui.horizontal(|ui| {
            if let Some(f) = self.library.found.as_ref().filter(|f| f.rigs.len() > 1) {
                let all: Vec<(u32, String)> = f.rigs.iter().map(|r| (*r, format!("rig_{r}"))).collect();
                let mut now = f.rig;
                if choose(ui, "Rig", &mut now, &all, 70.0, idle) {
                    presses.push(Press::Rig(now));
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if button(ui, "Look again", Look::Plain, idle).clicked() {
                    presses.push(Press::Scan { open: false });
                }
                if button(ui, "Check all files", Look::Plain, idle).on_hover_text("Opens every file and makes sure it really is an FBX or a GIF").clicked() {
                    presses.push(Press::Scan { open: true });
                }
                let all = [(Filter::All, "Show all"), (Filter::Problems, "Only problems"), (Filter::Missing, "Missing files"), (Filter::Damaged, "Empty or damaged"), (Filter::NoGif, "No GIF preview")].map(|(f, t)| (f, t.to_owned()));
                let mut now = self.library.filter.unwrap_or(Filter::All);
                let mut changed = choose(ui, "Which files to show", &mut now, &all, 130.0, true);
                self.library.filter = Some(now);
                let edit = TextEdit::singleline(&mut self.library.search).hint_text("Search by name").desired_width(f32::INFINITY).margin(Margin::symmetric(9, 6));
                let r = ui.add(edit);
                if ui.is_enabled() && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
                    r.request_focus();
                }
                changed |= r.changed();
                if changed {
                    self.pick_shown();
                }
            });
        });
    }

    fn draw_summary(&mut self, ui: &mut Ui, presses: &mut Vec<Press>) {
        let Some(f) = &self.library.found else { return };
        let t = f.totals.clone();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let quarter = (ui.available_width() - 18.0) / 4.0;
            number(ui, &f.items.len().to_string(), "animations", quarter);
            number(ui, &t.categories.to_string(), "category folders", quarter);
            number(ui, &t.packs.to_string(), "packs", quarter);
            number(ui, &megabytes(t.bytes), "of FBX files", quarter);
        });
        let (missing, damaged, checked, extras) = (t.fbx_missing + t.gif_missing, t.fbx_bad + t.gif_bad, f.checked, f.extras.len());
        let mut show = None;
        if missing + damaged == 0 {
            note(ui, GOOD, |ui| {
                small_in(ui, if checked { "Every file was opened and checked, and all of them are OK." } else { "All files are there. Check all files opens each one and makes sure none is damaged." }, INK);
            });
        }
        if missing > 0 {
            note(ui, WARN, |ui| {
                let parts = [(t.fbx_missing, "FBX file"), (t.gif_missing, "GIF preview")].into_iter().filter(|(n, _)| *n > 0).map(|(n, w)| count(n, w)).collect::<Vec<_>>().join(" and ");
                small_in(ui, format!("Missing: {parts}. Download all animations fetches what is missing."), INK);
                if button(ui, "Show what is missing", Look::Plain, true).clicked() {
                    show = Some(Filter::Missing);
                }
            });
        }
        if damaged > 0 {
            note(ui, BAD, |ui| {
                small_in(ui, format!("Empty or damaged: {}.", count(damaged, "file")), INK);
                ui.horizontal(|ui| {
                    if button(ui, "Show what is damaged", Look::Plain, true).clicked() {
                        show = Some(Filter::Damaged);
                    }
                    if button(ui, "Move them aside", Look::Plain, self.job.is_none()).on_hover_text("Into a folder called \"_Damaged files\", so that the next download fetches them again").clicked() {
                        presses.push(Press::AskMoveAside);
                    }
                });
            });
        }
        if checked && extras > 0 {
            CollapsingHeader::new(RichText::new(format!("{} the library doesn't know (left alone)", count(extras, "file"))).small()).id_salt("extras").show(ui, |ui| {
                ScrollArea::vertical().id_salt("extra list").max_height(110.0).auto_shrink([false, true]).show_rows(ui, 20.0, extras, |ui, rows| {
                    for e in &self.library.found.as_ref().unwrap().extras[rows] {
                        if link(ui, e).on_hover_text("Show in its folder").clicked() {
                            presses.push(Press::Show(e.clone()));
                        }
                    }
                });
            });
        }
        if let Some(f) = show {
            self.library.filter = Some(f);
            self.library.group.clear();
            self.pick_shown();
        }
    }

    fn draw_groups(&mut self, ui: &mut Ui) {
        let mut go = None;
        ScrollArea::vertical().id_salt("groups").auto_shrink(false).show_rows(ui, 25.0, self.library.groups.len(), |ui, rows| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for g in &self.library.groups[rows] {
                let on = g.key == self.library.group;
                let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 25.0), Sense::click());
                r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &g.name));
                if on || r.hovered() || r.has_focus() {
                    ui.painter().rect_filled(rect, 5.0, if on { PICKED } else { RAISED });
                }
                let ink = if g.problem { WARN } else if g.depth == 0 { INK } else { SOFT };
                let font = egui::FontId::new(12.5, if g.depth == 0 { look::bold() } else { egui::FontFamily::Proportional });
                let many = ui.painter().layout_no_wrap(g.count.to_string(), egui::FontId::proportional(11.5), SOFT);
                let left = rect.left() + 8.0 + g.depth as f32 * 12.0;
                let mut job = egui::text::LayoutJob::simple_singleline(g.name.clone(), font, ink);
                job.wrap = egui::text::TextWrapping::truncate_at_width(rect.right() - many.size().x - 14.0 - left);
                let name = ui.painter().layout_job(job);
                ui.painter().galley(egui::pos2(left, rect.center().y - name.size().y / 2.0), name, ink);
                ui.painter().galley(egui::pos2(rect.right() - 6.0 - many.size().x, rect.center().y - many.size().y / 2.0), many, SOFT);
                if r.clicked() {
                    go = Some(g.key.clone());
                }
            }
        });
        if let Some(g) = go {
            self.library.group = g;
            self.library.picked = None;
            self.pick_shown();
        }
    }

    fn draw_rows(&mut self, ui: &mut Ui) {
        let group = match self.library.group.as_str() {
            "" => "All animations",
            PROBLEMS => "Problems",
            g => g,
        };
        small(ui, format!("{group}: {}", count(self.library.shown.len(), "animation")));
        if self.library.shown.is_empty() {
            return soft(ui, "Nothing to show here.");
        }
        let Some(f) = &self.library.found else { return };
        let (folder, mut go) = (self.folder(), None);
        // A new group starts at its top.
        ScrollArea::vertical().id_salt(("rows", &self.library.group, &self.library.search)).auto_shrink(false).show_rows(ui, ROW, self.library.shown.len(), |ui, rows| {
            for i in self.library.shown[rows].iter().filter_map(|n| f.items.get(*n)) {
                let on = self.library.picked.as_ref() == Some(&i.id);
                let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), ROW - 6.0), Sense::click());
                r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &i.name));
                ui.painter().rect_filled(rect, 5.0, if on { PICKED } else if r.hovered() || r.has_focus() { RAISED } else { PANEL });
                let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(6.0, 4.0))).layout(Layout::left_to_right(Align::Center)));
                let side = ROW - 14.0;
                match i.gif.as_ref().filter(|_| i.gif_state == State::Fine) {
                    Some(g) => self.previews.show(&mut ui, &mds_core::library::at(&folder, g), side),
                    None => {
                        let (r, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
                        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, "no GIF", egui::FontId::proportional(10.5), SOFT);
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (color, text) = match (i.fbx_state, i.gif_state) {
                        (State::Fine, State::Fine) => (GOOD, if f.checked { "Checked".to_owned() } else { "OK".into() }),
                        (State::Fine, g) => (WARN, format!("GIF {}", g.word())),
                        (x, _) => (BAD, format!("FBX {}", x.word())),
                    };
                    ui.label(RichText::new(text).size(11.5).color(color));
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.add_space(5.0);
                        ui.add(egui::Label::new(&i.name).truncate());
                        ui.add(egui::Label::new(RichText::new(place(i)).size(11.5).color(SOFT)).truncate());
                    });
                });
                if r.clicked() {
                    go = Some((!on).then(|| i.id.clone()));
                }
            }
        });
        if let Some(p) = go {
            self.library.picked = p;
        }
    }

    fn draw_picked(&mut self, ui: &mut Ui, i: &Item, presses: &mut Vec<Press>) {
        let folder = self.folder();
        ui.horizontal_top(|ui| {
            if let Some(g) = i.gif.as_ref().filter(|_| i.gif_state == State::Fine) {
                let side = if ui.available_width() > 420.0 { 150.0 } else { 90.0 };
                self.previews.show(ui, &mds_core::library::at(&folder, g), side);
                ui.add_space(6.0);
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                title(ui, &i.name, 14.0);
                let size = if i.size > 0 { format!(", {}", megabytes(i.size)) } else { String::new() };
                let saved = i.saved.as_ref().and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok()).map(|d| d.with_timezone(&chrono::Local).format("%-d %B %Y, %H:%M").to_string());
                for (what, text) in [
                    ("Mixamo name", Some(i.mixamo_name.clone()).filter(|n| *n != i.name)),
                    ("Description", Some(i.description.clone()).filter(|d| *d != i.name)),
                    (if i.pack.is_some() { "Pack" } else { "Folder" }, Some(i.pack.clone().unwrap_or_else(|| i.group.clone()))),
                    ("FBX", Some(format!("{} ({}{size})", i.fbx.as_deref().unwrap_or("not in the library"), i.fbx_state.word()))),
                    ("GIF", Some(format!("{} ({})", i.gif.as_deref().unwrap_or("none"), i.gif_state.word()))),
                    ("Saved", saved),
                ] {
                    if let Some(t) = text.filter(|t| !t.is_empty()) {
                        let mut job = egui::text::LayoutJob::default();
                        for (s, color) in [(format!("{what}: "), SOFT), (t, INK)] {
                            job.append(&s, 0.0, egui::TextFormat::simple(egui::FontId::proportional(12.0), color));
                        }
                        ui.add(egui::Label::new(job).wrap().selectable(true));
                    }
                }
                ui.add_space(3.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.available_width() < 300.0 {
                        ui.spacing_mut().button_padding.x = 6.0;
                        ui.spacing_mut().item_spacing.x = 4.0;
                    }
                    if let Some(f) = i.fbx.as_ref().or(i.gif.as_ref())
                        && button(ui, "Show in folder", Look::Plain, true).clicked()
                    {
                        presses.push(Press::Show(f.clone()));
                    }
                    if let Some(f) = i.fbx.as_ref().filter(|_| i.fbx_state != State::Missing)
                        && button(ui, "Open FBX", Look::Plain, true).on_hover_text("In the program your computer uses for .fbx files").clicked()
                    {
                        presses.push(Press::Open(f.clone()));
                    }
                    if button(ui, "Close", Look::Plain, true).clicked() {
                        self.library.picked = None;
                    }
                });
            });
        });
    }

    // ---- Questions ----

    fn draw_dialog(&mut self, ui: &mut Ui, presses: &mut Vec<Press>) {
        let Some(d) = self.dialog else { return };
        let ctx = ui.ctx().clone();
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            presses.push(Press::No);
        }
        Modal::new(Id::unique("dialog")).frame(look::dialog()).backdrop_color(look::SHADE).show(&ctx, |ui| {
            ui.set_width(430.0_f32.min(ctx.content_rect().width() - 80.0));
            let (head, text, yes, press, look) = match d {
                Dialog::About => return draw_about(ui, presses),
                Dialog::Sort(Kind::Undo) => ("Undo the sorting?", "All single animations move back into one Animations folder. Packs stay where they are.".to_owned(), "Undo sorting", Press::Start(Kind::Undo), Look::Main),
                Dialog::Sort(_) => ("Sort this folder?", "The single animations move into category folders. Packs stay where they are. You can undo it.".into(), "Sort", Press::Start(Kind::Sort), Look::Main),
                Dialog::Forget => ("Forget this login?", "The app's own browser windows close and their saved login is removed from this computer. Your usual browser isn't touched. Next time you log in again.".into(), "Forget it", Press::Forget, Look::Danger),
                Dialog::MoveAside(n) => ("Move the damaged files aside?", format!("{} move into a folder called \"_Damaged files\". Nothing is deleted. Then press Download all animations to fetch them again.", count(n, "empty or damaged file")), "Move them", Press::MoveAside, Look::Main),
                Dialog::Closing => ("A download is still running", "If you close now, it stops after saving what is done. Next time it carries on from there.".into(), "Stop and close", Press::StopAndClose, Look::Danger),
            };
            title(ui, head, 16.0);
            ui.add_space(4.0);
            soft(ui, text);
            ui.add_space(10.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if button(ui, yes, look, true).clicked() {
                    presses.push(press);
                }
                if button(ui, if d == Dialog::Closing { "Keep going" } else { "Cancel" }, Look::Plain, true).clicked() {
                    presses.push(Press::No);
                }
            });
        });
    }
}

fn place(i: &Item) -> String {
    i.pack.as_ref().map_or_else(|| i.group.clone(), |p| format!("Pack: {p}"))
}

fn divide(ui: &mut Ui) {
    ui.add_space(8.0);
    look::rule(ui);
    ui.add_space(6.0);
}

fn field(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).small());
}

/// What a new person sees before anything has happened.
fn draw_first_steps(ui: &mut Ui) {
    ui.add_space(10.0);
    title(ui, "Three steps to your animations", 18.0);
    ui.add_space(8.0);
    for (n, head, text) in [
        ("1", "Log in to Mixamo", "The button opens a browser window. Log in there, and then click any animation so the app sees your character."),
        ("2", "Choose your animations folder", "Pick the one that holds rig_65 and _GIF if you already have animations. They are found and skipped."),
        ("3", "Press Download all animations", "Everything goes straight into category folders. You can stop at any time, and the next run carries on."),
    ] {
        ui.horizontal_top(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 14.0, PICKED);
            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, n, egui::FontId::new(14.0, look::bold()), ACCENT);
            ui.add_space(4.0);
            ui.vertical(|ui| {
                title(ui, head, 14.0);
                soft(ui, text);
            });
        });
        ui.add_space(8.0);
    }
}

fn draw_about(ui: &mut Ui, presses: &mut Vec<Press>) {
    title(ui, concat!("Mixamo Downloader Sorter ", env!("CARGO_PKG_VERSION")), 16.0);
    ui.add_space(4.0);
    soft(ui, "Downloads all your Mixamo animations, FBX files and GIF previews, straight into category folders.");
    soft(ui, "Based on Mixamo Downloader by UnderFusion, used under the MIT license. All credit for the original app goes to UnderFusion.");
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        for (text, page) in [("UnderFusion's original", CREDIT), ("This version", PROJECT)] {
            if link(ui, text).clicked() {
                presses.push(Press::Page(page));
            }
        }
    });
    ui.add_space(4.0);
    small(ui, "An unofficial tool, not made or endorsed by Adobe or Mixamo. It downloads from your own Mixamo account with your own login. Use it at your own risk and respect Mixamo's limits.");
    small(ui, "Ctrl and + or - change the interface size, and Ctrl 0 resets it. On a Mac it's Cmd. Ctrl F searches the library.");
    small(ui, "The parts written by others, and their licenses, are listed in THIRD-PARTY-NOTICES.md beside the app.");
    ui.add_space(8.0);
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if button(ui, "Close", Look::Plain, true).clicked() {
            presses.push(Press::No);
        }
    });
}
