//! The Stop button: a signal that every wait in a run listens to.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Default)]
pub struct Stop(Arc<Inner>);

#[derive(Default)]
struct Inner {
    flag: AtomicBool,
    lock: Mutex<()>,
    bell: Condvar,
}

impl Stop {
    pub fn new() -> Stop {
        Stop::default()
    }

    pub fn stop(&self) {
        self.0.flag.store(true, Ordering::SeqCst);
        let _hold = self.0.lock.lock().unwrap();
        self.0.bell.notify_all();
    }

    pub fn stopped(&self) -> bool {
        self.0.flag.load(Ordering::SeqCst)
    }

    /// Waits this long. False when Stop ended the wait.
    pub fn sleep(&self, time: Duration) -> bool {
        let end = Instant::now() + time;
        let mut hold = self.0.lock.lock().unwrap();
        loop {
            if self.stopped() {
                return false;
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return true;
            }
            hold = self.0.bell.wait_timeout(hold, left).unwrap().0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stop_ends_a_wait_at_once() {
        let (stop, start) = (Stop::new(), Instant::now());
        let other = stop.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            other.stop();
        });
        assert!(!stop.sleep(Duration::from_secs(60)));
        assert!(start.elapsed() < Duration::from_secs(10));
        assert!(!stop.sleep(Duration::ZERO));
    }
}
