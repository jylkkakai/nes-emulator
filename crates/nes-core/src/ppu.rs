//! The 2C02 picture chip, one dot at a time. Each line has 341 dots and each frame 262 lines:
//! 240 with the picture, an idle one, 20 of vertical blank and the pre-render line.

mod background;
mod sprites;
#[cfg(test)]
mod tests;

use crate::cartridge::Cartridge;
use background::Background;
use serde::{Deserialize, Serialize};
use sprites::Sprites;

pub const WIDTH: usize = 256;
pub const HEIGHT: usize = 240;

const DOTS: u16 = 341;
const VBLANK_LINE: u16 = 241;
const PRE_RENDER_LINE: u16 = 261;

// $2000
const CTRL_INCREMENT_32: u8 = 0x04;
const CTRL_SPRITE_TABLE: u8 = 0x08;
const CTRL_BACKGROUND_TABLE: u8 = 0x10;
const CTRL_TALL_SPRITES: u8 = 0x20;
const CTRL_NMI: u8 = 0x80;
// $2001
const MASK_GREY: u8 = 0x01;
const MASK_LEFT_BACKGROUND: u8 = 0x02;
const MASK_LEFT_SPRITES: u8 = 0x04;
const MASK_BACKGROUND: u8 = 0x08;
const MASK_SPRITES: u8 = 0x10;
// $2002
const STATUS_OVERFLOW: u8 = 0x20;
const STATUS_SPRITE_0: u8 = 0x40;
const STATUS_VBLANK: u8 = 0x80;

/// Frames until an undriven bit of the data bus has faded to 0, about 0.6 seconds.
const DECAY_FRAMES: u64 = 36;

/// Dots from the end of a CPU access until the chip acts on it. The tests allow 1 to 3 for the first.
const ADDRESS_DELAY: u8 = 2;
const READ_DELAY: u8 = 4;

#[derive(Serialize, Deserialize)]
pub struct Ppu {
    line: u16,
    /// The dot that the next [`Ppu::tick`] runs.
    dot: u16,
    frame: u64,

    ctrl: u8,
    mask: u8,
    /// Whether the picture is on. This follows `mask` two dots later.
    rendering: bool,
    /// The same for the dot after the next one.
    rendering_next: bool,
    status: u8,
    /// Sprite flags that come up in the next dot.
    late_flags: u8,
    /// The VBlank flag before the last dot.
    vblank_before: bool,
    /// Address in video memory, which is also the scroll position while drawing: fine Y (3 bits),
    /// nametable (2), coarse Y (5) and coarse X (5).
    v: u16,
    /// What `v` is reloaded from, at the start of each line and frame.
    t: u16,
    fine_x: u8,
    /// Whether the next write to $2005 or $2006 is the second one.
    second_write: bool,
    /// Dots until a write to $2006 copies `t` to `v`.
    copy_in: u8,
    read_buffer: u8,
    /// Dots until a read of $2007 fills the buffer. Until then, another one does nothing.
    read_in: u8,
    /// The low byte of the address and the data share their pins, so a chip on the board has to
    /// remember the former.
    address_latch: u8,
    /// What was last read from video memory.
    data: u8,

    /// The last value on the chip's own data bus, and the frame in which each bit was driven.
    bus: u8,
    bus_driven: [u64; 8],

    #[serde(with = "crate::state::bytes")]
    vram: [u8; 0x1000],
    palette: [u8; 32],
    background: Background,
    sprites: Sprites,
    /// Colours of the picture being drawn: bits 0-5 are the colour, 6-8 the emphasis bits.
    picture: Box<[u16]>,
}

impl Ppu {
    pub(crate) fn new() -> Self {
        Ppu {
            line: 0,
            dot: 0,
            frame: 0,
            ctrl: 0,
            mask: 0,
            rendering: false,
            rendering_next: false,
            status: 0,
            late_flags: 0,
            vblank_before: false,
            v: 0,
            t: 0,
            fine_x: 0,
            second_write: false,
            copy_in: 0,
            read_buffer: 0,
            read_in: 0,
            address_latch: 0,
            data: 0,
            bus: 0,
            bus_driven: [0; 8],
            vram: [0; 0x1000],
            palette: [0; 32],
            background: Background::default(),
            sprites: Sprites::new(),
            picture: vec![0x0F; WIDTH * HEIGHT].into(),
        }
    }

    /// What the console's reset button does. Memory and the position in the frame survive.
    pub(crate) fn reset(&mut self) {
        self.ctrl = 0;
        self.mask = 0;
        self.t = 0;
        self.fine_x = 0;
        self.second_write = false;
        self.read_buffer = 0;
    }

    /// Line and dot of the beam.
    pub fn position(&self) -> (u16, u16) {
        (self.line, self.dot)
    }

    /// Number of finished pictures.
    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// The picture, row by row; complete when [`Ppu::frame`] has just changed. Turn the values
    /// into colours with [`crate::video::rgb_palette`].
    pub fn picture(&self) -> &[u16] {
        &self.picture
    }

