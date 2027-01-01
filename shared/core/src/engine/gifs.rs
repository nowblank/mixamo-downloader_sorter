//! "Fix GIF previews": downloads missing previews, and gives every animation in a pack its own.

use super::export::{main_character, product};
use super::pool::Pool;
use super::run::{Places, id_in_pack, open_web, owners, write_whole};
use super::start::{self, Log, different_packs};
use super::{Job, Outcome, Progress, Stats, readme};
use crate::library::{self, at, file_for};
use crate::names::{Entries, file_name, is_uuid, single_names, text};
use crate::web::{Error, Web};
use serde_json::json;
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const AT_ONCE: usize = 6;

struct Work {
    job: Job,
    web: Web,
    character: String,
    libraries: Mutex<Vec<(PathBuf, Entries)>>,
    /// Animation id and the address of its preview.
    previews: Mutex<HashMap<String, String>>,
    progress: Mutex<(Stats, usize)>,
    total: usize,
}

impl Work {
    fn count(&self, add: impl FnOnce(&mut Stats)) {
        let mut p = self.progress.lock().unwrap();
        p.1 += 1;
        add(&mut p.0);
        let (stats, done) = *p;
        drop(p);
        (self.job.tell)(Progress::Gifs { stats, done, total: self.total });
    }

    fn fetch(&self, url: Option<&str>, to: &str) -> bool {
        let done = url.is_some_and(|u| self.web.file("Preview", u, 2).is_ok_and(|bytes| write_whole(&at(&self.job.folder, to), &bytes).is_ok()));
        if !done && self.job.stop.stopped() {
            return false; // Stopping is no failure.
        }
        self.count(|s| if done { s.downloaded += 1 } else { s.failed += 1 });
        done
    }

    /// Notes a preview in every library that has the animation. Previews are shared by all rigs.
    fn note(&self, id: &str, there: bool, gif: &str, url: Option<&str>) {
        for (_, entries) in self.libraries.lock().unwrap().iter_mut() {
            if let Some(e) = entries.get_mut(id) {
                e["gif_downloaded"] = there.into();
                e["gif_file"] = gif.into();
                if let Some(u) = url {
                    e["thumbnail_animated"] = u.into();
                }
            }
        }
    }
}

pub fn fix_gifs(job: Job) -> Result<Outcome, Error> {
    if let Some(wrong) = library::wrong_folder(&job.folder) {
        return Err(Error::Fatal(wrong));
    }
    let Some(all) = start::saved_list(&job.data_dir) else {
        return Err(Error::Fatal("There is no animation list from the last day. Run Download all animations once first.".into()));
    };
    let (log, web) = (Log::new(&job.data_dir), open_web(&job));
    let character = match job.character.trim() {
        c if is_uuid(c) => c.to_owned(),
        _ => match main_character(&web) {
            Err(Error::Stopped) => return Ok(Outcome::default()),
            c => c?.unwrap_or_default(),
        },
    };
    log.write(&format!("GIF RUN START out=\"{}\"", job.folder.display()));
    let mut files: Vec<PathBuf> = library::all_in(&job.folder).into_iter().map(|(_, f)| f).collect();
    let own = file_for(&job.folder, job.rig);
    if files.is_empty() {
        files.push(own.clone());
    }
    let mut libraries = vec![];
    for f in files {
        let (entries, warning) = library::open(&f)?;
        warning.into_iter().for_each(|w| (job.tell)(Progress::Log(w)));
        let _ = library::back_up(&f);
        libraries.push((f, entries));
    }
    // The library of the chosen rig says where its files are. Without one, all of them together do.
    let entries = libraries.iter().find(|(f, _)| *f == own).map(|(_, e)| e.clone()).unwrap_or_else(|| libraries.iter().flat_map(|(_, e)| e.clone()).collect());
    let (complete, _, _) = start::complete(all.clone(), &entries);
    let places = Places { folder: job.folder.clone(), rig: job.rig, into_categories: job.into_categories, names: single_names(&complete, &entries), owners: owners(&entries) };
    let (singles, packs) = (all.iter().filter(|a| !a.is_pack()).collect::<Vec<_>>(), different_packs(&all));
    let pool = Pool::new(AT_ONCE, job.stop.clone());
    let work = Arc::new(Work {
        previews: Mutex::new(singles.iter().filter_map(|a| Some((a.id.clone(), a.thumbnail_animated.clone()?))).collect()),
        total: singles.len() + packs.iter().filter_map(|p| p.motions.as_ref()).map(Vec::len).sum::<usize>(),
        libraries: Mutex::new(libraries),
        progress: Mutex::default(),
        job,
        web,
        character,
    });
    let stop = &work.job.stop;

    for a in singles {
        if stop.stopped() {
            break;
        }
        let place = places.find(a, entries.get(&a.id), &log);
        if place.moved_fbx {
            for (_, all) in work.libraries.lock().unwrap().iter_mut() {
                if let Some(e) = all.get_mut(&a.id).filter(|e| text(e, "pack").is_none()) {
                    e["fbx_file"] = place.fbx.as_str().into();
                    e["category"] = json!((!place.category.is_empty()).then_some(&place.category));
                }
            }
        }
        if place.has_gif {
            if place.moved_gif {
                work.note(&a.id, true, &place.gif, None);
            }
            work.count(|s| s.had += 1);
            continue;
        }
        let (work, a) = (work.clone(), a.clone());
        pool.add(move || {
            let done = work.fetch(a.thumbnail_animated.as_deref(), &place.gif);
            work.note(&a.id, done, &place.gif, None);
            Ok(())
        });
    }
    for p in packs {
        let label = file_name(&p.name);
        for (m, name) in p.motions.iter().flatten().zip(start::names_in_pack(p)) {
            if stop.stopped() {
                break;
            }
            let (work, id, gif) = (work.clone(), id_in_pack(&p.id, &name), format!("_GIF/_Packs/{label}/{name}.gif"));
            let (own, of_pack) = (m.product_id.clone(), p.thumbnail_animated.clone());
            pool.add(move || {
                let known = own.as_ref().and_then(|o| work.previews.lock().unwrap().get(o).cloned());
                let asked = || {
                    let about = product(&work.web, own.as_ref().filter(|_| !work.character.is_empty())?, &work.character).ok()?;
                    let url = text(&about, "thumbnail_animated").or(text(&about, "thumbnail"))?;
                    work.previews.lock().unwrap().insert(own.clone().unwrap(), url.clone());
                    Some(url)
                };
                let url = known.or_else(asked).or(of_pack);
                let done = work.fetch(url.as_deref(), &gif);
                if done || !at(&work.job.folder, &gif).is_file() {
                    work.note(&id, done, &gif, url.as_deref());
                }
                Ok(())
            });
        }
    }
    pool.finish();
    for (file, entries) in work.libraries.lock().unwrap().iter() {
        if !entries.is_empty() {
            library::save(entries, file).map_err(|e| Error::Other(format!("The previews are there, but the library could not be saved ({e}).")))?;
        }
    }
    readme::write(&work.job.folder, &all);
    let stats = work.progress.lock().unwrap().0;
    log.write(&format!("GIF RUN END downloaded={} had={} failed={}", stats.downloaded, stats.had, stats.failed));
    let _ = fs::create_dir_all(work.job.folder.join("_GIF"));
    Ok(Outcome { stats, problems: vec![] })
}
