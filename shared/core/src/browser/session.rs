//! One login: the browser window, what the app learns from it, and closing it again.

use super::cdp::{Cdp, Trouble};
use super::pipe::{self, Running};
use super::Browser;
use serde_json::{Value, json};
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const ANSWER: Duration = Duration::from_secs(10);
/// A browser that starts for the first time can be busy for a while before it answers. On a slow machine, Edge took 35 s.
const FIRST_ANSWER: Duration = Duration::from_secs(120);
const LOOK_EVERY: Duration = Duration::from_millis(1500);
/// A quiet look gives up after this, or sooner when Mixamo's page is there but nobody is logged in.
const QUIET_LIMIT: Duration = Duration::from_secs(30);
const QUIET_NOBODY: Duration = Duration::from_secs(12);

/// Says whether a login still works.
pub type Check = Box<dyn Fn(&str) -> bool + Send>;

pub enum Mode {
    /// A window the app is connected to. It sees the login by itself.
    Window,
    /// An ordinary window the app isn't connected to, for login pages that refuse a connected one. `finish` closes it,
    /// and a quiet look afterwards reads the login from the same profile.
    Plain,
    /// No window: looks whether the profile is still logged in. The check says whether a token still works.
    Quiet(Check),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The browser is there.
    Opened,
    /// A login, new or renewed by Mixamo itself.
    Token(String),
    /// Mixamo's page is open and nobody is logged in.
    NobodyLoggedIn,
    /// The character the person has open on Mixamo's page.
    Character(String),
    /// The browser has closed. Always the last event, unless it was `Failed`.
    Closed,
    /// The browser couldn't be used. The last event.
    Failed(String),
}

enum Command {
    Reload,
    Finish,
}

/// A running browser. Dropping it closes the browser.
pub struct Login {
    commands: Sender<Command>,
    thread: Option<JoinHandle<()>>,
}

impl Login {
    /// `site` is Mixamo's address without a slash at the end. Tests put in their own.
    pub fn start(browser: &Browser, data_dir: &Path, site: &str, mode: Mode, tell: impl Fn(Event) + Send + 'static) -> Login {
        let (commands, orders) = channel();
        let s = Session { browser: browser.clone(), profile: browser.profile(data_dir), site: site.to_owned(), tell: Box::new(tell), orders };
        let thread = std::thread::spawn(move || {
            let end = match mode {
                Mode::Window => s.window(None),
                Mode::Quiet(works) => s.window(Some(works)),
                Mode::Plain => s.plain(),
            };
            (s.tell)(end.map_or_else(Event::Failed, |()| Event::Closed));
        });
        Login { commands, thread: Some(thread) }
    }

    /// Loads Mixamo's page again, which makes it renew a login that ran out if it still can.
    pub fn reload(&self) {
        let _ = self.commands.send(Command::Reload);
    }

    /// Closes the browser. `Closed` follows.
    pub fn finish(&self) {
        let _ = self.commands.send(Command::Finish);
    }

