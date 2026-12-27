//! Background tiles and scrolling.

use super::{CTRL_BACKGROUND_TABLE, PRE_RENDER_LINE, Ppu};
use crate::cartridge::Cartridge;
use serde::{Deserialize, Serialize};

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Background {
    /// The tile being fetched.
    tile: u8,
    palette: u8,
    low: u8,
    high: u8,
    /// Two tiles on their way to the screen: both bits of the pixels, then of their palettes.
    /// Bit 15 comes first.
    shifters: [u16; 4],
}

impl Background {
    fn shift(&mut self) {
        for shifter in &mut self.shifters {
            *shifter <<= 1;
        }
    }

    /// Puts the fetched tile behind the one that is being drawn.
    fn load(&mut self) {
        let palette = |bit| if self.palette & bit != 0 { 0xFF } else { 0 };
        let tile = [self.low, self.high, palette(1), palette(2)];
        for (shifter, byte) in self.shifters.iter_mut().zip(tile) {
            *shifter = (*shifter & 0xFF00) | byte as u16;
        }
    }
}

impl Ppu {
    /// Palette index of the background's pixel, 0 if transparent.
    pub(super) fn background_pixel(&self) -> u8 {
        let bit = 15 - self.fine_x;
        let [low, high, palette_low, palette_high] =
            self.background.shifters.map(|s| (s >> bit) as u8 & 1);
        match high << 1 | low {
            0 => 0,
            pixel => palette_high << 3 | palette_low << 2 | pixel,
        }
    }

    pub(super) fn background_dot(&mut self, cartridge: &mut Cartridge) {
        let dot = self.dot;
        if matches!(dot, 2..=257 | 322..=337) {
            self.background.shift();
            if dot % 8 == 1 {
                self.background.load();
            }
        }
        // Each access takes two dots: the address goes out in the first one, and the data arrives
        // in the second one.
        match dot {
            1..=256 | 321..=336 => match dot % 8 {
                1 => cartridge.ppu_address(self.tile_address()),
                5 => cartridge.ppu_address(self.pattern_address()),
                2 => self.background.tile = self.fetch(self.tile_address(), cartridge),
                4 => {
                    let v = self.v;
                    let addr = 0x23C0 | (v & 0x0C00) | (v >> 4 & 0x38) | (v >> 2 & 0x07);
                    let quarter = (v >> 4 & 0x04) | (v & 0x02);
                    self.background.palette = self.fetch(addr, cartridge) >> quarter & 0x03;
                }
                6 => self.background.low = self.fetch(self.pattern_address(), cartridge),
                0 => {
                    self.background.high = self.fetch(self.pattern_address() | 8, cartridge);
                    self.next_column();
                    if dot == 256 {
                        self.next_row();
                    }
                }
                _ => {}
            },
            337 => cartridge.ppu_address(self.tile_address()),
            // Visible lines start with a pause, but the address is already that of a pattern.
            0 if self.line != PRE_RENDER_LINE => cartridge.ppu_address(self.pattern_address()),
            // Two fetches that nothing uses.
            338 | 340 => {
                self.fetch(self.tile_address(), cartridge);
            }
            257 => self.v = (self.v & !0x041F) | (self.t & 0x041F),
            280..=304 if self.line == PRE_RENDER_LINE => {
                self.v = (self.v & !0x7BE0) | (self.t & 0x7BE0);
            }
            _ => {}
        }
    }

    pub(super) fn tile_address(&self) -> u16 {
        0x2000 | (self.v & 0x0FFF)
    }

    fn pattern_address(&self) -> u16 {
        let table = if self.ctrl & CTRL_BACKGROUND_TABLE != 0 {
            0x1000
        } else {
            0
        };
        table | (self.background.tile as u16) << 4 | self.v >> 12 & 0x07
    }

    /// Moves `v` one tile to the right, into the next nametable at the edge.
    pub(super) fn next_column(&mut self) {
        if self.v & 0x001F == 0x001F {
            self.v = (self.v & !0x001F) ^ 0x0400;
        } else {
            self.v += 1;
        }
    }

    /// Moves `v` one line down.
    pub(super) fn next_row(&mut self) {
        if self.v & 0x7000 != 0x7000 {
            self.v += 0x1000;
            return;
        }
        self.v &= 0x0FFF;
        match self.v & 0x03E0 {
            // The nametable has 30 rows. The attributes below them are only drawn if a program
            // scrolls there, and then the next nametable doesn't follow.
            0x03A0 => self.v = (self.v & !0x03E0) ^ 0x0800,
            0x03E0 => self.v &= !0x03E0,
            _ => self.v += 0x0020,
        }
    }
}
