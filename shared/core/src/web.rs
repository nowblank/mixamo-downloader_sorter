//! Calls to Mixamo: trying again, slowing down when asked to, and waiting for a new login when the old one ran out.

use crate::stop::Stop;
use serde_json::Value;
use std::io::Read;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const CALL_LIMIT: Duration = Duration::from_secs(30);
const FILE_LIMIT: Duration = Duration::from_secs(120);
const TRIES: u32 = 4;
/// Never wait longer than this for one "slow down" answer.
const LONGEST_WAIT: Duration = Duration::from_secs(120);
/// No file of Mixamo's comes near this size.
const LARGEST_FILE: u64 = 1 << 30;

pub const LOGIN_RAN_OUT: &str = "Mixamo no longer accepts the login. Log in again, then start the download again. It carries on where it stopped.";

#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    /// Stops the whole run, instead of failing every animation one by one.
    Fatal(String),
    /// Stop was pressed.
    Stopped,
    /// Mixamo answered with an error number.
    Status { what: &'static str, code: u16 },
    Other(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Fatal(m) | Error::Other(m) => f.write_str(m),
            Error::Stopped => f.write_str("Stopped"),
            Error::Status { what, code } => write!(f, "{what}: Mixamo answered with error {code}"),
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Error {
        Error::Other(e.to_string())
    }
}

/// Asked for a new login when the one it is given ran out. Waits until there is one, or until Stop is pressed. `None` means
/// there won't be one.
pub type Renew = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// The login of a run. It can be replaced while the run is going.
#[derive(Clone, Default)]
pub struct Token(Arc<Mutex<String>>);

impl Token {
    pub fn new(token: &str) -> Token {
        Token(Arc::new(Mutex::new(token.to_owned())))
    }

    pub fn get(&self) -> String {
        self.0.lock().unwrap().clone()
    }

    pub fn set(&self, token: &str) {
        *self.0.lock().unwrap() = token.to_owned();
    }
}

/// One brake for all calls. After "too many requests" they go out one by one, with a gap that shrinks again slowly.
#[derive(Default)]
struct Pace {
    gap: Duration,
    until: Option<Instant>,
    last: Option<Instant>,
}

#[derive(Default)]
struct Renewing {
    /// A login that couldn't be renewed, so nobody asks again for it.
    given_up: Option<String>,
}

pub struct Web {
    agent: ureq::Agent,
    site: String,
    pub stop: Stop,
    token: Token,
    renew: Option<Renew>,
    renewing: Mutex<Renewing>,
    pace: Mutex<Pace>,
    on_slow: Box<dyn Fn(Duration) + Send + Sync>,
}

struct Answer {
    code: u16,
    retry_after: Option<u64>,
    body: Vec<u8>,
}

#[derive(Clone)]
struct Ask {
    url: String,
    body: Option<String>,
    token: Option<String>,
    limit: Duration,
}

impl Web {
    pub fn new(site: &str, token: Token, stop: Stop, renew: Option<Renew>, on_slow: impl Fn(Duration) + Send + Sync + 'static) -> Web {
        let mut setup = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .tls_config(ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build())
            .user_agent(concat!("MixamoDownloaderSorter/", env!("CARGO_PKG_VERSION")));
        // The made-up Mixamo of the tests is on this computer, where no proxy can reach it.
        if site.starts_with("http://127.0.0.1:") {
            setup = setup.proxy(None);
        }
        Web {
            agent: setup.build().into(),
            site: site.to_owned(),
            stop,
            token,
            renew,
            renewing: Mutex::default(),
            pace: Mutex::default(),
            on_slow: Box::new(on_slow),
        }
    }

    pub fn gap(&self) -> Duration {
        self.pace.lock().unwrap().gap
    }

    /// Waits. An error when Stop was pressed.
    pub fn sleep(&self, time: Duration) -> Result<(), Error> {
        if self.stop.sleep(time) { Ok(()) } else { Err(Error::Stopped) }
    }

    fn keep_pace(&self) -> Result<(), Error> {
        let wait = {
            let mut p = self.pace.lock().unwrap();
            let now = Instant::now();
            let spaced = p.last.filter(|_| !p.gap.is_zero()).map(|l| l + p.gap / 4);
            let next = [Some(now), p.until, spaced].into_iter().flatten().max().unwrap();
            p.last = Some(next);
            next - now
        };
        if wait.is_zero() { Ok(()) } else { self.sleep(wait) }
    }

    fn slow_down(&self, asked: Duration) {
        let wait = {
            let mut p = self.pace.lock().unwrap();
            p.gap = (p.gap * 2).clamp(Duration::from_secs(1), Duration::from_secs(20));
            let wait = asked.max(p.gap);
            p.until = p.until.max(Some(Instant::now() + wait));
            wait
        };
        (self.on_slow)(wait);
    }

    /// Calls Mixamo and reads its answer as JSON. Ends at once when Stop is pressed.
    pub fn json(&self, what: &'static str, path: &str, body: Option<&Value>, tries: u32) -> Result<Value, Error> {
        let answer = self.call(what, path, body, tries)?;
        if !(200..300).contains(&answer.code) {
            return Err(Error::Status { what, code: answer.code });
        }
        serde_json::from_slice(&answer.body).map_err(|_| Error::Other(format!("{what}: Mixamo's answer could not be read")))
    }

    fn call(&self, what: &'static str, path: &str, body: Option<&Value>, tries: u32) -> Result<Answer, Error> {
        let (mut last, mut renewed, mut round) = (Error::Stopped, false, 0);
        while round < tries {
            round += 1;
            if self.stop.stopped() {
                return Err(Error::Stopped);
            }
            self.keep_pace()?;
            let token = self.token.get();
            let ask = Ask { url: format!("{}/api/v1/{path}", self.site), body: body.map(Value::to_string), token: Some(token.clone()), limit: CALL_LIMIT };
            let answer = match self.send_unless_stopped(ask) {
                Ok(a) => a,
                Err(Error::Stopped) => return Err(Error::Stopped),
                Err(e) => {
                    last = Error::Other(format!("{what}: {e}"));
                    if round < tries {
                        self.sleep(Duration::from_millis(1500) * round)?;
                    }
                    continue;
                }
            };
            match answer.code {
                401 | 403 => {
                    // Another call may already have got a new login. Then just try again with it.
                    if self.token.get() == token {
                        if renewed || !self.renew_login(&token) {
                            return Err(if self.stop.stopped() { Error::Stopped } else { Error::Fatal(LOGIN_RAN_OUT.into()) });
                        }
                        renewed = true;
                    }
                    round -= 1;
                }
                429 | 500.. => {
                    last = Error::Status { what, code: answer.code };
                    let wait = answer.retry_after.map_or(Duration::from_secs(3) * round, Duration::from_secs).min(LONGEST_WAIT);
                    if answer.code == 429 {
                        self.slow_down(wait);
                    } else if round < tries {
                        self.sleep(wait)?;
                    }
                }
                code => {
                    if (200..300).contains(&code) {
                        let mut p = self.pace.lock().unwrap();
                        p.gap = if p.gap < Duration::from_millis(50) { Duration::ZERO } else { p.gap.mul_f32(0.9) };
                    }
                    return Ok(answer);
                }
            }
        }
        Err(last)
    }

    /// Gets a new login in place of this one. Calls that come here together share one request.
    fn renew_login(&self, old: &str) -> bool {
        let Some(renew) = &self.renew else { return false };
        let mut state = self.renewing.lock().unwrap();
        if self.token.get() != old {
            return true;
        }
        if state.given_up.as_deref() == Some(old) {
            return false;
        }
        match renew(old) {
            Some(fresh) => {
                self.token.set(&fresh);
                true
            }
            None => {
                state.given_up = Some(old.to_owned());
                false
            }
        }
    }

    /// The call runs on a thread of its own, so that Stop doesn't have to wait for Mixamo.
    fn send_unless_stopped(&self, ask: Ask) -> Result<Answer, Error> {
        let ((send, wait), agent) = (channel(), self.agent.clone());
        std::thread::spawn(move || send.send(request(&agent, &ask)));
        loop {
            match wait.recv_timeout(Duration::from_millis(40)) {
                Ok(r) => return r,
                Err(RecvTimeoutError::Timeout) if self.stop.stopped() => return Err(Error::Stopped),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(Error::Other("the call ended by itself".into())),
            }
        }
    }

    /// Downloads a file that Mixamo made ready. A file already on its way is finished even when Stop is pressed.
    pub fn file(&self, what: &'static str, url: &str, tries: u32) -> Result<Vec<u8>, Error> {
        let limit = if what == "Download" { FILE_LIMIT } else { CALL_LIMIT };
        let mut last = Error::Stopped;
        for round in 1..=tries {
            match request(&self.agent, &Ask { url: url.to_owned(), body: None, token: None, limit }) {
                Ok(a) if (200..300).contains(&a.code) && a.body.is_empty() => return Err(Error::Other(format!("{what}: the file is empty"))),
                Ok(a) if (200..300).contains(&a.code) => return Ok(a.body),
                Ok(a) if a.code == 429 || a.code >= 500 => {
                    last = Error::Status { what, code: a.code };
                    if round == tries {
                        break;
                    }
                    self.sleep(a.retry_after.map_or(Duration::from_secs(3) * round, Duration::from_secs).min(LONGEST_WAIT))?;
                }
                Ok(a) => return Err(Error::Status { what, code: a.code }),
                Err(e) => {
                    last = Error::Other(format!("{what}: {e}"));
                    if round < tries {
                        self.sleep(Duration::from_millis(1500) * round)?;
                    }
                }
            }
        }
        Err(last)
    }
}

fn request(agent: &ureq::Agent, ask: &Ask) -> Result<Answer, Error> {
    let headers = |token: &str| {
        [("Accept", "application/json".to_owned()), ("Content-Type", "application/json".into()), ("X-Api-Key", "mixamo2".into()), ("Authorization", format!("Bearer {token}"))]
    };
    let got = match &ask.body {
        Some(b) => {
            let mut r = agent.post(&ask.url).header("X-Requested-With", "XMLHttpRequest");
            for (k, v) in ask.token.iter().flat_map(|t| headers(t)) {
                r = r.header(k, v);
            }
            r.config().timeout_global(Some(ask.limit)).build().send(b.as_str())
        }
        None => {
            let mut r = agent.get(&ask.url);
            for (k, v) in ask.token.iter().flat_map(|t| headers(t)) {
                r = r.header(k, v);
            }
            r.config().timeout_global(Some(ask.limit)).build().call()
        }
    };
    let plain = |e: ureq::Error| match e {
        ureq::Error::Timeout(_) => Error::Other("no answer in time".into()),
        ureq::Error::HostNotFound => Error::Other("the site could not be found. Is this computer online?".into()),
        e => Error::Other(e.to_string()),
    };
    let mut got = got.map_err(plain)?;
    let retry_after = got.headers().get("retry-after").and_then(|v| v.to_str().ok()?.trim().parse().ok());
    let mut body = vec![];
    got.body_mut().as_reader().take(LARGEST_FILE).read_to_end(&mut body).map_err(|e| Error::Other(format!("the download was cut off ({e})")))?;
    Ok(Answer { code: got.status().as_u16(), retry_after, body })
}

pub const USUAL_TRIES: u32 = TRIES;
