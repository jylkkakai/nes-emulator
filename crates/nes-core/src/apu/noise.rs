//! The noise channel.

use super::envelope::{Envelope, LengthCounter};
use serde::{Deserialize, Serialize};

/// CPU cycles between two steps.
const PERIODS: [u16; 16] = [
    4, 8, 16, 32, 64, 96, 128, 160, 202, 254, 380, 508, 762, 1016, 2034, 4068,
];

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Noise {
    /// 15 bits that never are all 0.
    shifter: u16,
    /// Repeats after 93 or 31 steps instead of 32767, which sounds like a tone.
    short: bool,
    period: u16,
    timer: u16,
    envelope: Envelope,
    pub(super) length: LengthCounter,
}

impl Noise {
    pub(super) fn new() -> Self {
        Noise {
            shifter: 1,
            short: false,
            period: PERIODS[0],
            timer: 0,
            envelope: Envelope::default(),
            length: LengthCounter::default(),
        }
    }

    pub(super) fn write(&mut self, register: u16, value: u8) {
        match register {
            0 => {
                self.length.set_halted(value & 0x20 != 0);
                self.envelope.write(value);
            }
            1 => {}
            2 => {
                self.short = value & 0x80 != 0;
                self.period = PERIODS[value as usize & 0x0F];
            }
            _ => {
                self.length.load(value);
                self.envelope.restart();
            }
        }
    }

    /// Runs every CPU cycle.
    pub(super) fn clock_timer(&mut self) {
        if self.timer > 0 {
            self.timer -= 1;
            return;
        }
        self.timer = self.period - 1;
        let tap = if self.short { 6 } else { 1 };
        let feedback = (self.shifter ^ self.shifter >> tap) & 1;
        self.shifter = self.shifter >> 1 | feedback << 14;
    }

    pub(super) fn clock_envelope(&mut self) {
        self.envelope.clock();
    }

    pub(super) fn output(&self) -> u8 {
        if self.shifter & 1 == 0 && self.length.active() {
            self.envelope.volume()
        } else {
            0
        }
    }
}
