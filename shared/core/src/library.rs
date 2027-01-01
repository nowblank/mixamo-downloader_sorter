//! The library files, `animation-library-65.json` and so on: what has been downloaded, and where it is.
//!
//! They are the same files as in version 2 and in UnderFusion's original, so an existing folder just carries on.

use crate::names::{Entries, base, slashes, text, without_end};
use crate::order;
use crate::stop::Stop;
use crate::web::Error;
use chrono::{SecondsFormat, Utc};
use serde_json::{Map, Value, json};
use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

pub fn file_for(folder: &Path, rig: u32) -> PathBuf {
    folder.join(format!("animation-library-{rig}.json"))
}

/// A path from the library as a real one.
pub fn at(folder: &Path, relative: &str) -> PathBuf {
    relative.split(['/', '\\']).filter(|p| !p.is_empty()).fold(folder.to_path_buf(), |f, p| f.join(p))
}

fn names_in(folder: &Path) -> Vec<String> {
    fs::read_dir(folder).map(|d| d.flatten().filter_map(|e| e.file_name().into_string().ok()).collect()).unwrap_or_default()
}

/// The number in `rig_65` or `animation-library-65.json`.
pub fn number_in(name: &str, start: &str, end: &str) -> Option<u32> {
    let n = name.strip_prefix(start)?.strip_suffix(end)?;
    n.bytes().all(|b| b.is_ascii_digit()).then(|| n.parse().ok())?
}

/// The library files of a folder and the rig of each, the most bones first.
pub fn all_in(folder: &Path) -> Vec<(u32, PathBuf)> {
    let mut out: Vec<_> = names_in(folder).iter().filter_map(|n| Some((number_in(n, "animation-library-", ".json")?, folder.join(n)))).collect();
    out.sort_by_key(|(rig, _)| std::cmp::Reverse(*rig));
    out
}

fn has_library(folder: &Path) -> bool {
    folder.join("animation-library.json").is_file() || !all_in(folder).is_empty()
}

/// Says what is wrong when the library isn't in this folder but in one inside it. The person most likely picked the
/// folder above the right one, and going on would download everything twice.
pub fn wrong_folder(folder: &Path) -> Option<String> {
    if has_library(folder) {
        return None;
    }
    let mut inside: Vec<PathBuf> = fs::read_dir(folder).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    inside.sort();
    let right = inside.into_iter().find(|p| has_library(p))?;
    Some(format!(
        "The folder \"{}\" has no animation library, but the folder \"{}\" inside it has one. Press Choose and pick that folder instead, so that nothing is downloaded twice.",
        folder.display(),
        right.file_name().unwrap_or_default().to_string_lossy()
    ))
}

/// Reads both ways in which the animations were ever written: as a list, and as an object by id.
pub fn parse(written: &str) -> Result<Entries, String> {
    let mut all: Value = serde_json::from_str(written).map_err(|e| e.to_string())?;
    match all["animations"].take() {
        Value::Array(list) => Ok(list.into_iter().filter_map(|e| Some((text(&e, "id")?, e))).collect()),
        Value::Object(o) => Ok(o),
        _ => Err("it has no list of animations".into()),
    }
}

pub fn read(file: &Path) -> Result<Entries, String> {
    parse(&fs::read_to_string(file).map_err(|e| e.to_string())?)
}

/// Reads a library that a run is going to change. One that can't be read is never silently replaced by an empty one: the
/// backup of the last run is used, or the run stops. The second answer is what to tell the person.
pub fn open(file: &Path) -> Result<(Entries, Option<String>), Error> {
    if !file.exists() {
        return Ok((Map::new(), None));
    }
    let wrong = match read(file) {
        Ok(entries) => return Ok((entries, None)),
        Err(e) => e,
    };
    let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let Ok(entries) = read(&backup_of(file)) else {
        return Err(Error::Fatal(format!(
            "{name} in your animations folder could not be read ({wrong}). Nothing was changed. Move that file somewhere else and start again: animations that are already there are still found and skipped."
        )));
    };
    let kept = name.replace(".json", &format!(".damaged-{}.json", now().replace([':', '.'], "-")));
    rename_patiently(file, &file.with_file_name(&kept))?;
    Ok((entries, Some(format!("{name} could not be read ({wrong}). It was kept as {kept}, and the backup from the last run is used instead."))))
}

