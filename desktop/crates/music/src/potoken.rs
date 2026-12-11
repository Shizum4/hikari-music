
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const KEEP: Duration = Duration::from_secs(6 * 60 * 60);
const SOONEST: Duration = Duration::from_secs(5);
const SLOWEST: Duration = Duration::from_secs(5 * 60);

#[derive(Default)]
struct Shared {
    wanted: Option<String>,
    minted: HashMap<String, Minted>,
}

struct Minted {
    token: Option<String>,
    at: Instant,
    failures: u32,
}

fn shared() -> &'static Mutex<Shared> {
    static SHARED: OnceLock<Mutex<Shared>> = OnceLock::new();
    SHARED.get_or_init(Mutex::default)
}

pub fn token(binding: &str) -> Option<String> {
    let mut shared = shared().lock().ok()?;
    if let Some(minted) = shared.minted.get(binding) {
        let kept = match minted.token.is_some() {
            true => KEEP,
            false => hold(minted.failures),
        };
        if minted.at.elapsed() < kept {
            return minted.token.clone();
        }
    }
    shared.wanted = Some(binding.to_string());
    None
}

pub fn wanted() -> Option<String> {
    shared().lock().ok()?.wanted.take()
}

pub fn give(binding: &str, token: String) {
    let Ok(mut shared) = shared().lock() else {
        return;
    };
    shared.minted.insert(
        binding.to_string(),
        Minted {
            token: Some(token),
            at: Instant::now(),
            failures: 0,
        },
    );
}

pub fn failed(binding: &str) {
    let Ok(mut shared) = shared().lock() else {
        return;
    };
    let failures = shared
        .minted
        .get(binding)
        .map_or(0, |minted| minted.failures);
    shared.minted.insert(
        binding.to_string(),
        Minted {
            token: None,
            at: Instant::now(),
            failures: failures.saturating_add(1),
        },
    );
}

fn hold(failures: u32) -> Duration {
    let doublings = failures.saturating_sub(1).min(16);
    SOONEST.saturating_mul(1u32 << doublings).min(SLOWEST)
}
