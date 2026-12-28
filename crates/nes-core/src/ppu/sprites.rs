//! Sprites: choosing up to eight for each line, fetching and drawing them.

use super::{CTRL_SPRITE_TABLE, CTRL_TALL_SPRITES, PRE_RENDER_LINE, Ppu, STATUS_OVERFLOW};
use crate::cartridge::Cartridge;
use serde::{Deserialize, Serialize};

const PER_LINE: usize = 8;

/// Each of these draws one sprite. It waits until `x` has counted down to 0, then puts out its
/// pixels. All work at every dot, so this is laid out for the host to handle them together.
#[derive(Default, Serialize, Deserialize)]
struct Units {
    /// 0xFF or 0.
    waiting: [u8; PER_LINE],
    x: [u8; PER_LINE],
    attributes: [u8; PER_LINE],
    /// Pattern bits still to draw, the next pixel in bit 7.
    low: [u8; PER_LINE],
    high: [u8; PER_LINE],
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
    found: Found,
    /// The first sprite that the search looked at is among the found ones.
    zero_found: bool,

    /// Y, tile and attributes of the sprite whose pattern is being fetched.
    fetching: [u8; 3],
    units: Units,
    zero_on_line: bool,
    /// Dots until the units start to wait for their position.
    start_in: u8,
}

/// The sprites found for the next line, four bytes each, and the chip's place in them.
#[derive(Serialize, Deserialize)]
struct Found {
    bytes: [u8; PER_LINE * 4],
    address: u8,
    /// The address has come round to 0. It then stays there until it is reset.
    wrapped: bool,
}

impl Found {
    fn read(&self) -> u8 {
        self.bytes[self.address as usize]
    }

    fn write(&mut self, value: u8) {
        self.bytes[self.address as usize] = value;
    }

    fn step(&mut self) {
        if !self.wrapped {
            self.address = (self.address + 1) % self.bytes.len() as u8;
            self.wrapped = self.address == 0;
        }
    }

    fn rewind(&mut self) {
        self.address = 0;
        self.wrapped = false;
    }
}

