
use std::num::NonZero;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use rodio::Source;
use rodio::source::SeekError;

pub const BANDS: usize = 10;
pub const FREQUENCIES: [f32; BANDS] = [
    31.25, 62.5, 125., 250., 500., 1_000., 2_000., 4_000., 8_000., 16_000.,
];
pub const MIN_GAIN: f32 = -12.;
pub const MAX_GAIN: f32 = 12.;

pub type Gains = [f32; BANDS];

const Q: f32 = std::f32::consts::SQRT_2;
const RAMP: Duration = Duration::from_millis(40);
const NYQUIST_MARGIN: f32 = 0.95;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Flat,
    BassBoost,
    BassReducer,
    TrebleBoost,
    Vocal,
    Rock,
    Pop,
    Jazz,
    Classical,
    Electronic,
    Acoustic,
    Loudness,
}

impl Preset {
    pub const ALL: [Self; 12] = [
        Self::Flat,
        Self::BassBoost,
        Self::BassReducer,
        Self::TrebleBoost,
        Self::Vocal,
        Self::Rock,
        Self::Pop,
        Self::Jazz,
        Self::Classical,
        Self::Electronic,
        Self::Acoustic,
        Self::Loudness,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Flat => "flat",
            Self::BassBoost => "bass-boost",
            Self::BassReducer => "bass-reducer",
            Self::TrebleBoost => "treble-boost",
            Self::Vocal => "vocal",
            Self::Rock => "rock",
            Self::Pop => "pop",
            Self::Jazz => "jazz",
            Self::Classical => "classical",
            Self::Electronic => "electronic",
            Self::Acoustic => "acoustic",
            Self::Loudness => "loudness",
        }
    }

    pub fn gains(self) -> Gains {
        match self {
            Self::Flat => [0.; BANDS],
            Self::BassBoost => [6., 5., 4., 2.5, 1., 0., 0., 0., 0., 0.],
            Self::BassReducer => [-6., -5., -4., -2.5, -1., 0., 0., 0., 0., 0.],
            Self::TrebleBoost => [0., 0., 0., 0., 0., 1., 2.5, 4., 5., 6.],
            Self::Vocal => [-2., -3., -3., 1., 4., 4., 3., 1.5, 0., -1.5],
            Self::Rock => [5., 4., 3., 1., -0.5, -1., 0.5, 2.5, 3.5, 4.5],
            Self::Pop => [-1.5, -1., 0., 2., 4., 4., 2., 0., -1., -1.5],
            Self::Jazz => [4., 3., 1.5, 2., -1.5, -1.5, 0., 1.5, 3., 4.],
            Self::Classical => [4.5, 3.5, 3., 2.5, -1.5, -1.5, 0., 2.5, 3.5, 4.],
            Self::Electronic => [4.5, 4., 1., 0., -2., 2., 1., 1.5, 4., 5.],
            Self::Acoustic => [5., 4.5, 3.5, 1., 2., 1.5, 3.5, 4., 3.5, 2.],
            Self::Loudness => [6., 4., 0., 0., -2., 0., -1., -5., 5., 1.],
        }
    }

    pub fn matching(gains: &Gains) -> Option<Self> {
        Self::ALL.into_iter().find(|preset| {
            preset
                .gains()
                .iter()
                .zip(gains)
                .all(|(want, have)| (want - have).abs() < 0.05)
        })
    }
}

pub fn clamped(gains: &Gains) -> Gains {
    gains.map(|gain| match gain.is_finite() {
        true => gain.clamp(MIN_GAIN, MAX_GAIN),
        false => 0.,
    })
}

struct Shared {
    enabled: AtomicBool,
    gains: [AtomicU32; BANDS],
    generation: AtomicU32,
}

#[derive(Clone)]
pub struct Equalizer(Arc<Shared>);

impl Equalizer {
    pub fn new(enabled: bool, gains: &Gains) -> Self {
        let gains = clamped(gains);
        Self(Arc::new(Shared {
            enabled: AtomicBool::new(enabled),
            gains: gains.map(|gain| AtomicU32::new(gain.to_bits())),
            generation: AtomicU32::new(0),
        }))
    }

    pub fn enabled(&self) -> bool {
        self.0.enabled.load(Ordering::Relaxed)
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.0.enabled.store(enabled, Ordering::Relaxed);
        self.0.generation.fetch_add(1, Ordering::Release);
    }

    pub fn gains(&self) -> Gains {
        std::array::from_fn(|band| f32::from_bits(self.0.gains[band].load(Ordering::Relaxed)))
    }

    pub fn set_gains(&self, gains: &Gains) {
        for (slot, gain) in self.0.gains.iter().zip(clamped(gains)) {
            slot.store(gain.to_bits(), Ordering::Relaxed);
        }
        self.0.generation.fetch_add(1, Ordering::Release);
    }

    fn effective(&self) -> Gains {
        match self.enabled() {
            true => self.gains(),
            false => [0.; BANDS],
        }
    }

    fn generation(&self) -> u32 {
        self.0.generation.load(Ordering::Acquire)
    }
}

impl std::fmt::Debug for Equalizer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Equalizer")
            .field("enabled", &self.enabled())
            .field("gains", &self.gains())
            .finish()
    }
}

