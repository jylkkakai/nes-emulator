use super::*;

const RATE: f64 = 48_000.0;

struct Bench {
    apu: Apu,
    cycle: u64,
}

impl Bench {
    fn new(writes: &[(u16, u8)]) -> Self {
        let mut bench = Bench {
            apu: Apu::new(),
            cycle: 0,
        };
        bench.apu.set_sample_rate(RATE);
        bench.write(writes);
        bench
    }

    fn write(&mut self, writes: &[(u16, u8)]) {
        for &(addr, value) in writes {
            self.apu.write(addr, value, self.cycle.is_multiple_of(2));
            self.run(4);
        }
    }

    fn run(&mut self, cycles: u64) {
        for _ in 0..cycles {
            self.apu.tick(self.cycle.is_multiple_of(2));
            self.cycle += 1;
        }
    }

    /// One second of sound, after a moment to settle.
    fn listen(&mut self) -> Vec<f32> {
        self.run(200_000);
        self.apu.take_samples();
        self.run(CLOCK_HZ as u64);
        self.apu.take_samples()
    }
}

/// Waves per second. Ripples that are small compared to the wave don't count.
fn pitch(samples: &[f32]) -> f64 {
    let limit = samples.iter().fold(0.0, |max: f32, s| max.max(s.abs())) / 4.0;
    let mut low = false;
    let mut waves = 0;
    for &sample in samples {
        if sample < -limit {
            low = true;
        } else if sample > limit && low {
            low = false;
            waves += 1;
        }
    }
    waves as f64 * RATE / samples.len() as f64
}

fn loudness(samples: &[f32]) -> f32 {
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
}

fn assert_near(actual: f64, expected: f64) {
    assert!(
        (actual / expected - 1.0).abs() < 0.005,
        "{actual} is not near {expected}"
    );
}

#[test]
fn pulse_pitch() {
    for (channel, bit) in [(0x4000, 1), (0x4004, 2)] {
        // Half high, constant volume, period 253.
        let mut bench = Bench::new(&[
            (0x4015, bit),
            (channel, 0xBF),
            (channel + 1, 0x08),
            (channel + 2, 253),
            (channel + 3, 0),
        ]);
        assert_near(pitch(&bench.listen()), CLOCK_HZ / (16.0 * 254.0));
    }
}

#[test]
fn triangle_is_an_octave_lower() {
    let mut bench = Bench::new(&[(0x4015, 4), (0x4008, 0xFF), (0x400A, 253), (0x400B, 0)]);
    assert_near(pitch(&bench.listen()), CLOCK_HZ / (32.0 * 254.0));
}

#[test]
fn short_noise_repeats_every_93_steps() {
    let mut bench = Bench::new(&[(0x4015, 8), (0x400C, 0x3F), (0x400E, 0x88), (0x400F, 0)]);
    let samples = bench.listen();
    let period = (RATE * 93.0 * 202.0 / CLOCK_HZ).round() as usize;
    let difference: Vec<f32> = samples
        .windows(period + 1)
        .map(|w| w[period] - w[0])
        .collect();
    assert!(loudness(&samples) > 0.02);
    assert!(loudness(&difference) < loudness(&samples) * 0.4);
}

#[test]
fn a_silent_chip_makes_no_sound() {
    let mut bench = Bench::new(&[]);
    bench.run(CLOCK_HZ as u64);
    let samples = bench.apu.take_samples();
    assert!((samples.len() as f64 - RATE).abs() < 2.0);
    assert!(samples.iter().all(|s| s.abs() < 1e-4));
}

#[test]
fn length_counter_ends_a_note() {
    // Length setting 0 is 10 half frames, about 83 ms.
    let mut bench = Bench::new(&[(0x4015, 1), (0x4000, 0x9F), (0x4002, 253), (0x4003, 0)]);
    bench.run(100_000);
    assert_eq!(bench.apu.read_status() & 1, 1);
    bench.run(100_000);
    assert_eq!(bench.apu.read_status() & 1, 0);
}

#[test]
fn envelope_falls_to_silence() {
    // One step each quarter frame, and no length counter.
    let mut bench = Bench::new(&[(0x4015, 1), (0x4000, 0x80), (0x4002, 253), (0x4003, 0)]);
    bench.run(20_000);
    let volume = |bench: &Bench| bench.apu.pulses[0].envelope_volume();
    assert!((11..15).contains(&volume(&bench)));
    bench.run(120_000);
    assert_eq!(volume(&bench), 0);
}

#[test]
fn sweep_raises_and_lowers_the_pitch() {
    // Every half frame, by a quarter of the period.
    for (sweep, expected) in [(0x8A, 400 - 100 - 1), (0x82, 400 + 100)] {
        let mut bench = Bench::new(&[
            (0x4015, 1),
            (0x4000, 0xBF),
            (0x4001, sweep),
            (0x4002, 0x90),
            (0x4003, 0x01),
        ]);
        bench.run(16_000);
        assert_eq!(bench.apu.pulses[0].period(), expected);
    }
}

#[test]
fn channels_make_each_other_quieter() {
    let one = mixer::mix([15, 0, 0, 0, 0]);
    let two = mixer::mix([15, 15, 0, 0, 0]);
    assert!(two > one && two < 2.0 * one);
    assert_eq!(mixer::mix([0; 5]), 0.0);
    assert!((0.95..1.05).contains(&mixer::mix([15, 15, 15, 15, 127])));
}
