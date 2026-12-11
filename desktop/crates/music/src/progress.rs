
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

static CURRENT: AtomicU64 = AtomicU64::new(0);
static RUNNING: AtomicBool = AtomicBool::new(false);
static WALKING: AtomicBool = AtomicBool::new(true);
static INTERRUPTED: AtomicBool = AtomicBool::new(false);
static FOUND: AtomicUsize = AtomicUsize::new(0);
static READ: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub read: usize,
    pub found: usize,
    pub walking: bool,
}

impl Progress {
    pub fn percent(&self) -> Option<u8> {
        match (self.walking, self.found) {
            (false, found) if found > 0 => Some(((self.read.min(found) * 100) / found) as u8),
            _ => None,
        }
    }
}

pub fn scanning() -> Option<Progress> {
    RUNNING.load(Ordering::Relaxed).then(|| Progress {
        read: READ.load(Ordering::Relaxed),
        found: FOUND.load(Ordering::Relaxed),
        walking: WALKING.load(Ordering::Relaxed),
    })
}

pub fn cancel() {
    CURRENT.fetch_add(1, Ordering::Relaxed);
    if RUNNING.swap(false, Ordering::Relaxed) {
        INTERRUPTED.store(true, Ordering::Relaxed);
    }
}

pub fn interrupted() -> bool {
    INTERRUPTED.load(Ordering::Relaxed)
}

pub(crate) fn start() -> Scan {
    let id = CURRENT.fetch_add(1, Ordering::Relaxed) + 1;
    FOUND.store(0, Ordering::Relaxed);
    READ.store(0, Ordering::Relaxed);
    WALKING.store(true, Ordering::Relaxed);
    INTERRUPTED.store(false, Ordering::Relaxed);
    RUNNING.store(true, Ordering::Relaxed);
    Scan { id }
}

pub(crate) struct Scan {
    id: u64,
}

impl Scan {
    pub fn live(&self) -> bool {
        CURRENT.load(Ordering::Relaxed) == self.id
    }

    pub fn walking(&self, entries: usize) {
        FOUND.store(entries, Ordering::Relaxed);
    }

    pub fn found(&self, entries: usize) {
        FOUND.store(entries, Ordering::Relaxed);
        WALKING.store(false, Ordering::Relaxed);
    }

    pub fn read(&self) {
        READ.fetch_add(1, Ordering::Relaxed);
    }
}

impl Drop for Scan {
    fn drop(&mut self) {
        if self.live() {
            RUNNING.store(false, Ordering::Relaxed);
        }
    }
}
