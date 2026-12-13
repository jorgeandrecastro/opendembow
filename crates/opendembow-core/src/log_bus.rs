//! Hidden bridge publishing log lines from any thread (audio callback included) to the UI's
//! log console. Publishing never blocks: if the UI is draining the queue right now, the line
//! is dropped rather than stalling the real-time thread. Lines are also mirrored to stderr by
//! the publishers that already print there (the audio error callback, stream startup), so a
//! terminal run shows the same diagnostics.

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

const MAX_LINES: usize = 500;

static QUEUE: OnceLock<Mutex<VecDeque<String>>> = OnceLock::new();
static START: OnceLock<Instant> = OnceLock::new();

fn queue() -> &'static Mutex<VecDeque<String>> {
    QUEUE.get_or_init(|| Mutex::new(VecDeque::new()))
}

fn stamp() -> String {
    let t = START.get_or_init(Instant::now).elapsed().as_secs_f64();
    format!("[{t:6.1}s]")
}

/// Publishes one log line for the UI console. Safe to call from the audio callback:
/// it never blocks (the line is dropped if the queue is being drained) and does no I/O.
pub fn publish(msg: &str) {
    let line = format!("{} {msg}", stamp());
    if let Ok(mut q) = queue().try_lock() {
        if q.len() >= MAX_LINES {
            q.pop_front();
        }
        q.push_back(line);
    }
}

/// Takes every queued line (oldest first). Called once per UI frame.
pub fn drain() -> Vec<String> {
    match queue().lock() {
        Ok(mut q) => q.drain(..).collect(),
        Err(poisoned) => poisoned.into_inner().drain(..).collect(),
    }
}
