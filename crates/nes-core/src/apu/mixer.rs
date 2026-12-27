//! Adds up the channels. The chip does this with resistors, so channels make each other quieter.
//! The formulas are from the NESdev wiki, "APU Mixer".

use super::resampler::Resampler;
use std::f32::consts::TAU;

#[derive(Clone, Debug)]
pub(super) struct Mixer {
    inputs: [u8; 5],
    level: f32,
    resampler: Resampler,
    filters: [Filter; 3],
}

impl Mixer {
    /// Starts silently, however high the channels' outputs are at the moment.
    pub(super) fn new(sample_rate: f64, clock_hz: f64, inputs: [u8; 5]) -> Self {
        let rate = sample_rate as f32;
        let level = mix(inputs);
        Mixer {
            inputs,
            level,
            resampler: Resampler::new(sample_rate, clock_hz, level),
            // The console's output circuit.
            filters: [
                Filter::high_pass(90.0, rate, level),
                Filter::high_pass(440.0, rate, 0.0),
                Filter::low_pass(14_000.0, rate, 0.0),
            ],
        }
    }

    pub(super) fn set_rate(&mut self, sample_rate: f64, clock_hz: f64) {
        self.resampler.set_rate(sample_rate, clock_hz);
    }

    /// Takes the channels' outputs in one CPU cycle: both pulses, triangle, noise and DMC.
    pub(super) fn push(&mut self, inputs: [u8; 5]) {
        if inputs != self.inputs {
            self.inputs = inputs;
            self.level = mix(inputs);
        }
        self.resampler.push(self.level);
    }

    pub(super) fn take_samples(&mut self) -> Vec<f32> {
        let mut samples = std::mem::take(&mut self.resampler.samples);
        for sample in &mut samples {
            for filter in &mut self.filters {
                *sample = filter.next(*sample);
            }
            *sample = sample.clamp(-1.0, 1.0);
        }
        samples
    }
}

/// The voltage at the chip's output, from 0 to 1.
pub(super) fn mix(inputs: [u8; 5]) -> f32 {
    let [pulse_1, pulse_2, triangle, noise, dmc] = inputs.map(f32::from);
    // Without input, the division by zero gives infinity and so 0 at the end.
    let pulses = 95.88 / (8128.0 / (pulse_1 + pulse_2) + 100.0);
    let others = triangle / 8227.0 + noise / 12241.0 + dmc / 22638.0;
    pulses + 159.79 / (1.0 / others + 100.0)
}

/// A capacitor and a resistor.
#[derive(Clone, Debug)]
struct Filter {
    factor: f32,
    low: f32,
    high_pass: bool,
}

impl Filter {
    /// Starts as if the input had been `level` forever.
    fn low_pass(frequency: f32, sample_rate: f32, level: f32) -> Self {
        Filter {
            factor: 1.0 - (-TAU * frequency / sample_rate).exp(),
            low: level,
            high_pass: false,
        }
    }

    fn high_pass(frequency: f32, sample_rate: f32, level: f32) -> Self {
        Filter {
            high_pass: true,
            ..Self::low_pass(frequency, sample_rate, level)
        }
    }

    fn next(&mut self, input: f32) -> f32 {
        self.low += (input - self.low) * self.factor;
        if self.high_pass {
            input - self.low
        } else {
            self.low
        }
    }
}
