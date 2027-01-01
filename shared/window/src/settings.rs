//! What the app remembers between two times.

use serde_json::{Value, json};
use std::path::Path;

pub const ZOOMS: [f32; 8] = [0.75, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0];
pub const RIGS: [(u32, &str); 4] = [(65, "Standard Skeleton (65)"), (49, "3 Chain Fingers (49)"), (41, "2 Chain Fingers (41)"), (25, "No Fingers (25)")];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub character: String,
    pub rig: u32,
    /// The rig was typed as a number.
    pub own_rig: bool,
    pub folder: String,
    pub into_categories: bool,
    pub zoom: f32,
    /// Name of the browser to log in with.
    pub browser: String,
    /// The last login was made in an ordinary window.
    pub plain_login: bool,
    /// The browser whose profile holds a login.
    pub logged_in_with: Option<String>,
    pub window: Option<Shape>,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { character: String::new(), rig: 65, own_rig: false, folder: String::new(), into_categories: true, zoom: 1.0, browser: String::new(), plain_login: false, logged_in_with: None, window: None }
    }
}

impl Settings {
    pub fn load(data_dir: &Path) -> Settings {
        let v: Value = std::fs::read_to_string(data_dir.join("settings.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let (text, yes) = (|k: &str| v[k].as_str().unwrap_or("").to_owned(), |k: &str, usual: bool| v[k].as_bool().unwrap_or(usual));
        let size = |k: &str| v["window"][k].as_f64().map(|n| n as f32);
        Settings {
            character: text("character"),
            rig: v["rig"].as_u64().and_then(|r| r.try_into().ok()).filter(|r| *r > 0).unwrap_or(65),
            own_rig: yes("own_rig", false),
            folder: text("folder"),
            into_categories: yes("into_categories", true),
            zoom: nearest(v["zoom"].as_f64().unwrap_or(1.0) as f32),
            browser: text("browser"),
            plain_login: yes("plain_login", false),
            logged_in_with: v["logged_in_with"].as_str().map(str::to_owned),
            window: size("width").zip(size("height")).map(|(width, height)| Shape { width, height, maximized: v["window"]["maximized"] == true }),
        }
    }

    pub fn save(&self, data_dir: &Path) {
        let v = json!({
            "character": self.character, "rig": self.rig, "own_rig": self.own_rig, "folder": self.folder, "into_categories": self.into_categories,
            "zoom": self.zoom, "browser": self.browser, "plain_login": self.plain_login, "logged_in_with": self.logged_in_with,
            "window": self.window.map(|w| json!({ "width": w.width, "height": w.height, "maximized": w.maximized })),
        });
        let _ = std::fs::create_dir_all(data_dir);
        let _ = mds_core::library::save_text(&serde_json::to_string_pretty(&v).unwrap(), &data_dir.join("settings.json"));
    }
}

/// The step that is closest to this size.
pub fn nearest(zoom: f32) -> f32 {
    ZOOMS.into_iter().min_by(|a, b| (a - zoom).abs().total_cmp(&(b - zoom).abs())).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_saved_comes_back() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Settings::load(dir.path()), Settings::default());
        let s = Settings { rig: 30, own_rig: true, folder: "D:\\Mixamo".into(), into_categories: false, zoom: 1.25, logged_in_with: Some("Edge".into()), window: Some(Shape { width: 900.0, height: 700.5, maximized: true }), ..Settings::default() };
        s.save(dir.path());
        assert_eq!(Settings::load(dir.path()), s);
        std::fs::write(dir.path().join("settings.json"), r#"{"rig": -4, "zoom": 1.3, "character": 7}"#).unwrap();
        assert_eq!(Settings::load(dir.path()), Settings { zoom: 1.25, ..Settings::default() });
    }
}
