//! A made-up Mixamo. It answers the calls the app makes, a little slowly, and can be told to go wrong.

use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const CHARACTER: &str = "4f5d21e1-0000-4000-8000-000000000000";

/// How long each kind of answer takes, in milliseconds.
#[derive(Clone)]
pub struct Delays {
    pub list: u64,
    pub product: u64,
    pub export: u64,
    pub monitor: u64,
    pub file: u64,
    pub gif: u64,
    /// From the start of an export until its file is ready.
    pub job: u64,
}

impl Delays {
    pub fn quick() -> Delays {
        Delays { list: 20, product: 20, export: 20, monitor: 20, file: 50, gif: 20, job: 300 }
    }

    /// The same numbers as version 2.2's own speed test.
    pub fn real() -> Delays {
        Delays { list: 150, product: 120, export: 150, monitor: 80, file: 700, gif: 250, job: 1500 }
    }
}

/// What can go wrong. Tests change it while the server runs.
#[derive(Default)]
pub struct Faults {
    /// Logins that ran out: every call with one gets a 401.
    pub expired: HashSet<String>,
    /// Product name: how many more times its file fails with a 500.
    pub bad_files: HashMap<String, u32>,
    /// Every n-th call gets "too many requests", with this many seconds to wait.
    pub slow_down: Option<(u64, u64)>,
    /// Exports for this character get a 404.
    pub wrong_character: Option<String>,
    /// Product name: its export never gets ready.
    pub stuck: Option<String>,
}

struct Job {
    name: String,
    number: u64,
    ready: Instant,
}

struct State {
    items: Vec<Value>,
    delays: Delays,
    faults: Mutex<Faults>,
    counts: Mutex<BTreeMap<&'static str, u64>>,
    jobs: Mutex<HashMap<String, Job>>,
    overlaps: Mutex<u64>,
    exported: Mutex<Vec<String>>,
    page: Mutex<String>,
    seen: Mutex<Vec<String>>,
    over: AtomicBool,
}

pub struct Mixamo {
    pub site: String,
    state: Arc<State>,
}

impl Drop for Mixamo {
    fn drop(&mut self) {
        self.state.over.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.site.trim_start_matches("http://"));
    }
}

impl Mixamo {
    /// `GIFS/` at the start of a preview's address is replaced by this server's own address.
    pub fn start(items: Vec<Value>, delays: Delays) -> Mixamo {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let site = format!("http://{}", listener.local_addr().unwrap());
        let items = items.into_iter().map(|i| serde_json::from_str(&i.to_string().replace("GIFS/", &format!("{site}/gifs/"))).unwrap()).collect();
        let state = Arc::new(State {
            items,
            delays,
            faults: Mutex::default(),
            counts: Mutex::default(),
            jobs: Mutex::default(),
            overlaps: Mutex::default(),
            exported: Mutex::default(),
            page: Mutex::default(),
            seen: Mutex::default(),
            over: AtomicBool::new(false),
        });
        let (shared, own) = (state.clone(), site.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                if shared.over.load(Ordering::SeqCst) {
                    return;
                }
                let (state, site) = (shared.clone(), own.clone());
                std::thread::spawn(move || drop(answer(stream, &state, &site)));
            }
        });
        Mixamo { site, state }
    }

    pub fn faults(&self) -> std::sync::MutexGuard<'_, Faults> {
        self.state.faults.lock().unwrap()
    }

    /// The web page at the address itself.
    pub fn set_page(&self, html: impl Into<String>) {
        *self.state.page.lock().unwrap() = html.into();
    }

    /// What the web page told about itself by asking for `/seen?…`.
    pub fn seen(&self) -> Vec<String> {
        self.state.seen.lock().unwrap().clone()
    }

    /// How many calls of a kind there were: list, product, export, monitor, file, gif, 401, 429 or 500.
    pub fn count(&self, kind: &str) -> u64 {
        self.state.counts.lock().unwrap().get(kind).copied().unwrap_or(0)
    }

    pub fn counts(&self) -> String {
        format!("{:?}", self.state.counts.lock().unwrap())
    }

    /// Lets an export that was stuck get ready after this time.
    pub fn free_stuck(&self, after: Duration) {
        self.faults().stuck = None;
        self.state.jobs.lock().unwrap().values_mut().for_each(|j| j.ready = Instant::now() + after);
    }

    /// Exports that were started while another one was still going. Real Mixamo can't do that.
    pub fn overlaps(&self) -> u64 {
        *self.state.overlaps.lock().unwrap()
    }

    /// The names sent with the exports.
    pub fn exported(&self) -> Vec<String> {
        self.state.exported.lock().unwrap().clone()
    }
}