fn backup_of(file: &Path) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(".bak");
    name.into()
}

/// One backup, made when a run starts. Only of a file that can be read.
pub fn back_up(file: &Path) -> io::Result<()> {
    if file.exists() && read(file).is_ok() {
        fs::copy(file, backup_of(file))?;
    }
    Ok(())
}

/// Antivirus, search and sync programs can hold a file for a moment.
pub fn rename_patiently(from: &Path, to: &Path) -> io::Result<()> {
    let mut round = 0;
    loop {
        round += 1;
        match fs::rename(from, to) {
            Err(e) if round <= 8 && is_busy(&e) => std::thread::sleep(Duration::from_millis(150) * round),
            r => return r,
        }
    }
}

/// On Windows a file in use gives "access denied" (5) or "used by another process" (32, 33).
fn is_busy(e: &io::Error) -> bool {
    cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32 | 33))
}

/// The text of a library file: a summary, then single animations, then packs, each by name.
pub fn to_text(entries: &Entries) -> String {
    let mut all: Vec<(Option<String>, String, &Value)> = entries.values().map(|e| (text(e, "pack"), text(e, "description").unwrap_or_default(), e)).collect();
    all.sort_by(|a, b| order::compare(a.0.as_deref().unwrap_or(""), b.0.as_deref().unwrap_or("")).then_with(|| order::compare(&a.1, &b.1)));
    let count = |key: &str| all.iter().filter(|(_, _, e)| e[key] == true).count();
    let summary = json!({
        "generated_at": now(),
        "total_animations": all.len(),
        "from_packs": all.iter().filter(|(p, _, _)| p.is_some()).count(),
        "fbx_downloaded": count("fbx_downloaded"),
        "gif_downloaded": count("gif_downloaded"),
    });
    let animations: Vec<&Value> = all.iter().map(|(_, _, e)| *e).collect();
    serde_json::to_string_pretty(&json!({ "summary": summary, "animations": animations })).unwrap()
}

/// Written to a file beside it first, so that a crash halfway never breaks the library.
pub fn save_text(written: &str, file: &Path) -> io::Result<()> {
    let mut beside = file.as_os_str().to_owned();
    beside.push(".tmp");
    fs::write(&beside, written)?;
    rename_patiently(Path::new(&beside), file)
}

pub fn save(entries: &Entries, file: &Path) -> io::Result<()> {
    save_text(&to_text(entries), file)
}

/// Adds to an entry, or makes it. What isn't named stays as it was.
pub fn put(entries: &mut Entries, id: &str, what: Value) {
    let e = entries.entry(id).or_insert_with(|| json!({}));
    if let (Some(e), Value::Object(what)) = (e.as_object_mut(), what) {
        e.extend(what);
        e.insert("updated_at".into(), now().into());
    }
}

// ---- Looking at what is there ----

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Fine,
    Missing,
    Empty,
    Damaged,
}

impl State {
    pub fn bad(self) -> bool {
        matches!(self, State::Empty | State::Damaged)
    }

    pub fn word(self) -> &'static str {
        match self {
            State::Fine => "OK",
            State::Missing => "missing",
            State::Empty => "empty",
            State::Damaged => "damaged",
        }
    }
}

/// One animation of the library.
#[derive(Clone, Debug)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub mixamo_name: String,
    pub description: String,
    pub pack: Option<String>,
    /// Its category folder, `Packs/<name>`, or "Not sorted".
    pub group: String,
    pub fbx: Option<String>,
    pub gif: Option<String>,
    pub fbx_state: State,
    pub gif_state: State,
    pub size: u64,
    pub saved: Option<String>,
}

