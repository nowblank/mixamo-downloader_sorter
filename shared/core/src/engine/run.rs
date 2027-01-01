//! "Download all animations".

use super::export::{Exporter, list, product};
use super::pool::Pool;
use super::start::{self, Log};
use super::{Job, Outcome, Progress, Stats, readme};
use crate::categories::category;
use crate::library::{self, at, file_for, rename_patiently};
use crate::names::{Anim, Entries, base, file_name, pack_names, single_names, slashes, text};
use crate::web::{Error, USUAL_TRIES, Web};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

const DOWNLOADS_AT_ONCE: usize = 4;
const DETAILS_AHEAD: usize = 2;
const SAVE_EVERY: Duration = Duration::from_secs(5);
/// The run stops when this many fail one after another.
const MOST_IN_A_ROW: usize = 25;

/// What changes during a run. The background downloads share it.
pub(super) struct Shared {
    pub entries: Entries,
    pub stats: Stats,
    /// What failed and hasn't worked since: its id and what to tell about it.
    failed: Vec<(String, String)>,
    again: Vec<(Anim, usize)>,
    second_round: bool,
    good: usize,
    bad_in_a_row: usize,
    wrong_character: usize,
    changed: bool,
    last_save: Instant,
    warned: bool,
}

/// Everything a run works with.
pub(super) struct Run {
    pub job: Job,
    pub web: Web,
    pub log: Log,
    pub library: PathBuf,
    pub character: String,
    pub shared: Mutex<Shared>,
    pub places: Places,
    total: usize,
    previews: HashMap<String, String>,
    loose: HashMap<String, String>,
    /// Set when the run is over. A download that comes in later is thrown away.
    left: AtomicBool,
}

// ---- Where a single animation lives ----

/// Finds the files of single animations.
pub(super) struct Places {
    pub folder: PathBuf,
    pub rig: u32,
    pub into_categories: bool,
    pub names: HashMap<String, String>,
    /// Each path in the library, in small letters, and the id it belongs to.
    pub owners: HashMap<String, String>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Place {
    pub name: String,
    pub category: String,
    pub fbx: String,
    pub gif: String,
    pub has_fbx: bool,
    pub has_gif: bool,
    pub moved_fbx: bool,
    pub moved_gif: bool,
}

pub(super) fn owners(entries: &Entries) -> HashMap<String, String> {
    let files = |e: &Value| [text(e, "fbx_file"), text(e, "gif_file")].into_iter().flatten().collect::<Vec<_>>();
    entries.values().filter_map(|e| Some((text(e, "id")?, files(e)))).flat_map(|(id, f)| f.into_iter().map(move |f| (slashes(&f).to_lowercase(), id.clone()))).collect()
}

impl Places {
    fn exists(&self, path: &str, id: &str) -> bool {
        // A file that belongs to another animation is never taken for this one's.
        self.owners.get(&path.to_lowercase()).is_none_or(|o| o == id) && at(&self.folder, path).is_file()
    }

    /// Moves a file that lies in the one big folder into its category. Never replaces anything.
    fn move_in(&self, from: &str, to: &str, log: &Log) -> bool {
        let target = at(&self.folder, to);
        if target.exists() {
            return false;
        }
        let done = fs::create_dir_all(target.parent().unwrap()).and_then(|()| rename_patiently(&at(&self.folder, from), &target));
        if let Err(e) = &done {
            log.write(&format!("MOVE ERR \"{from}\" -> \"{to}\": {e}"));
        }
        done.is_ok()
    }

