//! File names: plain letters, allowed on Windows, and never shared by two animations.

use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use unicode_normalization::UnicodeNormalization;

/// An animation or a pack in Mixamo's list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Anim {
    pub id: String,
    pub motion_id: Option<String>,
    pub kind: String,
    pub name: String,
    pub description: String,
    pub character_type: Option<String>,
    pub thumbnail: Option<String>,
    pub thumbnail_animated: Option<String>,
    /// What is in a pack. `None` for a single animation.
    pub motions: Option<Vec<Motion>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Motion {
    pub name: String,
    pub product_id: Option<String>,
}

pub fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned)
}

impl Anim {
    /// Reads one item of Mixamo's list, or an entry of the library.
    pub fn read(v: &Value) -> Option<Anim> {
        let motions = v.get("motions").and_then(Value::as_array);
        Some(Anim {
            id: text(v, "id")?,
            motion_id: text(v, "motion_id"),
            kind: text(v, "type").unwrap_or_else(|| "Motion".into()),
            name: text(v, "name").unwrap_or_default(),
            description: text(v, "description").unwrap_or_default(),
            character_type: text(v, "character_type"),
            thumbnail: text(v, "thumbnail"),
            thumbnail_animated: text(v, "thumbnail_animated"),
            motions: motions.map(|m| m.iter().map(|m| Motion { name: text(m, "name").unwrap_or_default(), product_id: text(m, "product_id") }).collect()),
        })
    }

    pub fn is_pack(&self) -> bool {
        self.kind == "MotionPack"
    }

    /// The description, or what comes closest to one.
    pub fn title(&self) -> &str {
        [&self.description, &self.name, &self.id].into_iter().find(|s| !s.is_empty()).unwrap()
    }
}

/// Plain characters for special ones. Mixamo's export fails on names like "Here'S The Windup…And The Pitch…BOOM".
pub fn simplify(name: &str) -> String {
    let swapped: String = name
        .chars()
        .map(|c| match c {
            '…' => ' ',
            '\u{2018}' | '\u{2019}' | '\u{201B}' | '\u{2032}' => '\'',
            '\u{201C}' | '\u{201D}' | '\u{201F}' | '\u{2033}' => '"',
            '\u{2010}'..='\u{2015}' => '-',
            c => c,
        })
        .collect();
    let plain: String = swapped.nfkd().filter(|c| (' '..='~').contains(c)).collect();
    squeeze(&plain)
}

fn squeeze(s: &str) -> String {
    s.split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

/// A name that Windows, Linux and Mac all accept.
pub fn file_name(name: &str) -> String {
    let (mut out, mut bad_before) = (String::new(), false);
    for c in simplify(name).chars() {
        let bad = "<>:\"/\\|?*".contains(c);
        if !bad {
            out.push(c);
        } else if !bad_before {
            out.push('_');
        }
        bad_before = bad;
    }
    // Windows drops dots and spaces at the end, and Explorer can't open such folders.
    let mut out = squeeze(&out).trim_end_matches(['.', ' ']).to_owned();
    let stem = out.split('.').next().unwrap_or("").to_lowercase();
    let numbered = |p: &str| stem.strip_prefix(p).is_some_and(|r| r.len() == 1 && matches!(r.as_bytes()[0], b'1'..=b'9'));
    if matches!(stem.as_str(), "con" | "prn" | "aux" | "nul") || numbered("com") || numbered("lpt") {
        out.insert(0, '_');
    }
    if out.is_empty() { "unnamed".into() } else { out }
}

pub fn is_uuid(s: &str) -> bool {
    s.len() == 36 && s.bytes().enumerate().all(|(i, b)| if matches!(i, 8 | 13 | 18 | 23) { b == b'-' } else { b.is_ascii_hexdigit() })
}

/// Paths in the library use forward slashes on every system.
pub fn slashes(path: &str) -> String {
    path.replace('\\', "/")
}

pub fn base(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

pub fn without_end<'a>(name: &'a str, end: &str) -> &'a str {
    let cut = name.len().saturating_sub(end.len());
    if name.is_char_boundary(cut) && name[cut..].eq_ignore_ascii_case(end) { &name[..cut] } else { name }
}