    /// Closes the browser and waits until its profile is free again.
    pub fn close(mut self) {
        self.finish();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// An open tab of the browser.
struct Page {
    id: String,
    /// It shows Mixamo, not another site.
    ours: bool,
    /// The app's connection to it. Only pages of Mixamo get one.
    line: Option<String>,
}

struct Session {
    browser: Browser,
    profile: PathBuf,
    site: String,
    tell: Box<dyn Fn(Event) + Send>,
    orders: Receiver<Command>,
}

impl Session {
    fn arguments(&self, more: &[&str]) -> io::Result<Vec<OsString>> {
        make_private(&self.profile)?;
        let mut profile = OsString::from("--user-data-dir=");
        profile.push(&self.profile);
        let mut args = vec![profile];
        args.extend(["--no-first-run", "--no-default-browser-check", "--hide-crash-restore-bubble", "--disable-background-mode"].map(OsString::from));
        args.extend(more.iter().map(OsString::from));
        args.push(format!("{}/", self.site).into());
        Ok(args)
    }

    fn cant_start(&self, e: &io::Error) -> String {
        format!("{} could not be started ({e}).", self.browser.name)
    }

    fn plain(&self) -> Result<(), String> {
        let args = self.arguments(&["--new-window"]).map_err(|e| self.cant_start(&e))?;
        let mut running = pipe::start_plain(&self.browser.program, &args).map_err(|e| self.cant_start(&e))?;
        (self.tell)(Event::Opened);
        while !running.has_ended() {
            match self.orders.try_recv() {
                Ok(Command::Finish) | Err(TryRecvError::Disconnected) => {
                    close_kindly(running.as_mut());
                    break;
                }
                _ => std::thread::sleep(Duration::from_millis(200)),
            }
        }
        Ok(())
    }

    fn window(&self, quiet: Option<Check>) -> Result<(), String> {
        let more: &[&str] = if quiet.is_some() { &["--remote-debugging-pipe", "--headless=new"] } else { &["--remote-debugging-pipe", "--new-window"] };
        let args = self.arguments(more).map_err(|e| self.cant_start(&e))?;
        let piped = pipe::start_piped(&self.browser.program, &args).map_err(|e| self.cant_start(&e))?;
        let mut running = piped.running;
        let mut cdp = Cdp::new(piped.commands, piped.answers);
        let name = &self.browser.name;
        let hello = cdp.call(None, "Browser.getVersion", json!({}), FIRST_ANSWER).and_then(|_| cdp.call(None, "Target.setDiscoverTargets", json!({ "discover": true }), FIRST_ANSWER));
        if let Err(t) = hello {
            close_kindly(running.as_mut());
            return Err(match t {
                Trouble::Gone => format!("{name} closed right away. If a Mixamo login window of this app is still open, close it and try again."),
                _ => format!("{name} doesn't let this app read the login. On a work computer, a company rule may block it. Try another browser."),
            });
        }
        (self.tell)(Event::Opened);
        self.watch(&mut cdp, quiet);
        let _ = cdp.call(None, "Browser.close", json!({}), Duration::from_secs(2));
        drop(cdp);
        close_kindly(running.as_mut());
        Ok(())
    }

    /// Follows the browser until it closes, the app says to finish, or a quiet look has its answer.
    fn watch(&self, cdp: &mut Cdp, quiet: Option<Check>) {
        let (start, mut looked) = (Instant::now(), Instant::now());
        let mut pages: Vec<Page> = vec![];
        let (mut had_pages, mut token, mut nobody_since) = (false, None::<String>, None::<Instant>);
        let (mut told_nobody, mut character) = (false, None::<String>);
        loop {
            match self.orders.try_recv() {
                Ok(Command::Reload) => {
                    for page in pages.iter().filter_map(|p| p.line.as_deref()) {
                        let _ = cdp.call(Some(page), "Page.reload", json!({}), ANSWER);
                    }
                }
                Ok(Command::Finish) | Err(TryRecvError::Disconnected) => return,
                Err(TryRecvError::Empty) => {}
            }
            let event = match cdp.event(Duration::from_millis(250)) {
                Ok(e) => e,
                Err(Trouble::Gone) => return,
                Err(_) => Value::Null,
            };
            let about = &event["params"];
            let mut found = None;
            match event["method"].as_str().unwrap_or("") {
                "Target.targetCreated" | "Target.targetInfoChanged" if about["targetInfo"]["type"] == "page" => {
                    let info = &about["targetInfo"];
                    let (Some(id), url) = (info["targetId"].as_str(), info["url"].as_str().unwrap_or("")) else { continue };
                    had_pages = true;
                    let at = pages.iter().position(|p| p.id == id).unwrap_or_else(|| {
                        pages.push(Page { id: id.to_owned(), ours: false, line: None });
                        pages.len() - 1
                    });
                    pages[at].ours = url.strip_prefix(&self.site).is_some_and(|r| r.is_empty() || r.starts_with(['/', '?', '#']));
                    if !pages[at].ours && let Some(p) = pages[at].line.take() {
                        // The page went on to another site, such as Adobe's login: let go of it.
                        let _ = cdp.call(None, "Target.detachFromTarget", json!({ "sessionId": p }), ANSWER);
                    }
                }
                "Target.targetDestroyed" | "Target.targetCrashed" => pages.retain(|p| about["targetId"] != p.id.as_str()),
                "Target.detachedFromTarget" => {
                    for p in pages.iter_mut().filter(|p| p.line.as_deref().is_some_and(|l| about["sessionId"] == l)) {
                        p.line = None;
                    }
                }
                "Network.responseReceived" => {
                    let answer = &about["response"];
                    let good = answer["status"].as_i64().is_some_and(|s| (200..300).contains(&s));
                    found = answer["url"].as_str().filter(|u| good && u.starts_with(&self.site)).and_then(character_in);
                }
                _ => {}
            }
            // A page that couldn't be reached yet, because the browser was busy, is tried again every time.
            for p in pages.iter_mut().filter(|p| p.ours && p.line.is_none()) {
                let answer = cdp.call(None, "Target.attachToTarget", json!({ "targetId": p.id, "flatten": true }), Duration::from_secs(15));
                if let Some(line) = answer.ok().and_then(|r| r["sessionId"].as_str().map(str::to_owned)) {
                    let _ = cdp.call(Some(&line), "Network.enable", json!({}), ANSWER);
                    found = self.asked_before(cdp, &line).or(found);
                    p.line = Some(line);
                }
            }
            if found.is_some() && found != character {
                character = found;
                (self.tell)(Event::Character(character.clone().unwrap()));
            }
            // On a Mac the browser stays open after its last window is closed.
            if had_pages && pages.is_empty() {
                return;
            }
            if looked.elapsed() >= LOOK_EVERY {
                looked = Instant::now();
                match self.read_token(cdp, &pages) {
                    Some(t) if !t.is_empty() => {
                        nobody_since = None;
                        told_nobody = false;
                        if token.as_ref() != Some(&t) {
                            token = Some(t.clone());
                            match &quiet {
                                Some(works) if works(&t) => return (self.tell)(Event::Token(t)),
                                Some(_) => {} // Ran out. Mixamo's page may still renew it.
                                None => (self.tell)(Event::Token(t)),
                            }
                        }
                    }
                    Some(_) => {
                        token = None;
                        let since = *nobody_since.get_or_insert_with(Instant::now);
                        // Right after loading, the page may not have put its token back yet.
                        if !told_nobody && since.elapsed() > Duration::from_secs(4) {
                            told_nobody = true;
                            (self.tell)(Event::NobodyLoggedIn);
                        }
                        if quiet.is_some() && since.elapsed() > QUIET_NOBODY {
                            return;
                        }
                    }
                    None => {}
                }
            }
            if quiet.is_some() && start.elapsed() > QUIET_LIMIT {
                return;
            }
        }
    }

    /// The character in what the page asked for before the app was connected to it.
    fn asked_before(&self, cdp: &mut Cdp, page: &str) -> Option<String> {
        let ask = format!(
            "location.origin === {} ? performance.getEntriesByType('resource').filter(e => e.responseStatus >= 200 && e.responseStatus < 300 && /character/.test(e.name)).map(e => e.name) : []",
            json!(self.site)
        );
        let answer = cdp.call(Some(page), "Runtime.evaluate", json!({ "expression": ask, "returnByValue": true }), ANSWER).ok()?;
        answer["result"]["value"].as_array()?.iter().rev().filter_map(Value::as_str).filter(|u| u.starts_with(&self.site)).find_map(character_in)
    }

    /// The login token in the page's storage. Empty when nobody is logged in, `None` when no page could be asked.
    fn read_token(&self, cdp: &mut Cdp, pages: &[Page]) -> Option<String> {
        let ask = format!("location.origin === {} ? (localStorage.getItem('access_token') || '') : null", json!(self.site));
        let mut best = None;
        for page in pages.iter().filter_map(|p| p.line.as_deref()) {
            let answer = cdp.call(Some(page), "Runtime.evaluate", json!({ "expression": ask, "returnByValue": true }), Duration::from_secs(3));
            if let Some(t) = answer.ok().and_then(|r| r["result"]["value"].as_str().map(str::to_owned)) {
                // Shorter than this isn't a login.
                if t.len() > 20 {
                    return Some(t);
                }
                best = Some(String::new());
            }
        }
        best
    }
}

/// Asks the browser to close and gives it time to write its profile. Only then ends it.
fn close_kindly(running: &mut dyn Running) {
    for round in 0..3 {
        if round > 0 {
            running.ask_to_close();
        }
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(if round == 0 { 1 } else { 5 }) {
            if running.has_ended() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    running.end();
}

/// The profile holds a login, so other people on this computer must not read it.
fn make_private(folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(folder, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Mixamo's page asks for `/api/v1/products/…?character_id=…` and `/api/v1/characters/…/…` for the character that is open.
fn character_in(url: &str) -> Option<String> {
    let (_, rest) = url.split_once("/api/")?;
    let after = |mark: &str| rest.split_once(mark).and_then(|(_, r)| r.get(..36)).filter(|id| crate::names::is_uuid(id)).map(str::to_lowercase);
    after("character_id=").or_else(|| after("characters/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_character_in_what_the_page_asks_for() {
        const ID: &str = "4f5d21e1-0000-4000-8000-00000000000a";
        let site = "https://www.mixamo.com";
        assert_eq!(character_in(&format!("{site}/api/v1/products/abc?similar=0&character_id={}", ID.to_uppercase())).as_deref(), Some(ID));
        assert_eq!(character_in(&format!("{site}/api/v1/characters/{ID}/monitor")).as_deref(), Some(ID));
        assert_eq!(character_in(&format!("{site}/api/v1/characters/primary")), None);
        assert_eq!(character_in(&format!("{site}/characters/{ID}")), None);
    }
}
