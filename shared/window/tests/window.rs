//! Opens the real window on a made-up computer with a made-up Mixamo, and presses the real buttons.

use eframe::egui::{self, accesskit::Role};
use egui_kittest::{Harness, kittest::NodeT, kittest::Queryable};
use mds_core::browser::{Browser, Event, Mode};
use mds_core::system::System;
use mds_testing::{CHARACTER, Delays, Mixamo, catalog, files_in};
use mds_window::App;
use mds_window::app::{Dialog, Login, Press, Tab};
use mds_window::login::{Logins, Open};
use mds_window::settings::Settings;
use mds_window::shell::{Shell, Waiting};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tempfile::TempDir;

/// A browser that does what the test says.
#[derive(Default)]
struct Shared {
    tell: Option<Box<dyn Fn(Event) + Send>>,
    /// How it was opened, one after another: "window", "plain" or "quiet".
    opened: Vec<String>,
    reloads: usize,
    /// What a quiet look finds.
    remembered: Option<String>,
    profile: PathBuf,
}

#[derive(Clone, Default)]
struct FakeBrowser(Arc<Mutex<Shared>>);

impl FakeBrowser {
    fn say(&self, e: Event) {
        let s = self.0.lock().unwrap();
        s.tell.as_ref().expect("no browser is open")(e);
    }

    fn opened(&self) -> Vec<String> {
        self.0.lock().unwrap().opened.clone()
    }
}

impl Logins for FakeBrowser {
    fn start(&self, browser: &Browser, data_dir: &Path, _: &str, mode: Mode, tell: Box<dyn Fn(Event) + Send>) -> Box<dyn Open> {
        let mut s = self.0.lock().unwrap();
        s.profile = browser.profile(data_dir);
        fs::create_dir_all(&s.profile).unwrap();
        s.opened.push(match &mode { Mode::Window => "window", Mode::Plain => "plain", Mode::Quiet(_) => "quiet" }.into());
        tell(Event::Opened);
        if let Mode::Quiet(works) = mode {
            if let Some(t) = s.remembered.clone().filter(|t| works(t)) {
                tell(Event::Token(t));
            }
            tell(Event::Closed);
        }
        s.tell = Some(tell);
        Box::new(self.clone())
    }
}

impl Open for FakeBrowser {
    fn reload(&self) {
        self.0.lock().unwrap().reloads += 1;
    }

    fn finish(&self) {
        self.say(Event::Closed);
    }

    fn close(self: Box<Self>) {}
}

#[derive(Default)]
struct FakeShell {
    pick: Mutex<Option<PathBuf>>,
    did: Mutex<Vec<String>>,
}

impl FakeShell {
    fn note(&self, s: String) {
        self.did.lock().unwrap().push(s);
    }
}

impl Shell for FakeShell {
    fn pick_folder(&self, _: &Path) -> Waiting {
        let p = self.pick.lock().unwrap().clone();
        Box::new(move || p)
    }
    fn open(&self, what: &Path) {
        self.note(format!("open {}", what.file_name().unwrap().to_string_lossy()));
    }
    fn show(&self, file: &Path) {
        self.note(format!("show {}", file.file_name().unwrap().to_string_lossy()));
    }
    fn open_page(&self, address: &'static str) {
        self.note(format!("page {address}"));
    }
    fn notify(&self, title: &str, _: &str) {
        self.note(format!("notify {title}"));
    }
}

struct Test {
    mixamo: Mixamo,
    dir: TempDir,
    browser: FakeBrowser,
    shell: Arc<FakeShell>,
}

impl Test {
    fn new(singles: usize, packs: usize) -> Test {
        Test { mixamo: Mixamo::start(catalog(singles, packs, 3), Delays::quick()), dir: tempfile::tempdir().unwrap(), browser: FakeBrowser::default(), shell: Arc::default() }
    }

    fn folder(&self) -> PathBuf {
        self.dir.path().join("Documents/Mixamo Animations")
    }

    fn open(&self, size: [f32; 2]) -> Screen {
        self.open_with(size, vec![Browser::new("Chrome", "chrome"), Browser::new("Edge", "edge")])
    }

    fn open_with(&self, size: [f32; 2], browsers: Vec<Browser>) -> Screen {
        let system = System {
            data_dir: self.dir.path().join("app"),
            documents: self.dir.path().join("Documents"),
            browsers,
            keep_awake: || Box::new(()),
        };
        let (site, browser, shell) = (self.mixamo.site.clone(), self.browser.clone(), self.shell.clone());
        let builder = Harness::builder().with_size(size).with_max_steps(200);
        let mut s = Screen(builder.build_eframe(move |cc| App::new(system, site, Box::new(browser), shell, &cc.egui_ctx)));
        s.settle();
        s
    }

