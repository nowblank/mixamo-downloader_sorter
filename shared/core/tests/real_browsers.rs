//! Opens the browsers that are really on this computer, with a made-up Mixamo page in them, and reads the login.
//! Runs only when MDS_REAL_BROWSERS is set, because it opens windows. GitHub's machines have Chrome and Edge.

use mds_core::browser::{Browser, Event, Login, Mode, present};
use mds_testing::{CHARACTER, Delays, Mixamo, catalog};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

const FIRST: &str = "made-up-token-of-the-first-login";
const SECOND: &str = "made-up-token-after-it-was-renewed";

/// Logs in by itself after a second, like a person who is quick. Loading it again renews the login.
/// It also says whether the page can tell that an app is connected to it.
fn page() -> String {
    format!(
        "<title>Made-up Mixamo</title><h1>Made-up Mixamo</h1><script>
        fetch('/api/v1/products/00000000-0000-4000-8000-000000000000?similar=0&character_id={CHARACTER}');
        fetch('/seen?webdriver=' + navigator.webdriver + '&headless=' + /Headless/.test(navigator.userAgent));
        const old = localStorage.getItem('access_token');
        if (!old) setTimeout(() => localStorage.setItem('access_token', '{FIRST}'), 1000);
        else if (performance.getEntriesByType('navigation')[0].type === 'reload') localStorage.setItem('access_token', '{SECOND}');
        </script>"
    )
}

fn wait_for(events: &Receiver<Event>, what: &str, want: impl Fn(&Event) -> bool) -> Event {
    // GitHub's machines can take more than a minute for the first start of Edge.
    let end = Instant::now() + Duration::from_secs(180);
    loop {
        let e = events.recv_timeout(end.saturating_duration_since(Instant::now())).unwrap_or_else(|_| panic!("never saw: {what}"));
        println!("  {e:?}");
        assert!(!matches!(e, Event::Failed(_)) || want(&e), "{e:?} while waiting for: {what}");
        if want(&e) {
            return e;
        }
    }
}

fn browsers() -> Vec<Browser> {
    let (pf, pf86) = (std::env::var("ProgramFiles").unwrap_or_default(), std::env::var("ProgramFiles(x86)").unwrap_or_default());
    present([
        Browser::new("Chrome", format!(r"{pf}\Google\Chrome\Application\chrome.exe")),
        Browser::new("Edge", format!(r"{pf86}\Microsoft\Edge\Application\msedge.exe")),
        Browser::new("Chrome", "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"),
        Browser::new("Edge", "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge"),
        Browser::new("Chrome", "/opt/google/chrome/chrome"),
        Browser::new("Edge", "/opt/microsoft/msedge/msedge"),
        Browser::new("Chromium", "/usr/bin/chromium"),
    ])
}

#[test]
fn reads_the_login_from_real_browsers() {
    if std::env::var_os("MDS_REAL_BROWSERS").is_none() {
        return;
    }
    let all = browsers();
    assert!(!all.is_empty(), "no browser on this computer");
    for b in all {
        println!("== {} ({})", b.name, b.program.display());
        let mixamo = Mixamo::start(catalog(3, 0, 0), Delays::quick());
        mixamo.set_page(page());
        let data = tempfile::tempdir().unwrap();
        let open = |mode| {
            let (send, events) = channel();
            (Login::start(&b, data.path(), &mixamo.site, mode, move |e| drop(send.send(e))), events)
        };

        println!("- a window the app is connected to");
        let (login, events) = open(Mode::Window);
        wait_for(&events, "the browser", |e| *e == Event::Opened);
        let mut missing = vec![Event::Token(FIRST.into()), Event::Character(CHARACTER.into())];
        while !missing.is_empty() {
            let e = wait_for(&events, "the login and the character", |e| missing.contains(e));
            missing.retain(|m| *m != e);
        }
        login.reload();
        wait_for(&events, "the renewed login", |e| *e == Event::Token(SECOND.into()));
        login.close();
        wait_for(&events, "the end", |e| *e == Event::Closed);

        println!("- a quiet look finds the same login");
        let (_login, events) = open(Mode::Quiet(Box::new(|t| t == SECOND)));
        wait_for(&events, "the login", |e| *e == Event::Token(SECOND.into()));
        wait_for(&events, "the end", |e| *e == Event::Closed);

        println!("- an ordinary window, closed by the app, and a quiet look after it");
        std::fs::remove_dir_all(b.profile(data.path())).unwrap();
        let (login, events) = open(Mode::Plain);
        wait_for(&events, "the browser", |e| *e == Event::Opened);
        std::thread::sleep(Duration::from_secs(12));
        login.close();
        wait_for(&events, "the end", |e| *e == Event::Closed);
        let (_login, events) = open(Mode::Quiet(Box::new(|t| t == FIRST)));
        wait_for(&events, "the login", |e| *e == Event::Token(FIRST.into()));
        wait_for(&events, "the end", |e| *e == Event::Closed);
        println!("pages said: {:?}", mixamo.seen());
    }
}