    /// Looks where the library says it is, then in the category folder, then in the one big folder of older versions.
    pub fn find(&self, a: &Anim, entry: Option<&Value>, log: &Log) -> Place {
        let name = self.names.get(&a.id).cloned().unwrap_or_else(|| file_name(a.title()));
        let (fbx_name, gif_name) = (format!("{name}.fbx"), format!("{name}.gif"));
        let top = format!("rig_{}/Animations", self.rig);
        let category = if self.into_categories { category(a) } else { String::new() };
        let below = |c: &str| if c.is_empty() { String::new() } else { format!("{c}/") };
        let (target, flat) = (format!("{top}/{}{fbx_name}", below(&category)), format!("{top}/{fbx_name}"));
        let in_library = |key: &str| entry.and_then(|e| text(e, key)).map(|p| slashes(&p));
        let known = in_library("fbx_file").filter(|f| {
            entry.is_some_and(|e| text(e, "pack").is_none()) && f.starts_with(&format!("{top}/")) && base(f) == fbx_name && *f != flat && self.exists(f, &a.id)
        });

        let mut p = Place { name, category, fbx: target.clone(), gif: String::new(), has_fbx: false, has_gif: false, moved_fbx: false, moved_gif: false };
        if let Some(f) = known {
            (p.fbx, p.has_fbx) = (f, true); // Kept where it is: sorted earlier, or moved by hand.
        } else if self.exists(&target, &a.id) {
            p.has_fbx = true;
        } else if self.exists(&flat, &a.id) {
            p.has_fbx = true;
            if target != flat && self.move_in(&flat, &target, log) {
                p.moved_fbx = true;
            } else {
                p.fbx = flat;
            }
        }
        if p.fbx != target {
            p.category = p.fbx[top.len() + 1..].rsplit_once('/').map_or("", |(c, _)| c).to_owned();
        }
        // The preview goes along with the animation.
        let flat = format!("_GIF/{gif_name}");
        p.gif = format!("_GIF/{}{gif_name}", below(&p.category));
        if let Some(g) = in_library("gif_file").filter(|g| base(g) == gif_name && *g != flat && self.exists(g, &a.id)) {
            (p.gif, p.has_gif) = (g, true);
        } else if self.exists(&p.gif, &a.id) {
            p.has_gif = true;
        } else if p.gif != flat && self.exists(&flat, &a.id) {
            p.has_gif = true;
            if self.move_in(&flat, &p.gif, log) {
                p.moved_gif = true;
            } else {
                p.gif = flat;
            }
        }
        p
    }
}

// ---- Files ----

/// Writes beside the place first and then renames, so a file is there completely or not at all.
pub(super) fn write_whole(file: &Path, bytes: &[u8]) -> io::Result<()> {
    fs::create_dir_all(file.parent().unwrap())?;
    let mut piece = file.as_os_str().to_owned();
    piece.push(".part");
    let piece = PathBuf::from(piece);
    fs::write(&piece, bytes).and_then(|()| rename_patiently(&piece, file)).inspect_err(|_| drop(fs::remove_file(&piece)))
}

impl Run {
    pub fn shared(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap()
    }

    fn tell(&self, p: Progress) {
        (self.job.tell)(p);
    }

    fn stopped(&self) -> bool {
        self.job.stop.stopped()
    }

    fn fetch(&self, url: &str, to: &str) -> Result<usize, Error> {
        let bytes = self.web.file("Download", url, USUAL_TRIES)?;
        if self.left.load(Ordering::SeqCst) {
            return Err(Error::Stopped);
        }
        write_whole(&at(&self.job.folder, to), &bytes)?;
        Ok(bytes.len())
    }

    /// Downloads a preview. Without one, the animation still counts as downloaded.
    fn fetch_gif(&self, url: Option<&str>, to: &str) -> bool {
        let Some(url) = url else { return false };
        let got = self.web.file("Preview", url, 2);
        !self.left.load(Ordering::SeqCst) && got.is_ok_and(|bytes| write_whole(&at(&self.job.folder, to), &bytes).is_ok())
    }

    // ---- The library file ----

    fn put(&self, id: &str, what: Value) {
        let mut s = self.shared();
        library::put(&mut s.entries, id, what);
        s.changed = true;
        let written = (s.last_save.elapsed() >= SAVE_EVERY).then(|| {
            s.last_save = Instant::now();
            s.changed = false;
            library::to_text(&s.entries)
        });
        drop(s);
        if let Some(w) = written {
            self.save(&w);
        }
    }

    fn save(&self, written: &str) {
        // One at a time, and never while the run is already over.
        static SAVING: Mutex<()> = Mutex::new(());
        let _one = SAVING.lock().unwrap();
        if self.left.load(Ordering::SeqCst) {
            return;
        }
        let done = library::save_text(written, &self.library);
        let mut s = self.shared();
        let first = done.is_err() && !std::mem::replace(&mut s.warned, done.is_err());
        s.changed |= done.is_err();
        drop(s);
        if let Err(e) = done {
            self.log.write(&format!("LIBRARY SAVE ERR: {e}"));
            if first {
                self.tell(Progress::Log("The library file could not be saved just now, maybe because another program is using it. The app keeps trying.".into()));
            }
        }
    }

