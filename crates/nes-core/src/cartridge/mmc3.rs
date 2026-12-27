//! Nintendo's MMC3, which switches small banks and counts lines of the picture.

use super::mapper::Layout;
use super::{Header, Mirroring};
use serde::{Deserialize, Serialize};

/// The count only goes on if the PPU's address line A12 was low for this many CPU cycles before.
/// So the short pauses between the tiles of a line don't count.
const FILTER: u8 = 3;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Mmc3 {
    /// Which of `banks` the next write sets, and two bits that swap parts of the layout.
    select: u8,
    banks: [u8; 8],
    horizontal: bool,
    /// Bit 7 switches the RAM on and bit 6 protects it from writes.
    ram: u8,

    counter: u8,
    counter_start: u8,
    restart: bool,
    irq_enabled: bool,
    pub(super) irq: bool,
    a12: bool,
    cycles_low: u8,
    /// Chips made by NEC don't request an interrupt when 0 is followed by 0.
    nec: bool,
}

impl Mmc3 {
    pub(super) fn new(header: &Header) -> Self {
        Mmc3 {
            select: 0,
            banks: [0, 2, 4, 5, 6, 7, 0, 1],
            horizontal: header.mirroring == Mirroring::Horizontal,
            ram: 0x80,
            counter: 0,
            counter_start: 0,
            restart: false,
            irq_enabled: false,
            irq: false,
            a12: false,
            cycles_low: 0,
            nec: header.submapper == 4,
        }
    }

    pub(super) fn write(&mut self, addr: u16, value: u8) {
        match (addr & 0xE000, addr & 1) {
            (0x8000, 0) => self.select = value,
            (0x8000, _) => self.banks[self.select as usize & 7] = value,
            (0xA000, 0) => self.horizontal = value & 1 != 0,
            (0xA000, _) => self.ram = value,
            (0xC000, 0) => self.counter_start = value,
            (0xC000, _) => {
                self.counter = 0;
                self.restart = true;
            }
            (_, 0) => {
                self.irq_enabled = false;
                self.irq = false;
            }
            _ => self.irq_enabled = true,
        }
    }

    /// The PPU puts this address on its bus.
    pub(super) fn ppu_address(&mut self, addr: u16) {
        let a12 = addr & 0x1000 != 0;
        if a12 && !self.a12 && self.cycles_low >= FILTER {
            self.count();
        }
        if a12 {
            self.cycles_low = 0;
        }
        self.a12 = a12;
    }

    pub(super) fn end_cpu_cycle(&mut self) {
        if !self.a12 {
            self.cycles_low = self.cycles_low.saturating_add(1);
        }
    }

    fn count(&mut self) {
        let was_zero = self.counter == 0 && !self.restart;
        if self.counter == 0 || self.restart {
            self.counter = self.counter_start;
            self.restart = false;
        } else {
            self.counter -= 1;
        }
        if self.counter == 0 && self.irq_enabled && !(self.nec && was_zero) {
            self.irq = true;
        }
    }

    pub(super) fn layout(&self, header: &Header) -> Layout {
        let bank = |i: usize| self.banks[i] as usize;
        let last = (header.prg_rom_size / 0x2000).saturating_sub(1);
        let (switched, fixed) = (bank(6) & 0x3F, last.saturating_sub(1));
        let (first, third) = if self.select & 0x40 != 0 {
            (fixed, switched)
        } else {
            (switched, fixed)
        };
        let mut chr = [
            bank(0) & !1,
            bank(0) | 1,
            bank(1) & !1,
            bank(1) | 1,
            bank(2),
            bank(3),
            bank(4),
            bank(5),
        ];
        if self.select & 0x80 != 0 {
            chr.rotate_left(4);
        }
        Layout {
            prg: [first, bank(7) & 0x3F, third, last],
            chr,
            ram: (self.ram & 0x80 != 0).then_some(0),
            ram_protected: self.ram & 0x40 != 0,
            mirroring: match header.mirroring {
                Mirroring::FourScreen => Mirroring::FourScreen,
                _ if self.horizontal => Mirroring::Horizontal,
                _ => Mirroring::Vertical,
            },
        }
    }
}
