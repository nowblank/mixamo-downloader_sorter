//! "My library" and the folder tools. The first checks are version 2.2's own.

use mds_core::engine::Progress;
use mds_core::library::{self, NOT_SORTED, State, look, move_aside};
use mds_core::sorter::{Sorted, sort};
use mds_core::stop::Stop;
use mds_testing::{fbx, files_in, gif};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::sync::Arc;
use tempfile::TempDir;

/// A folder with 40 single animations and a pack of 6.
fn folder(sorted: bool) -> (TempDir, Vec<Value>) {
    let dir = tempfile::tempdir().unwrap();
    let mut entries = vec![];
    for i in 0..40 {
        let (name, category) = if i % 2 == 0 { (format!("Run {i}"), "Locomotion/Run") } else { (format!("Hip Hop {i}"), "Dance/Hip Hop") };
        let below = if sorted { format!("{category}/") } else { String::new() };
        let mut e = json!({ "id": format!("id{i}"), "name": name, "description": name, "pack": null, "fbx_file": format!("rig_65/Animations/{below}{name}.fbx"), "gif_file": format!("_GIF/{below}{name}.gif") });
        if sorted {
            e["category"] = category.into();
        }
        entries.push(e);
    }
    for i in 0..6 {
        entries.push(json!({ "id": format!("p_{i}"), "name": format!("move {i}"), "description": format!("move {i}"), "pack": "Test Pack",
            "fbx_file": format!("rig_65/_Packs/Test Pack/move {i}.fbx"), "gif_file": format!("_GIF/_Packs/Test Pack/move {i}.gif") }));
    }
    for e in &entries {
        for (key, bytes) in [("fbx_file", fbx("x")), ("gif_file", gif("x"))] {
            write(dir.path(), e[key].as_str().unwrap(), &bytes);
        }
    }
    fs::write(dir.path().join("animation-library-65.json"), serde_json::to_string_pretty(&json!({ "summary": { "note": 1 }, "animations": entries })).unwrap()).unwrap();
    (dir, entries)
}

fn write(folder: &Path, file: &str, bytes: &[u8]) {
    let f = library::at(folder, file);
    fs::create_dir_all(f.parent().unwrap()).unwrap();
    fs::write(f, bytes).unwrap();
}

fn see(folder: &Path, open: bool) -> library::Found {
    look(folder, None, open, &Stop::new(), |_, _| {}).unwrap()
}

#[test]
fn every_kind_of_bad_file_is_found_and_moved_aside() {
    let (dir, all) = folder(true);
    let f = dir.path();
    let clean = see(f, true);
    assert_eq!((clean.items.len(), clean.totals.packs, clean.totals.categories, clean.extras.len()), (46, 1, 2, 0));
    assert!(clean.items.iter().all(|i| !i.has_problem()));

    let path = |i: usize, key: &str| all[i][key].as_str().unwrap();
    fs::remove_file(library::at(f, path(0, "fbx_file"))).unwrap();
    write(f, path(1, "fbx_file"), b"");
    write(f, path(2, "fbx_file"), "<html>error</html>".repeat(100).as_bytes());
    write(f, path(3, "fbx_file"), &fbx("x")[..300]);
    fs::remove_file(library::at(f, path(4, "gif_file"))).unwrap();
    write(f, path(5, "gif_file"), b"nope");
    write(f, "rig_65/Animations/Locomotion/Run/My own copy.fbx", &fbx("x"));
    write(f, "rig_65/Animations/Locomotion/Run/text.fbx", format!("; FBX 7.4.0 project file\n{}", " ".repeat(2000)).as_bytes());

    let quick = see(f, false).totals;
    assert_eq!((quick.fbx_missing, quick.fbx_bad, quick.gif_missing, quick.gif_bad), (1, 1, 1, 0));
    let found = see(f, true);
    let state = |i: usize| found.items.iter().find(|x| x.id == format!("id{i}")).map(|x| (x.fbx_state, x.gif_state)).unwrap();
    use State::*;
    assert_eq!([0, 1, 2, 3, 4, 5].map(state), [(Missing, Fine), (Empty, Fine), (Damaged, Fine), (Damaged, Fine), (Fine, Missing), (Fine, Damaged)]);
    assert_eq!(found.extras, ["rig_65/Animations/Locomotion/Run/My own copy.fbx", "rig_65/Animations/Locomotion/Run/text.fbx"]);
    assert_eq!(library::look_at(&library::at(f, &found.extras[1]), true, true).0, Fine);

    let mut bad: Vec<String> = found.items.iter().flat_map(|i| [(i.fbx_state, &i.fbx), (i.gif_state, &i.gif)]).filter(|(s, _)| s.bad()).filter_map(|(_, p)| p.clone()).collect();
    bad.extend(["../outside.fbx", "/etc/x.fbx", r"C:\x.fbx", "animation-library-65.json"].map(String::from));
    let moved = move_aside(f, &bad);
    assert_eq!((moved.count, moved.problems.len(), files_in(&moved.to).len()), (4, 0, 4));
    let after = see(f, true).totals;
    assert_eq!((after.fbx_bad, after.gif_bad, after.fbx_missing), (0, 0, 4));
    assert!(f.join("animation-library-65.json").exists());
}

