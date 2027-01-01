//! Lets the finished program work through a whole download by itself, against the made-up Mixamo and with a real
//! browser. GitHub's machines use this. It never runs against the real site.

use crate::app::{App, Kind, Press, Tab};
use crate::login::Way;
use eframe::egui::{self, ViewportCommand};
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

static PASSED: AtomicBool = AtomicBool::new(false);

enum Step {
    LogIn,
    Download,
    Library,
    Picture,
    Save(Receiver<Arc<egui::ColorImage>>),
    Over,
}

pub struct Check {
    folder: PathBuf,
    start: Instant,
    since: Instant,
    step: Step,
}

impl Check {
    pub fn new(folder: PathBuf) -> Check {
        Check { folder, start: Instant::now(), since: Instant::now(), step: Step::LogIn }
    }

    pub fn passed() -> bool {
        PASSED.load(Ordering::Relaxed)
    }

    fn go(&mut self, step: Step) {
        self.step = step;
        self.since = Instant::now();
    }

    pub fn look(&mut self, app: &mut App, ctx: &egui::Context) {
        ctx.request_repaint_after(Duration::from_millis(100));
        if self.start.elapsed() > Duration::from_secs(240) && !matches!(self.step, Step::Over) {
            self.write(app, None);
            return ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        match &self.step {
            Step::LogIn => {
                if self.start.elapsed() > Duration::from_secs(1) && app.idle() {
                    app.press(Press::LogIn(Way::Window));
                    self.go(Step::Download);
                }
            }
            Step::Download => {
                if app.logged_in() && app.character_found && app.job.is_none() {
                    app.press(Press::Start(Kind::Download));
                    self.go(Step::Library);
                }
            }
            Step::Library => {
                if app.job.is_none() {
                    app.press(Press::Tab(Tab::Library));
                    app.press(Press::Scan { open: true });
                    self.go(Step::Picture);
                }
            }
            Step::Picture => {
                if app.idle() && self.since.elapsed() > Duration::from_secs(2) {
                    let (send, wait) = channel();
                    ctx.request_screenshot(move |p| drop(send.send(p)));
                    self.go(Step::Save(wait));
                }
            }
            Step::Save(wait) => {
                if let Ok(p) = wait.try_recv() {
                    self.write(app, Some(&p));
                    self.go(Step::Over);
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
            Step::Over => {}
        }
    }

    fn write(&self, app: &App, picture: Option<&egui::ColorImage>) {
        let mut text = format!("login: {:?} with {}\nlogin problem: {:?}\nstats: {:?}\n", app.login.state, app.browser_name(), app.login.problem, app.shown.stats);
        let fine = app.library.found.as_ref().is_some_and(|f| {
            text += &format!("library: {} animations, {:?}\n", f.items.len(), f.totals);
            f.checked && !f.items.is_empty() && f.items.iter().all(|i| !i.has_problem())
        });
        app.log.iter().for_each(|l| text += &format!("  {}\n", l.text));
        println!("{text}");
        let _ = fs::create_dir_all(&self.folder);
        let mut saved = fs::write(self.folder.join("window.txt"), &text);
        if let Some(p) = picture {
            let mut out = format!("P6 {} {} 255\n", p.width(), p.height()).into_bytes();
            out.extend(p.pixels().iter().flat_map(|c| [c.r(), c.g(), c.b()]));
            saved = saved.and_then(|()| fs::File::create(self.folder.join("window.ppm"))?.write_all(&out));
        }
        let drawn = picture.is_some_and(|p| p.pixels().iter().any(|c| *c != p.pixels()[0]));
        PASSED.store(saved.is_ok() && drawn && fine, Ordering::Relaxed);
    }
}
