//! Downloads in the background, a few at a time.

use crate::stop::Stop;
use crate::web::Error;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// How long files already on their way get to finish after Stop.
const AFTER_STOP: Duration = Duration::from_secs(20);

#[derive(Default)]
struct State {
    busy: usize,
    /// The first error that has to stop the run.
    fatal: Option<Error>,
}

pub struct Pool {
    most: usize,
    stop: Stop,
    state: Arc<(Mutex<State>, Condvar)>,
}

/// Counts a task as over, also when it crashed.
struct Over(Arc<(Mutex<State>, Condvar)>);

impl Drop for Over {
    fn drop(&mut self) {
        self.0.0.lock().unwrap().busy -= 1;
        self.0.1.notify_all();
    }
}

impl Pool {
    pub fn new(most: usize, stop: Stop) -> Pool {
        Pool { most, stop, state: Arc::default() }
    }

    /// Runs a task as soon as there is room.
    pub fn add(&self, task: impl FnOnce() -> Result<(), Error> + Send + 'static) {
        if !self.wait_for(self.most - 1) {
            return;
        }
        self.state.0.lock().unwrap().busy += 1;
        let over = Over(self.state.clone());
        std::thread::spawn(move || {
            if let Err(e @ Error::Fatal(_)) = task() {
                over.0.0.lock().unwrap().fatal.get_or_insert(e);
            }
        });
    }

    /// Waits until no more than this many are left. False when Stop was pressed and they took too long.
    fn wait_for(&self, left: usize) -> bool {
        let mut state = self.state.0.lock().unwrap();
        let mut end = None;
        while state.busy > left {
            if self.stop.stopped() && Instant::now() > *end.get_or_insert_with(|| Instant::now() + AFTER_STOP) {
                return false;
            }
            state = self.state.1.wait_timeout(state, Duration::from_millis(100)).unwrap().0;
        }
        true
    }

    /// Waits for everything that is still going. False when something was left behind after Stop.
    pub fn finish(&self) -> bool {
        self.wait_for(0)
    }

    pub fn check(&self) -> Result<(), Error> {
        self.state.0.lock().unwrap().fatal.take().map_or(Ok(()), Err)
    }
}