impl Default for Equalizer {
    fn default() -> Self {
        Self::new(false, &[0.; BANDS])
    }
}

#[derive(Clone, Copy, Default)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

impl Biquad {
    fn peaking(frequency: f32, gain_db: f32, rate: f32) -> Self {
        if gain_db == 0. || frequency >= rate / 2. * NYQUIST_MARGIN {
            return Self::identity();
        }
        let a = 10f32.powf(gain_db / 40.);
        let w0 = std::f32::consts::TAU * frequency / rate;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / (2. * Q);

        let a0 = 1. + alpha / a;
        Self {
            b0: (1. + alpha * a) / a0,
            b1: (-2. * cos) / a0,
            b2: (1. - alpha * a) / a0,
            a1: (-2. * cos) / a0,
            a2: (1. - alpha / a) / a0,
        }
    }

    fn identity() -> Self {
        Self {
            b0: 1.,
            ..Self::default()
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Delay {
    z1: f32,
    z2: f32,
}

impl Delay {
    #[inline]
    fn run(&mut self, coefficients: &Biquad, x: f32) -> f32 {
        let y = coefficients.b0 * x + self.z1;
        self.z1 = coefficients.b1 * x - coefficients.a1 * y + self.z2;
        self.z2 = coefficients.b2 * x - coefficients.a2 * y;
        y
    }
}

pub struct Equalized<I> {
    input: I,
    equalizer: Equalizer,
    seen: u32,

    current: Gains,
    target: Gains,
    step: Gains,
    frames_left: u32,
    ramp_frames: u32,

    coefficients: [Biquad; BANDS],
    delays: Vec<[Delay; BANDS]>,
    active: bool,

    channel: usize,
    channels: usize,
    rate: u32,
}

impl<I: Source> Equalized<I> {
    pub fn new(input: I, equalizer: Equalizer) -> Self {
        let current = equalizer.effective();
        let seen = equalizer.generation();
        let mut this = Self {
            input,
            equalizer,
            seen,
            current,
            target: current,
            step: [0.; BANDS],
            frames_left: 0,
            ramp_frames: 1,
            coefficients: [Biquad::identity(); BANDS],
            delays: Vec::new(),
            active: false,
            channel: 0,
            channels: 0,
            rate: 0,
        };
        this.resync();
        this
    }

    fn resync(&mut self) {
        let channels = self.input.channels().get() as usize;
        let rate = self.input.sample_rate().get();
        if channels == self.channels && rate == self.rate {
            return;
        }

        self.channels = channels;
        self.rate = rate;
        self.ramp_frames = (RAMP.as_secs_f64() * rate as f64).round().max(1.) as u32;
        self.frames_left = self.frames_left.min(self.ramp_frames);
        self.delays = vec![[Delay::default(); BANDS]; channels];
        self.recompute();
    }

    fn recompute(&mut self) {
        let rate = self.rate as f32;
        for (band, coefficients) in self.coefficients.iter_mut().enumerate() {
            *coefficients = Biquad::peaking(FREQUENCIES[band], self.current[band], rate);
        }
        self.active = self.current.iter().any(|gain| *gain != 0.);
    }

    fn advance(&mut self) {
        let generation = self.equalizer.generation();
        if generation != self.seen {
            self.seen = generation;
            let target = self.equalizer.effective();
            if target != self.target {
                self.target = target;
                self.frames_left = self.ramp_frames;
                for ((step, goal), now) in self.step.iter_mut().zip(target).zip(self.current) {
                    *step = (goal - now) / self.ramp_frames as f32;
                }
            }
        }

        if self.frames_left == 0 {
            return;
        }
        self.frames_left -= 1;
        match self.frames_left {
            0 => self.current = self.target,
            _ => {
                for (now, step) in self.current.iter_mut().zip(self.step) {
                    *now += step;
                }
            }
        }
        self.recompute();
    }
}

impl<I: Source> Iterator for Equalized<I> {
    type Item = f32;

    fn next(&mut self) -> Option<Self::Item> {
        let sample = self.input.next()?;

        if self.channel == 0 {
            self.resync();
            self.advance();
        }

        let output = match self.active {
            true => {
                let delays = &mut self.delays[self.channel];
                self.coefficients
                    .iter()
                    .zip(delays.iter_mut())
                    .fold(sample, |x, (coefficients, delay)| {
                        delay.run(coefficients, x)
                    })
            }
            false => sample,
        };

        self.channel += 1;
        if self.channel >= self.channels {
            self.channel = 0;
        }

        Some(output)
    }
}

impl<I: Source> Source for Equalized<I> {
    fn current_span_len(&self) -> Option<usize> {
        self.input.current_span_len()
    }

    fn channels(&self) -> NonZero<u16> {
        self.input.channels()
    }

    fn sample_rate(&self) -> NonZero<u32> {
        self.input.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.input.total_duration()
    }

    fn try_seek(&mut self, position: Duration) -> Result<(), SeekError> {
        self.input.try_seek(position)?;
        for delays in &mut self.delays {
            *delays = [Delay::default(); BANDS];
        }
        Ok(())
    }
}