    fn logged_in(&self) -> Screen {
        let mut s = self.open([1240.0, 820.0]);
        s.press("Log in to Mixamo with Chrome");
        s.until("the browser", |a| a.login.state == Login::Waiting);
        self.browser.say(Event::Character(CHARACTER.into()));
        self.browser.say(Event::Token("the first login".into()));
        s.until("the login", |a| a.login.state == Login::In);
        s
    }
}

struct Screen(Harness<'static, App>);

impl Screen {
    fn app(&self) -> &App {
        self.0.state()
    }

    fn until(&mut self, what: &str, done: impl Fn(&App) -> bool) {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(60) {
            self.0.step();
            if done(self.app()) {
                self.0.run_steps(3);
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("never saw: {what}");
    }

    fn settle(&mut self) {
        self.until("the end of the work", App::idle);
        self.0.run_steps(8);
    }

    fn at(&self, text: &str) -> Option<egui::Rect> {
        self.0.query_all_by_role_and_label(Role::Button, text).rfind(|n| !n.accesskit_node().is_disabled()).map(|n| n.rect())
    }

    /// Presses a button the way a mouse does, and scrolls the side panel to it first if it has to.
    fn press(&mut self, text: &str) {
        let inside = self.0.ctx.content_rect();
        for by in [0.0, -300.0, -300.0, -300.0, 1200.0] {
            if by != 0.0 {
                self.wheel(egui::pos2(inside.right() - 100.0, 400.0), by);
            }
            if let Some(r) = self.at(text).filter(|r| inside.shrink(4.0).contains(r.center())) {
                self.click(r.center());
                return;
            }
        }
        panic!("no button \"{text}\" to press");
    }

    fn click(&mut self, p: egui::Pos2) {
        self.0.hover_at(p);
        self.0.run_steps(2);
        self.0.drag_at(p);
        self.0.run_steps(1);
        self.0.drop_at(p);
        self.0.run_steps(4);
    }

    fn wheel(&mut self, at: egui::Pos2, by: f32) {
        self.0.hover_at(at);
        self.0.event(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, by), phase: egui::TouchPhase::Move, modifiers: Default::default(), source: egui::MouseWheelSource::Wheel });
        self.0.run_steps(30);
    }

    fn can_press(&self, text: &str) -> bool {
        self.at(text).is_some()
    }

    fn shows(&self, text: &str) -> bool {
        self.0.query_all_by_label_contains(text).next().is_some()
    }

    /// Saves a picture to look at, when `MDS_PICTURES` names a folder.
    fn picture(&mut self, name: &str) {
        let Some(folder) = std::env::var_os("MDS_PICTURES").map(PathBuf::from) else { return };
        fs::create_dir_all(&folder).unwrap();
        self.0.remove_cursor();
        self.0.run_steps(6);
        std::thread::sleep(Duration::from_millis(300));
        self.0.run_steps(6);
        self.0.render().unwrap().save(folder.join(format!("{name}.png"))).unwrap();
    }
}

#[test]
fn from_the_first_start_to_a_checked_library() {
    let t = Test::new(8, 1);
    let mut s = t.open([1240.0, 820.0]);
    assert!(s.shows("Three steps") && !s.can_press("Download all animations") && t.browser.opened().is_empty());
    s.picture("1-first-start");

    s.press("Log in to Mixamo with Chrome");
    s.until("the browser", |a| a.login.state == Login::Waiting);
    s.picture("2-waiting-for-login");
    t.browser.say(Event::NobodyLoggedIn);
    t.browser.say(Event::Character(CHARACTER.into()));
    t.browser.say(Event::Token("the first login".into()));
    s.until("the login", |a| a.login.state == Login::In);
    assert_eq!(s.app().settings.character, CHARACTER);

    s.press("Download all animations");
    s.until("the middle", |a| a.shown.stats.downloaded >= 3);
    assert!(s.can_press("Stop") && !s.can_press("Choose"));
    s.picture("3-downloading");
    s.settle();
    assert_eq!(s.app().shown.stats.downloaded, 11);
    assert!(s.shows("Download finished. Downloaded 11"));
    assert!(t.folder().join("rig_65/Animations/Weapons/Rifle/Reload/Rifle Reload.fbx").is_file());

    s.press("My library");
    s.settle();
    s.press("Check all files");
    s.settle();
    assert!(s.shows("all of them are OK"));
    assert_eq!(s.app().library.groups.iter().filter(|g| g.depth == 0).map(|g| g.name.as_str()).collect::<Vec<_>>(), ["All animations", "Dance", "Locomotion", "Melee", "Reactions", "Sitting and Lying", "Weapons", "Packs"]);
    s.press("Rifle Reload");
    assert_eq!(s.app().library.picked.as_deref(), Some("00000000-0000-4000-8000-000000000000"));
    s.settle();
    s.picture("4-library");
    s.press("Show in folder");
    s.press("Open FBX");
    assert_eq!(*t.shell.did.lock().unwrap(), ["show Rifle Reload.fbx", "open Rifle Reload.fbx"]);

    // The same in a small window, or with everything at 200%.
    drop(s);
    let mut s = t.open([620.0, 410.0]);
    s.press("My library");
    s.settle();
    s.press("Idle");
    s.settle();
    s.picture("4-library-small");

    // The next start finds the login again without a window.
    drop(s);
    t.browser.0.lock().unwrap().remembered = Some("the first login".into());
    let s = t.open([1240.0, 820.0]);
    assert_eq!((s.app().login.state, t.browser.opened()), (Login::In, vec!["window".to_owned(), "quiet".into(), "quiet".into()]));
    assert!(s.can_press("Download all animations"));
    let saved = fs::read_to_string(t.dir.path().join("app/settings.json")).unwrap();
    assert!(!saved.contains("the first login"), "the login must never be in a file of the app");
}

#[test]
fn damaged_files_are_shown_and_moved_aside() {
    let t = Test::new(8, 0);
    let mut s = t.logged_in();
    s.press("Download all animations");
    s.settle();
    fs::write(t.folder().join("rig_65/Animations/Locomotion/Idle/Idle.fbx"), "oops").unwrap();
    fs::remove_file(t.folder().join("_GIF/Locomotion/Jump/Jumping.gif")).unwrap();
    s.press("My library");
    s.settle();
    s.press("Check all files");
    s.settle();
    assert!(s.shows("Empty or damaged: 1 file.") && s.shows("Missing: 1 GIF preview."));
    s.press("Show what is damaged");
    assert_eq!(s.app().library.shown.len(), 1);
    s.picture("5-damaged");
    s.press("Move them aside");
    s.press("Move them");
    s.until("the files moved", |a| a.library.found.as_ref().is_some_and(|f| f.totals.fbx_bad == 0) && a.library.scanning.is_none());
    assert!(files_in(&t.folder()).iter().any(|f| f.starts_with("_Damaged files/") && f.ends_with("Idle/Idle.fbx")));
    s.press("Download all animations");
    s.settle();
    assert_eq!((s.app().shown.stats.downloaded, s.app().shown.stats.had), (1, 7));
}

#[test]
fn a_login_that_runs_out_comes_back_in_the_open_window() {
    let t = Test::new(8, 0);
    let mut s = t.logged_in();
    s.press("Download all animations");
    s.until("the middle", |a| a.shown.stats.downloaded >= 2);
    t.mixamo.faults().expired.insert("the first login".into());
    s.until("the question", |a| a.job.as_ref().is_some_and(|j| j.needs_login));
    assert!(s.shows("Your Mixamo login ran out.") && t.browser.0.lock().unwrap().reloads == 1);
    s.picture("6-login-ran-out");
    t.browser.say(Event::Token("the first login".into())); // The old one again: that is no news.
    t.browser.say(Event::Token("the second login".into()));
    s.settle();
    assert_eq!((s.app().shown.stats.downloaded, s.app().shown.stats.failed), (8, 0));
}

#[test]
fn a_login_that_runs_out_opens_a_closed_window_again() {
    let t = Test::new(6, 0);
    let mut s = t.logged_in();
    s.press("Close the browser window");
    s.until("the window closed", |a| !a.login.window);
    assert_eq!(s.app().login.state, Login::In);
    t.mixamo.faults().expired.insert("the first login".into());
    s.press("Download all animations");
    s.until("the window", |a| a.login.window);
    assert_eq!(t.browser.opened(), ["window", "quiet", "window"], "first a look without a window");
    t.browser.say(Event::Token("the second login".into()));
    s.settle();
    assert_eq!(s.app().shown.stats.downloaded, 6);
}

#[test]
fn the_ordinary_window_for_pages_that_refuse() {
    let t = Test::new(2, 0);
    let mut s = t.open([1240.0, 820.0]);
    s.press("Doesn't the login page let you in?");
    s.until("the browser", |a| a.login.state == Login::Waiting);
    s.picture("7-ordinary-window");
    s.press("I've logged in");
    s.settle();
    assert_eq!((s.app().login.state, t.browser.opened()), (Login::Out, vec!["plain".to_owned(), "quiet".into()]));
    assert!(s.shows("no login was found"));
    s.press("Log in to Mixamo with Chrome"); // It remembers the way.
    s.until("the browser", |a| a.login.state == Login::Waiting);
    t.browser.0.lock().unwrap().remembered = Some("a login from there".into());
    s.press("I've logged in");
    s.settle();
    assert!(s.app().logged_in() && t.browser.opened()[2] == "plain");

    let profile = t.browser.0.lock().unwrap().profile.clone();
    assert!(profile.exists());
    s.press("Forget this login");
    s.press("Forget it");
    s.settle();
    assert!(!profile.exists() && !s.app().logged_in() && s.app().settings.logged_in_with.is_none());
}

#[test]
fn a_browser_that_fails_says_why() {
    let t = Test::new(1, 0);
    let mut s = t.open([1240.0, 820.0]);
    s.press("Log in to Mixamo with Chrome");
    s.until("the browser", |a| a.login.state == Login::Waiting);
    t.browser.say(Event::Failed("Chrome closed right away.".into()));
    s.until("the end", |a| a.login.state == Login::Out);
    assert!(s.shows("Chrome closed right away.") && s.can_press("Log in to Mixamo with Chrome"));
}

#[test]
fn closing_asks_first_and_then_stops_cleanly() {
    let t = Test::new(8, 2);
    let mut s = t.logged_in();
    s.press("Download all animations");
    s.until("the middle", |a| a.shown.stats.downloaded >= 2);
    assert!(!s.0.state_mut().close());
    s.0.run_steps(4);
    s.picture("8-closing");
    s.press("Keep going");
    assert!(s.app().dialog.is_none() && s.app().job.is_some());
    s.0.state_mut().close();
    s.0.run_steps(4);
    assert_eq!(s.app().dialog, Some(Dialog::Closing));
    let start = Instant::now();
    s.press("Stop and close");
    s.until("the end", |a| a.may_close);
    assert!(start.elapsed() < Duration::from_secs(10) && s.0.state_mut().close());
    let done = s.app().shown.stats.downloaded;
    let kept = mds_core::library::read(&mds_core::library::file_for(&t.folder(), 65)).unwrap();
    assert!(done < 14 && kept.len() >= done, "what was done is in the library");
}

#[test]
fn sorting_and_undoing_from_the_window() {
    let t = Test::new(8, 0);
    let mut s = t.logged_in();
    s.0.state_mut().settings.into_categories = false;
    s.press("Download all animations");
    s.settle();
    assert!(t.folder().join("rig_65/Animations/Idle.fbx").is_file());
    s.0.state_mut().press(Press::AskSort(mds_window::app::Kind::Sort));
    s.0.run_steps(4);
    s.picture("9-sort");
    s.press("Cancel");
    assert!(t.folder().join("rig_65/Animations/Idle.fbx").is_file());
    s.0.state_mut().press(Press::AskSort(mds_window::app::Kind::Sort));
    s.0.run_steps(4);
    s.press("Sort");
    s.settle();
    assert!(t.folder().join("rig_65/Animations/Locomotion/Idle/Idle.fbx").is_file() && s.shows("Sorting finished. Moved 8"));
}

#[test]
fn every_size_fits() {
    let t = Test::new(1, 0);
    for (size, zoom, name) in [([1240.0, 820.0], 2.0, "a-big-text"), ([1240.0, 820.0], 0.75, "b-small-text"), ([560.0, 480.0], 1.0, "c-small-window")] {
        Settings { zoom, ..Settings::default() }.save(&t.dir.path().join("app"));
        let mut s = t.open(size);
        assert_eq!(s.0.ctx.zoom_factor(), zoom);
        if s.can_press("Download") {
            s.press("Download");
            assert_eq!(s.app().tab, Tab::Setup);
        }
        s.picture(name);
        assert!(s.can_press("Log in to Mixamo with Chrome"), "{name}");
        s.0.state_mut().zoom_by(1);
        s.0.run_steps(3);
        s.0.state_mut().zoom_by(-1);
        assert!((s.app().settings.zoom - zoom.min(1.75)).abs() < 0.01);
    }
    let mut s = t.open([1240.0, 820.0]);
    s.press("About");
    s.picture("d-about");
    s.press("UnderFusion's original");
    assert!(t.shell.did.lock().unwrap()[0].contains("UnderFusion"));
}

#[test]
fn a_computer_without_a_fitting_browser_is_told() {
    let t = Test::new(1, 0);
    let s = t.open_with([1240.0, 820.0], vec![]);
    assert_eq!(s.0.query_all_by_label_contains("No browser was found").count(), 1);
    assert_eq!(s.0.query_all_by_label_contains("Log in to Mixamo with").count(), 0);
}

#[test]
fn another_folder_can_be_chosen() {
    let t = Test::new(1, 0);
    let mut s = t.open([1240.0, 820.0]);
    *t.shell.pick.lock().unwrap() = Some(t.dir.path().join("Other"));
    s.press("Choose");
    s.settle();
    assert_eq!(s.app().folder(), t.dir.path().join("Other"));
    *t.shell.pick.lock().unwrap() = None;
    s.press("Choose");
    s.settle();
    assert_eq!(s.app().folder(), t.dir.path().join("Other"), "cancelling changes nothing");
    drop(s);
    assert_eq!(t.open([1240.0, 820.0]).app().folder(), t.dir.path().join("Other"));
}