    // ---- What worked and what didn't ----

    fn worked(&self, id: &str) {
        let mut s = self.shared();
        s.failed.retain(|(f, _)| f != id);
        s.stats.failed = s.failed.len();
    }

    /// Notes a failure. An error when the whole run has to stop.
    fn failed(&self, id: &str, name: &str, e: Error, (anim, index): (&Anim, usize)) -> Result<(), Error> {
        if e == Error::Stopped || self.stopped() {
            return Ok(()); // Stopping is no failure.
        }
        if matches!(e, Error::Fatal(_)) {
            return Err(e);
        }
        let mut s = self.shared();
        let line = format!("{name}: {e}");
        match s.failed.iter_mut().find(|(f, _)| f == id) {
            Some(f) => f.1 = line,
            None => s.failed.push((id.to_owned(), line)),
        }
        s.stats.failed = s.failed.len();
        if !s.again.iter().any(|(a, _)| a.id == anim.id) {
            s.again.push((anim.clone(), index));
        }
        s.bad_in_a_row += 1;
        s.wrong_character += usize::from(e == Error::Status { what: "Export", code: 404 });
        let (again, in_a_row) = (!s.second_round, s.bad_in_a_row);
        let wrong_character = s.good == 0 && s.wrong_character >= 3;
        drop(s);
        self.log.write(&format!("ERR [{index}/{}] \"{name}\": {e}", self.total));
        self.tell(Progress::Failed { name: name.to_owned(), why: e.to_string(), again });
        if wrong_character {
            return Err(Error::Fatal(format!(
                "Mixamo doesn't know the character {} in your account. Click any animation in the Mixamo window, so that the app sees your character, or empty the character ID to use your main one. Then try again.",
                self.character
            )));
        }
        if in_a_row >= MOST_IN_A_ROW {
            return Err(Error::Fatal(format!("{in_a_row} downloads failed one after another (the last one: {e}). Mixamo may be down or limiting downloads. Try again later. What is finished is kept.")));
        }
        Ok(())
    }

    fn saved(&self, index: usize, path: &str, name: &str, bytes: usize, gif: bool) {
        let mut s = self.shared();
        s.stats.downloaded += 1;
        s.good += 1;
        s.bad_in_a_row = 0;
        drop(s);
        self.log.write(&format!("OK [{index}/{}] {:.2}MB \"{path}\" gif:{gif}", self.total, bytes as f64 / 1_048_576.0));
        self.tell(Progress::Saved { name: name.to_owned(), bytes });
    }
}

pub(super) fn single_entry(a: &Anim, p: &Place, has_gif: bool) -> Value {
    let mut e = json!({
        "id": a.id, "motion_id": a.motion_id, "source": "mixamo", "type": a.kind, "name": a.name, "description": a.title(),
        "character_type": a.character_type, "pack": null, "pack_description": null,
        "category": (!p.category.is_empty()).then_some(&p.category), "fbx_file": p.fbx, "gif_file": p.gif,
        "thumbnail": a.thumbnail, "thumbnail_animated": a.thumbnail_animated, "fbx_downloaded": true, "gif_downloaded": has_gif,
    });
    // What Mixamo didn't tell this time doesn't wipe out what the library already knows.
    e.as_object_mut().unwrap().retain(|k, v| !v.is_null() || !matches!(k.as_str(), "motion_id" | "character_type" | "thumbnail"));
    e
}

/// What is in a pack has the same product id as the single animation, so it gets an id of its own in the library.
pub(super) fn id_in_pack(pack: &str, name: &str) -> String {
    format!("{pack}_{name}")
}

// ---- The run ----

/// Details that are fetched ahead, on their way or already there.
#[derive(Default)]
struct Ahead(HashMap<String, Receiver<Result<Value, Error>>>);

impl Ahead {
    fn fetch(&mut self, run: &Arc<Run>, id: &str) {
        if !self.0.contains_key(id) {
            let ((send, wait), run, own) = (channel(), run.clone(), id.to_owned());
            std::thread::spawn(move || send.send(product(&run.web, &own, &run.character)));
            self.0.insert(id.to_owned(), wait);
        }
    }