#[test]
fn sorting_and_undoing_it() {
    let (dir, _) = folder(false);
    let (f, tell) = (dir.path(), Arc::new(|_: Progress| {}) as mds_core::engine::Tell);
    write(f, "rig_65/Animations/mine.txt", b"mine");
    let before = files_in(f);
    assert!(see(f, false).items.iter().filter(|i| i.pack.is_none()).all(|i| i.group == NOT_SORTED));

    let out = sort(f, false, &Stop::new(), &tell).unwrap();
    assert_eq!(out, Sorted { moved: 40, ..Sorted::default() });
    let found = see(f, true);
    assert!(found.items.iter().all(|i| !i.has_problem()) && found.extras.is_empty());
    assert_eq!(found.items.iter().find(|i| i.id == "id0").unwrap().group, "Locomotion/Run");
    let kept: Value = serde_json::from_str(&fs::read_to_string(f.join("animation-library-65.json")).unwrap()).unwrap();
    assert_eq!(kept["summary"]["note"], 1);
    assert_eq!(sort(f, false, &Stop::new(), &tell).unwrap(), Sorted { in_place: 40, ..Sorted::default() });

    assert_eq!(sort(f, true, &Stop::new(), &tell).unwrap().moved, 40);
    let after: Vec<String> = files_in(f).into_iter().filter(|n| !n.contains(".backup-")).collect();
    assert_eq!(after, before);
    assert!(!f.join("rig_65/Animations/Dance").exists() && f.join("_GIF/_Packs").exists());
}

#[test]
fn sorting_never_replaces_a_file() {
    let (dir, _) = folder(false);
    let f = dir.path();
    write(f, "rig_65/Animations/Locomotion/Run/Run 0.fbx", b"another one");
    let out = sort(f, false, &Stop::new(), &(Arc::new(|_| {}) as mds_core::engine::Tell)).unwrap();
    assert_eq!((out.moved, out.problems), (39, 1));
    assert_eq!(fs::read(f.join("rig_65/Animations/Locomotion/Run/Run 0.fbx")).unwrap(), b"another one");
    assert!(f.join("rig_65/Animations/Run 0.fbx").exists());
    assert!(fs::read_to_string(out.list.unwrap()).unwrap().contains("Run 0.fbx"));
}

#[test]
fn a_folder_without_a_library() {
    let dir = tempfile::tempdir().unwrap();
    assert!(see(dir.path(), true).rigs.is_empty());
    assert!(sort(dir.path(), false, &Stop::new(), &(Arc::new(|_| {}) as mds_core::engine::Tell)).is_err());
}
