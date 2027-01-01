//! What is special about Windows.

use mds_core::browser::{Browser, present};
use std::path::{Path, PathBuf};

/// Where browsers install themselves: for everyone in Program Files, or for one person in AppData. Edge comes with
/// Windows, so there is always at least one.
pub fn browsers(program_files: &[PathBuf], local: &Path) -> Vec<Browser> {
    let places = |parts: &str| program_files.iter().map(PathBuf::as_path).chain([local]).map(|p| parts.split('/').fold(p.to_path_buf(), |f, n| f.join(n))).collect::<Vec<_>>();
    let all = [
        ("Chrome", "Google/Chrome/Application/chrome.exe"),
        ("Edge", "Microsoft/Edge/Application/msedge.exe"),
        ("Brave", "BraveSoftware/Brave-Browser/Application/brave.exe"),
        ("Vivaldi", "Vivaldi/Application/vivaldi.exe"),
        ("Opera", "Programs/Opera/opera.exe"),
        ("Opera", "Opera/opera.exe"),
        ("Chromium", "Chromium/Application/chrome.exe"),
    ];
    present(all.into_iter().flat_map(|(name, parts)| places(parts).into_iter().map(move |p| Browser::new(name, p))))
}

#[cfg(windows)]
pub fn this_pc() -> mds_core::system::System {
    let folder = |name: &str| std::env::var_os(name).map(PathBuf::from).unwrap_or_default();
    let (local, home) = (folder("LOCALAPPDATA"), folder("USERPROFILE"));
    let program_files = ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"].map(folder);
    mds_core::system::System {
        data_dir: local.join("Mixamo Downloader Sorter"),
        documents: documents().unwrap_or_else(|| home.join("Documents")),
        browsers: browsers(&program_files, &local),
        keep_awake,
    }
}

/// Windows knows where Documents is, also when OneDrive has moved it.
#[cfg(windows)]
fn documents() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_Documents, SHGetKnownFolderPath};
    let mut text = std::ptr::null_mut();
    // SAFETY: Windows fills in a text that ends with a zero, and it is freed exactly once, also after an error.
    unsafe {
        let ok = SHGetKnownFolderPath(&FOLDERID_Documents, 0, std::ptr::null_mut(), &mut text) == 0;
        let found = ok.then(|| {
            let length = (0..).take_while(|i| *text.add(*i) != 0).count();
            std::ffi::OsString::from_wide(std::slice::from_raw_parts(text, length)).into()
        });
        CoTaskMemFree(text.cast());
        found
    }
}

/// Windows ties "stay awake" to a thread, so one thread holds it until the sender is dropped.
#[cfg(windows)]
fn keep_awake() -> Box<dyn Send> {
    use windows_sys::Win32::System::Power::{ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
    let (hold, wait) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        // SAFETY: only sets a state of this thread.
        unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
        let _ = wait.recv();
        unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
    });
    Box::new(hold)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn finds_browsers_for_everyone_and_for_one_person() {
        let top = std::env::temp_dir().join(format!("mds-browsers-{}", std::process::id()));
        let (pf, pf86, local) = (top.join("pf"), top.join("pf86"), top.join("local"));
        for f in [pf86.join("Microsoft/Edge/Application/msedge.exe"), local.join("Google/Chrome/Application/chrome.exe"), local.join("Programs/Opera/opera.exe")] {
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            fs::write(f, "").unwrap();
        }
        let names: Vec<String> = browsers(&[pf, pf86], &local).into_iter().map(|b| b.name).collect();
        fs::remove_dir_all(top).unwrap();
        assert_eq!(names, ["Chrome", "Edge", "Opera"]);
    }
}