    fn take(&mut self, run: &Arc<Run>, id: &str) -> Result<Value, Error> {
        self.fetch(run, id);
        self.0.remove(id).unwrap().recv().unwrap_or(Err(Error::Stopped))
    }
}

struct Worker {
    run: Arc<Run>,
    pool: Pool,
    exporter: Exporter,
    ahead: Ahead,
}

impl Worker {
    fn single(&mut self, a: &Anim, index: usize, known: Option<Value>) -> Result<(), Error> {
        let run = self.run.clone();
        let place = {
            let entry = run.shared().entries.get(&a.id).cloned();
            run.places.find(a, entry.as_ref(), &run.log)
        };
        if place.has_fbx {
            run.worked(&a.id);
            run.shared().stats.had += 1;
            run.put(&a.id, single_entry(a, &place, place.has_gif));
            return Ok(());
        }
        run.tell(Progress::Exporting(a.title().to_owned()));
        let hash = match known {
            Some(h) => h,
            None => self.ahead.take(&run, &a.id)?["details"]["gms_hash"].take(),
        };
        let url = self.exporter.export(&run.web, &hash, a.title())?;
        let a = a.clone();
        self.pool.add(move || {
            let bytes = match run.fetch(&url, &place.fbx) {
                Ok(b) => b,
                Err(e) => return run.failed(&a.id, a.title(), e, (&a, index)),
            };
            let gif = place.has_gif || run.fetch_gif(a.thumbnail_animated.as_deref(), &place.gif);
            let mut entry = single_entry(&a, &place, gif);
            entry["rig_bones"] = run.job.rig.into();
            entry["character_id"] = run.character.as_str().into();
            run.put(&a.id, entry);
            run.worked(&a.id);
            run.saved(index, &place.fbx, place.fbx.splitn(3, '/').last().unwrap(), bytes, gif);
            Ok(())
        });
        Ok(())
    }

