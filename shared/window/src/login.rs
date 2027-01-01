//! Opening and closing browsers takes seconds, so one thread does it, one after another. Two browsers at once in the
//! same profile would get in each other's way.

use mds_core::browser::{Browser, Event, Login, Mode};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

/// A browser that was opened for a login.
pub trait Open: Send {
    fn reload(&self);
    /// Asks it to close.
    fn finish(&self);
    /// Closes it and waits until it's gone.
    fn close(self: Box<Self>);
}

/// Opens browsers. Tests put in a made-up one.
pub trait Logins: Send {
    fn start(&self, browser: &Browser, data_dir: &Path, site: &str, mode: Mode, tell: Box<dyn Fn(Event) + Send>) -> Box<dyn Open>;
}

pub struct RealLogins;

impl Logins for RealLogins {
    fn start(&self, browser: &Browser, data_dir: &Path, site: &str, mode: Mode, tell: Box<dyn Fn(Event) + Send>) -> Box<dyn Open> {
        Box::new(Login::start(browser, data_dir, site, mode, tell))
    }
}

impl Open for Login {
    fn reload(&self) {
        Login::reload(self);
    }

    fn finish(&self) {
        Login::finish(self);
    }

    fn close(self: Box<Self>) {
        Login::close(*self);
    }
}

/// How the app opens a browser.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    Window,
    Plain,
    Quiet,
}

pub enum Order {
    Start { browser: Browser, way: Way, tell: Box<dyn Fn(Event) + Send> },
    Reload,
    Finish,
    /// Removes the profiles, and with them every login. The sender hears whether that worked.
    Forget(PathBuf, Vec<PathBuf>, Box<dyn FnOnce(bool) + Send>),
    End(Sender<()>),
}

/// Starts the thread. It ends when the sender is dropped.
pub fn clerk(logins: Box<dyn Logins>, data_dir: PathBuf, site: String) -> Sender<Order> {
    let (send, orders): (_, Receiver<Order>) = channel();
    std::thread::spawn(move || {
        let mut open: Option<Box<dyn Open>> = None;
        for order in orders {
            match order {
                Order::Start { browser, way, tell } => {
                    if let Some(o) = open.take() {
                        o.close();
                    }
                    let mode = match way {
                        Way::Window => Mode::Window,
                        Way::Plain => Mode::Plain,
                        Way::Quiet => {
                            let site = site.clone();
                            Mode::Quiet(Box::new(move |token| mds_core::engine::login_works(&site, token)))
                        }
                    };
                    open = Some(logins.start(&browser, &data_dir, &site, mode, tell));
                }
                Order::Reload => open.iter().for_each(|o| o.reload()),
                Order::Finish => open.iter().for_each(|o| o.finish()),
                Order::Forget(all, more, tell) => {
                    if let Some(o) = open.take() {
                        o.close();
                    }
                    let gone = more.iter().chain([&all]).all(|f| !f.exists() || remove_patiently(f));
                    tell(gone);
                }
                Order::End(done) => {
                    if let Some(o) = open.take() {
                        o.close();
                    }
                    let _ = done.send(());
                    return;
                }
            }
        }
    });
    send
}

/// A browser can hold its files for a moment after it closed.
fn remove_patiently(folder: &Path) -> bool {
    (0..10).any(|round| {
        std::thread::sleep(Duration::from_millis(200) * round);
        std::fs::remove_dir_all(folder).is_ok()
    })
}
