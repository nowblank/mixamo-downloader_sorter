//! Sorts a folder that was downloaded without category folders, or puts everything back into one.
//!
//! Packs stay where they are. The library gets the new places, after a backup of it is made. Doing it again is safe:
//! what is already in the right folder is skipped.

use crate::categories::category;
use crate::engine::{Progress, Tell};
use crate::library::{at, number_in, rename_patiently, save_text, wrong_folder};
use crate::names::{Anim, base, slashes, text};
use crate::stop::Stop;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sorted {
    pub moved: usize,
    pub in_place: usize,
    pub missing: usize,
    pub problems: usize,
    /// Where the problems are written down.
    pub list: Option<PathBuf>,
}

enum Move {
    Done,
    AlreadyThere,
    Missing,
    Problem(String),
}

fn move_file(folder: &Path, from: &str, to: &str) -> Move {
    if from == to {
        return Move::AlreadyThere;
    }
    let (a, b) = (at(folder, from), at(folder, to));
    match (a.exists(), b.exists()) {
        (false, true) => Move::AlreadyThere,
        (false, false) => Move::Missing,
        (true, true) => Move::Problem(format!("Not moved, a file with this name is already there: {from} -> {to}")),
        (true, false) => match fs::create_dir_all(b.parent().unwrap()).and_then(|()| rename_patiently(&a, &b)) {
            Ok(()) => Move::Done,
            Err(e) => Move::Problem(format!("Failed: {from} -> {to} ({e})")),
        },
    }
}

/// `undo` puts all single animations back into one folder.
pub fn sort(folder: &Path, undo: bool, stop: &Stop, tell: &Tell) -> Result<Sorted, String> {
    if !folder.is_dir() {
        return Err(format!("The folder {} doesn't exist.", folder.display()));
    }
    let libraries = crate::library::all_in(folder);
    if libraries.is_empty() {
        return Err(wrong_folder(folder).unwrap_or_else(|| "This folder has no animation library. Pick the folder you download into, the one with rig_65 and _GIF in it.".into()));
    }
    let (mut out, mut problems) = (Sorted::default(), vec![]);
    for (_, file) in &libraries {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        let bad = |e: String| format!("{name} could not be read ({e}). Nothing in it was moved.");
        let mut all: Value = serde_json::from_str(&fs::read_to_string(file).map_err(|e| bad(e.to_string()))?).map_err(|e| bad(e.to_string()))?;
        let entries: Vec<&mut Value> = match &mut all["animations"] {
            Value::Array(a) => a.iter_mut().collect(),
            Value::Object(o) => o.values_mut().collect(),
            _ => vec![],
        };
        let (total, mut changed) = (entries.len(), false);
        for (i, e) in entries.into_iter().enumerate() {
            if stop.stopped() {
                break; // What was moved so far is still written down below.
            }
            if i % 50 == 0 {
                tell(Progress::Sorting { library: name.clone(), done: i, total });
            }
            let (None, Some(written)) = (text(e, "pack"), text(e, "fbx_file")) else { continue };
            let fbx = slashes(&written);
            let Some((rig, rest)) = fbx.split_once("/Animations/").filter(|(r, _)| number_in(r, "rig_", "").is_some()) else { continue };
            let category = if undo { None } else { Anim::read(e).map(|a| category(&a)) };
            let below = category.as_ref().map_or(String::new(), |c| format!("{c}/"));
            let new = format!("{rig}/Animations/{below}{}", base(rest));
            let there = match move_file(folder, &fbx, &new) {
                Move::Done => {
                    out.moved += 1;
                    true
                }
                Move::AlreadyThere => {
                    out.in_place += 1;
                    true
                }
                Move::Missing => {
                    out.missing += 1;
                    false
                }
                Move::Problem(p) => {
                    out.problems += 1;
                    problems.push(p);
                    false
                }
            };
            if !there {
                continue;
            }
            if let Some(gif) = text(e, "gif_file").map(|g| slashes(&g)) {
                let to = format!("_GIF/{below}{}", base(&gif));
                if gif != to {
                    if let Move::Problem(p) = move_file(folder, &gif, &to) {
                        problems.push(p);
                    }
                    if at(folder, &to).exists() {
                        e["gif_file"] = to.into();
                        changed = true;
                    }
                }
            }
            if written != new {
                e["fbx_file"] = new.into();
                changed = true;
            }
            let e = e.as_object_mut().unwrap();
            match category {
                None => changed |= e.shift_remove("category").is_some(),
                Some(c) if e.get("category").and_then(Value::as_str) != Some(&c) => {
                    e.insert("category".into(), c.into());
                    changed = true;
                }
                Some(_) => {}
            }
        }
        if changed {
            let backup = name.replace(".json", &format!(".backup-{}.json", chrono::Local::now().format("%Y%m%d-%H%M%S")));
            let save = fs::copy(file, file.with_file_name(&backup)).and_then(|_| save_text(&serde_json::to_string_pretty(&all).unwrap(), file));
            save.map_err(|e| format!("The files were moved, but {name} could not be written ({e}). Press the same button again to finish."))?;
            tell(Progress::Log(format!("Updated {name}. The backup is {backup}.")));
        }
    }
    for e in fs::read_dir(folder).into_iter().flatten().flatten() {
        if e.file_name().to_str().is_some_and(|n| number_in(n, "rig_", "").is_some()) {
            remove_empty(&e.path().join("Animations"));
        }
    }
    remove_empty(&folder.join("_GIF"));

    let list = folder.join(if undo { "undo-sort-errors.txt" } else { "sort-errors.txt" });
    if problems.is_empty() {
        let _ = fs::remove_file(&list);
    } else if fs::write(&list, problems.join("\r\n") + "\r\n").is_ok() {
        out.list = Some(list);
    }
    Ok(out)
}

/// Removes folders with nothing in them, but never the packs.
fn remove_empty(folder: &Path) {
    for e in fs::read_dir(folder).into_iter().flatten().flatten() {
        if e.file_type().is_ok_and(|t| t.is_dir()) && e.file_name() != "_Packs" {
            remove_empty(&e.path());
            let _ = fs::remove_dir(e.path()); // Only works on an empty one.
        }
    }
}