    /// State of the interrupt line to the CPU.
    pub(crate) fn nmi(&self) -> bool {
        self.ctrl & CTRL_NMI != 0 && self.status & STATUS_VBLANK != 0
    }

    /// Whether the chip is using video memory by itself right now.
    fn fetching(&self) -> bool {
        self.rendering && (self.line < HEIGHT as u16 || self.line == PRE_RENDER_LINE)
    }

    /// Runs one dot.
    pub(crate) fn tick(&mut self, cartridge: &mut Cartridge) {
        self.vblank_before = self.status & STATUS_VBLANK != 0;
        self.status |= std::mem::take(&mut self.late_flags);
        match (self.line, self.dot) {
            (VBLANK_LINE, 1) => self.status |= STATUS_VBLANK,
            (PRE_RENDER_LINE, 1) => self.status = 0,
            _ => {}
        }
        if self.fetching() {
            self.sprite_dot(cartridge);
            self.background_dot(cartridge);
        } else {
            self.sprites.rest();
            // The bus shows where the CPU will read or write next.
            cartridge.ppu_address(self.v & 0x3FFF);
            if self.read_in == 1 {
                self.address_latch = self.v as u8;
                self.fetch(self.v, cartridge);
            }
        }
        let visible = self.line < HEIGHT as u16;
        if visible && (1..=WIDTH as u16).contains(&self.dot) {
            self.draw_pixel();
        }
        self.sprites.start_units();
        if visible && self.dot < WIDTH as u16 {
            self.sprites.count_down();
        }
        self.finish_accesses();
        self.advance();
        self.rendering = self.rendering_next;
        self.rendering_next = self.picture_on();
    }

    /// Whether the program wants a picture.
    fn picture_on(&self) -> bool {
        self.mask & (MASK_BACKGROUND | MASK_SPRITES) != 0
    }

    /// The late part of what the CPU did with $2006 and $2007.
    fn finish_accesses(&mut self) {
        if self.read_in > 0 {
            self.read_in -= 1;
            if self.read_in == 0 {
                // While the chip fetches its own data, the buffer gets a copy of that.
                self.read_buffer = self.data;
                self.step_address();
            }
        }
        if self.copy_in > 0 {
            self.copy_in -= 1;
            if self.copy_in == 0 {
                self.v = self.t;
            }
        }
    }

    fn advance(&mut self) {
        self.dot += 1;
        // Every second frame is one dot shorter while the picture is on. This looks at the register
        // itself, without the usual delay.
        let skip = self.line == PRE_RENDER_LINE
            && self.dot == DOTS - 1
            && self.frame % 2 == 1
            && self.picture_on();
        if self.dot < DOTS && !skip {
            return;
        }
        self.dot = 0;
        self.line += 1;
        if self.line == HEIGHT as u16 {
            self.frame += 1;
        } else if self.line > PRE_RENDER_LINE {
            self.line = 0;
        }
    }

    fn draw_pixel(&mut self) {
        let x = self.dot as usize - 1;
        let index = if self.rendering {
            let background = self.background_pixel();
            let sprite = self.sprites.pixel();
            self.sprites.shift();
            let show = |all, left| self.mask & all != 0 && (x >= 8 || self.mask & left != 0);
            let background = if show(MASK_BACKGROUND, MASK_LEFT_BACKGROUND) {
                background
            } else {
                0
            };
            match sprite.filter(|_| show(MASK_SPRITES, MASK_LEFT_SPRITES)) {
                Some(sprite) => {
                    if sprite.is_zero && background != 0 && x != 255 {
                        self.late_flags |= STATUS_SPRITE_0;
                    }
                    if background == 0 || !sprite.behind {
                        sprite.colour
                    } else {
                        background
                    }
                }
                None => background,
            }
        } else if self.v & 0x3F00 == 0x3F00 {
            // With the picture off, the chip shows the palette entry that it is pointed at.
            self.v as u8 & 0x1F
        } else {
            0
        };
        let emphasis = (self.mask as u16 >> 5) << 6;
        self.picture[self.line as usize * WIDTH + x] = self.colour(index) as u16 | emphasis;
    }

    fn colour(&self, index: u8) -> u8 {
        let grey = if self.mask & MASK_GREY != 0 {
            0x30
        } else {
            0x3F
        };
        self.palette[palette_index(index as u16)] & grey
    }

    /// The first half of a fetch.
    fn put_address(&mut self, addr: u16, cartridge: &mut Cartridge) {
        cartridge.ppu_address(addr);
        if self.read_in == 1 {
            // The CPU's read puts data on the shared pins at the same time, and that wins.
            self.address_latch = self.data;
            self.fetch(addr, cartridge);
        } else {
            self.address_latch = addr as u8;
        }
    }

