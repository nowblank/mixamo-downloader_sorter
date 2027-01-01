//! What is special about Linux.

use mds_core::browser::{Browser, present};
use mds_core::system::{Helper, System};
use std::fs;
use std::path::{Path, PathBuf};

/// Where the packages of each browser put the program itself. Flatpak browsers run in a closed box of their own, which
/// the connection can't get into.
pub fn browsers(root: &Path, home: &Path) -> Vec<Browser> {
    let all = [
        ("Chrome", "opt/google/chrome/chrome"),
        ("Chromium", "usr/lib/chromium/chromium"),
        ("Chromium", "usr/lib64/chromium-browser/chromium-browser"),
        ("Chromium", "usr/bin/chromium"),
        ("Brave", "opt/brave.com/brave/brave"),
        ("Brave", "opt/brave-bin/brave"),
        ("Edge", "opt/microsoft/msedge/msedge"),
        ("Vivaldi", "opt/vivaldi/vivaldi-bin"),
    ];
    // A Snap browser may only write in its own folder, so its profile goes there.
    let snap = |name: &str, command: &str| Browser { profiles_in: Some(home.join("snap").join(command).join("common")), ..Browser::new(name, root.join("snap/bin").join(command)) };
    present(all.into_iter().map(|(name, p)| Browser::new(name, root.join(p))).chain([snap("Chromium", "chromium"), snap("Brave", "brave")]))
}

/// The Documents folder can have a name in the person's own language. It's written in this file.
fn documents(config: &Path, home: &Path) -> PathBuf {
    let written = fs::read_to_string(config.join("user-dirs.dirs")).unwrap_or_default();
    let line = written.lines().find_map(|l| l.trim().strip_prefix("XDG_DOCUMENTS_DIR="));
    match line.map(|l| l.trim_matches('"')) {
        Some(l) if l.starts_with("$HOME/") && l.len() > 6 => home.join(&l[6..]),
        Some(l) if l.starts_with('/') => l.into(),
        _ => home.join("Documents"),
    }
}

pub fn this_pc() -> System {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let folder = |name: &str, usual: &str| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home.join(usual));
    System {
        data_dir: folder("XDG_DATA_HOME", ".local/share").join("mixamo-downloader-sorter"),
        documents: documents(&folder("XDG_CONFIG_HOME", ".config"), &home),
        browsers: browsers(Path::new("/"), &home),
        keep_awake,
    }
}

/// `cat` ends by itself as soon as the app lets go of it, and the wish to stay awake ends with it.
fn keep_awake() -> Box<dyn Send> {
    Box::new(Helper::start("systemd-inhibit", &["--what=sleep:idle", "--who=Mixamo Downloader Sorter", "--why=Downloading animations", "cat"]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_browsers_and_documents() {
        let top = std::env::temp_dir().join(format!("mds-linux-{}", std::process::id()));
        for f in ["opt/google/chrome/chrome", "snap/bin/chromium"] {
            fs::create_dir_all(top.join(f).parent().unwrap()).unwrap();
            fs::write(top.join(f), "").unwrap();
        }
        let home = top.join("home");
        let found = browsers(&top, &home);
        fs::write(top.join("user-dirs.dirs"), "# comment\nXDG_MUSIC_DIR=\"$HOME/Musik\"\nXDG_DOCUMENTS_DIR=\"$HOME/Dokumente\"\n").unwrap();
        let (own, usual) = (documents(&top, &home), documents(&home, &home));
        fs::remove_dir_all(&top).unwrap();
        assert_eq!(found.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["Chrome", "Chromium"]);
        assert!(found[1].profile(Path::new("/data")).starts_with(home.join("snap/chromium/common")));
        assert_eq!((own, usual), (home.join("Dokumente"), home.join("Documents")));
    }
}
