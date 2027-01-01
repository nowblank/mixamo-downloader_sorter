//! What happens before a run looks at the animations: the saved list, folders of older versions, and the log.

use super::{Progress, Tell};
use crate::library::{self, file_for};
use crate::names::{Anim, Entries, file_name, pack_names, text};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The list is fetched again after a day.
const LIST_AGE: Duration = Duration::from_secs(24 * 60 * 60);
/// The first version of UnderFusion's app had no rig folders. Its animations have no finger bones.
const OLD_BONES: u32 = 25;

pub struct Log(PathBuf);

impl Log {
    pub fn new(data_dir: &Path) -> Log {
        let _ = fs::create_dir_all(data_dir);
        Log(log_file(data_dir))
    }

    pub fn write(&self, line: &str) {
        // A log that can't be written is no reason to stop a download.
        let _ = fs::File::options().create(true).append(true).open(&self.0).and_then(|mut f| f.write_all(format!("[{}] {line}\n", library::now()).as_bytes()));
    }
}

pub fn log_file(data_dir: &Path) -> PathBuf {
    data_dir.join("download.log")
}

fn list_file(data_dir: &Path) -> PathBuf {
    data_dir.join("animations-cache.json")
}

fn age_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

/// The animation list of the last run, if it's from the last day.
pub fn saved_list(data_dir: &Path) -> Option<Vec<Anim>> {
    let v: Value = serde_json::from_str(&fs::read_to_string(list_file(data_dir)).ok()?).ok()?;
    let age = age_now().checked_sub(v["timestamp"].as_u64()?)?;
    (u128::from(age) < LIST_AGE.as_millis()).then(|| v["anims"].as_array().map(|a| a.iter().filter_map(Anim::read).collect()))?
}

pub fn save_list(data_dir: &Path, all: &[Anim]) {
    let item = |a: &Anim| {
        let motions = a.motions.as_ref().map(|m| m.iter().map(|m| json!({ "name": m.name, "product_id": m.product_id })).collect::<Vec<_>>());
        json!({ "id": a.id, "motion_id": a.motion_id, "type": a.kind, "name": a.name, "description": a.description, "character_type": a.character_type,
            "thumbnail": a.thumbnail, "thumbnail_animated": a.thumbnail_animated, "motions": motions })
    };
    let _ = library::save_text(&json!({ "timestamp": age_now(), "anims": all.iter().map(item).collect::<Vec<_>>() }).to_string(), &list_file(data_dir));
}

/// Makes the next run fetch the list again.
pub fn forget_list(data_dir: &Path) {
    let _ = fs::remove_file(list_file(data_dir));
}

/// Mixamo's pages overlap: some animations come twice and others are left out, differently each time. Repeats are
/// dropped, and single animations the library knows are added back.
pub fn complete(all: Vec<Anim>, library: &Entries) -> (Vec<Anim>, usize, usize) {
    let (before, mut seen) = (all.len(), HashSet::new());
    let mut out: Vec<Anim> = all.into_iter().filter(|a| seen.insert(a.id.clone())).collect();
    let once = out.len();
    out.extend(library.values().filter(|e| text(e, "pack").is_none()).filter_map(Anim::read).filter(|a| !a.is_pack() && seen.insert(a.id.clone())).map(|a| Anim { motions: None, ..a }));
    let added = out.len() - once;
    (out, added, before - once)
}

/// Packs that are really different. Mixamo lists some of them twice.
pub fn different_packs(all: &[Anim]) -> Vec<&Anim> {
    let mut seen = HashSet::new();
    all.iter().filter(|a| a.is_pack() && a.motions.as_ref().is_some_and(|m| !m.is_empty() && seen.insert((&a.name, m.len())))).collect()
}

