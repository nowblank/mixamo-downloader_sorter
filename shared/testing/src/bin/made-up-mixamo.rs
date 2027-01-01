//! Runs the made-up Mixamo by itself, to try the app without the real site:
//!
//! ```text
//! cargo run -p mds-testing --bin made-up-mixamo
//! MDS_SITE=http://127.0.0.1:<port> cargo run -p mds-linux      (or -windows, -mac)
//! ```
//!
//! With a file as argument, that file is the animation list (a JSON list of items as Mixamo gives them).

use mds_testing::{CHARACTER, Delays, Mixamo, catalog};

fn main() {
    let items: Vec<serde_json::Value> = match std::env::args().nth(1) {
        Some(f) => serde_json::from_str(&std::fs::read_to_string(f).unwrap()).unwrap(),
        None => catalog(60, 2, 4),
    };
    // The page asks for one animation with its character, as the real one does when an animation is clicked.
    let first = items.iter().find(|i| i["motions"].is_null()).and_then(|i| i["id"].as_str()).unwrap_or_default().to_owned();
    let quick = std::env::var_os("QUICK").is_some();
    let m = Mixamo::start(items, if quick { Delays { list: 0, product: 0, export: 0, monitor: 0, file: 0, gif: 0, job: 0 } } else { Delays::real() });
    // Without a person to press it, the page logs in by itself. For GitHub's machines.
    let hurry = if std::env::var_os("LOG_IN_BY_ITSELF").is_some() { "<script>setTimeout(() => document.querySelector('button').click(), 1000)</script>" } else { "" };
    m.set_page(format!(
        "<title>Made-up Mixamo</title><body style='font:20px sans-serif;margin:3em'><h1>Made-up Mixamo</h1><p>This page stands in for the real one.</p>
        <button onclick=\"localStorage.setItem('access_token','made-up-login-'+Date.now()+'-0000000000');fetch('/api/v1/products/{first}?character_id={CHARACTER}')\">Log in</button>
        <button onclick=\"localStorage.removeItem('access_token')\">Log out</button>{hurry}"
    ));
    println!("{}", m.site);
    loop {
        std::thread::park();
    }
}
