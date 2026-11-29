//! Crossfade and skip silence: the settings the engine reads live, and the two pieces of maths
//! it applies to decoded samples.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

/// The longest crossfade the settings offer, in seconds.
pub const MAX_CROSSFADE: u32 = 12;
/// A frame whose loudest channel stays under this, about -50 dBFS, counts as silent.
const SILENCE: f32 = 0.003_162;
/// How long a silent stretch plays before the rest of it is dropped.
const SILENCE_HOLD: Duration = Duration::from_millis(300);

/// Crossfade length and skip silence, shared between the settings and every running engine the
/// way `Equalizer` is, so a change applies from the next track without a restart.
#[derive(Clone, Debug, Default)]
pub struct Blend {
    crossfade: Arc<AtomicU32>,
    skip_silence: Arc<AtomicBool>,
}

impl Blend {
    pub fn new(crossfade: u32, skip_silence: bool) -> Self {
        let blend = Self::default();
        blend.set_crossfade(crossfade);
        blend.set_skip_silence(skip_silence);
        blend
    }

    /// How long one track overlaps the next, zero when crossfade is off.
    pub fn crossfade(&self) -> Duration {
        Duration::from_secs(self.crossfade.load(Ordering::Relaxed).into())
    }

    pub fn crossfade_secs(&self) -> u32 {
        self.crossfade.load(Ordering::Relaxed)
    }

    pub fn set_crossfade(&self, secs: u32) {
        self.crossfade
            .store(secs.min(MAX_CROSSFADE), Ordering::Relaxed);
    }

    pub fn skip_silence(&self) -> bool {
        self.skip_silence.load(Ordering::Relaxed)
    }

    pub fn set_skip_silence(&self, on: bool) {
        self.skip_silence.store(on, Ordering::Relaxed);
    }
}

/// The equal-power gains at `t` (0 to 1) through a crossfade: what the track ending is
/// multiplied by, then what the track starting is. Their squares always add up to one, so the
/// overlap is as loud as either track alone.
pub(crate) fn equal_power(t: f32) -> (f32, f32) {
    let angle = t.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2;
    (angle.cos(), angle.sin())
}

/// Counts silent frames and says which ones to drop. A track starts as if a long silence had
/// just played, so its leading silence is dropped at once.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Gate {
    silent: u64,
    hold: u64,
}

impl Gate {
    pub(crate) fn new(rate: u32) -> Self {
        let hold = (SILENCE_HOLD.as_secs_f64() * f64::from(rate)) as u64;
        Self { silent: hold, hold }
    }

    /// Whether to drop this frame, judged on the raw decoded samples of its channels.
    pub(crate) fn drop(&mut self, frame: &[f32]) -> bool {
        match frame.iter().all(|sample| sample.abs() < SILENCE) {
            true => self.silent = self.silent.saturating_add(1),
            false => self.silent = 0,
        }
        self.silent > self.hold
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_power_keeps_the_level() {
        for step in 0..=10 {
            let (out, inn) = equal_power(step as f32 / 10.0);
            assert!((out * out + inn * inn - 1.0).abs() < 1e-5);
        }
        assert_eq!(equal_power(0.0), (1.0, 0.0));
    }

    #[test]
    fn the_gate_drops_leading_silence_and_long_gaps_only() {
        // 10 frames a second, so the hold is 3 frames
        let mut gate = Gate::new(10);
        assert!(gate.drop(&[0.0, 0.0]), "leading silence goes at once");
        assert!(!gate.drop(&[0.5, 0.0]));
        let gap: Vec<bool> = (0..5).map(|_| gate.drop(&[0.001, -0.001])).collect();
        assert_eq!(gap, [false, false, false, true, true]);
        assert!(!gate.drop(&[0.0, 0.2]));
    }
}
