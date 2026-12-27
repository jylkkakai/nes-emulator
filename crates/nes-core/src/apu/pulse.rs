//! The two pulse wave channels.

use super::envelope::{Envelope, LengthCounter};
use serde::{Deserialize, Serialize};

/// Whether the wave is high in each of its eight steps, for the four settings.
const DUTY: [[bool; 8]; 4] = {
    const L: bool = false;
    const H: bool = true;
    [
        [L, H, L, L, L, L, L, L],
        [L, H, H, L, L, L, L, L],
        [L, H, H, H, H, L, L, L],
        [H, L, L, H, H, H, H, H],
    ]
};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(super) struct Pulse {
    /// The first channel's sweep subtracts one more than the second's.
    first: bool,
    duty: usize,
    step: usize,
    period: u16,
    timer: u16,
    envelope: Envelope,
    pub(super) length: LengthCounter,
    sweep: Sweep,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Sweep {
    enabled: bool,
    period: u8,
    down: bool,
    shift: u8,
    reload: bool,
    divider: u8,
}

impl Pulse {
    pub(super) fn new(first: bool) -> Self {
        Pulse {
            first,
            ..Pulse::default()
        }
    }

    pub(super) fn write(&mut self, register: u16, value: u8) {
        match register {
            0 => {
                self.duty = value as usize >> 6;
                self.length.set_halted(value & 0x20 != 0);
                self.envelope.write(value);
            }
            1 => {
                self.sweep = Sweep {
                    enabled: value & 0x80 != 0,
                    period: value >> 4 & 7,
                    down: value & 0x08 != 0,
                    shift: value & 7,
                    reload: true,
                    divider: self.sweep.divider,
                };
            }
            2 => self.period = (self.period & 0x700) | value as u16,
            _ => {
                self.period = (self.period & 0x0FF) | (value as u16 & 7) << 8;
                self.length.load(value);
                self.envelope.restart();
                self.step = 0;
            }
        }
    }

    /// Runs every second CPU cycle.
    pub(super) fn clock_timer(&mut self) {
        if self.timer == 0 {
            self.timer = self.period;
            self.step = (self.step + 1) % 8;
        } else {
            self.timer -= 1;
        }
    }

    pub(super) fn clock_envelope(&mut self) {
        self.envelope.clock();
    }

    pub(super) fn clock_length_and_sweep(&mut self) {
        self.length.clock();
        let sweep = &self.sweep;
        if sweep.divider == 0 && sweep.enabled && sweep.shift > 0 && !self.sweep_mutes() {
            self.period = self.sweep_target();
        }
        if self.sweep.divider == 0 || self.sweep.reload {
            self.sweep.divider = self.sweep.period;
            self.sweep.reload = false;
        } else {
            self.sweep.divider -= 1;
        }
    }

    fn sweep_target(&self) -> u16 {
        let change = self.period >> self.sweep.shift;
        if self.sweep.down {
            self.period
                .saturating_sub(change + if self.first { 1 } else { 0 })
        } else {
            self.period + change
        }
    }

    /// The sweep silences very high notes, and those that it would make too low, even when it is
    /// switched off.
    fn sweep_mutes(&self) -> bool {
        self.period < 8 || self.sweep_target() > 0x7FF
    }

    #[cfg(test)]
    pub(super) fn period(&self) -> u16 {
        self.period
    }

    #[cfg(test)]
    pub(super) fn envelope_volume(&self) -> u8 {
        self.envelope.volume()
    }

    pub(super) fn output(&self) -> u8 {
        if DUTY[self.duty][self.step] && self.length.active() && !self.sweep_mutes() {
            self.envelope.volume()
        } else {
            0
        }
    }
}
