//! Sprites: choosing up to eight for each line, fetching and drawing them.

use super::{CTRL_SPRITE_TABLE, CTRL_TALL_SPRITES, PRE_RENDER_LINE, Ppu, STATUS_OVERFLOW};
use crate::cartridge::Cartridge;
use serde::{Deserialize, Serialize};

const PER_LINE: usize = 8;

/// A sprite's pixels on the current line.
#[derive(Clone, Copy, Default, Serialize, Deserialize)]
struct Unit {
    x: u8,
    attributes: u8,
    /// Pattern bits, leftmost pixel in bit 7.
    low: u8,
    high: u8,
}

pub(super) struct Pixel {
    /// Palette index.
    pub colour: u8,
    pub behind: bool,
    pub is_zero: bool,
}

/// What the search through sprite memory for the next line is doing.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
enum Search {
    Looking,
    /// Copying the rest of a sprite, with this many bytes to go.
    Copying(u8),
    /// Eight were found. Now the chip looks for a ninth one, with a bug.
    Full,
    /// Reading the rest of the ninth sprite.
    Skipping(u8),
    Done,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Sprites {
    #[serde(with = "crate::state::bytes")]
    memory: [u8; 256],
    address: u8,
    /// What the chip has just read, which the CPU sees at $2004 during the picture.
    bus: u8,

    search: Search,
    /// The sprites found for the next line, four bytes each.
    found: [u8; PER_LINE * 4],
    found_bytes: usize,
    zero_found: bool,

    units: [Unit; PER_LINE],
    count: usize,
    zero_on_line: bool,
}

impl Sprites {
    pub(super) fn new() -> Self {
        Sprites {
            memory: [0; 256],
            address: 0,
            bus: 0,
            search: Search::Done,
            found: [0xFF; PER_LINE * 4],
            found_bytes: 0,
            zero_found: false,
            units: [Unit::default(); PER_LINE],
            count: 0,
            zero_on_line: false,
        }
    }

    pub(super) fn set_address(&mut self, value: u8) {
        self.address = value;
    }

    pub(super) fn read(&self) -> u8 {
        self.memory[self.address as usize]
    }

    pub(super) fn bus(&self) -> u8 {
        self.bus
    }

    pub(super) fn write(&mut self, value: u8) {
        // Three attribute bits don't exist.
        let mask = if self.address % 4 == 2 { 0xE3 } else { 0xFF };
        self.memory[self.address as usize] = value & mask;
        self.address = self.address.wrapping_add(1);
    }

    /// A write during the picture stores nothing, but moves to the next sprite.
    pub(super) fn glitch_address(&mut self) {
        self.address = self.address.wrapping_add(4) & 0xFC;
    }

    /// Leaves the next line without sprites.
    pub(super) fn clear_line(&mut self) {
        self.count = 0;
        self.found_bytes = 0;
    }

    /// The first sprite with a visible pixel at `x`.
    pub(super) fn pixel(&self, x: usize) -> Option<Pixel> {
        self.units[..self.count]
            .iter()
            .enumerate()
            .find_map(|(i, unit)| {
                let column = x.checked_sub(unit.x as usize).filter(|&c| c < 8)?;
                let bit = 7 - column;
                let pixel = (unit.high >> bit & 1) << 1 | (unit.low >> bit & 1);
                (pixel != 0).then_some(Pixel {
                    colour: 0x10 | (unit.attributes & 0x03) << 2 | pixel,
                    behind: unit.attributes & 0x20 != 0,
                    is_zero: i == 0 && self.zero_on_line,
                })
            })
    }

    fn start_search(&mut self) {
        self.search = Search::Looking;
        self.found_bytes = 0;
        self.zero_found = false;
    }

    /// Handles the byte that was just read. Returns true when it finds a ninth sprite.
    fn search_step(&mut self, line: u16, height: u16, first: bool) -> bool {
        let in_range = line.wrapping_sub(self.bus as u16) < height;
        if self.found_bytes < self.found.len() {
            self.found[self.found_bytes] = self.bus;
        }
        match self.search {
            Search::Looking if in_range => {
                self.zero_found |= first;
                self.found_bytes += 1;
                self.search = Search::Copying(3);
                self.next_byte();
            }
            Search::Looking => self.next_sprite(0),
            Search::Copying(left) => {
                self.found_bytes += 1;
                self.search = match left {
                    1 if self.found_bytes == self.found.len() => Search::Full,
                    1 => Search::Looking,
                    _ => Search::Copying(left - 1),
                };
                self.next_byte();
            }
            Search::Full if in_range => {
                self.search = Search::Skipping(3);
                self.next_byte();
                return true;
            }
            // The bug: this also moves to the next byte within the sprite, so the chip goes on to
            // take tile numbers, attributes and X for Y.
            Search::Full => self.next_sprite(self.address.wrapping_add(1) & 0x03),
            Search::Skipping(1) => self.search = Search::Done,
            Search::Skipping(left) => {
                self.search = Search::Skipping(left - 1);
                self.next_byte();
            }
            Search::Done => self.next_sprite(0),
        }
        false
    }

