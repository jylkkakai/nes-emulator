//! The standard controllers, read one button at a time.

use serde::{Deserialize, Serialize};

/// Button bits, in the order in which programs read them.
pub mod button {
    pub const A: u8 = 0x01;
    pub const B: u8 = 0x02;
    pub const SELECT: u8 = 0x04;
    pub const START: u8 = 0x08;
    pub const UP: u8 = 0x10;
    pub const DOWN: u8 = 0x20;
    pub const LEFT: u8 = 0x40;
    pub const RIGHT: u8 = 0x80;
}

#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Controller {
    pub(crate) buttons: u8,
    shifter: u8,
    strobe: bool,
    last_read: Option<u64>,
}

impl Controller {
    /// While the strobe is on, the shift register keeps copying the buttons.
    pub(crate) fn set_strobe(&mut self, on: bool) {
        if self.strobe || on {
            self.shifter = self.buttons;
        }
        if on {
            self.last_read = None;
        }
        self.strobe = on;
    }

    /// The next button, in bit 0. Reads in consecutive CPU cycles are one long read for the
    /// controller, so they all get the same button.
    pub(crate) fn read(&mut self, cycle: u64) -> u8 {
        if self.strobe {
            self.shifter = self.buttons;
        } else if self.last_read.is_some_and(|last| last + 1 != cycle) {
            // Move on from the button of the last read. After the eighth, all bits are 1.
            self.shifter = self.shifter >> 1 | 0x80;
        }
        self.last_read = Some(cycle);
        self.shifter & 1
    }
}
