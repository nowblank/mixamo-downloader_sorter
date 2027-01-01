//! Whole runs against a made-up Mixamo: what goes well, and how the app copes with what goes wrong.
//! The first nine are version 2.2's own checks.

use mds_core::engine::{Job, Outcome, Progress, Stats, download_all, fix_gifs, login_works};
use mds_core::library::{self, State};
use mds_core::names::text;
use mds_core::stop::Stop;
use mds_core::web::{Error, Token};
use mds_testing::{CHARACTER, Delays, Mixamo, catalog, files_in, pack, single};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tempfile::TempDir;

struct Test {
    mixamo: Mixamo,
    dir: TempDir,
    told: Arc<Mutex<Vec<Progress>>>,
}

impl Test {
    fn new(items: Vec<Value>) -> Test {
        Test { mixamo: Mixamo::start(items, Delays::quick()), dir: tempfile::tempdir().unwrap(), told: Arc::default() }
    }

    fn folder(&self) -> PathBuf {
        self.dir.path().join("Mixamo")
    }

    fn library(&self) -> PathBuf {
        library::file_for(&self.folder(), 65)
    }

    fn entries(&self) -> mds_core::names::Entries {
        library::read(&self.library()).unwrap()
    }

    fn job(&self) -> Job {
        let told = self.told.clone();
        Job {
            site: self.mixamo.site.clone(),
            token: Token::new("token-A"),
            character: CHARACTER.into(),
            folder: self.folder(),
            rig: 65,
            into_categories: true,
            data_dir: self.dir.path().join("app"),
            stop: Stop::new(),
            renew: None,
            tell: Arc::new(move |p| told.lock().unwrap().push(p)),
        }
    }

    fn run(&self) -> Outcome {
        mds_core::engine::forget_list(&self.dir.path().join("app"));
        download_all(self.job()).unwrap()
    }

    fn logs(&self) -> String {
        self.told.lock().unwrap().iter().filter_map(|p| if let Progress::Log(t) = p { Some(format!("{t}\n")) } else { None }).collect()
    }
}

fn stats(downloaded: usize, had: usize, sorted: usize, failed: usize) -> Stats {
    Stats { downloaded, had, sorted, failed }
}

#[test]
fn everything_lands_in_its_folder_and_a_second_run_asks_nothing() {
    let t = Test::new(catalog(8, 1, 3));
    assert_eq!(t.run(), Outcome { stats: stats(11, 0, 0, 0), problems: vec![] });
    let files = files_in(&t.folder());
    for f in [
        "rig_65/Animations/Weapons/Rifle/Reload/Rifle Reload.fbx",
        "_GIF/Weapons/Rifle/Reload/Rifle Reload.gif",
        "rig_65/Animations/Locomotion/Idle/Idle.fbx",
        "rig_65/_Packs/Test Pack 0/pack 0 move 2.fbx",
        "_GIF/_Packs/Test Pack 0/pack 0 move 2.gif",
        "LIBRARY_README.md",
    ] {
        assert!(files.contains(&f.to_owned()), "{f} is missing in {files:#?}");
    }
    assert_eq!(files.len(), 11 * 2 + 2);
    assert_eq!(t.mixamo.overlaps(), 0, "Mixamo runs one export at a time");
    // Each file really is the one its name says.
    for f in files.iter().filter(|f| f.ends_with(".fbx")) {
        let inside = fs::read(library::at(&t.folder(), f)).unwrap();
        assert_eq!(inside, mds_testing::fbx(f.rsplit('/').next().unwrap().trim_end_matches(".fbx")), "{f}");
    }
    let all = t.entries();
    assert_eq!(all.len(), 11);
    let e = &all["00000000-0000-4000-8000-000000000000"];
    assert_eq!((e["category"].as_str(), e["rig_bones"].as_u64(), e["fbx_downloaded"].as_bool()), (Some("Weapons/Rifle/Reload"), Some(65), Some(true)));
    assert!(all["11111111-0000-4000-8000-000000000000_pack 0 move 1"]["pack"] == "Test Pack 0");

    let (exports, details) = (t.mixamo.count("export"), t.mixamo.count("product"));
    assert_eq!(t.run().stats, stats(0, 11, 0, 0));
    assert_eq!((t.mixamo.count("export"), t.mixamo.count("product"), t.mixamo.count("file")), (exports, details, 11));
    assert!(t.logs().contains("Nothing to download"));
    let log = fs::read_to_string(t.dir.path().join("app/download.log")).unwrap();
    assert!(!log.contains("token-A"), "the login must never be in the log");
}

