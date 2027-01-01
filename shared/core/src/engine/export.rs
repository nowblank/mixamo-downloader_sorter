//! One export at Mixamo: start it, wait until it's ready, and get the address of the file.

use crate::names::{Anim, is_uuid, simplify};
use crate::web::{Error, USUAL_TRIES, Web};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const FIRST_LOOK: Duration = Duration::from_millis(300);
const LOOK_EVERY: Duration = Duration::from_millis(500);
const GIVE_UP: Duration = Duration::from_secs(120);
/// Exports never start closer together than this.
const SMALLEST_GAP: Duration = Duration::from_millis(500);
const PAGE: usize = 96;

pub struct Exporter {
    pub character: String,
    /// The file of the last finished export. Mixamo tells about the latest job of the character, so the same address
    /// again means that the new export hasn't begun yet.
    last_file: Option<String>,
    timed_out: bool,
    last_start: Option<Instant>,
    give_up: Duration,
}

fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// The sliders of an animation, as the export wants them: only their numbers, in one text.
fn for_export(details: &Value) -> Option<Value> {
    let mut hash = details.as_object()?.clone();
    if let Some(all) = hash.get("params").and_then(Value::as_array) {
        let number = |p: &Value| match &p[1] {
            Value::String(s) => s.clone(),
            Value::Null => String::new(),
            // 1.0 is written as 1, the way a web page would.
            v if v.as_f64().is_some_and(|f| f.fract() == 0.0 && f.abs() < 1e15) => format!("{}", v.as_f64().unwrap() as i64),
            v => v.to_string(),
        };
        let joined = all.iter().map(number).collect::<Vec<_>>().join(",");
        hash.insert("params".into(), joined.into());
    }
    Some(hash.into())
}

impl Exporter {
    /// Picks the character. Without one, Mixamo is asked for the main character of the account.
    pub fn new(web: &Web, wanted: &str, tell: impl Fn(&str)) -> Result<Exporter, Error> {
        let wanted = wanted.trim();
        let character = if wanted.is_empty() {
            let main = main_character(web)?.ok_or_else(|| Error::Fatal("No character yet. Click any animation in the Mixamo window, so that the app can see your character, or type a character ID.".into()))?;
            tell(&main);
            main
        } else if is_uuid(wanted) {
            wanted.to_owned()
        } else {
            return Err(Error::Fatal(format!("\"{wanted}\" isn't a character ID. One looks like xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx.")));
        };
        let mut e = Exporter { character, last_file: None, timed_out: false, last_start: None, give_up: GIVE_UP };
        // Remember what was exported last, so that it's never taken for the first file of this run.
        match e.status(web) {
            Ok(s) => e.last_file = crate::names::text(&s, "job_result"),
            Err(e @ (Error::Fatal(_) | Error::Stopped)) => return Err(e),
            Err(_) => {} // Never exported before.
        }
        Ok(e)
    }

    fn status(&self, web: &Web) -> Result<Value, Error> {
        web.json("Status", &format!("characters/{}/monitor", encode(&self.character)), None, USUAL_TRIES)
    }

    /// Exports one animation and gives the address of its file.
    pub fn export(&mut self, web: &Web, hash: &Value, name: &str) -> Result<String, Error> {
        let hash = for_export(hash).ok_or_else(|| Error::Other("Mixamo gave no details for the export".into()))?;
        if std::mem::take(&mut self.timed_out) {
            self.wait_until_idle(web)?;
        }
        if let Some(last) = self.last_start {
            web.sleep((SMALLEST_GAP.max(web.gap())).saturating_sub(last.elapsed()))?;
        }
        let start = Instant::now();
        self.last_start = Some(start);
        let body = json!({
            "character_id": self.character,
            "gms_hash": [hash],
            "preferences": { "format": "fbx7", "skin": "false", "fps": "30", "reducekf": "0" },
            "product_name": simplify(name),
            "type": "Motion",
        });
        web.json("Export", "animations/export", Some(&body), USUAL_TRIES)?;
        let start = Instant::now();
        web.sleep(FIRST_LOOK)?;
        while start.elapsed() < self.give_up {
            let s = self.status(web)?;
            match (s["status"].as_str(), crate::names::text(&s, "job_result")) {
                // The file of the export before this one means ours hasn't begun. After 15 seconds it's taken anyway.
                (Some("completed"), Some(file)) if self.last_file.as_ref() != Some(&file) || start.elapsed() > Duration::from_secs(15) => {
                    self.last_file = Some(file.clone());
                    return Ok(file);
                }
                (Some("failed"), _) => {
                    let why = crate::names::text(&s, "message").unwrap_or_else(|| "no reason given".into());
                    return Err(Error::Other(format!("Mixamo's export failed ({why})")));
                }
                _ => web.sleep(LOOK_EVERY)?,
            }
        }
        self.timed_out = true;
        Err(Error::Other("Mixamo's export took longer than 2 minutes".into()))
    }