    fn pack(&mut self, a: &Anim, index: usize) -> Result<(), Error> {
        let run = self.run.clone();
        let about = product(&run.web, &a.id, &run.character)?;
        let details = &about["details"];
        let Some(motions) = details["motions"].as_array().filter(|m| !m.is_empty()) else {
            if details["gms_hash"].is_object() {
                // Not really a pack.
                return self.single(&Anim { kind: "Motion".into(), ..a.clone() }, index, Some(details["gms_hash"].clone()));
            }
            return Err(Error::Other("Mixamo lists nothing in this pack".into()));
        };
        let full_name = text(&about, "name").unwrap_or_else(|| a.title().to_owned());
        let label = file_name(&full_name);
        let fbx_folder = format!("rig_{}/_Packs/{label}", run.job.rig);
        run.log.write(&format!("PACK [{index}/{}] \"{label}\": {} animations", run.total, motions.len()));
        run.tell(Progress::Log(format!("Pack \"{label}\": {} animations", motions.len())));
        let picture = text(&about, "thumbnail").or(a.thumbnail.clone());
        let preview = text(&about, "thumbnail_animated").or(a.thumbnail_animated.clone());
        let products: HashMap<&str, &str> = a.motions.iter().flatten().filter_map(|m| Some((m.name.as_str(), m.product_id.as_deref()?))).collect();
        let names = pack_names(motions.iter().map(|m| m["name"].as_str().unwrap_or("")));

        for (m, file) in motions.iter().zip(&names) {
            if run.stopped() {
                return Ok(());
            }
            self.pool.check()?;
            let title = m["name"].as_str().unwrap_or("");
            let (fbx, gif) = (format!("{fbx_folder}/{file}.fbx"), format!("_GIF/_Packs/{label}/{file}.gif"));
            let id = id_in_pack(&a.id, file);
            let product_id = text(m, "product_id");
            if let Some(p) = &product_id {
                // Older versions wrote what is in a pack over the entry of the single animation.
                let mut s = run.shared();
                if s.entries.get(p).is_some_and(|e| text(e, "pack").as_ref() == Some(&full_name)) {
                    s.entries.shift_remove(p);
                }
            }
            let entry = json!({
                "id": id, "product_id": product_id, "motion_id": m["motion_id"], "source": "mixamo", "type": "Motion", "name": title, "description": title,
                "character_type": a.character_type.as_deref().unwrap_or("human"), "pack": full_name,
                "pack_description": Some(&a.description).filter(|d| !d.is_empty()), "fbx_file": fbx, "gif_file": gif,
                "thumbnail": picture, "thumbnail_animated": preview,
            });
            let own = products.get(title).map(|p| (*p).to_owned()).or(product_id);
            let gif_from = {
                let (run, preview) = (run.clone(), preview.clone());
                move || {
                    let known = own.as_ref().and_then(|p| run.previews.get(p).cloned());
                    let asked = || product(&run.web, own.as_ref()?, &run.character).ok().and_then(|p| text(&p, "thumbnail_animated").or(text(&p, "thumbnail")));
                    known.or_else(asked).or(preview)
                }
            };

            // A loose file in the rig folder that can only belong to this pack.
            let loose = at(&run.job.folder, &format!("rig_{}/{file}.fbx", run.job.rig));
            let place = at(&run.job.folder, &fbx);
            if !place.exists() && loose.is_file() && run.loose.get(&format!("{file}.fbx")) == Some(&label) {
                let _ = fs::create_dir_all(place.parent().unwrap()).and_then(|()| rename_patiently(&loose, &place));
            }

            if place.is_file() {
                run.worked(&id);
                run.shared().stats.had += 1;
                let has_gif = at(&run.job.folder, &gif).is_file();
                let mut entry = entry;
                entry["fbx_downloaded"] = true.into();
                entry["gif_downloaded"] = has_gif.into();
                if run.shared().entries.get(&id).is_none_or(|e| e["rig_bones"].is_null()) {
                    entry["rig_bones"] = run.job.rig.into();
                    entry["character_id"] = run.character.as_str().into();
                }
                run.put(&id, entry);
                if !has_gif {
                    let run = run.clone();
                    self.pool.add(move || {
                        if run.fetch_gif(gif_from().as_deref(), &gif) {
                            run.put(&id, json!({ "gif_downloaded": true }));
                        }
                        Ok(())
                    });
                }
                continue;
            }

            let shown = format!("{label}/{title}");
            run.tell(Progress::Exporting(format!("{title} ({label})")));
            let url = match self.exporter.export(&run.web, &m["gms_hash"], title) {
                Ok(u) => u,
                Err(e @ (Error::Fatal(_) | Error::Stopped)) => return Err(e),
                Err(e) => {
                    run.failed(&id, &shown, e, (a, index))?;
                    continue;
                }
            };
            let (run, a, done) = (run.clone(), a.clone(), format!("{label}/{file}.fbx"));
            self.pool.add(move || {
                let bytes = match run.fetch(&url, &fbx) {
                    Ok(b) => b,
                    Err(e) => return run.failed(&id, &shown, e, (&a, index)),
                };
                let has_gif = run.fetch_gif(gif_from().as_deref(), &gif);
                let mut entry = entry;
                entry["fbx_downloaded"] = true.into();
                entry["gif_downloaded"] = has_gif.into();
                entry["rig_bones"] = run.job.rig.into();
                entry["character_id"] = run.character.as_str().into();
                run.put(&id, entry);
                run.worked(&id);
                run.saved(index, &fbx, &done, bytes, has_gif);
                Ok(())
            });
        }
        run.worked(&a.id);
        Ok(())
    }

    /// Goes through a queue. Ends early when Stop was pressed.
    fn queue(&mut self, all: &[(Anim, usize)]) -> Result<(), Error> {
        let run = self.run.clone();
        for (i, (a, index)) in all.iter().enumerate() {
            if run.stopped() {
                break;
            }
            self.pool.check()?;
            for (next, _) in all[i + 1..].iter().filter(|(a, _)| !a.is_pack()).take(DETAILS_AHEAD) {
                self.ahead.fetch(&run, &next.id);
            }
            let done = if a.is_pack() { self.pack(a, *index) } else { self.single(a, *index, None) };
            if let Err(e) = done {
                run.failed(&a.id, a.title(), e, (a, *index))?;
                let _ = run.web.sleep(Duration::from_secs(1));
            }
            let stats = run.shared().stats;
            run.tell(Progress::Stats { stats, done: i + 1, total: all.len() });
        }
        Ok(())
    }