/// Moves a folder of Mixamo Downloader 1.0, which had no rig folders, into `rig_25`.
pub fn move_old_folder(folder: &Path, log: &Log, tell: &Tell) {
    let old = folder.join("animation-library.json");
    // Only with the old library file and nothing newer beside it. An "Animations" folder alone isn't enough: it may
    // be the folder above the real one.
    let newer = |f: &Path| fs::read_dir(f).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok()).any(|n| library::number_in(&n, "rig_", "").is_some() || n.starts_with("animation-library"));
    let has_rigs = fs::read_dir(folder).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok()).any(|n| library::number_in(&n, "rig_", "").is_some());
    if !old.is_file() || has_rigs || !library::all_in(folder).is_empty() || newer(&folder.join("Animations")) {
        return;
    }
    let rig = format!("rig_{OLD_BONES}");
    let mut moved = false;
    for part in ["Animations", "_Packs"] {
        let (from, to) = (folder.join(part), folder.join(&rig).join(part));
        if from.is_dir() && !to.exists() {
            match fs::create_dir_all(folder.join(&rig)).and_then(|()| library::rename_patiently(&from, &to)) {
                Ok(()) => moved = true,
                Err(e) => log.write(&format!("MOVE ERR {part}: {e}")),
            }
        }
    }
    match library::read(&old) {
        Ok(mut entries) => {
            for e in entries.values_mut() {
                if let Some(f) = text(e, "fbx_file").filter(|f| !f.starts_with("rig_")) {
                    e["fbx_file"] = format!("{rig}/{f}").into();
                }
                if e.get("rig_bones").is_none_or(Value::is_null) {
                    e["rig_bones"] = OLD_BONES.into();
                }
            }
            if library::save(&entries, &file_for(folder, OLD_BONES)).and_then(|()| fs::remove_file(&old)).is_ok() {
                moved = true;
            }
        }
        Err(e) => log.write(&format!("MOVE ERR library: {e}")),
    }
    if moved {
        let message = format!("Moved the animations of an older version into {rig} ({OLD_BONES} bones).");
        log.write(&message);
        tell(Progress::Log(message));
    }
}

/// Which pack a file name belongs to, for names that are in one pack only, and the names of single animations.
pub fn who_has(all: &[Anim]) -> (HashMap<String, String>, HashSet<String>) {
    let singles: HashSet<String> = all.iter().filter(|a| !a.is_pack()).map(|a| file_name(a.title()) + ".fbx").collect();
    let mut claims: HashMap<String, Vec<String>> = HashMap::new();
    for p in different_packs(all) {
        for m in p.motions.iter().flatten() {
            claims.entry(file_name(&m.name) + ".fbx").or_default().push(file_name(&p.name));
        }
    }
    let packs = claims.into_iter().filter(|(f, p)| p.len() == 1 && !singles.contains(f)).map(|(f, mut p)| (f, p.remove(0))).collect();
    (packs, singles)
}

/// Loose files right in the folder that have the name of a Mixamo animation go to their place. Anything else, such as
/// the person's own models, is left alone. Nothing is ever replaced.
pub fn tidy_loose_files(folder: &Path, rig: &Path, packs: &HashMap<String, String>, singles: &HashSet<String>, log: &Log, tell: &Tell) {
    let (mut in_packs, mut alone) = (0, 0);
    for e in fs::read_dir(folder).into_iter().flatten().flatten() {
        let Ok(name) = e.file_name().into_string() else { continue };
        let (to, count) = match packs.get(&name) {
            Some(p) => (rig.join("_Packs").join(p), &mut in_packs),
            None if singles.contains(&name) => (rig.join("Animations"), &mut alone),
            None => continue,
        };
        if to.join(&name).exists() || !e.path().is_file() {
            continue;
        }
        match fs::create_dir_all(&to).and_then(|()| library::rename_patiently(&e.path(), &to.join(&name))) {
            Ok(()) => *count += 1,
            Err(e) => log.write(&format!("MOVE ERR \"{name}\": {e}")),
        }
    }
    if in_packs + alone > 0 {
        let rig = rig.file_name().unwrap_or_default().to_string_lossy();
        let message = format!("Moved loose files into their folders: {alone} into {rig}/Animations, {in_packs} into {rig}/_Packs.");
        log.write(&message);
        tell(Progress::Log(message));
    }
}

/// Pieces of downloads that were cut off by a crash or a power cut.
pub fn remove_pieces(folder: &Path) -> usize {
    let mut removed = 0;
    for e in fs::read_dir(folder).into_iter().flatten().flatten() {
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            removed += remove_pieces(&e.path());
        } else if e.file_name().to_str().is_some_and(|n| n.ends_with(".fbx.part") || n.ends_with(".gif.part")) && fs::remove_file(e.path()).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// The names of a pack's files, without an ending.
pub fn names_in_pack(pack: &Anim) -> Vec<String> {
    pack_names(pack.motions.iter().flatten().map(|m| m.name.as_str()))
}