    /// After an export that took too long, lets Mixamo finish or drop it. Otherwise its file would be saved under the
    /// name of the next animation.
    fn wait_until_idle(&mut self, web: &Web) -> Result<(), Error> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(60) {
            let s = self.status(web)?;
            match s["status"].as_str() {
                Some("completed") => {
                    self.last_file = crate::names::text(&s, "job_result").or(self.last_file.take());
                    return Ok(());
                }
                None | Some("failed") => return Ok(()),
                _ => web.sleep(Duration::from_secs(1))?,
            }
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn impatient(mut self, give_up: Duration) -> Exporter {
        self.give_up = give_up;
        self
    }
}

pub fn main_character(web: &Web) -> Result<Option<String>, Error> {
    match web.json("Main character", "characters/primary", None, 2) {
        Ok(v) => Ok(["primary_character_id", "character_id", "id"].iter().find_map(|k| crate::names::text(&v, k)).filter(|id| is_uuid(id))),
        Err(e @ (Error::Fatal(_) | Error::Stopped)) => Err(e),
        Err(_) => Ok(None),
    }
}

/// The details of an animation or a pack.
pub fn product(web: &Web, id: &str, character: &str) -> Result<Value, Error> {
    web.json("Details", &format!("products/{}?similar=0&character_id={}", encode(id), encode(character)), None, USUAL_TRIES)
}

/// Mixamo's whole list, page by page.
pub fn list(web: &Web, mut tell: impl FnMut(u64, u64, usize)) -> Result<Vec<Anim>, Error> {
    let (mut all, mut page, mut pages) = (vec![], 1, 1);
    while page <= pages {
        let got = web.json("List", &format!("products?page={page}&limit={PAGE}&order=&type=Motion%2CMotionPack&query="), None, USUAL_TRIES)?;
        pages = got["pagination"]["num_pages"].as_u64().unwrap_or(1);
        all.extend(got["results"].as_array().into_iter().flatten().filter_map(Anim::read));
        tell(page, pages, all.len());
        page += 1;
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stop::Stop;
    use mds_testing::{CHARACTER, Delays, Mixamo, catalog};

    #[test]
    fn a_late_export_is_never_taken_for_the_next_one() {
        let mixamo = Mixamo::start(catalog(2, 0, 0), Delays::quick());
        mixamo.faults().stuck = Some("Late".into());
        let web = Web::new(&mixamo.site, crate::web::Token::new("t"), Stop::new(), None, |_| {});
        let mut e = Exporter::new(&web, CHARACTER, |_| {}).unwrap().impatient(Duration::from_secs(1));
        let hash = json!({ "params": [["a", 0], ["b", 0]] });
        assert!(e.export(&web, &hash, "Late").unwrap_err().to_string().contains("longer"));
        mixamo.free_stuck(Duration::from_millis(1500));
        let file = e.export(&web, &hash, "Next").unwrap();
        assert!(file.contains("/Next.fbx"), "{file}");
        assert_eq!(mixamo.overlaps(), 0);
    }

    #[test]
    fn sliders_become_one_text() {
        assert_eq!(for_export(&json!({ "x": 1, "params": [["a", 0], ["b", 50.5], ["c", -3.0]] })).unwrap(), json!({ "x": 1, "params": "0,50.5,-3" }));
        assert_eq!(for_export(&json!({ "params": "1,2" })).unwrap(), json!({ "params": "1,2" }));
        assert!(for_export(&Value::Null).is_none());
    }
}