#[test]
fn a_login_that_runs_out_is_asked_for_once_and_the_run_goes_on() {
    let t = Test::new(catalog(8, 0, 0));
    let asked = Arc::new(AtomicUsize::new(0));
    let (count, mut job) = (asked.clone(), t.job());
    job.renew = Some(Arc::new(move |old| {
        count.fetch_add(1, SeqCst);
        std::thread::sleep(Duration::from_millis(300));
        (old == "token-A").then(|| "token-B".into())
    }));
    let out = std::thread::scope(|s| {
        let run = s.spawn(|| download_all(job).unwrap());
        while t.mixamo.count("file") < 3 {
            std::thread::sleep(Duration::from_millis(5));
        }
        t.mixamo.faults().expired.insert("token-A".into());
        run.join().unwrap()
    });
    assert_eq!((out.stats, asked.load(SeqCst)), (stats(8, 0, 0, 0), 1));
}

#[test]
fn without_a_new_login_the_run_ends_with_a_clear_message() {
    let t = Test::new(catalog(3, 0, 0));
    t.mixamo.faults().expired.insert("token-A".into());
    let Err(Error::Fatal(why)) = download_all(t.job()) else { panic!("it must stop") };
    assert!(why.contains("Log in again"), "{why}");
    assert!(!login_works(&t.mixamo.site, "token-A"));
    assert!(login_works(&t.mixamo.site, "token-B"));
}

#[test]
fn stop_also_ends_the_wait_for_a_login() {
    let t = Test::new(catalog(3, 0, 0));
    t.mixamo.faults().expired.insert("token-A".into());
    let mut job = t.job();
    let (stop, waiting) = (job.stop.clone(), job.stop.clone());
    job.renew = Some(Arc::new(move |_| {
        while waiting.sleep(Duration::from_secs(1)) {}
        None
    }));
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(400));
        stop.stop();
    });
    let start = Instant::now();
    assert_eq!(download_all(job).unwrap(), Outcome::default());
    assert!(start.elapsed() < Duration::from_secs(5));
}

#[test]
fn what_fails_is_tried_once_more_at_the_end() {
    let t = Test::new(catalog(6, 0, 0));
    t.mixamo.faults().bad_files.insert("Jumping".into(), 5);
    assert_eq!(t.run(), Outcome { stats: stats(6, 0, 0, 0), problems: vec![] });
    let told = t.told.lock().unwrap();
    assert_eq!(told.iter().filter(|p| matches!(p, Progress::Failed { again: true, .. })).count(), 1);
}

#[test]
fn what_keeps_failing_is_listed_with_the_reason() {
    let t = Test::new(catalog(3, 0, 0));
    t.mixamo.faults().bad_files.insert("Idle".into(), 1000);
    let out = t.run();
    assert_eq!(out.stats, stats(2, 0, 0, 1));
    assert_eq!(out.problems, ["Idle: Download: Mixamo answered with error 500"]);
    t.mixamo.faults().bad_files.clear();
    assert_eq!(t.run().stats, stats(1, 2, 0, 0));
}

#[test]
fn stop_ends_a_long_wait_at_once() {
    let t = Test::new(catalog(10, 0, 0));
    t.mixamo.faults().slow_down = Some((4, 100));
    let job = t.job();
    let (stop, start) = (job.stop.clone(), Instant::now());
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1500));
        stop.stop();
    });
    let out = download_all(job).unwrap();
    assert!(start.elapsed() < Duration::from_secs(5), "{:?}", start.elapsed());
    assert_eq!(out.stats.failed, 0);
    assert!(t.logs().contains("slow down. Waiting 100 s"), "{}", t.logs());
}

#[test]
fn slowing_down_still_gets_everything() {
    let t = Test::new(catalog(6, 0, 0));
    t.mixamo.faults().slow_down = Some((9, 0));
    assert_eq!(t.run().stats, stats(6, 0, 0, 0));
    assert!(t.mixamo.count("429") > 0);
}