    fn all(&mut self, queue: &[(Anim, usize)]) -> Result<(), Error> {
        self.queue(queue)?;
        self.pool.finish();
        self.pool.check()?;
        let again = {
            let mut s = self.run.shared();
            s.second_round = true;
            std::mem::take(&mut s.again)
        };
        if !again.is_empty() && !self.run.stopped() {
            self.run.tell(Progress::Again(again.len()));
            self.queue(&again)?;
            self.pool.finish();
            self.pool.check()?;
        }
        Ok(())
    }
}

/// Nothing in this pack is missing, so Mixamo needn't be asked about it.
fn pack_is_there(run: &Run, a: &Anim) -> bool {
    let s = run.shared();
    let label = file_name(&a.name);
    let names = start::names_in_pack(a);
    !names.is_empty()
        && names.iter().all(|n| {
            s.entries.get(&id_in_pack(&a.id, n)).is_some_and(|e| e["fbx_downloaded"] == true)
                && at(&run.job.folder, &format!("rig_{}/_Packs/{label}/{n}.fbx", run.job.rig)).is_file()
                && at(&run.job.folder, &format!("_GIF/_Packs/{label}/{n}.gif")).is_file()
        })
}

pub(super) fn open_web(job: &Job) -> Web {
    let tell = job.tell.clone();
    Web::new(&job.site, job.token.clone(), job.stop.clone(), job.renew.clone(), move |wait| {
        tell(Progress::Log(format!("Mixamo asked to slow down. Waiting {} s, then going on more slowly.", wait.as_secs_f32().ceil())));
    })
}

/// Downloads everything that isn't there yet.
pub fn download_all(job: Job) -> Result<Outcome, Error> {
    if let Some(wrong) = library::wrong_folder(&job.folder) {
        return Err(Error::Fatal(wrong));
    }
    let (tell, log, web) = (job.tell.clone(), Log::new(&job.data_dir), open_web(&job));
    let found = |id: &str| {
        tell(Progress::Character(id.to_owned()));
        tell(Progress::Log(format!("Using the main character of your Mixamo account: {id}")));
    };
    let exporter = match Exporter::new(&web, &job.character, found) {
        Err(Error::Stopped) => return Ok(Outcome::default()),
        e => e?,
    };
    log.write(&format!("RUN START version=3 character={} rig={} sort={} out=\"{}\"", exporter.character, job.rig, job.into_categories, job.folder.display()));

    let listed = match start::saved_list(&job.data_dir) {
        Some(l) => {
            tell(Progress::Log(format!("Using the animation list from the last day ({} items). Refresh list fetches a new one.", l.len())));
            l
        }
        None => match list(&web, |page, pages, count| tell(Progress::List { page, pages, count })) {
            // A list that isn't complete is never kept: it would hide animations for a day.
            Err(Error::Stopped) => return Ok(Outcome::default()),
            l => {
                let l = l?;
                start::save_list(&job.data_dir, &l);
                l
            }
        },
    };

    let rig_folder = job.folder.join(format!("rig_{}", job.rig));
    start::move_old_folder(&job.folder, &log, &tell);
    for f in [rig_folder.join("Animations"), job.folder.join("_GIF")] {
        fs::create_dir_all(&f).map_err(|e| Error::Fatal(format!("The folder {} could not be made ({e}). Choose another animations folder.", f.display())))?;
    }
    let pieces = start::remove_pieces(&rig_folder) + start::remove_pieces(&job.folder.join("_GIF"));
    if pieces > 0 {
        tell(Progress::Log(format!("Removed {pieces} unfinished pieces of an earlier download.")));
    }
    let (loose, singles) = start::who_has(&listed);
    start::tidy_loose_files(&job.folder, &rig_folder, &loose, &singles, &log, &tell);

    let file = file_for(&job.folder, job.rig);
    let (entries, warning) = library::open(&file)?;
    if let Some(w) = warning {
        log.write(&format!("LIBRARY: {w}"));
        tell(Progress::Log(w));
    }
    if let Err(e) = library::back_up(&file) {
        log.write(&format!("LIBRARY BACKUP ERR: {e}"));
    }
    let (all, added, repeats) = start::complete(listed, &entries);
    tell(Progress::Log(format!("Animation list: {} items ({repeats} repeats left out, {added} added from your library).", all.len())));

    let run = Arc::new(Run {
        character: exporter.character.clone(),
        library: file,
        places: Places { folder: job.folder.clone(), rig: job.rig, into_categories: job.into_categories, names: single_names(&all, &entries), owners: owners(&entries) },
        total: all.len(),
        previews: all.iter().filter(|a| !a.is_pack()).filter_map(|a| Some((a.id.clone(), a.thumbnail_animated.clone()?))).collect(),
        loose,
        left: AtomicBool::new(false),
        shared: Mutex::new(Shared {
            entries,
            stats: Stats::default(),
            failed: vec![],
            again: vec![],
            second_round: false,
            good: 0,
            bad_in_a_row: 0,
            wrong_character: 0,
            changed: false,
            last_save: Instant::now(),
            warned: false,
        }),
        job,
        web,
        log,
    });
    let mut worker = Worker { run: run.clone(), pool: Pool::new(DOWNLOADS_AT_ONCE, run.job.stop.clone()), exporter, ahead: Ahead::default() };
    let queue = look_around(&run, &worker.pool, &all);
    let end = worker.all(&queue);

    // What is done is always written down, also when the run ends with an error.
    worker.pool.finish();
    let written = library::to_text(&run.shared().entries);
    run.save(&written);
    run.left.store(true, Ordering::SeqCst);
    readme::write(&run.job.folder, &all);
    let s = run.shared();
    run.log.write(&format!("RUN END downloaded={} sorted={} exists={} failed={}", s.stats.downloaded, s.stats.sorted, s.stats.had, s.stats.failed));
    s.failed.iter().for_each(|(_, line)| run.log.write(&format!("STILL FAILED: {line}")));
    tell(Progress::Stats { stats: s.stats, done: 0, total: 0 });
    match end {
        Err(Error::Stopped) | Ok(()) => Ok(Outcome { stats: s.stats, problems: s.failed.iter().map(|(_, line)| line.clone()).collect() }),
        Err(e) => {
            run.log.write(&format!("FATAL: {e}"));
            Err(e)
        }
    }
}

/// Finds what is already on the disk, without asking Mixamo. Gives back what is left to download.
fn look_around(run: &Arc<Run>, pool: &Pool, all: &[Anim]) -> Vec<(Anim, usize)> {
    let mut queue = vec![];
    for (i, a) in all.iter().enumerate() {
        if run.stopped() {
            break;
        }
        if i % 50 == 0 {
            run.tell(Progress::Checking { done: i, total: all.len() });
        }
        if a.is_pack() {
            if pack_is_there(run, a) {
                run.shared().stats.had += a.motions.as_ref().map_or(0, Vec::len);
            } else {
                queue.push((a.clone(), i + 1));
            }
            continue;
        }
        let entry = run.shared().entries.get(&a.id).cloned();
        let place = run.places.find(a, entry.as_ref(), &run.log);
        if !place.has_fbx {
            queue.push((a.clone(), i + 1));
            continue;
        }
        let mut s = run.shared();
        s.stats.had += 1;
        s.stats.sorted += usize::from(place.moved_fbx);
        drop(s);
        let mut what = single_entry(a, &place, place.has_gif);
        if entry.is_none_or(|e| e["rig_bones"].is_null()) {
            what["rig_bones"] = run.job.rig.into();
            what["character_id"] = run.character.as_str().into();
        }
        run.put(&a.id, what);
        if !place.has_gif && a.thumbnail_animated.is_some() {
            let (run, a) = (run.clone(), a.clone());
            pool.add(move || {
                if run.fetch_gif(a.thumbnail_animated.as_deref(), &place.gif) {
                    run.put(&a.id, json!({ "gif_downloaded": true }));
                }
                Ok(())
            });
        }
    }
    let stats = run.shared().stats;
    run.tell(Progress::Checked { stats, left: queue.len() });
    if stats.sorted > 0 {
        run.tell(Progress::Log(format!("Moved {} animations you already had into their category folders.", stats.sorted)));
    }
    if !run.stopped() {
        run.tell(Progress::Log(match queue.len() {
            0 => format!("All {} animations are already there. Nothing to download.", stats.had),
            n => format!("{} are already there, {n} to download.", stats.had),
        }));
    }
    queue
}