    /// After the last byte of sprite memory, the search is over.
    fn next_byte(&mut self) {
        self.address = self.address.wrapping_add(1);
        if self.address == 0 {
            self.search = Search::Done;
        }
    }

    fn next_sprite(&mut self, byte: u8) {
        self.address = (self.address & 0xFC).wrapping_add(4) | byte;
        if self.address & 0xFC == 0 {
            self.search = Search::Done;
        }
    }
}

impl Ppu {
    pub(super) fn sprite_dot(&mut self, cartridge: &mut Cartridge) {
        let pre_render = self.line == PRE_RENDER_LINE;
        match self.dot {
            1..=64 if !pre_render => {
                self.sprites.bus = 0xFF;
                self.sprites.found[(self.dot as usize - 1) / 2] = 0xFF;
                if self.dot == 1 {
                    self.sprites.start_search();
                }
            }
            65..=256 if !pre_render => {
                if self.dot % 2 == 1 {
                    self.sprites.bus = self.sprites.read();
                } else if self
                    .sprites
                    .search_step(self.line, self.sprite_height(), self.dot == 66)
                {
                    self.status |= STATUS_OVERFLOW;
                }
            }
            257..=320 => {
                if self.dot == 257 {
                    // Nothing was searched on the pre-render line, so line 0 has no sprites.
                    let found = if pre_render {
                        0
                    } else {
                        self.sprites.found_bytes / 4
                    };
                    self.sprites.count = found;
                    self.sprites.zero_on_line = self.sprites.zero_found;
                }
                self.sprites.address = 0;
                self.fetch_sprite(cartridge);
            }
            321.. => self.sprites.bus = self.sprites.found[0],
            _ => {}
        }
    }

    fn sprite_height(&self) -> u16 {
        if self.ctrl & CTRL_TALL_SPRITES != 0 {
            16
        } else {
            8
        }
    }

    /// Eight dots for each of the eight sprites. Unused places fetch tile $FF, which some mappers
    /// notice.
    fn fetch_sprite(&mut self, cartridge: &mut Cartridge) {
        let index = (self.dot as usize - 257) / 8;
        let step = (self.dot as usize - 257) % 8;
        let start = index * 4;
        self.sprites.bus = self.sprites.found[start + step.min(3)];
        match step {
            0 => cartridge.ppu_address(self.tile_address()),
            // Two nametable fetches that nothing uses.
            1 | 3 => {
                self.fetch(self.tile_address(), cartridge);
            }
            4 => {
                let [y, tile, attributes] =
                    [0, 1, 2].map(|offset| self.sprites.found[start + offset]);
                cartridge.ppu_address(self.sprite_pattern_address(y, tile, attributes));
            }
            5 | 7 => {
                let [y, tile, attributes, x] =
                    [0, 1, 2, 3].map(|offset| self.sprites.found[start + offset]);
                let addr = self.sprite_pattern_address(y, tile, attributes);
                let plane = if step == 7 { 8 } else { 0 };
                let mut bits = self.fetch(addr | plane, cartridge);
                if attributes & 0x40 != 0 {
                    bits = bits.reverse_bits();
                }
                let unit = &mut self.sprites.units[index];
                (unit.x, unit.attributes) = (x, attributes);
                if step == 5 {
                    unit.low = bits;
                } else {
                    unit.high = bits;
                }
            }
            _ => {}
        }
    }

    fn sprite_pattern_address(&self, y: u8, tile: u8, attributes: u8) -> u16 {
        let height = self.sprite_height();
        let mut row = self.line.wrapping_sub(y as u16) & (height - 1);
        if attributes & 0x80 != 0 {
            row = height - 1 - row;
        }
        let tile = tile as u16;
        if height == 16 {
            // The tile number's lowest bit selects the table.
            (tile & 1) << 12 | (tile & 0xFE) << 4 | (row & 8) << 1 | (row & 7)
        } else {
            let table = if self.ctrl & CTRL_SPRITE_TABLE != 0 {
                0x1000
            } else {
                0
            };
            table | tile << 4 | row
        }
    }
}