#[test]
fn a_new_animation_never_takes_the_file_of_another() {
    let id = |n: u32| format!("00000000-0000-4000-8000-0000000000{n}");
    let twin = |n: u32| single(&id(n), "Walk Turn", "Turn Left");
    let mut t = Test::new(vec![twin(20), twin(30)]);
    t.run();
    let before = t.entries();
    let path = |n: u32| at(&t.folder(), before[&id(n)]["fbx_file"].as_str().unwrap());
    fn at(folder: &Path, f: &str) -> PathBuf {
        library::at(folder, f)
    }
    let (p20, p30) = (path(20), path(30));
    fs::write(&p20, "twenty").unwrap();
    fs::write(&p30, "thirty").unwrap();
    t.mixamo = Mixamo::start(vec![twin(10), twin(20), twin(30)], Delays::quick());
    assert_eq!(t.run().stats, stats(1, 2, 0, 0));
    let after = t.entries();
    assert_eq!((fs::read_to_string(p20).unwrap(), fs::read_to_string(p30).unwrap()), ("twenty".into(), "thirty".into()));
    for n in [20, 30] {
        assert_eq!(after[&id(n)]["fbx_file"], before[&id(n)]["fbx_file"]);
    }
    assert_eq!(after[&id(10)]["fbx_file"], "rig_65/Animations/Locomotion/Turn/Turn Left (Walk Turn) 3.fbx");
}

