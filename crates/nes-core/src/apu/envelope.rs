//! Parts that several channels share.

use serde::{Deserialize, Serialize};

const LENGTHS: [u8; 32] = [
    10, 254, 20, 2, 40, 4, 80, 6, 160, 8, 60, 10, 14, 12, 26, 14, 12, 16, 24, 18, 48, 20, 96, 22,
    192, 24, 72, 26, 16, 28, 32, 30,
];

/// Silences a channel after a while.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(super) struct LengthCounter {
    enabled: bool,
    value: u8,
    halted: bool,
    // Register writes take effect at the end of the cycle, after the frame counter's clock.
    next_halted: bool,
    /// The value to load, and what the counter was when the write came.
    load: Option<(u8, u8)>,
}

impl LengthCounter {
    pub(super) fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.value = 0;
        }
    }

    pub(super) fn set_halted(&mut self, halted: bool) {
        self.next_halted = halted;
    }

    /// Loads a value chosen by the upper five bits of the channel's last register.
    pub(super) fn load(&mut self, register: u8) {
        if self.enabled {
            self.load = Some((LENGTHS[register as usize >> 3], self.value));
        }
    }

    pub(super) fn clock(&mut self) {
        if !self.halted {
            self.value = self.value.saturating_sub(1);
        }
    }

    pub(super) fn end_cycle(&mut self) {
        // If the counter was clocked in the same cycle, that wins.
        if let Some((value, before)) = self.load.take()
            && self.value == before
        {
            self.value = value;
        }
        self.halted = self.next_halted;
    }

    pub(super) fn active(&self) -> bool {
        self.value > 0
    }
}

/// A volume that is constant or falls from 15 to 0.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(super) struct Envelope {
    restart: bool,
    repeat: bool,
    constant: bool,
    /// The constant volume, or the time between two steps.
    setting: u8,
    divider: u8,
    level: u8,
}

impl Envelope {
    pub(super) fn write(&mut self, value: u8) {
        self.repeat = value & 0x20 != 0;
        self.constant = value & 0x10 != 0;
        self.setting = value & 0x0F;
    }

    pub(super) fn restart(&mut self) {
        self.restart = true;
    }

    pub(super) fn clock(&mut self) {
        if self.restart {
            self.restart = false;
            self.level = 15;
            self.divider = self.setting;
        } else if self.divider > 0 {
            self.divider -= 1;
        } else {
            self.divider = self.setting;
            if self.level > 0 {
                self.level -= 1;
            } else if self.repeat {
                self.level = 15;
            }
        }
    }

    pub(super) fn volume(&self) -> u8 {
        if self.constant {
            self.setting
        } else {
            self.level
        }
    }
}
