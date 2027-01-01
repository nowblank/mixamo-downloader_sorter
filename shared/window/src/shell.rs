//! What the app asks of the system: its dialogs, its file manager and its messages. Tests put in their own.

use std::path::{Path, PathBuf};
use std::process::Command;

/// A dialog that is open. Waiting for its answer happens on another thread.
pub type Waiting = Box<dyn FnOnce() -> Option<PathBuf> + Send>;

pub trait Shell: Send + Sync {
    /// Called on the window's own thread, which a Mac insists on.
    fn pick_folder(&self, start: &Path) -> Waiting;
    /// Opens a folder or a file in the program the system uses for it.
    fn open(&self, what: &Path);
    /// Shows a file in its folder.
    fn show(&self, file: &Path);
    fn open_page(&self, address: &'static str);
    fn notify(&self, title: &str, text: &str);
}

pub struct RealShell;

fn start(mut c: Command) {
    if let Ok(mut child) = c.spawn() {
        std::thread::spawn(move || child.wait());
    }
}

fn opener() -> Command {
    Command::new(if cfg!(windows) {
        "explorer.exe"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    })
}

impl Shell for RealShell {
    fn pick_folder(&self, at: &Path) -> Waiting {
        let mut dialog = rfd::AsyncFileDialog::new().set_title("Choose your animations folder").set_can_create_directories(true);
        if let Some(there) = at.ancestors().find(|f| f.is_dir()) {
            dialog = dialog.set_directory(there);
        }
        let answer = dialog.pick_folder();
        Box::new(|| pollster::block_on(answer).map(|f| f.path().to_path_buf()))
    }

    fn open(&self, what: &Path) {
        let mut c = opener();
        c.arg(what);
        start(c);
    }

    fn show(&self, file: &Path) {
        #[cfg(windows)]
        {
            // Explorer wants the quotes after the comma, which the usual way of passing arguments can't do. A file
            // name can't have a quote in it on Windows.
            use std::os::windows::process::CommandExt;
            let mut c = opener();
            c.raw_arg(format!("/select,\"{}\"", file.display()));
            start(c);
        }
        #[cfg(target_os = "macos")]
        {
            let mut c = opener();
            c.arg("-R").arg(file);
            start(c);
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        self.open(file.parent().unwrap_or(file));
    }

    fn open_page(&self, address: &'static str) {
        let mut c = opener();
        c.arg(address);
        start(c);
    }

    fn notify(&self, title: &str, text: &str) {
        let (title, text) = (title.to_owned(), text.to_owned());
        // It can take a moment, and a system without messages is no problem.
        std::thread::spawn(move || {
            let _ = notify_rust::Notification::new().appname("Mixamo Downloader Sorter").summary(&title).body(&text).show();
        });
    }
}