impl Item {
    pub fn has_problem(&self) -> bool {
        self.fbx_state != State::Fine || self.gif_state != State::Fine
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Totals {
    pub categories: usize,
    pub packs: usize,
    pub fbx_missing: usize,
    pub fbx_bad: usize,
    pub gif_missing: usize,
    pub gif_bad: usize,
    pub bytes: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Found {
    /// Every rig that has a library here. Empty when there is none.
    pub rigs: Vec<u32>,
    pub rig: u32,
    pub items: Vec<Item>,
    /// Files in the folders that the library doesn't know.
    pub extras: Vec<String>,
    /// Every file was opened, not only looked for.
    pub checked: bool,
    pub totals: Totals,
}

pub const NOT_SORTED: &str = "Not sorted";

fn group_of(e: &Value, fbx: Option<&str>, rig: u32) -> String {
    if let Some(p) = text(e, "pack") {
        return format!("Packs/{p}");
    }
    match fbx.and_then(|f| f.strip_prefix(&format!("rig_{rig}/Animations/"))) {
        Some(f) => f.rsplit_once('/').map_or(NOT_SORTED, |(folder, _)| folder).to_owned(),
        None => text(e, "category").unwrap_or_else(|| NOT_SORTED.into()),
    }
}

/// How a file is, and its size. `open` also reads the start of it, to make sure that it really is an FBX or a GIF.
pub fn look_at(file: &Path, is_fbx: bool, open: bool) -> (State, u64) {
    let Ok(about) = fs::metadata(file) else { return (State::Missing, 0) };
    let size = about.len();
    if !about.is_file() {
        return (State::Missing, 0);
    }
    if size == 0 {
        return (State::Empty, 0);
    }
    if !open {
        return (State::Fine, size);
    }
    let mut start = vec![];
    let read = fs::File::open(file).and_then(|f| f.take(64).read_to_end(&mut start));
    let good = if is_fbx {
        let as_text = String::from_utf8_lossy(&start).trim_start().trim_start_matches(';').trim_start().to_uppercase();
        // One that was cut off is caught by its size: real ones are never this small.
        (start.starts_with(b"Kaydara FBX Binary") || (start.trim_ascii_start().starts_with(b";") && as_text.starts_with("FBX"))) && size >= 1024
    } else {
        start.starts_with(b"GIF87a") || start.starts_with(b"GIF89a")
    };
    (if read.is_ok() && good { State::Fine } else { State::Damaged }, size)
}

/// Looks at everything in the library of one rig. `open` opens every file and also lists the files it doesn't know.
pub fn look(folder: &Path, rig: Option<u32>, open: bool, stop: &Stop, mut tell: impl FnMut(usize, usize)) -> Result<Found, String> {
    let all = all_in(folder);
    let Some((rig, file)) = all.iter().find(|(r, _)| Some(*r) == rig).or(all.first()).cloned() else { return Ok(Found::default()) };
    let entries = read(&file).map_err(|e| format!("{} could not be read ({e}).", file.file_name().unwrap_or_default().to_string_lossy()))?;
    let mut found = Found { rigs: all.iter().map(|(r, _)| *r).collect(), rig, checked: open, ..Found::default() };
    let mut known = HashSet::new();
    for (i, e) in entries.values().enumerate() {
        if stop.stopped() {
            break;
        }
        if i % 50 == 0 {
            tell(i, entries.len());
        }
        let Some(id) = text(e, "id") else { continue };
        let path = |key: &str| text(e, key).map(|p| slashes(&p));
        let (fbx, gif) = (path("fbx_file"), path("gif_file"));
        known.extend([&fbx, &gif].into_iter().flatten().map(|p| p.to_lowercase()));
        let state = |p: &Option<String>, is_fbx| p.as_ref().map_or((State::Missing, 0), |p| look_at(&at(folder, p), is_fbx, open));
        let ((fbx_state, size), (gif_state, _)) = (state(&fbx, true), state(&gif, false));
        let (mixamo_name, description) = (text(e, "name").unwrap_or_default(), text(e, "description").unwrap_or_default());
        let name = match &fbx {
            Some(f) => without_end(base(f), ".fbx").to_owned(),
            None => [&description, &mixamo_name, &id].into_iter().find(|s| !s.is_empty()).unwrap().clone(),
        };
        let group = group_of(e, fbx.as_deref(), rig);
        found.items.push(Item { id, name, mixamo_name, description, pack: text(e, "pack"), group, fbx, gif, fbx_state, gif_state, size, saved: text(e, "updated_at") });
    }
    if open && !stop.stopped() {
        // Previews are shared by all rigs, so the other libraries know some of them too.
        for (_, other) in all.iter().filter(|(r, _)| *r != rig) {
            known.extend(read(other).unwrap_or_default().values().filter_map(|e| text(e, "gif_file")).map(|p| slashes(&p).to_lowercase()));
        }
        let mut there = vec![];
        for top in [format!("rig_{rig}"), "_GIF".into()] {
            files_below(&folder.join(&top), &top, &mut there);
        }
        found.extras = there.into_iter().filter(|p| !known.contains(&p.to_lowercase())).collect();
        found.extras.sort_by(|a, b| order::compare(a, b));
    }
    found.items.sort_by(|a, b| order::compare(&a.name, &b.name));
    found.totals = count(&found.items);
    tell(entries.len(), entries.len());
    Ok(found)
}

fn count(items: &[Item]) -> Totals {
    let many = |f: &dyn Fn(&Item) -> bool| items.iter().filter(|i| f(i)).count();
    Totals {
        categories: items.iter().filter(|i| i.pack.is_none() && i.group != NOT_SORTED).map(|i| &i.group).collect::<BTreeSet<_>>().len(),
        packs: items.iter().filter_map(|i| i.pack.as_ref()).collect::<BTreeSet<_>>().len(),
        fbx_missing: many(&|i| i.fbx_state == State::Missing),
        fbx_bad: many(&|i| i.fbx_state.bad()),
        gif_missing: many(&|i| i.gif_state == State::Missing),
        gif_bad: many(&|i| i.gif_state.bad()),
        bytes: items.iter().map(|i| i.size).sum(),
    }
}

fn is_ours(name: &str) -> bool {
    let n = name.to_lowercase();
    n.ends_with(".fbx") || n.ends_with(".gif")
}

fn files_below(folder: &Path, so_far: &str, out: &mut Vec<String>) {
    for e in fs::read_dir(folder).into_iter().flatten().flatten() {
        let Ok(name) = e.file_name().into_string() else { continue };
        let path = format!("{so_far}/{name}");
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            files_below(&e.path(), &path, out);
        } else if is_ours(&name) {
            out.push(path);
        }
    }
}

pub struct Moved {
    pub count: usize,
    pub problems: Vec<String>,
    pub to: PathBuf,
}

/// Moves empty and damaged files into `_Damaged files`, so that the next download fetches them again. Nothing is deleted.
pub fn move_aside(folder: &Path, files: &[String]) -> Moved {
    let to = folder.join("_Damaged files").join(now()[..19].replace([':', 'T'], "-"));
    let mut out = Moved { count: 0, problems: vec![], to };
    for f in files.iter().map(|f| slashes(f)) {
        let inside = !f.starts_with('/') && !f.contains(':') && f.split('/').all(|p| !p.is_empty() && p != "." && p != "..");
        if !inside || !is_ours(&f) {
            continue;
        }
        let target = at(&out.to, &f);
        match fs::create_dir_all(target.parent().unwrap()).and_then(|()| rename_patiently(&at(folder, &f), &target)) {
            Ok(()) => out.count += 1,
            Err(e) => out.problems.push(format!("{f}: {e}")),
        }
    }
    out
}