#[test]
fn the_folder_above_the_right_one_is_refused() {
    let t = Test::new(catalog(2, 0, 0));
    let real = t.folder().join("Animations");
    fs::create_dir_all(real.join("rig_65/Animations")).unwrap();
    fs::write(real.join("animation-library-65.json"), r#"{"animations":[]}"#).unwrap();
    fs::write(t.folder().join("my character.fbx"), "mine").unwrap();
    let before = files_in(&t.folder());
    let Err(Error::Fatal(why)) = download_all(t.job()) else { panic!("it must refuse") };
    assert!(why.contains("pick that folder"), "{why}");
    assert_eq!(files_in(&t.folder()), before);
    assert!(fix_gifs(t.job()).is_err());
}

#[test]
fn a_damaged_library_is_never_overwritten() {
    let t = Test::new(catalog(4, 0, 0));
    t.run();
    t.run(); // Makes the backup.
    fs::write(t.library(), r#"{ "animations": [ {"id": "broken""#).unwrap();
    assert_eq!(t.run().stats, stats(0, 4, 0, 0));
    assert_eq!(t.entries().len(), 4);
    assert!(files_in(&t.folder()).iter().any(|f| f.contains(".damaged-")));
    fs::write(t.library(), "not json").unwrap();
    fs::remove_file(t.folder().join("animation-library-65.json.bak")).unwrap();
    let Err(Error::Fatal(why)) = download_all(t.job()) else { panic!("it must stop") };
    assert!(why.contains("could not be read"));
    assert_eq!(fs::read_to_string(t.library()).unwrap(), "not json");
}

#[test]
fn names_that_differ_in_capitals_get_two_files() {
    let t = Test::new(vec![pack("11111111-0000-4000-8000-000000000001", "Case Pack", &["Idle", "idle", "Walk"])]);
    assert_eq!(t.run().stats, stats(3, 0, 0, 0));
    let fbx: Vec<String> = files_in(&t.folder()).into_iter().filter(|f| f.ends_with(".fbx")).collect();
    assert_eq!(fbx, ["Idle", "Walk", "idle 2"].map(|n| format!("rig_65/_Packs/Case Pack/{n}.fbx")));
    assert_eq!(t.run().stats, stats(0, 3, 0, 0));
}

#[test]
fn unfinished_pieces_are_removed_and_fetched_again() {
    let t = Test::new(catalog(2, 0, 0));
    t.run();
    let file = library::at(&t.folder(), t.entries().values().next().unwrap()["fbx_file"].as_str().unwrap());
    let piece = file.with_extension("fbx.part");
    fs::rename(&file, &piece).unwrap();
    assert_eq!(t.run().stats, stats(1, 1, 0, 0));
    assert!(!piece.exists() && file.exists());
}

#[test]
fn files_from_an_old_flat_folder_are_sorted_and_not_downloaded_again() {
    let t = Test::new(catalog(8, 1, 2));
    let mut job = t.job();
    job.into_categories = false;
    assert_eq!(download_all(job).unwrap().stats, stats(10, 0, 0, 0));
    assert!(t.folder().join("rig_65/Animations/Jumping.fbx").is_file());
    // One that was moved by hand stays where it was put, as long as the library says so.
    let mut entries = t.entries();
    let idle = entries.values_mut().find(|e| e["name"] == "Idle").unwrap();
    idle["fbx_file"] = r"rig_65\Animations\My own\Idle.fbx".into();
    library::save(&entries, &t.library()).unwrap();
    fs::create_dir(t.folder().join("rig_65/Animations/My own")).unwrap();
    fs::rename(t.folder().join("rig_65/Animations/Idle.fbx"), t.folder().join("rig_65/Animations/My own/Idle.fbx")).unwrap();
    fs::write(t.folder().join("my model.fbx"), "mine").unwrap();
    assert_eq!(t.run().stats, stats(0, 10, 7, 0));
    let files = files_in(&t.folder());
    for f in ["rig_65/Animations/Locomotion/Jump/Jumping.fbx", "_GIF/Locomotion/Jump/Jumping.gif", "rig_65/Animations/My own/Idle.fbx", "_GIF/My own/Idle.gif", "my model.fbx"] {
        assert!(files.contains(&f.to_owned()), "{f} is missing in {files:#?}");
    }
    assert_eq!(t.mixamo.count("file"), 10);
}

#[test]
fn a_folder_of_version_1_0_moves_into_a_rig_folder() {
    let t = Test::new(catalog(2, 0, 0));
    fs::create_dir_all(t.folder().join("Animations")).unwrap();
    fs::write(t.folder().join("Animations/Rifle Reload.fbx"), "old").unwrap();
    let old = json!({ "animations": { "00000000-0000-4000-8000-000000000000": { "id": "00000000-0000-4000-8000-000000000000", "name": "Rifle Reload", "description": "Rifle Reload", "fbx_file": "Animations/Rifle Reload.fbx" } } });
    fs::write(t.folder().join("animation-library.json"), old.to_string()).unwrap();
    let mut job = t.job();
    job.rig = 25;
    assert_eq!(download_all(job).unwrap().stats, stats(1, 1, 1, 0));
    assert_eq!(fs::read_to_string(t.folder().join("rig_25/Animations/Weapons/Rifle/Reload/Rifle Reload.fbx")).unwrap(), "old");
    assert!(!t.folder().join("animation-library.json").exists());
}

#[test]
fn the_wrong_character_is_noticed_early() {
    let t = Test::new(catalog(12, 0, 0));
    t.mixamo.faults().wrong_character = Some(CHARACTER.into());
    let Err(Error::Fatal(why)) = download_all(t.job()) else { panic!("it must stop") };
    assert!(why.contains("doesn't know the character"), "{why}");
    assert!(t.mixamo.count("export") <= 4);
}

#[test]
fn without_a_character_the_main_one_is_used() {
    let t = Test::new(catalog(1, 0, 0));
    let mut job = t.job();
    job.character = " ".into();
    assert_eq!(download_all(job).unwrap().stats, stats(1, 0, 0, 0));
    assert!(t.told.lock().unwrap().contains(&Progress::Character(CHARACTER.into())));
    let mut job = t.job();
    job.character = "nonsense".into();
    assert!(matches!(download_all(job), Err(Error::Fatal(_))));
}

#[test]
fn previews_are_fetched_again_without_any_export() {
    let t = Test::new(catalog(4, 1, 2));
    assert!(matches!(fix_gifs(t.job()), Err(Error::Fatal(_))), "there is no list yet");
    t.run();
    let gif = t.folder().join("_GIF/Locomotion/Idle/Idle.gif");
    fs::remove_file(&gif).unwrap();
    let exports = t.mixamo.count("export");
    let out = fix_gifs(t.job()).unwrap();
    assert_eq!(out.stats, stats(3, 3, 0, 0)); // The missing one and both in the pack.
    assert!(gif.is_file());
    assert_eq!(t.mixamo.count("export"), exports);
    let found = library::look(&t.folder(), None, true, &Stop::new(), |_, _| {}).unwrap();
    assert!(found.items.iter().all(|i| i.fbx_state == State::Fine && i.gif_state == State::Fine), "{:?}", found.totals);
}

#[test]
fn entries_keep_what_the_app_does_not_know() {
    let t = Test::new(catalog(1, 0, 0));
    t.run();
    let mut entries = t.entries();
    entries.values_mut().next().unwrap()["my_note"] = "keep me".into();
    library::save(&entries, &t.library()).unwrap();
    t.run();
    assert_eq!(text(t.entries().values().next().unwrap(), "my_note").as_deref(), Some("keep me"));
}
