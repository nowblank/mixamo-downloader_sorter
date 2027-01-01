//! What differs between Windows, Linux and Mac. Each system's own folder in this project fills this in.

use crate::browser::Browser;
use std::path::PathBuf;

pub struct System {
    /// The app's own folder: settings, log, the animation list and the login's browser profile.
    pub data_dir: PathBuf,
    /// The person's Documents folder.
    pub documents: PathBuf,
    /// The browsers that can be used to log in, the best first.
    pub browsers: Vec<Browser>,
    /// Keeps the computer from going to sleep until what it gives back is dropped.
    pub keep_awake: fn() -> Box<dyn Send>,
}

/// A program that runs as long as its input is open. When this is dropped, or the app ends in any way, it ends too.
pub struct Helper {
    child: std::process::Child,
}

impl Helper {
    pub fn start(program: &str, args: &[&str]) -> Option<Helper> {
        use std::process::{Command, Stdio};
        let child = Command::new(program).args(args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok()?;
        Some(Helper { child })
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Mixamo's address, or the made-up Mixamo on this computer that is used to try the app out.
pub fn site() -> String {
    std::env::var("MDS_SITE").ok().filter(|s| s.starts_with("http://127.0.0.1:")).unwrap_or_else(|| crate::SITE.into())
}
