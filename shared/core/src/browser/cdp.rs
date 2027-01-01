//! Talks to the browser: JSON messages with a zero byte after each.

use serde_json::{Value, json};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

#[derive(Debug, PartialEq)]
pub enum Trouble {
    /// The browser is gone.
    Gone,
    /// No answer in time.
    Silent,
    /// The browser said no, for example because the page just closed.
    Refused(String),
}

pub struct Cdp {
    out: Box<dyn Write + Send>,
    inbox: Receiver<Value>,
    events: VecDeque<Value>,
    last: u64,
}

impl Cdp {
    pub fn new(out: impl Write + Send + 'static, answers: impl Read + Send + 'static) -> Cdp {
        let (send, inbox) = channel();
        std::thread::spawn(move || {
            let mut answers = BufReader::new(answers);
            let mut text = vec![];
            while matches!(answers.read_until(0, &mut text), Ok(n) if n > 0) {
                text.pop();
                if let Ok(v) = serde_json::from_slice(&text)
                    && send.send(v).is_err()
                {
                    return;
                }
                text.clear();
            }
        });
        Cdp { out: Box::new(out), inbox, events: VecDeque::new(), last: 0 }
    }

    /// Sends a command and waits for its answer. `page` names the page it is for; without one it's for the browser.
    pub fn call(&mut self, page: Option<&str>, method: &str, params: Value, wait: Duration) -> Result<Value, Trouble> {
        self.last += 1;
        let id = self.last;
        let mut message = json!({ "id": id, "method": method, "params": params });
        if let Some(p) = page {
            message["sessionId"] = p.into();
        }
        let mut text = message.to_string().into_bytes();
        text.push(0);
        self.out.write_all(&text).and_then(|()| self.out.flush()).map_err(|_| Trouble::Gone)?;
        let end = Instant::now() + wait;
        eprintln!("    > {method}");
        loop {
            let mut v = self.receive(end).inspect_err(|e| eprintln!("    {method}: {e:?}"))?;
            if v["params"]["targetInfo"]["type"] == "page" || v["id"].as_u64() == Some(id) { eprintln!("    < {v}"); }
            if v["id"].as_u64() == Some(id) {
                if let Some(e) = v.get("error") {
                    return Err(Trouble::Refused(e["message"].as_str().unwrap_or("unknown reason").into()));
                }
                return Ok(v["result"].take());
            }
            if v.get("method").is_some() {
                self.events.push_back(v);
            }
        }
    }

    fn receive(&mut self, end: Instant) -> Result<Value, Trouble> {
        self.inbox.recv_timeout(end.saturating_duration_since(Instant::now())).map_err(|e| match e {
            RecvTimeoutError::Timeout => Trouble::Silent,
            RecvTimeoutError::Disconnected => Trouble::Gone,
        })
    }

    /// The next thing the browser tells by itself. `Silent` when nothing came in this time.
    pub fn event(&mut self, wait: Duration) -> Result<Value, Trouble> {
        if let Some(e) = self.events.pop_front() {
            return Ok(e);
        }
        let end = Instant::now() + wait;
        loop {
            let v = self.receive(end)?;
            if v.get("method").is_some() {
                return Ok(v);
            }
        }
    }
}