    /// The second half: reads video memory below the palette. The low byte of the address is the
    /// one from the first half.
    fn fetch(&mut self, addr: u16, cartridge: &mut Cartridge) -> u8 {
        self.data = match (addr & 0x3F00) | self.address_latch as u16 {
            addr @ 0x2000.. => self.vram[cartridge.nametable_index(addr)],
            addr => cartridge.ppu_read(addr),
        };
        self.data
    }

    /// Looks at video memory without side effects.
    pub(crate) fn peek(&self, addr: u16, cartridge: &Cartridge) -> u8 {
        match addr & 0x3FFF {
            addr @ 0x3F00.. => self.palette[palette_index(addr)],
            addr @ 0x2000.. => self.vram[cartridge.nametable_index(addr)],
            addr => cartridge.ppu_read(addr),
        }
    }

    /// Puts the bits in `driven` on the chip's data bus and gives all of it. The others keep
    /// their last value until it has faded.
    fn drive_bus(&mut self, value: u8, driven: u8) -> u8 {
        for bit in 0..8 {
            let selected = 1 << bit;
            if driven & selected != 0 {
                self.bus = (self.bus & !selected) | (value & selected);
                self.bus_driven[bit] = self.frame;
            } else if self.frame - self.bus_driven[bit] > DECAY_FRAMES {
                self.bus &= !selected;
            }
        }
        self.bus
    }

    /// A read by the CPU of register `$2000 + register`.
    pub(crate) fn read(&mut self, register: u16) -> u8 {
        match register {
            2 => {
                // The chip looks at the VBlank flag when the access starts, and at the others when
                // it ends. A flag that comes up in between is lost.
                let mut value = self.status & !STATUS_VBLANK;
                if self.vblank_before {
                    value |= STATUS_VBLANK;
                }
                self.status &= !STATUS_VBLANK;
                self.second_write = false;
                self.drive_bus(value, 0xE0)
            }
            4 => {
                let value = if self.fetching() {
                    self.sprites.bus()
                } else {
                    self.sprites.read()
                };
                self.drive_bus(value, 0xFF)
            }
            // The CPU cycle right after another read comes too soon.
            7 if self.read_in > 0 => self.drive_bus(0, 0),
            7 => {
                self.read_in = READ_DELAY;
                if self.v & 0x3F00 == 0x3F00 {
                    let colour = self.colour(self.v as u8 & 0x1F);
                    self.drive_bus(colour, 0x3F)
                } else {
                    self.drive_bus(self.read_buffer, 0xFF)
                }
            }
            _ => self.drive_bus(0, 0),
        }
    }

    /// A write by the CPU to register `$2000 + register`.
    pub(crate) fn write(&mut self, register: u16, value: u8, cartridge: &mut Cartridge) {
        self.drive_bus(value, 0xFF);
        let wide = value as u16;
        match register {
            0 => {
                self.ctrl = value;
                self.t = (self.t & !0x0C00) | (wide & 0x03) << 10;
            }
            1 => self.mask = value,
            3 => self.sprites.set_address(value),
            4 if self.fetching() => self.sprites.glitch_address(),
            4 => self.sprites.write(value),
            5 if !self.second_write => {
                self.t = (self.t & !0x001F) | wide >> 3;
                self.fine_x = value & 0x07;
                self.second_write = true;
            }
            5 => {
                self.t = (self.t & !0x73E0) | (wide & 0x07) << 12 | (wide & 0xF8) << 2;
                self.second_write = false;
            }
            6 if !self.second_write => {
                self.t = (self.t & 0x00FF) | (wide & 0x3F) << 8;
                self.second_write = true;
            }
            6 => {
                self.t = (self.t & 0xFF00) | wide;
                self.copy_in = ADDRESS_DELAY;
                self.second_write = false;
            }
            7 => {
                if self.read_in > 0 {
                    // Read-modify-write instructions don't wait for their read.
                    self.read_in = 0;
                    self.address_latch = self.v as u8;
                    self.read_buffer = self.fetch(self.v, cartridge);
                    self.step_address();
                }
                match self.v & 0x3FFF {
                    addr @ 0x3F00.. => self.palette[palette_index(addr)] = value & 0x3F,
                    addr @ 0x2000.. => self.vram[cartridge.nametable_index(addr)] = value,
                    addr => cartridge.ppu_write(addr, value),
                }
                self.step_address();
            }
            _ => {}
        }
    }

    /// Moves `v` after an access to $2007.
    fn step_address(&mut self) {
        if self.fetching() {
            // The chip is using v as its scroll position, and both of its counters step.
            self.next_column();
            self.next_row();
        } else {
            let step = if self.ctrl & CTRL_INCREMENT_32 != 0 {
                32
            } else {
                1
            };
            self.v = self.v.wrapping_add(step) & 0x7FFF;
        }
    }
}

/// Colour 0 of each sprite palette is the same memory as that of the background palette.
fn palette_index(addr: u16) -> usize {
    let index = addr as usize & 0x1F;
    if index & 0x13 == 0x10 {
        index & 0x0F
    } else {
        index
    }
}