pub type Entries = Map<String, Value>;

/// Names for the single animations, without `.fbx`.
///
/// Mixamo uses one description for several animations: "Rifle Turn" and "Rifle Crouch Turn" are both "135 Degree Left
/// Turn". A description that only one has is its name. A shared one gets "(short name)" behind it, and a number if that
/// is still shared. An animation in the library keeps its name for good, so a change in Mixamo's list can never move a
/// name to another animation.
pub fn single_names(all: &[Anim], library: &Entries) -> HashMap<String, String> {
    let (mut names, mut taken) = (HashMap::new(), HashSet::new());
    for e in library.values() {
        let (Some(id), None, Some(file)) = (text(e, "id"), text(e, "pack"), text(e, "fbx_file")) else { continue };
        let file = slashes(&file);
        let own = without_end(base(&file), ".fbx");
        if !own.is_empty() && taken.insert(own.to_lowercase()) {
            names.insert(id, own.to_owned());
        }
    }
    let (mut seen, mut order, mut groups) = (HashSet::new(), vec![], HashMap::<String, Vec<&Anim>>::new());
    for a in all.iter().filter(|a| !a.is_pack()) {
        if seen.insert(&a.id) {
            let key = file_name(named(a)).to_lowercase();
            if !groups.contains_key(&key) {
                order.push(key.clone());
            }
            groups.entry(key).or_default().push(a);
        }
    }
    for key in order {
        let group = &groups[&key];
        let mut fresh: Vec<&&Anim> = group.iter().filter(|a| !names.contains_key(&a.id)).collect();
        fresh.sort_by(|a, b| a.id.cmp(&b.id));
        for a in fresh {
            let plain = file_name(named(a));
            let first = if group.len() == 1 && !taken.contains(&plain.to_lowercase()) { plain } else { file_name(&format!("{} ({})", named(a), a.name)) };
            let (mut name, mut n) = (first.clone(), 1);
            while !taken.insert(name.to_lowercase()) {
                n += 1;
                name = format!("{first} {n}");
            }
            names.insert(a.id.clone(), name);
        }
    }
    names
}

fn named(a: &Anim) -> &str {
    if a.description.is_empty() { &a.name } else { &a.description }
}

/// Names for what is in a pack, unique inside the pack. Windows sees "Idle" and "idle" as one name.
pub fn pack_names<'a>(motions: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut taken = HashSet::new();
    motions
        .into_iter()
        .map(|m| {
            let first = file_name(m);
            let (mut name, mut n) = (first.clone(), 1);
            while !taken.insert(name.to_lowercase()) {
                n += 1;
                name = format!("{first} {n}");
            }
            name
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_plain_and_allowed_on_windows() {
        assert_eq!(simplify("Here’S The Windup…And “The” Pitch — Café"), "Here'S The Windup And \"The\" Pitch - Cafe");
        for (from, to) in [
            ("135 Degree Left Turn", "135 Degree Left Turn"),
            ("What?! <Now>", "What_! _Now_"),
            ("a <>:/ b", "a _ b"),
            ("Wait...", "Wait"),
            ("CON", "_CON"),
            ("com1.part", "_com1.part"),
            ("common", "common"),
            ("com10", "com10"),
            ("日本", "unnamed"),
            ("  two   spaces ", "two spaces"),
        ] {
            assert_eq!(file_name(from), to, "{from}");
        }
    }

    #[test]
    fn ids() {
        assert!(is_uuid("4f5d21e1-0000-4000-8000-00000000000A"));
        assert!(!is_uuid("4f5d21e1-0000-4000-8000-00000000000"));
        assert!(!is_uuid("4f5d21e1x0000-4000-8000-000000000000"));
        assert_eq!(without_end("Idle.FBX", ".fbx"), "Idle");
        assert_eq!(without_end("é", ".fbx"), "é");
    }
}