impl Sprites {
    pub(super) fn new() -> Self {
        Sprites {
            memory: [0; 256],
            address: 0,
            bus: 0,
            search: Search::Done,
            found: Found {
                bytes: [0xFF; PER_LINE * 4],
                address: 0,
                wrapped: false,
            },
            zero_found: false,
            fetching: [0xFF; 3],
            units: Units::default(),
            zero_on_line: false,
            start_in: 0,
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

    /// While the picture is off, the chip keeps reading where the CPU will.
    pub(super) fn rest(&mut self) {
        self.bus = self.read();
    }

    /// When VBlank ends, the chip goes back to work on the found sprites, and its address changes
    /// in the middle of an access. That copies a row of eight bytes over another one.
    ///
    /// Switching the picture on later can do the same, but that depends on how the clocks of the
    /// CPU and PPU happen to line up, so we leave it out.
    fn corrupt_row(&mut self) {
        let from = self.address as usize / 8;
        let to = self.found.address as usize;
        self.memory.copy_within(from * 8..from * 8 + 8, to * 8);
        self.found.bytes[to] = self.found.bytes[from];
    }

    /// The first sprite with a visible pixel.
    pub(super) fn pixel(&self) -> Option<Pixel> {
        let units = &self.units;
        let mut solid = [0; PER_LINE];
        for (i, solid) in solid.iter_mut().enumerate() {
            *solid = (units.low[i] | units.high[i]) & !units.waiting[i] & 0x80;
        }
        if solid == [0; PER_LINE] {
            return None;
        }
        let i = solid.iter().position(|&solid| solid != 0)?;
        let pixel = (units.high[i] >> 7) << 1 | units.low[i] >> 7;
        Some(Pixel {
            colour: 0x10 | (units.attributes[i] & 0x03) << 2 | pixel,
            behind: units.attributes[i] & 0x20 != 0,
            is_zero: i == 0 && self.zero_on_line,
        })
    }

    /// Moves on to the next pixel, after drawing one.
    pub(super) fn shift(&mut self) {
        let Units {
            waiting, low, high, ..
        } = &mut self.units;
        for i in 0..PER_LINE {
            // Adding a number to itself shifts it.
            low[i] = low[i].wrapping_add(low[i] & !waiting[i]);
            high[i] = high[i].wrapping_add(high[i] & !waiting[i]);
        }
    }

    /// Starts the units for a new line, if it is time. At the end of the pre-render line's missing
    /// dot this comes too late for the first pixel, which then is drawn at the left edge.
    pub(super) fn start_units(&mut self) {
        if self.start_in > 0 {
            self.start_in -= 1;
            if self.start_in == 0 {
                self.units.waiting = [0xFF; PER_LINE];
            }
        }
    }

    /// Counts down to each sprite's position. This goes on even while the picture is off.
    pub(super) fn count_down(&mut self) {
        let Units { waiting, x, .. } = &mut self.units;
        for i in 0..PER_LINE {
            waiting[i] &= if x[i] == 0 { 0 } else { 0xFF };
            x[i] = x[i].saturating_sub(1);
        }
    }

    /// Handles the byte that was just read. Returns true when it finds a ninth sprite.
    fn search_step(&mut self, line: u16, height: u16, first: bool) -> bool {
        let in_range = in_range(line, self.bus, height);
        match self.search {
            Search::Looking | Search::Copying(_) => self.found.write(self.bus),
            // The found sprites are complete, so the chip reads them instead.
            _ => self.bus = self.found.read(),
        }
        match self.search {
            Search::Looking if in_range => {
                self.zero_found |= first;
                self.found.step();
                self.search = Search::Copying(3);
                self.next_byte();
            }
            Search::Looking => self.next_sprite(0),
            Search::Copying(left) => {
                self.found.step();
                self.search = match left {
                    1 if self.found.wrapped => Search::Full,
                    1 => Search::Looking,
                    _ => Search::Copying(left - 1),
                };
                self.next_byte();
                self.align(left, in_range);
            }
            Search::Full if in_range => {
                self.search = Search::Skipping(3);
                self.next_byte();
                return true;
            }
            // The bug: this also moves to the next byte within the sprite, so the chip goes on to
            // take tile numbers, attributes and X for Y.
            Search::Full => self.next_sprite(self.address.wrapping_add(1) & 0x03),
            Search::Skipping(left) => {
                self.search = match left {
                    1 => Search::Done,
                    _ => Search::Skipping(left - 1),
                };
                self.next_byte();
                self.align(left, in_range);
            }
            Search::Done => self.next_sprite(0),
        }
        false
    }

    /// The chip also compares X with the line, by mistake. It only matters if a program has
    /// started the search in the middle of a sprite.
    fn align(&mut self, bytes_left: u8, in_range: bool) {
        if bytes_left == 1 && !in_range {
            self.address &= 0xFC;
        }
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

/// Whether a sprite with this Y is on the line after `line`. The pre-render line counts as line 5.
fn in_range(line: u16, y: u8, height: u16) -> bool {
    (line & 0xFF).wrapping_sub(y as u16) < height
}

impl Ppu {
    pub(super) fn sprite_dot(&mut self, cartridge: &mut Cartridge) {
        let dot = self.dot;
        let search = self.line != PRE_RENDER_LINE;
        let height = self.sprite_height();
        let switched_on = self.picture_on();
        let sprites = &mut self.sprites;
        match dot {
            1..=64 => {
                if dot == 1 && !search {
                    sprites.corrupt_row();
                }
                sprites.bus = 0xFF;
                if search && dot.is_multiple_of(2) {
                    sprites.found.write(0xFF);
                    sprites.found.step();
                }
            }
            65..=256 if search => {
                if dot == 65 {
                    sprites.search = Search::Looking;
                    sprites.zero_found = false;
                }
                if dot % 2 == 1 {
                    sprites.bus = sprites.read();
                } else {
                    let address = sprites.address;
                    if sprites.search_step(self.line, height, dot == 66) {
                        self.late_flags |= STATUS_OVERFLOW;
                    }
                    if !switched_on {
                        // This address stops a little before the rest of the chip.
                        sprites.address = address;
                    }
                }
            }
            257..=320 => {
                if dot == 257 {
                    sprites.zero_on_line = sprites.zero_found;
                }
                sprites.address = 0;
                self.fetch_sprite(cartridge);
            }
            321.. => sprites.bus = sprites.found.read(),
            _ => {}
        }
        match dot {
            64 | 256 | 340 => self.sprites.found.rewind(),
            339 => self.sprites.start_in = 3,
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
        let sprites = &mut self.sprites;
        // The chip stores each byte one dot after it has read it.
        let last = std::mem::replace(&mut sprites.bus, sprites.found.read());
        match step {
            1..=3 => sprites.fetching[step - 1] = last,
            4 => {
                sprites.units.x[index] = last;
                sprites.units.attributes[index] = sprites.fetching[2];
            }
            _ => {}
        }
        // The chip stays at X while it fetches the pattern.
        if matches!(step, 0..=2 | 7) {
            sprites.found.step();
        }

        let plane = if step >= 6 { 8 } else { 0 };
        match step {
            // Two nametable fetches that nothing uses.
            0 | 2 => self.put_address(self.tile_address(), cartridge),
            1 | 3 => {
                self.fetch(self.tile_address(), cartridge);
            }
            4 | 6 => self.put_address(self.sprite_pattern_address() | plane, cartridge),
            _ => {
                let mut bits = self.fetch(self.sprite_pattern_address() | plane, cartridge);
                let [y, _, attributes] = self.sprites.fetching;
                if !in_range(self.line, y, self.sprite_height()) {
                    bits = 0;
                }
                if attributes & 0x40 != 0 {
                    bits = bits.reverse_bits();
                }
                if step == 5 {
                    self.sprites.units.low[index] = bits;
                } else {
                    self.sprites.units.high[index] = bits;
                }
            }
        }
    }

    fn sprite_pattern_address(&self) -> u16 {
        let [y, tile, attributes] = self.sprites.fetching;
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
