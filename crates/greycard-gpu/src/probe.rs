//! A measuring probe for the speed experiments: where a device op's
//! wall time goes, as time waiting for queued work (compute), time
//! copying back to the host (read back), and time handing bytes to
//! the queue (upload).
//!
//! Off unless `GREYCARD_PROBE` is set. When on, every read back first
//! waits for everything submitted so far, so the wait that follows is
//! the copy's alone; that changes when the waits happen and not what
//! is computed.

use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

/// Whether the probe is on, read once.
pub fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("GREYCARD_PROBE").is_some())
}

/// One kind of time: seconds, bytes moved, and how many times.
#[derive(Debug, Clone, Copy, Default)]
pub struct Entry {
    pub seconds: f64,
    pub bytes: u64,
    pub count: u32,
}

fn table() -> &'static Mutex<BTreeMap<&'static str, Entry>> {
    static TABLE: OnceLock<Mutex<BTreeMap<&'static str, Entry>>> = OnceLock::new();
    TABLE.get_or_init(|| Mutex::new(BTreeMap::new()))
}

/// Add to a kind's total.
pub fn add(kind: &'static str, seconds: f64, bytes: u64) {
    if !on() {
        return;
    }
    let mut t = table().lock().unwrap_or_else(|e| e.into_inner());
    let e = t.entry(kind).or_default();
    e.seconds += seconds;
    e.bytes += bytes;
    e.count += 1;
}

/// Time `f` under `kind` when the probe is on.
pub fn time<T>(kind: &'static str, bytes: u64, f: impl FnOnce() -> T) -> T {
    if !on() {
        return f();
    }
    let started = Instant::now();
    let out = f();
    add(kind, started.elapsed().as_secs_f64(), bytes);
    out
}

/// The totals since the last take, emptied.
pub fn take() -> Vec<(&'static str, Entry)> {
    let mut t = table().lock().unwrap_or_else(|e| e.into_inner());
    std::mem::take(&mut *t).into_iter().collect()
}

/// Whether marks are kept ([`record_marks`]): off unless a harness
/// asks, and apart from `GREYCARD_PROBE`, which changes how the ops
/// submit.
static MARKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn marks() -> &'static Mutex<Vec<(Instant, &'static str)>> {
    static MARKS: OnceLock<Mutex<Vec<(Instant, &'static str)>>> = OnceLock::new();
    MARKS.get_or_init(|| Mutex::new(Vec::new()))
}

/// Keep the marks from now on, or stop: for a harness that asks which
/// stage of a develop a frame of the window fell in.
pub fn record_marks(on: bool) {
    MARKING.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// A stage begins now. Nothing unless marks are kept.
pub fn mark(name: &'static str) {
    if MARKING.load(std::sync::atomic::Ordering::Relaxed) {
        marks()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((Instant::now(), name));
    }
}

/// The marks since the last take, in order, emptied.
pub fn take_marks() -> Vec<(Instant, &'static str)> {
    std::mem::take(&mut *marks().lock().unwrap_or_else(|e| e.into_inner()))
}
