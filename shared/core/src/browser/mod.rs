//! Logging in to Mixamo through a browser that is already on the computer.
//!
//! The app opens Chrome, Edge or another browser of that family as a window of its own, with its own profile folder, so
//! nothing in the person's usual browser is touched. Mixamo's page keeps its login token in the page's storage, and the
//! app reads it from there over the browser's debugging connection.
//!
//! How that is kept small:
//! - The connection is a pair of private pipes between the app and the browser it started. No network port is opened, so
//!   no other program and no website can connect to it. When the app ends, the pipes close and the browser closes too.
//! - Only pages of mixamo.com are connected to. Adobe's login page, where the password is typed, never is.
//! - The token stays in memory. It is never written to a file or to the log.

mod cdp;
mod pipe;
mod session;

pub use session::{Event, Login, Mode};

use std::path::{Path, PathBuf};

/// A browser on this computer that the login can use.
#[derive(Clone, Debug, PartialEq)]
pub struct Browser {
    pub name: String,
    pub program: PathBuf,
    /// Where it may keep a profile, when it isn't allowed in the app's own folder (Linux Snap packages).
    pub profiles_in: Option<PathBuf>,
}

impl Browser {
    pub fn new(name: &str, program: impl Into<PathBuf>) -> Browser {
        Browser { name: name.into(), program: program.into(), profiles_in: None }
    }

    /// The folder for the login of this browser. Two browsers can't share one.
    pub fn profile(&self, data_dir: &Path) -> PathBuf {
        let plain: String = self.name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        match &self.profiles_in {
            Some(p) => p.join("mixamo-downloader-sorter"),
            None => data_dir.join("browser").join(plain),
        }
    }
}

/// Keeps the browsers that are really there, each program once.
pub fn present(list: impl IntoIterator<Item = Browser>) -> Vec<Browser> {
    let mut out: Vec<Browser> = vec![];
    for b in list {
        if b.program.is_file() && !out.iter().any(|o| o.program == b.program || o.name == b.name) {
            out.push(b);
        }
    }
    out
}
