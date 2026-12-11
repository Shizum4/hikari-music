
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

pub const MAX_CROSSFADE: u32 = 12;
const SILENCE: f32 = 0.003_162;
const SILENCE_HOLD: Duration = Duration::from_millis(300);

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

pub(crate) fn equal_power(t: f32) -> (f32, f32) {
    let angle = t.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2;
    (angle.cos(), angle.sin())
}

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
        let mut gate = Gate::new(10);
        assert!(gate.drop(&[0.0, 0.0]), "leading silence goes at once");
        assert!(!gate.drop(&[0.5, 0.0]));
        let gap: Vec<bool> = (0..5).map(|_| gate.drop(&[0.001, -0.001])).collect();
        assert_eq!(gap, [false, false, false, true, true]);
        assert!(!gate.drop(&[0.0, 0.2]));
    }
}
