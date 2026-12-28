//! The sound part of the 2A03, one CPU cycle at a time.

mod dmc;
mod envelope;
mod mixer;
mod noise;
mod pulse;
mod resampler;
#[cfg(test)]
mod tests;
mod triangle;

use dmc::Dmc;
pub(crate) use dmc::Fetch;
use mixer::Mixer;
use noise::Noise;
use pulse::Pulse;
use serde::{Deserialize, Serialize};
use triangle::Triangle;

/// CPU cycles per second on an NTSC console.
pub const CLOCK_HZ: f64 = 236_250_000.0 / 11.0 / 12.0;

#[derive(Serialize, Deserialize)]
pub(crate) struct Apu {
    pulses: [Pulse; 2],
    triangle: Triangle,
    noise: Noise,
    dmc: Dmc,
    frame: FrameCounter,
    /// `None` while nobody listens.
    #[serde(skip)]
    mixer: Option<Mixer>,
}

impl Apu {
    pub(crate) fn new() -> Self {
        Apu {
            pulses: [Pulse::new(true), Pulse::new(false)],
            triangle: Triangle::default(),
            noise: Noise::new(),
            dmc: Dmc::new(),
            frame: FrameCounter::default(),
            mixer: None,
        }
    }

    /// What the console's reset button does.
    pub(crate) fn reset(&mut self, read_cycle: bool) {
        self.write(0x4015, 0, read_cycle);
        self.triangle.reset();
        self.frame.write(self.frame.register, read_cycle);
        self.frame.flag = false;
    }

    /// Makes sound from now on, or changes its sample rate slightly if it already does.
    pub(crate) fn set_sample_rate(&mut self, rate: f64) {
        match &mut self.mixer {
            Some(mixer) => mixer.set_rate(rate, CLOCK_HZ),
            None => self.mixer = Some(Mixer::new(rate, CLOCK_HZ, self.outputs())),
        }
    }

    /// Goes on making sound where `old` stops.
    pub(crate) fn take_output(&mut self, old: &mut Apu) {
        self.mixer = old.mixer.take();
    }

    fn outputs(&self) -> [u8; 5] {
        [
            self.pulses[0].output(),
            self.pulses[1].output(),
            self.triangle.output(),
            self.noise.output(),
            self.dmc.output(),
        ]
    }

    pub(crate) fn take_samples(&mut self) -> Vec<f32> {
        self.mixer
            .as_mut()
            .map_or_else(Vec::new, Mixer::take_samples)
    }

    /// State of the interrupt line to the CPU.
    pub(crate) fn irq(&self) -> bool {
        self.frame.irq() || self.dmc.irq
    }

    /// The sample byte that the DMC is waiting for: why, and its address.
    pub(crate) fn fetch(&self) -> Option<(Fetch, u16)> {
        self.dmc.fetch()
    }

    /// See [`Dmc::fetch_is_late`].
    pub(crate) fn fetch_is_late(&self) -> bool {
        self.dmc.fetch_is_late()
    }

    pub(crate) fn cancel_fetch(&mut self) {
        self.dmc.cancel_fetch();
    }

    pub(crate) fn supply(&mut self, value: u8) {
        self.dmc.supply(value);
    }

    /// Reads $4015. Bit 5 doesn't exist.
    pub(crate) fn read_status(&mut self) -> u8 {
        let status = [
            self.pulses[0].length.active(),
            self.pulses[1].length.active(),
            self.triangle.length.active(),
            self.noise.length.active(),
            self.dmc.active(),
            false,
            self.frame.flag,
            self.dmc.irq,
        ];
        self.frame.flag_was_read = true;
        (0..8).fold(0, |bits, i| bits | (status[i] as u8) << i)
    }

