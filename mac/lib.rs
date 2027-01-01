//! What is special about a Mac.

use mds_core::browser::{Browser, present};
use mds_core::system::{Helper, System};
use std::path::{Path, PathBuf};

/// Apps for everyone are in /Applications, those of one person in the same folder in their home. Safari can't be used:
/// it has no connection of this kind.
pub fn browsers(root: &Path, home: &Path) -> Vec<Browser> {
    let all = [("Chrome", "Google Chrome"), ("Edge", "Microsoft Edge"), ("Brave", "Brave Browser"), ("Vivaldi", "Vivaldi"), ("Opera", "Opera"), ("Chromium", "Chromium")];
    present(all.into_iter().flat_map(|(name, app)| [root, home].map(|p| Browser::new(name, p.join("Applications").join(format!("{app}.app/Contents/MacOS/{app}"))))))
}

pub fn this_pc() -> System {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    System {
        data_dir: home.join("Library/Application Support/Mixamo Downloader Sorter"),
        documents: home.join("Documents"),
        browsers: browsers(Path::new("/"), &home),
        keep_awake,
    }
}

/// `cat` ends by itself as soon as the app lets go of it, and the wish to stay awake ends with it.
fn keep_awake() -> Box<dyn Send> {
    Box::new(Helper::start("caffeinate", &["-i", "cat"]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn finds_browsers_for_everyone_and_for_one_person() {
        let top = std::env::temp_dir().join(format!("mds-mac-{}", std::process::id()));
        let home = top.join("Users/me");
        for f in [home.join("Applications/Google Chrome.app/Contents/MacOS/Google Chrome"), top.join("Applications/Brave Browser.app/Contents/MacOS/Brave Browser")] {
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            fs::write(f, "").unwrap();
        }
        let names: Vec<String> = browsers(&top, &home).into_iter().map(|b| b.name).collect();
        fs::remove_dir_all(top).unwrap();
        assert_eq!(names, ["Chrome", "Brave"]);
    }
}
