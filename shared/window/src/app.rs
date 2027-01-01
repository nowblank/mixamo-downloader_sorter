//! What the window knows and what happens when something is pressed. How it looks is in `draw`.

use crate::login::{Logins, Order, Way, clerk};
use crate::previews::Previews;
use crate::settings::{Settings, ZOOMS, nearest};
use crate::shell::Shell;
use eframe::egui;
use mds_core::browser::{Browser, Event};
use mds_core::engine::{self, Job, Outcome, Progress, Stats, Tell};
use mds_core::library::{self, Found, Item, Moved, State};
use mds_core::names::is_uuid;
use mds_core::sorter::{self, Sorted};
use mds_core::stop::Stop;
use mds_core::system::System;
use mds_core::web::Token;
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

const MOST_LINES: usize = 1000;
/// How long a run waits for the person to log in again.
const LOGIN_WAIT: Duration = Duration::from_secs(30 * 60);
pub const CREDIT: &str = "https://github.com/UnderFusion/mixamo-downloader";
pub const PROJECT: &str = "https://github.com/nowblank/mixamo-downloader_sorter";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tone {
    Plain,
    Good,
    Warn,
    Bad,
}

pub struct Line {
    pub text: String,
    pub tone: Tone,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tab {
    Setup,
    Activity,
    Library,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Download,
    Gifs,
    Sort,
    Undo,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Press {
    LogIn(Way),
    /// "I've logged in" in an ordinary window, or closing the connected one.
    LoginDone,
    AskForget,
    Forget,
    Browser(String),
    Start(Kind),
    AskSort(Kind),
    Stop,
    RefreshList,
    ChooseFolder,
    OpenFolder,
    OpenLog,
    Tab(Tab),
    Zoom(f32),
    About,
    Page(&'static str),
    Scan { open: bool },
    Rig(u32),
    Show(String),
    Open(String),
    AskMoveAside,
    MoveAside,
    StopAndClose,
    No,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dialog {
    About,
    Sort(Kind),
    Forget,
    MoveAside(usize),
    Closing,
}

enum Msg {
    Login(u64, Event),
    Forgotten(bool),
    Progress(Progress),
    LoginRanOut(String),
    Finished(Kind, Result<Outcome, String>),
    Sorted(Kind, Result<Sorted, String>),
    Folder(Option<PathBuf>),
    Scanning(u64, usize, usize),
    Scanned(u64, Result<Found, String>),
    MovedAside(Moved),
}

// ---- Parts of what the window knows ----

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Login {
    Out,
    /// Looking without a window whether the last login still works.
    Looking,
    Opening,
    /// A browser window is open and nobody has logged in yet.
    Waiting,
    In,
}

pub struct LoginPart {
    pub state: Login,
    pub way: Way,
    /// A browser window of the app is open.
    pub window: bool,
    pub problem: Option<String>,
    token: Option<String>,
    /// A login that Mixamo no longer accepts. The browser may still show it for a while.
    dead: Option<String>,
    /// Counts the browsers, so that news from an older one is left out.
    number: u64,
    after_plain: bool,
    orders: Sender<Order>,
}

pub struct Running {
    pub kind: Kind,
    pub stopping: bool,
    pub needs_login: bool,
    stop: Stop,
    token: Token,
    _awake: Box<dyn Send>,
}

#[derive(Default)]
pub struct Shown {
    pub any: bool,
    pub phase: String,
    /// From 0 to 1, for the bar.
    pub part: f32,
    /// The same over the whole job, for the title and the taskbar.
    pub whole: f32,
    pub current: String,
    pub stats: Stats,
    pub problems: Vec<String>,
    started: Option<Instant>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Filter {
    All,
    Problems,
    Missing,
    Damaged,
    NoGif,
}

pub struct Group {
    pub key: String,
    pub name: String,
    pub depth: usize,
    pub count: usize,
    pub problem: bool,
}

/// The key of the group with everything that isn't right. No folder can have this name.
pub const PROBLEMS: &str = "?problems";

#[derive(Default)]
pub struct LibraryPart {
    pub found: Option<Found>,
    pub problem: Option<String>,
    pub scanning: Option<Scanning>,
    pub groups: Vec<Group>,
    pub group: String,
    pub search: String,
    pub filter: Option<Filter>,
    /// Places in `found.items` of what the list shows.
    pub shown: Vec<usize>,
    pub picked: Option<String>,
    /// The folder that `found` is about.
    of: PathBuf,
    rig: Option<u32>,
    number: u64,
}

pub struct Scanning {
    pub done: usize,
    pub total: usize,
    pub open: bool,
    stop: Stop,
}

pub struct App {
    pub ctx: egui::Context,
    pub settings: Settings,
    pub browsers: Vec<Browser>,
    pub login: LoginPart,
    pub job: Option<Running>,
    pub shown: Shown,
    pub log: VecDeque<Line>,
    pub library: LibraryPart,
    pub previews: Previews,
    pub dialog: Option<Dialog>,
    pub tab: Tab,
    pub character_found: bool,
    pub picking: bool,
    /// Set when the window may close now.
    pub may_close: bool,
    /// Stop and close was pressed.
    closing: Option<Instant>,
    character_typed: bool,
    site: String,
    data_dir: PathBuf,
    usual_folder: PathBuf,
    keep_awake: fn() -> Box<dyn Send>,
    shell: Arc<dyn Shell>,
    saved: Settings,
    send: Sender<Msg>,
    inbox: Receiver<Msg>,
}

pub const NO_BROWSER: &str = "No browser was found that can be used for the login. Install Chrome, Edge, Brave or Chromium, and open this app again.";

impl App {
    pub fn new(system: System, site: String, logins: Box<dyn Logins>, shell: Arc<dyn Shell>, ctx: &egui::Context) -> App {
        crate::look::set_up(ctx);
        let settings = Settings::load(&system.data_dir);
        ctx.set_zoom_factor(settings.zoom);
        let (send, inbox) = channel();
        let orders = clerk(logins, system.data_dir.clone(), site.clone());
        let mut app = App {
            ctx: ctx.clone(),
            browsers: system.browsers,
            login: LoginPart { state: Login::Out, way: Way::Window, window: false, problem: None, token: None, dead: None, number: 0, after_plain: false, orders },
            job: None,
            shown: Shown::default(),
            log: VecDeque::new(),
            library: LibraryPart::default(),
            previews: Previews::new(ctx),
            dialog: None,
            tab: Tab::Activity,
            character_found: false,
            picking: false,
            may_close: false,
            closing: None,
            character_typed: false,
            site,
            usual_folder: system.documents.join("Mixamo Animations"),
            data_dir: system.data_dir,
            keep_awake: system.keep_awake,
            shell,
            saved: settings.clone(),
            settings,
            send,
            inbox,
        };
        // A login from last time may still work.
        let last = app.settings.logged_in_with.clone();
        if let Some(b) = app.browsers.iter().find(|b| Some(&b.name) == last.as_ref()).cloned() {
            app.settings.browser = b.name;
            app.open_browser(Way::Quiet);
        }
        app
    }

    fn sender(&self) -> impl Fn(Msg) + Clone + Send + Sync + 'static {
        let (send, ctx) = (self.send.clone(), self.ctx.clone());
        move |m| {
            let _ = send.send(m);
            ctx.request_repaint();
        }
    }

    pub fn note(&mut self, text: impl Into<String>, tone: Tone) {
        self.log.push_back(Line { text: text.into(), tone });
        if self.log.len() > MOST_LINES {
            self.log.pop_front();
        }
    }

    pub fn folder(&self) -> PathBuf {
        let f = self.settings.folder.trim();
        if f.is_empty() { self.usual_folder.clone() } else { f.into() }
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// Nothing is going on in the background.
    pub fn idle(&self) -> bool {
        self.job.is_none() && !self.picking && self.library.scanning.is_none() && self.previews.idle() && !matches!(self.login.state, Login::Looking | Login::Opening)
    }

    pub fn character_fits(&self) -> bool {
        let c = self.settings.character.trim();
        c.is_empty() || is_uuid(c)
    }

    pub fn character_was_typed(&mut self) {
        self.character_typed = true;
        self.character_found = false;
    }

    // ---- Once for every picture of the window ----

    pub fn catch_up(&mut self) {
        let ctx = self.ctx.clone();
        self.previews.catch_up(&ctx);
        while let Ok(m) = self.inbox.try_recv() {
            self.hear(m);
        }
        if self.settings != self.saved {
            self.settings.save(&self.data_dir);
            self.saved = self.settings.clone();
        }
        if self.closing.is_some_and(|since| self.job.is_none() || since.elapsed() > Duration::from_secs(25)) {
            self.may_close = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if self.closing.is_some() {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
        if self.shown.started.is_some() && self.job.is_some() {
            ctx.request_repaint_after(Duration::from_secs(1)); // For the time that is left.
        }
    }

    /// The person wants to close the window. False when a question has to be answered first.
    pub fn close(&mut self) -> bool {
        if self.may_close || self.job.is_none() {
            return true;
        }
        if self.closing.is_none() {
            self.dialog = Some(Dialog::Closing);
        }
        false
    }

    /// Closes the browser too, but never keeps the person waiting long for it.
    pub fn end(&mut self) {
        self.settings.save(&self.data_dir);
        let (done, wait) = channel();
        if self.login.orders.send(Order::End(done)).is_ok() {
            let _ = wait.recv_timeout(Duration::from_secs(6));
        }
    }

    // ---- News from the background ----

    fn hear(&mut self, m: Msg) {
        match m {
            Msg::Login(number, e) if number == self.login.number => self.login_news(e),
            Msg::Login(..) => {}
            Msg::Forgotten(gone) => {
                self.login.state = Login::Out;
                if gone {
                    self.note("The saved Mixamo login was removed from this computer.", Tone::Good);
                } else {
                    self.login.problem = Some("The saved login could not be removed, because the browser still uses it. Close its windows and try again.".into());
                }
            }
            Msg::Progress(p) => self.progress(p),
            Msg::LoginRanOut(old) => self.login_ran_out(old),
            Msg::Finished(kind, result) => self.finished(kind, result),
            Msg::Sorted(kind, result) => self.sorted(kind, result),
            Msg::Folder(f) => {
                self.picking = false;
                if let Some(f) = f {
                    self.settings.folder = f.display().to_string();
                    self.look_again_if_open();
                }
            }
            Msg::Scanning(number, done, total) => {
                if let Some(s) = self.library.scanning.as_mut().filter(|_| number == self.library.number) {
                    (s.done, s.total) = (done, total);
                }
            }
            Msg::Scanned(number, result) => {
                if number == self.library.number {
                    self.scanned(result);
                }
            }
            Msg::MovedAside(m) => {
                let files = count(m.count, "damaged file");
                if m.count > 0 {
                    self.note(format!("Moved {files} to {}. Press Download all animations to fetch them again.", m.to.display()), Tone::Good);
                }
                m.problems.into_iter().for_each(|p| self.note(format!("Not moved: {p}"), Tone::Bad));
                self.scan(true);
            }
        }
    }

    // ---- The login ----

    pub fn logged_in(&self) -> bool {
        self.login.token.is_some()
    }

    fn browser(&self) -> Option<Browser> {
        self.browsers.iter().find(|b| b.name == self.settings.browser).or(self.browsers.first()).cloned()
    }

    pub fn browser_name(&self) -> String {
        self.browser().map(|b| b.name).unwrap_or_default()
    }

    fn open_browser(&mut self, way: Way) {
        let Some(browser) = self.browser() else {
            self.login.problem = Some(NO_BROWSER.into());
            return;
        };
        self.login.number += 1;
        self.login.problem = None;
        self.login.way = way;
        self.login.state = if way == Way::Quiet { Login::Looking } else { Login::Opening };
        if way != Way::Quiet {
            self.settings.plain_login = way == Way::Plain;
        }
        self.login.after_plain &= way == Way::Quiet;
        let (send, number) = (self.sender(), self.login.number);
        let _ = self.login.orders.send(Order::Start { browser, way, tell: Box::new(move |e| send(Msg::Login(number, e))) });
    }

    fn login_news(&mut self, e: Event) {
        let way = self.login.way;
        match e {
            Event::Opened => {
                self.login.window = way != Way::Quiet;
                if self.login.window {
                    self.login.state = if self.logged_in() { Login::In } else { Login::Waiting };
                }
            }
            Event::Token(t) => {
                if self.login.dead.as_ref() == Some(&t) {
                    return; // Mixamo's page is about to ask for a new login.
                }
                if !self.logged_in() {
                    self.note("Logged in to Mixamo.", Tone::Good);
                }
                self.login.problem = None;
                self.login.after_plain = false;
                self.login.state = Login::In;
                self.settings.logged_in_with = Some(self.browser_name());
                if let Some(j) = &mut self.job {
                    j.token.set(&t);
                    j.needs_login = false;
                }
                self.login.token = Some(t);
            }
            Event::NobodyLoggedIn if way == Way::Window => {
                self.login.token = None;
                self.login.state = Login::Waiting;
            }
            Event::NobodyLoggedIn => {}
            Event::Character(c) => self.character(c),
            Event::Closed => {
                self.login.window = false;
                match way {
                    Way::Plain => {
                        self.login.after_plain = true;
                        self.open_browser(Way::Quiet);
                    }
                    _ if self.logged_in() => self.login.state = Login::In,
                    Way::Quiet if self.job.as_ref().is_some_and(|j| j.needs_login) && !self.login.after_plain => {
                        self.open_browser(if self.settings.plain_login { Way::Plain } else { Way::Window });
                    }
                    _ => {
                        self.login.state = Login::Out;
                        if way == Way::Window || self.login.after_plain {
                            self.login.problem = Some("The browser closed, but no login was found. Log in until you see Mixamo's animations, and then close it.".into());
                        }
                        self.login.after_plain = false;
                    }
                }
            }
            Event::Failed(why) => {
                self.login.window = false;
                self.login.state = if self.logged_in() { Login::In } else { Login::Out };
                if way != Way::Quiet || self.login.after_plain {
                    self.note(why.clone(), Tone::Bad);
                    self.login.problem = Some(why);
                } else if self.job.as_ref().is_some_and(|j| j.needs_login) {
                    self.open_browser(Way::Window);
                }
            }
        }
    }

    fn login_ran_out(&mut self, old: String) {
        if self.job.is_none() || self.login.token.as_ref().is_some_and(|t| *t != old) {
            return; // A new one is already there.
        }
        self.login.token = None;
        self.login.dead = Some(old);
        if let Some(j) = &mut self.job {
            j.needs_login = true;
        }
        self.note("Your Mixamo login ran out. Log in again in the browser window. The download waits and then carries on by itself.", Tone::Warn);
        self.shell.notify("Log in to Mixamo again", "The download is waiting for you.");
        self.attention();
        if self.login.window && self.login.way == Way::Window {
            self.login.state = Login::Waiting;
            let _ = self.login.orders.send(Order::Reload);
        } else {
            self.open_browser(Way::Quiet);
        }
    }

    fn character(&mut self, id: String) {
        let typed = self.character_typed && !self.settings.character.trim().is_empty();
        if self.job.is_none() && !typed && !self.settings.character.eq_ignore_ascii_case(&id) {
            self.settings.character = id;
            self.character_found = true;
        }
    }

    // ---- Jobs ----

    fn start(&mut self, kind: Kind) {
        if self.job.is_some() {
            return;
        }
        let sorting = matches!(kind, Kind::Sort | Kind::Undo);
        if !sorting && (!self.logged_in() || !self.character_fits()) {
            return;
        }
        let (stop, token) = (Stop::new(), Token::new(self.login.token.as_deref().unwrap_or("")));
        self.shown = Shown { any: true, ..Shown::default() };
        let folder = self.folder();
        self.note(format!("Folder: {}", folder.display()), Tone::Plain);
        if kind == Kind::Download {
            self.note(format!("Rig: {} bones. Category folders: {}.", self.settings.rig, if self.settings.into_categories { "on" } else { "off" }), Tone::Plain);
        }
        let (send, telling) = (self.sender(), self.sender());
        let tell: Tell = Arc::new(move |p| telling(Msg::Progress(p)));
        if sorting {
            let stop = stop.clone();
            std::thread::spawn(move || {
                let done = guarded(|| sorter::sort(&folder, kind == Kind::Undo, &stop, &tell));
                send(Msg::Sorted(kind, done));
            });
        } else {
            let (own, waiting, asking) = (token.clone(), stop.clone(), self.sender());
            let job = Job {
                site: self.site.clone(),
                token: token.clone(),
                character: self.settings.character.trim().into(),
                folder,
                rig: self.settings.rig,
                into_categories: self.settings.into_categories,
                data_dir: self.data_dir.clone(),
                stop: stop.clone(),
                // Tells the window, and waits until it has put in a new login.
                renew: Some(Arc::new(move |old: &str| {
                    asking(Msg::LoginRanOut(old.to_owned()));
                    let since = Instant::now();
                    while since.elapsed() < LOGIN_WAIT && waiting.sleep(Duration::from_millis(200)) {
                        let now = own.get();
                        if now != old {
                            return Some(now);
                        }
                    }
                    None
                })),
                tell,
            };
            std::thread::spawn(move || {
                let done = guarded(|| if kind == Kind::Gifs { engine::fix_gifs(job) } else { engine::download_all(job) }.map_err(|e| e.to_string()));
                send(Msg::Finished(kind, done));
            });
        }
        self.job = Some(Running { kind, stopping: false, needs_login: false, stop, token, _awake: (self.keep_awake)() });
    }

    fn progress(&mut self, p: Progress) {
        let part = |done: usize, total: usize| if total == 0 { 1.0 } else { done as f32 / total as f32 };
        let s = &mut self.shown;
        match p {
            Progress::List { page, pages, count } => {
                s.phase = format!("Getting Mixamo's animation list: page {page} of {pages} ({count} items)");
                s.part = part(page as usize, pages as usize);
                s.whole = s.part * 0.05;
            }
            Progress::Checking { done, total } => {
                s.phase = format!("Checking what you already have: {done} of {total}");
                s.part = part(done, total);
                s.whole = 0.05 + s.part * 0.05;
            }
            Progress::Checked { stats, left } => {
                (s.stats, s.started) = (stats, Some(Instant::now()));
                s.phase = if left > 0 { format!("Downloading {}", count(left, "item")) } else { "Nothing new to download".into() };
                s.part = if left > 0 { 0.0 } else { 1.0 };
            }
            Progress::Again(n) => {
                (s.part, s.started) = (0.0, Some(Instant::now()));
                s.phase = format!("Trying {} once more", count(n, "failed item"));
                let text = format!("{}...", s.phase);
                self.note(text, Tone::Plain);
            }
            Progress::Exporting(name) => s.current = format!("Exporting: {name}"),
            Progress::Saved { name, bytes } => {
                s.stats.downloaded += 1;
                self.note(format!("OK: {name} ({:.2} MB)", bytes as f64 / 1_048_576.0), Tone::Good);
            }
            Progress::Failed { name, why, again } => {
                self.note(format!("Error: {name}: {why}{}", if again { " (tried again at the end)" } else { "" }), Tone::Bad);
            }
            Progress::Stats { stats, done, total } => {
                s.stats = stats;
                if total > 0 {
                    s.part = part(done, total);
                    s.whole = 0.1 + s.part * 0.9;
                    s.phase = format!("Downloading: {done} of {total}.{}", time_left(s.started, done, total));
                }
            }
            Progress::Gifs { stats, done, total } => {
                let started = *s.started.get_or_insert_with(Instant::now);
                (s.stats, s.part) = (stats, part(done, total));
                s.whole = s.part;
                s.phase = format!("GIF previews: {done} of {total}.{}", time_left(Some(started), done, total));
            }
            Progress::Sorting { library, done, total } => {
                s.part = part(done, total);
                s.whole = s.part;
                s.phase = format!("Sorting {library}: {done} of {total}");
            }
            Progress::Character(id) => {
                self.settings.character = id;
                self.character_found = true;
            }
            Progress::Log(text) => self.note(text, Tone::Plain),
        }
    }

    fn job_over(&mut self) -> bool {
        self.shown.current.clear();
        self.look_again_if_open();
        self.job.take().is_some_and(|j| j.stopping)
    }

    fn finished(&mut self, kind: Kind, result: Result<Outcome, String>) {
        let stopped = self.job_over();
        let name = if kind == Kind::Gifs { "GIF previews" } else { "Download" };
        match result {
            Ok(out) => {
                let s = out.stats;
                let moved = if s.sorted > 0 { format!(", moved {} into folders", s.sorted) } else { String::new() };
                let end = if stopped { "stopped" } else { "finished" };
                self.note(format!("{name} {end}. Downloaded {}, already had {}{moved}, errors {}.", s.downloaded, s.had, s.failed), if stopped { Tone::Warn } else { Tone::Good });
                self.shown.stats = s;
                self.shown.phase = format!("{name} {end}.");
                if !stopped {
                    self.shown.part = 1.0;
                    self.tell_if_away(&format!("{name} finished"), &format!("Downloaded {}{}.", s.downloaded, if s.failed > 0 { format!(", {} failed", s.failed) } else { String::new() }));
                }
                self.shown.problems = out.problems;
            }
            Err(why) => {
                self.shown.phase = format!("{name} stopped: {why}");
                self.note(format!("Error: {why}"), Tone::Bad);
                self.tell_if_away(&format!("{name} stopped"), &why);
            }
        }
    }

    fn sorted(&mut self, kind: Kind, result: Result<Sorted, String>) {
        let stopped = self.job_over();
        match result {
            Ok(s) => {
                self.shown.phase = format!("Moved {}. Already in place: {}.", s.moved, s.in_place);
                self.shown.part = 1.0;
                let (what, end) = (if kind == Kind::Undo { "Undoing the sorting" } else { "Sorting" }, if stopped { "stopped" } else { "finished" });
                self.note(format!("{what} {end}. Moved {}, already in place {}, missing {}, problems {}.", s.moved, s.in_place, s.missing, s.problems), Tone::Good);
                if let Some(list) = s.list {
                    self.note(format!("The problems are listed in {}", list.display()), Tone::Warn);
                }
            }
            Err(why) => {
                self.shown.phase = format!("Nothing was sorted: {why}");
                self.note(format!("Error: {why}"), Tone::Bad);
            }
        }
    }

    fn attention(&self) {
        self.ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational));
    }

    fn tell_if_away(&self, title: &str, text: &str) {
        if !self.ctx.input(|i| i.focused) {
            self.attention();
            self.shell.notify(title, text);
        }
    }

    // ---- My library ----

    fn look_again_if_open(&mut self) {
        self.previews.clear();
        if self.tab == Tab::Library {
            self.scan(false);
        } else {
            self.library.found = None;
        }
    }

    fn scan(&mut self, open: bool) {
        if let Some(s) = self.library.scanning.take() {
            s.stop.stop();
        }
        let (stop, folder, rig) = (Stop::new(), self.folder(), self.library.rig);
        self.library.number += 1;
        self.library.scanning = Some(Scanning { done: 0, total: 0, open, stop: stop.clone() });
        if self.library.of != folder {
            self.library = LibraryPart { scanning: self.library.scanning.take(), number: self.library.number, of: folder.clone(), ..LibraryPart::default() };
        }
        let (send, number) = (self.sender(), self.library.number);
        std::thread::spawn(move || {
            let found = guarded(|| library::look(&folder, rig, open, &stop, |done, total| send(Msg::Scanning(number, done, total))));
            send(Msg::Scanned(number, found));
        });
    }

    fn scanned(&mut self, result: Result<Found, String>) {
        self.library.scanning = None;
        match result {
            Ok(f) => {
                if f.checked {
                    let t = &f.totals;
                    match t.fbx_missing + t.fbx_bad + t.gif_missing + t.gif_bad {
                        0 => self.note(format!("Checked {}: every file is OK.", count(f.items.len(), "animation")), Tone::Good),
                        n => self.note(format!("Checked {}: found {}.", count(f.items.len(), "animation"), count(n, "file problem")), Tone::Warn),
                    }
                }
                self.library.problem = None;
                self.library.groups = groups(&f.items);
                self.library.found = Some(f);
            }
            Err(why) => {
                self.library.problem = Some(why);
                self.library.found = None;
            }
        }
        if !self.library.groups.iter().any(|g| g.key == self.library.group) {
            self.library.group.clear();
        }
        self.pick_shown();
    }

    /// Works out what the list shows, after the search, the filter or the group changed.
    pub fn pick_shown(&mut self) {
        let l = &mut self.library;
        let want = l.search.trim().to_lowercase();
        let fits = |i: &Item| {
            let in_group = match l.group.as_str() {
                "" => true,
                PROBLEMS => i.has_problem(),
                g => i.group.strip_prefix(g).is_some_and(|r| r.is_empty() || r.starts_with('/')),
            };
            let filter = match l.filter.unwrap_or(Filter::All) {
                Filter::All => true,
                Filter::Problems => i.has_problem(),
                Filter::Missing => i.fbx_state == State::Missing || i.gif_state == State::Missing,
                Filter::Damaged => i.fbx_state.bad() || i.gif_state.bad(),
                Filter::NoGif => i.gif_state != State::Fine,
            };
            in_group && filter && (want.is_empty() || [&i.name, &i.mixamo_name, &i.description, &i.group].iter().any(|t| t.to_lowercase().contains(&want)))
        };
        l.shown = l.found.iter().flat_map(|f| f.items.iter().enumerate()).filter(|(_, i)| fits(i)).map(|(n, _)| n).collect();
    }

    fn bad_files(&self) -> Vec<String> {
        let items = self.library.found.iter().flat_map(|f| &f.items);
        items.flat_map(|i| [(i.fbx_state, &i.fbx), (i.gif_state, &i.gif)]).filter(|(s, _)| s.bad()).filter_map(|(_, f)| f.clone()).collect()
    }

    // ---- What is pressed ----

    pub fn press(&mut self, p: Press) {
        match p {
            Press::LogIn(way) => self.open_browser(way),
            Press::LoginDone => {
                if self.login.way == Way::Plain {
                    self.login.state = Login::Looking;
                }
                let _ = self.login.orders.send(Order::Finish);
            }
            Press::AskForget => self.dialog = Some(Dialog::Forget),
            Press::Forget => {
                self.dialog = None;
                self.login.number += 1;
                self.login.token = None;
                self.login.window = false;
                self.login.problem = None;
                self.login.state = Login::Looking;
                self.settings.logged_in_with = None;
                let others = self.browsers.iter().map(|b| b.profile(&self.data_dir)).collect();
                let send = self.sender();
                let _ = self.login.orders.send(Order::Forget(self.data_dir.join("browser"), others, Box::new(move |gone| send(Msg::Forgotten(gone)))));
            }
            Press::Browser(name) => self.settings.browser = name,
            Press::Start(kind) => {
                self.dialog = None;
                self.start(kind);
            }
            Press::AskSort(kind) => self.dialog = Some(Dialog::Sort(kind)),
            Press::Stop => {
                if let Some(j) = self.job.as_mut().filter(|j| !j.stopping) {
                    j.stopping = true;
                    j.stop.stop();
                    self.note("Stopping. Files that are already on their way are finished first.", Tone::Warn);
                }
            }
            Press::RefreshList => {
                engine::forget_list(&self.data_dir);
                self.note("The next download fetches a fresh animation list from Mixamo.", Tone::Plain);
            }
            Press::ChooseFolder => {
                self.picking = true;
                let (wait, send) = (self.shell.pick_folder(&self.folder()), self.sender());
                std::thread::spawn(move || send(Msg::Folder(wait())));
            }
            Press::OpenFolder => {
                let f = self.folder();
                if f.is_dir() { self.shell.open(&f) } else { self.note("That folder isn't there yet. It's made when the first download starts.", Tone::Warn) }
            }
            Press::OpenLog => {
                let f = engine::log_file(&self.data_dir);
                if f.is_file() { self.shell.open(&f) } else { self.note("There is no log yet. It's made when the first download starts.", Tone::Warn) }
            }
            Press::Tab(t) => {
                self.tab = t;
                if t == Tab::Library && self.library.scanning.is_none() && (self.library.found.is_none() || self.library.of != self.folder()) {
                    self.scan(false);
                }
            }
            Press::Zoom(z) => {
                self.settings.zoom = nearest(z);
                self.ctx.set_zoom_factor(self.settings.zoom);
            }
            Press::About => self.dialog = Some(Dialog::About),
            Press::Page(p) => self.shell.open_page(p),
            Press::Scan { open } => self.scan(open),
            Press::Rig(rig) => {
                self.library.rig = Some(rig);
                let open = self.library.found.as_ref().is_some_and(|f| f.checked);
                self.scan(open);
            }
            Press::Show(f) => {
                let f = library::at(&self.library.of, &f);
                if f.exists() { self.shell.show(&f) } else if let Some(p) = f.parent().filter(|p| p.is_dir()) { self.shell.open(p) }
            }
            Press::Open(f) => {
                let f = library::at(&self.library.of, &f);
                if f.is_file() { self.shell.open(&f) } else { self.note("That file is no longer there.", Tone::Warn) }
            }
            Press::AskMoveAside => match self.bad_files().len() {
                0 => {}
                n => self.dialog = Some(Dialog::MoveAside(n)),
            },
            Press::MoveAside => {
                self.dialog = None;
                if self.job.is_none() {
                    let (folder, files, send) = (self.library.of.clone(), self.bad_files(), self.sender());
                    std::thread::spawn(move || send(Msg::MovedAside(library::move_aside(&folder, &files))));
                }
            }
            Press::StopAndClose => {
                self.dialog = None;
                self.closing = Some(Instant::now());
                self.press(Press::Stop);
            }
            Press::No => self.dialog = None,
        }
    }

    /// One step bigger (1) or smaller (-1).
    pub fn zoom_by(&mut self, step: isize) {
        let at = ZOOMS.iter().position(|z| *z == self.settings.zoom).unwrap_or(2) as isize;
        self.press(Press::Zoom(ZOOMS[(at + step).clamp(0, ZOOMS.len() as isize - 1) as usize]));
    }
}

/// A crash in a job ends the job with a message, and not the whole app.
fn guarded<T>(work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or_else(|_| Err("Something unexpected went wrong in the app. What was finished is kept. Please try again.".into()))
}

pub fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

fn time_left(started: Option<Instant>, done: usize, total: usize) -> String {
    let Some(s) = started.filter(|_| done >= 3 && total > done) else { return String::new() };
    let minutes = (s.elapsed().as_secs_f64() / done as f64 * (total - done) as f64 / 60.0).round() as u64;
    match minutes {
        60.. => format!(" About {} h {} min left.", minutes / 60, minutes % 60),
        m => format!(" About {} min left.", m.max(1)),
    }
}

/// The folders on the left of the library: categories first, then what isn't sorted, then packs.
fn groups(items: &[Item]) -> Vec<Group> {
    let mut all: BTreeMap<String, (usize, bool)> = BTreeMap::new();
    for i in items {
        let ends = i.group.match_indices('/').map(|(at, _)| at).chain([i.group.len()]);
        for end in ends {
            let g = all.entry(i.group[..end].to_owned()).or_default();
            g.0 += 1;
            g.1 |= i.has_problem();
        }
    }
    let rank = |k: &str| if k == "Packs" || k.starts_with("Packs/") { 2 } else { u8::from(k == library::NOT_SORTED) };
    let mut keys: Vec<_> = all.into_iter().collect();
    // Part by part, so that what is in a folder stays right under it.
    keys.sort_by(|(a, _), (b, _)| {
        let by_parts = || {
            let (mut x, mut y) = (a.split('/'), b.split('/'));
            loop {
                match (x.next(), y.next()) {
                    (Some(p), Some(q)) => match mds_core::compare(p, q) {
                        std::cmp::Ordering::Equal => {}
                        o => return o,
                    },
                    (p, q) => return p.is_some().cmp(&q.is_some()),
                }
            }
        };
        rank(a).cmp(&rank(b)).then_with(by_parts)
    });
    let bad = items.iter().filter(|i| i.has_problem()).count();
    let mut out = vec![Group { key: String::new(), name: "All animations".into(), depth: 0, count: items.len(), problem: false }];
    if bad > 0 {
        out.push(Group { key: PROBLEMS.into(), name: "Problems".into(), depth: 0, count: bad, problem: true });
    }
    out.extend(keys.into_iter().map(|(key, (count, problem))| Group { name: key.rsplit('/').next().unwrap().into(), depth: key.matches('/').count(), key, count, problem }));
    out
}