/// Answers every call on one connection.
fn answer(stream: TcpStream, state: &State, site: &str) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut out = stream;
    loop {
        let mut first = String::new();
        if reader.read_line(&mut first)? == 0 {
            return Ok(());
        }
        let mut words = first.split_whitespace();
        let (method, path) = (words.next().unwrap_or("").to_owned(), words.next().unwrap_or("/").to_owned());
        let (mut size, mut token) = (0, String::new());
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
                break;
            }
            let (key, value) = line.split_once(':').unwrap_or((&line, ""));
            match key.to_ascii_lowercase().as_str() {
                "content-length" => size = value.trim().parse().unwrap_or(0),
                "authorization" => token = value.trim().trim_start_matches("Bearer ").to_owned(),
                _ => {}
            }
        }
        let mut body = vec![0; size];
        reader.read_exact(&mut body)?;
        let (wait, code, kind, body, more) = respond(state, site, &method, &path, &token, &body);
        std::thread::sleep(Duration::from_millis(wait));
        write!(out, "HTTP/1.1 {code} X\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n{more}\r\n", body.len())?;
        out.write_all(&body)?;
        out.flush()?;
    }
}

type Reply = (u64, u16, &'static str, Vec<u8>, String);

fn respond(state: &State, site: &str, method: &str, path: &str, token: &str, body: &[u8]) -> Reply {
    let bump = |k: &'static str| *state.counts.lock().unwrap().entry(k).or_default() += 1;
    let send = |wait: u64, code: u16, v: Value| -> Reply { (wait, code, "application/json", v.to_string().into_bytes(), String::new()) };
    let (place, query) = path.split_once('?').unwrap_or((path, ""));
    let query: HashMap<&str, &str> = query.split('&').filter_map(|p| p.split_once('=')).collect();
    let d = &state.delays;

    if let Some(call) = place.strip_prefix("/api/v1/") {
        {
            let faults = state.faults.lock().unwrap();
            if faults.expired.contains(token) {
                bump("401");
                return send(10, 401, json!({ "error": "expired" }));
            }
            if let Some((every, seconds)) = faults.slow_down {
                bump("calls");
                if state.counts.lock().unwrap()["calls"].is_multiple_of(every) {
                    bump("429");
                    return (10, 429, "application/json", b"{}".to_vec(), format!("Retry-After: {seconds}\r\n"));
                }
            }
        }
        if call == "products" {
            bump("list");
            let (page, limit): (usize, usize) = (query["page"].parse().unwrap(), query["limit"].parse().unwrap());
            let results: Vec<&Value> = state.items.iter().skip((page - 1) * limit).take(limit).collect();
            return send(d.list, 200, json!({ "results": results, "pagination": { "num_pages": state.items.len().div_ceil(limit) } }));
        }
        if let Some(id) = call.strip_prefix("products/") {
            bump("product");
            let id = decode(id);
            let gms = || json!({ "model-id": 1, "mirror": false, "trim": [0, 100], "params": [["Overdrive", 0], ["Emotion", 0]] });
            let Some(item) = state.items.iter().find(|i| i["id"] == *id) else {
                // A motion of a pack that isn't in the list by itself.
                let known = state.items.iter().filter_map(|i| i["motions"].as_array()).flatten().find(|m| m["product_id"] == *id);
                return match known {
                    Some(m) => send(d.product, 200, json!({ "id": id, "name": m["name"], "thumbnail_animated": format!("{site}/gifs/{id}.gif"), "details": { "gms_hash": gms() } })),
                    None => send(d.product, 404, json!({})),
                };
            };
            let details = match item["motions"].as_array() {
                Some(m) => json!({ "motions": m.iter().map(|m| json!({ "name": m["name"], "product_id": m["product_id"], "motion_id": m["product_id"], "gms_hash": gms() })).collect::<Vec<_>>() }),
                None => json!({ "gms_hash": gms() }),
            };
            return send(d.product, 200, json!({ "id": id, "name": item["name"], "thumbnail_animated": item["thumbnail_animated"], "details": details }));
        }
        if call == "animations/export" && method == "POST" {
            bump("export");
            let b: Value = serde_json::from_slice(body).unwrap();
            let (character, name) = (b["character_id"].as_str().unwrap().to_owned(), b["product_name"].as_str().unwrap().to_owned());
            if state.faults.lock().unwrap().wrong_character.as_ref() == Some(&character) {
                return send(10, 404, json!({}));
            }
            assert_eq!(b["gms_hash"][0]["params"], "0,0", "Mixamo wants the numbers of the sliders in one text");
            state.exported.lock().unwrap().push(name.clone());
            let mut jobs = state.jobs.lock().unwrap();
            if jobs.get(&character).is_some_and(|j| Instant::now() < j.ready) {
                *state.overlaps.lock().unwrap() += 1;
            }
            let number = state.counts.lock().unwrap()["export"];
            let stuck = state.faults.lock().unwrap().stuck.as_ref() == Some(&name);
            let ready = Instant::now() + Duration::from_millis(if stuck { 3_600_000 } else { d.job });
            jobs.insert(character, Job { name, number, ready });
            return send(d.export, 202, json!({ "status": "processing" }));
        }
        if call == "characters/primary" {
            bump("primary");
            return send(d.product, 200, json!({ "primary_character_id": CHARACTER }));
        }
        if let Some(character) = call.strip_prefix("characters/").and_then(|c| c.strip_suffix("/monitor")) {
            bump("monitor");
            let jobs = state.jobs.lock().unwrap();
            return match jobs.get(character) {
                None => send(d.monitor, 404, json!({})),
                Some(j) if Instant::now() < j.ready => send(d.monitor, 202, json!({ "status": "processing" })),
                Some(j) => send(d.monitor, 200, json!({ "status": "completed", "job_result": format!("{site}/files/{}.fbx?job={}", encode(&j.name), j.number) })),
            };
        }
    }
    if let Some(name) = place.strip_prefix("/files/") {
        bump("file");
        let name = decode(name.trim_end_matches(".fbx"));
        if let Some(n) = state.faults.lock().unwrap().bad_files.get_mut(&name).filter(|n| **n > 0) {
            *n -= 1;
            bump("500");
            return (10, 500, "application/json", b"{}".to_vec(), "Retry-After: 0\r\n".into());
        }
        return (d.file, 200, "application/octet-stream", fbx(&name), String::new());
    }
    if place.starts_with("/gifs/") {
        bump("gif");
        return (d.gif, 200, "image/gif", gif(place), String::new());
    }
    if place == "/seen" {
        state.seen.lock().unwrap().push(path[6..].to_owned());
        return send(0, 200, json!({}));
    }
    if place == "/" {
        return (0, 200, "text/html", state.page.lock().unwrap().clone().into_bytes(), String::new());
    }
    send(5, 404, json!({}))
}

/// Enough of an FBX file to count as one, with its name inside.
pub fn fbx(name: &str) -> Vec<u8> {
    let mut out = b"Kaydara FBX Binary  \0\x1a\0".to_vec();
    out.extend(name.as_bytes());
    out.resize(4096, 7);
    out
}

/// A small moving picture: a square that walks from left to right. The name decides its colour.
pub fn gif(name: &str) -> Vec<u8> {
    const SIDE: usize = 64;
    let h = name.bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ u32::from(b));
    let strong = |s: u32| 90 + (h >> s & 0x7f) as u8;
    let mut out = b"GIF89a".to_vec();
    // Four colours, and "repeat forever".
    out.extend([SIDE as u8, 0, SIDE as u8, 0, 0xF1, 0, 0, 236, 239, 244, strong(0), strong(8), strong(16), 120, 128, 140, 0, 0, 0]);
    out.extend(b"\x21\xFF\x0BNETSCAPE2.0\x03\x01\0\0\0");
    for frame in 0..12 {
        out.extend([0x21, 0xF9, 4, 4, 8, 0, 0, 0, 0x2C, 0, 0, 0, 0, SIDE as u8, 0, SIDE as u8, 0, 0, 2]);
        // Written without packing: every pixel is a code of 3 bits, and a "start over" code keeps it at 3.
        let (mut bits, mut have, mut data) = (0u32, 0, vec![]);
        let mut put = |code: u32| {
            bits |= code << have;
            have += 3;
            while have >= 8 {
                data.push(bits as u8);
                bits >>= 8;
                have -= 8;
            }
        };
        put(4);
        for i in 0..SIDE * SIDE {
            if i > 0 && i % 2 == 0 {
                put(4);
            }
            let (x, y) = (i % SIDE, i / SIDE);
            let left = 4 + frame * 3;
            let body = (left..left + 20).contains(&x) && (18..50).contains(&y);
            put(if body { 1 } else if y > 52 { 2 } else { 0 });
        }
        put(5);
        put(0);
        put(0);
        for part in data.chunks(255) {
            out.push(part.len() as u8);
            out.extend(part);
        }
        out.push(0);
    }
    out.push(0x3B);
    out
}

fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            out.push(u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap());
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap()
}

/// A single animation in Mixamo's list.
pub fn single(id: &str, name: &str, description: &str) -> Value {
    json!({ "id": id, "type": "Motion", "name": name, "description": description, "character_type": "human",
        "thumbnail": format!("GIFS/{id}.png"), "thumbnail_animated": format!("GIFS/{id}.gif") })
}

/// A pack in Mixamo's list, with the names of what is in it.
pub fn pack(id: &str, name: &str, motions: &[&str]) -> Value {
    let motions: Vec<Value> = motions.iter().map(|m| json!({ "name": m })).collect();
    json!({ "id": id, "type": "MotionPack", "name": name, "description": "a, b", "thumbnail_animated": "GIFS/pack.gif", "motions": motions })
}

/// Every file below a folder, with forward slashes, in order.
pub fn files_in(folder: &std::path::Path) -> Vec<String> {
    fn walk(f: &std::path::Path, so_far: &str, out: &mut Vec<String>) {
        for e in std::fs::read_dir(f).unwrap().flatten() {
            let path = format!("{so_far}{}", e.file_name().to_str().unwrap());
            if e.path().is_dir() { walk(&e.path(), &format!("{path}/"), out) } else { out.push(path) }
        }
    }
    let mut out = vec![];
    walk(folder, "", &mut out);
    out.sort();
    out
}

/// The same made-up list as version 2.2's tests: single animations and packs.
pub fn catalog(singles: usize, packs: usize, in_pack: usize) -> Vec<Value> {
    const NAMES: [&str; 8] = ["Rifle Reload", "Pistol Walk", "Idle", "Jumping", "Hip Hop Dancing", "Sword Slash", "Death From Front", "Sitting Idle"];
    let mut out = vec![];
    for i in 0..singles {
        let name = NAMES[i % NAMES.len()];
        let description = if i < NAMES.len() { name.to_owned() } else { format!("{name} {i}") };
        out.push(single(&format!("00000000-0000-4000-8000-00000000{i:04}"), name, &description));
    }
    for p in 0..packs {
        let motions: Vec<Value> = (0..in_pack).map(|k| json!({ "name": format!("pack {p} move {k}"), "product_id": format!("22222222-0000-4000-8000-0000{p:04}{k:04}") })).collect();
        out.push(json!({ "id": format!("11111111-0000-4000-8000-00000000{p:04}"), "type": "MotionPack", "name": format!("Test Pack {p}"),
            "description": "a, b", "thumbnail_animated": format!("GIFS/pack{p}.gif"), "motions": motions }));
    }
    out
}
