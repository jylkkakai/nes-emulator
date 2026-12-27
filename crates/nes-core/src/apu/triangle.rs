//! The triangle wave channel.

use super::envelope::LengthCounter;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(super) struct Triangle {
    step: u8,
    period: u16,
    timer: u16,
    pub(super) length: LengthCounter,
    /// A second, finer length counter.
    linear: u8,
    linear_setting: u8,
    linear_reload: bool,
    /// Keep reloading the linear counter, and halt the length counter.
    control: bool,
}

impl Triangle {
    pub(super) fn write(&mut self, register: u16, value: u8) {
        match register {
            0 => {
                self.control = value & 0x80 != 0;
                self.length.set_halted(self.control);
                self.linear_setting = value & 0x7F;
            }
            1 => {}
            2 => self.period = (self.period & 0x700) | value as u16,
            _ => {
                self.period = (self.period & 0x0FF) | (value as u16 & 7) << 8;
                self.length.load(value);
                self.linear_reload = true;
            }
        }
    }

    pub(super) fn reset(&mut self) {
        self.step = 0;
    }

    /// Runs every CPU cycle.
    pub(super) fn clock_timer(&mut self) {
        if self.timer > 0 {
            self.timer -= 1;
            return;
        }
        self.timer = self.period;
        if self.length.active() && self.linear > 0 {
            self.step = (self.step + 1) % 32;
        }
    }

    pub(super) fn clock_linear(&mut self) {
        if self.linear_reload {
            self.linear = self.linear_setting;
        } else {
            self.linear = self.linear.saturating_sub(1);
        }
        if !self.control {
            self.linear_reload = false;
        }
    }

    /// 15 down to 0 and up again. A silenced channel stops where it is.
    pub(super) fn output(&self) -> u8 {
        if self.step < 16 {
            15 - self.step
        } else {
            self.step - 16
        }
    }
}