    /// Writes $4000 to $4013, $4015 or $4017. The CPU's cycles alternate between those in which
    /// DMA would read and write, and the APU works at half the CPU's speed in step with that.
    pub(crate) fn write(&mut self, addr: u16, value: u8, read_cycle: bool) {
        let register = addr % 4;
        match addr {
            0x4000..=0x4003 => self.pulses[0].write(register, value),
            0x4004..=0x4007 => self.pulses[1].write(register, value),
            0x4008..=0x400B => self.triangle.write(register, value),
            0x400C..=0x400F => self.noise.write(register, value),
            0x4010..=0x4013 => self.dmc.write(register, value),
            0x4015 => {
                self.pulses[0].length.set_enabled(value & 0x01 != 0);
                self.pulses[1].length.set_enabled(value & 0x02 != 0);
                self.triangle.length.set_enabled(value & 0x04 != 0);
                self.noise.length.set_enabled(value & 0x08 != 0);
                self.dmc.set_enabled(value & 0x10 != 0, read_cycle);
            }
            0x4017 => self.frame.write(value, read_cycle),
            _ => {}
        }
    }

    /// Runs one CPU cycle, after the CPU's own access.
    pub(crate) fn tick(&mut self, read_cycle: bool) {
        let clocks = self.frame.tick(read_cycle);
        if clocks.quarter {
            for pulse in &mut self.pulses {
                pulse.clock_envelope();
            }
            self.triangle.clock_linear();
            self.noise.clock_envelope();
        }
        if clocks.half {
            for pulse in &mut self.pulses {
                pulse.clock_length_and_sweep();
            }
            self.triangle.length.clock();
            self.noise.length.clock();
        }
        for pulse in &mut self.pulses {
            pulse.length.end_cycle();
            if read_cycle {
                pulse.clock_timer();
            }
        }
        self.triangle.length.end_cycle();
        self.noise.length.end_cycle();
        self.triangle.clock_timer();
        self.noise.clock_timer();
        self.dmc.clock_timer();
        let outputs = self.outputs();
        if let Some(mixer) = &mut self.mixer {
            mixer.push(outputs);
        }
    }
}

/// Clocks the envelopes four times per frame and the length counters twice.
#[derive(Default, Serialize, Deserialize)]
struct FrameCounter {
    register: u8,
    cycle: u16,
    /// Cycles until a write to $4017 restarts the sequence.
    restart_in: u8,
    long: bool,
    /// Bit 6 of $4015.
    flag: bool,
    /// The flag goes off at the end of the next write cycle.
    flag_was_read: bool,
}

/// What to clock in this cycle: envelopes, and length counters and sweeps.
#[derive(Default)]
struct Clocks {
    quarter: bool,
    half: bool,
}

const QUARTER: Clocks = Clocks {
    quarter: true,
    half: false,
};
const HALF: Clocks = Clocks {
    quarter: true,
    half: true,
};
const NOTHING: Clocks = Clocks {
    quarter: false,
    half: false,
};

impl FrameCounter {
    fn write(&mut self, value: u8, read_cycle: bool) {
        self.register = value;
        if self.irq_disabled() {
            self.flag = false;
        }
        self.restart_in = if read_cycle { 4 } else { 3 };
    }

    fn irq_disabled(&self) -> bool {
        self.register & 0x40 != 0
    }

    fn irq(&self) -> bool {
        self.flag && !self.irq_disabled()
    }

    fn tick(&mut self, read_cycle: bool) -> Clocks {
        if self.flag_was_read && !read_cycle {
            self.flag = false;
            self.flag_was_read = false;
        }
        self.cycle += 1;
        if self.restart_in > 0 {
            self.restart_in -= 1;
            if self.restart_in == 0 {
                self.cycle = 0;
                self.long = self.register & 0x80 != 0;
                if self.long {
                    return HALF;
                }
            }
        }
        if !self.long && self.cycle >= 29828 {
            // Even a disabled interrupt shows its flag for two cycles.
            self.flag = self.cycle < 29830 || !self.irq_disabled();
        }
        match (self.long, self.cycle) {
            (_, 7457 | 22371) => QUARTER,
            (_, 14913) | (false, 29829) | (true, 37281) => HALF,
            (false, 29830) | (true, 37282) => {
                self.cycle = 0;
                NOTHING
            }
            _ => NOTHING,
        }
    }
}
