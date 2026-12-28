//! The delta modulation channel, which plays samples from memory.

use serde::{Deserialize, Serialize};

/// CPU cycles for each bit.
const PERIODS: [u16; 16] = [
    428, 380, 340, 320, 286, 254, 226, 214, 190, 160, 142, 128, 106, 84, 72, 54,
];

/// Why the channel wants a byte. This decides in which kind of cycle the CPU is stopped.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub(crate) enum Fetch {
    /// A program has started a sample.
    Start,
    /// The last byte has gone to the output.
    Next,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Dmc {
    irq_enabled: bool,
    pub(super) irq: bool,
    repeat: bool,
    period: u16,
    timer: u16,
    level: u8,

    start_address: u16,
    start_length: u16,
    address: u16,
    remaining: u16,

    buffer: Option<u8>,
    /// Bits on their way to the output, or `None` while there was no byte in time.
    shifter: Option<u8>,
    bits_left: u8,

    /// The part that asks for bytes notices the start or end of a sample a few cycles late.
    running: bool,
    /// Cycles until it does.
    notice_in: u8,
    fetch: Option<Fetch>,
}

impl Dmc {
    pub(super) fn new() -> Self {
        Dmc {
            irq_enabled: false,
            irq: false,
            repeat: false,
            period: PERIODS[0],
            // Runs out in read cycles, just before the kind in which DMA can stop the CPU.
            timer: PERIODS[0],
            level: 0,
            start_address: 0xC000,
            start_length: 1,
            address: 0xC000,
            remaining: 0,
            buffer: None,
            shifter: None,
            bits_left: 8,
            running: false,
            notice_in: 0,
            fetch: None,
        }
    }

    pub(super) fn write(&mut self, register: u16, value: u8) {
        match register {
            0 => {
                self.irq_enabled = value & 0x80 != 0;
                self.irq &= self.irq_enabled;
                self.repeat = value & 0x40 != 0;
                self.period = PERIODS[value as usize & 0x0F];
            }
            1 => self.level = value & 0x7F,
            2 => self.start_address = 0xC000 | (value as u16) << 6,
            _ => self.start_length = (value as u16) << 4 | 1,
        }
    }

    pub(super) fn set_enabled(&mut self, enabled: bool, read_cycle: bool) {
        self.irq = false;
        if enabled == self.active() {
            return;
        }
        if enabled {
            self.restart();
        } else {
            self.remaining = 0;
        }
        self.notice_in = if read_cycle { 4 } else { 3 };
    }

    fn restart(&mut self) {
        self.address = self.start_address;
        self.remaining = self.start_length;
    }

    pub(super) fn active(&self) -> bool {
        self.remaining > 0
    }

    /// The byte that the channel is waiting for.
    pub(super) fn fetch(&self) -> Option<(Fetch, u16)> {
        self.fetch.map(|fetch| (fetch, self.address))
    }

    /// Whether the sample has ended, so that DMA which has only just begun is given up.
    pub(super) fn fetch_is_late(&self) -> bool {
        self.fetch.is_some() && !self.running
    }

    pub(super) fn cancel_fetch(&mut self) {
        self.fetch = None;
    }

    pub(super) fn supply(&mut self, value: u8) {
        self.fetch = None;
        if self.remaining == 0 {
            return;
        }
        self.buffer = Some(value);
        self.address = self.address.wrapping_add(1) | 0x8000;
        self.remaining -= 1;
        if self.remaining == 0 {
            if self.repeat {
                self.restart();
            } else {
                // Long enough for the next byte to be requested if the output wants one now.
                self.notice_in = 4;
                self.irq |= self.irq_enabled;
            }
        }
    }

    /// Runs every CPU cycle.
    pub(super) fn clock_timer(&mut self) {
        if self.notice_in > 0 {
            self.notice_in -= 1;
            if self.notice_in == 0 {
                self.running = self.active();
                if self.running && self.buffer.is_none() && self.fetch.is_none() {
                    self.fetch = Some(Fetch::Start);
                }
            }
        }
        if self.timer > 0 {
            self.timer -= 1;
            return;
        }
        self.timer = self.period - 1;
        if let Some(bits) = &mut self.shifter {
            let level = if *bits & 1 != 0 {
                self.level + 2
            } else {
                self.level.wrapping_sub(2)
            };
            if level < 0x80 {
                self.level = level;
            }
            *bits >>= 1;
        }
        self.bits_left -= 1;
        if self.bits_left == 0 {
            self.bits_left = 8;
            self.shifter = self.buffer.take();
            if self.running && self.fetch.is_none() {
                self.fetch = Some(Fetch::Next);
            }
        }
    }

    pub(super) fn output(&self) -> u8 {
        self.level
    }
}
