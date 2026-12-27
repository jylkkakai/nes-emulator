//! Converts one value per clock cycle to an audio sample rate.

use std::f64::consts::PI;

/// Length of the low-pass filter in clock cycles, a multiple of [`LANES`].
const LENGTH: usize = 512;
const LANES: usize = 8;

#[derive(Clone, Debug)]
pub(super) struct Resampler {
    filter: Vec<f32>,
    /// The last inputs, stored twice so that a run of them is always contiguous.
    history: Vec<f32>,
    position: usize,
    /// Output samples per clock cycle, and the time since the last one.
    step: f64,
    phase: f64,
    previous: f32,
    pub(super) samples: Vec<f32>,
}

impl Resampler {
    /// Starts as if the input had been `level` forever.
    pub(super) fn new(sample_rate: f64, clock_hz: f64, level: f32) -> Self {
        // A windowed sinc that is half as strong at the cutoff frequency. What folds back from
        // above half the sample rate then lands above most people's hearing.
        let cutoff = (sample_rate * 0.42).min(20_000.0) / clock_hz;
        let mut filter: Vec<f64> = (0..LENGTH)
            .map(|i| {
                let x = i as f64 - (LENGTH - 1) as f64 / 2.0;
                let angle = 2.0 * PI * i as f64 / (LENGTH - 1) as f64;
                let window = 0.42 - 0.5 * angle.cos() + 0.08 * (2.0 * angle).cos();
                (2.0 * PI * cutoff * x).sin() / (PI * x) * window
            })
            .collect();
        let sum: f64 = filter.iter().sum();
        filter.iter_mut().for_each(|value| *value /= sum);
        Resampler {
            filter: filter.into_iter().map(|value| value as f32).collect(),
            history: vec![level; LENGTH * 2],
            position: 0,
            step: sample_rate / clock_hz,
            phase: 0.0,
            previous: level,
            samples: Vec::new(),
        }
    }

    pub(super) fn set_rate(&mut self, sample_rate: f64, clock_hz: f64) {
        self.step = sample_rate / clock_hz;
    }

    pub(super) fn push(&mut self, value: f32) {
        self.history[self.position] = value;
        self.history[self.position + LENGTH] = value;
        self.position = (self.position + 1) % LENGTH;

        // A sample usually falls between two cycles, so it is interpolated.
        self.phase += self.step;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
            let current = self.filtered();
            let late = (self.phase / self.step) as f32;
            self.samples
                .push(current + (self.previous - current) * late);
        } else if self.phase + self.step >= 1.0 {
            self.previous = self.filtered();
        }
    }

    fn filtered(&self) -> f32 {
        let inputs = &self.history[self.position..self.position + LENGTH];
        let mut sums = [0.0; LANES];
        let (inputs, _) = inputs.as_chunks::<LANES>();
        let (filter, _) = self.filter.as_chunks::<LANES>();
        for (a, b) in inputs.iter().zip(filter) {
            for i in 0..LANES {
                sums[i] += a[i] * b[i];
            }
        }
        sums.iter().sum()
    }
}
