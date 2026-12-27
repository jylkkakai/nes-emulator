//! Bank switching. A mapper holds only its registers, and works out from them which parts of the
//! cartridge's memory the console sees.

use super::mmc3::Mmc3;
use super::{Header, LoadError, Mirroring};
use serde::{Deserialize, Serialize};

/// Units of the banks in [`Layout`].
pub(super) const PRG_BANK: usize = 0x2000;
pub(super) const CHR_BANK: usize = 0x0400;

/// What the console sees of the cartridge. Bank numbers beyond the end of the memory wrap around.
#[derive(Clone, Debug, Default)]
pub(super) struct Layout {
    /// The 8 KiB banks at 0x8000, 0xA000, 0xC000 and 0xE000.
    pub prg: [usize; 4],
    /// The 1 KiB banks of pattern data at 0x0000, 0x0400 and so on.
    pub chr: [usize; 8],
    /// The 8 KiB bank of RAM at 0x6000, if it is switched on.
    pub ram: Option<usize>,
    /// Writes to the RAM do nothing.
    pub ram_protected: bool,
    pub mirroring: Mirroring,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) enum Mapper {
    /// Mapper 0: no bank switching.
    Nrom,
    /// Mapper 1.
    Mmc1(Mmc1),
    /// Mapper 2: 16 KiB of PRG, and the last 16 KiB fixed.
    Uxrom { bank: u8 },
    /// Mapper 3: 8 KiB of CHR.
    Cnrom { bank: u8 },
    /// Mapper 4.
    Mmc3(Mmc3),
    /// Mapper 7: 32 KiB of PRG, and a choice of one of the two nametables.
    Axrom { register: u8 },
}

impl Mapper {
    pub(super) fn new(header: &Header) -> Result<Self, LoadError> {
        match header.mapper {
            0 if header.prg_rom_size > 0x8000 => Err(LoadError::BadHeader(
                "mapper 0 has at most 32 KiB of PRG ROM",
            )),
            0 if header.chr_rom_size > 0x2000 => Err(LoadError::BadHeader(
                "mapper 0 has at most 8 KiB of CHR ROM",
            )),
            0 => Ok(Mapper::Nrom),
            1 => Ok(Mapper::Mmc1(Mmc1::new())),
            2 => Ok(Mapper::Uxrom { bank: 0 }),
            3 => Ok(Mapper::Cnrom { bank: 0 }),
            4 => Ok(Mapper::Mmc3(Mmc3::new(header))),
            7 => Ok(Mapper::Axrom { register: 0 }),
            other => Err(LoadError::UnsupportedMapper(other)),
        }
    }

    /// Whether the ROM also drives the data bus during a write, so that the mapper only sees the
    /// bits that are 1 in both. iNES files can't tell, and most games work either way.
    pub(super) fn has_bus_conflicts(&self, header: &Header) -> bool {
        let simple = matches!(
            self,
            Mapper::Uxrom { .. } | Mapper::Cnrom { .. } | Mapper::Axrom { .. }
        );
        simple && header.submapper == 2
    }

    /// A write to 0x8000 or above in the given CPU cycle.
    pub(super) fn write(&mut self, addr: u16, value: u8, cycle: u64) {
        match self {
            Mapper::Nrom => {}
            Mapper::Mmc1(mmc1) => mmc1.write(addr, value, cycle),
            Mapper::Uxrom { bank } | Mapper::Cnrom { bank } => *bank = value,
            Mapper::Mmc3(mmc3) => mmc3.write(addr, value),
            Mapper::Axrom { register } => *register = value,
        }
    }

    /// The PPU puts this address on its bus.
    pub(super) fn ppu_address(&mut self, addr: u16) {
        if let Mapper::Mmc3(mmc3) = self {
            mmc3.ppu_address(addr);
        }
    }

    pub(super) fn end_cpu_cycle(&mut self) {
        if let Mapper::Mmc3(mmc3) = self {
            mmc3.end_cpu_cycle();
        }
    }

    /// State of the interrupt line to the CPU.
    pub(super) fn irq(&self) -> bool {
        matches!(self, Mapper::Mmc3(mmc3) if mmc3.irq)
    }

    pub(super) fn layout(&self, header: &Header) -> Layout {
        let last_16k = (header.prg_rom_size / 0x4000).saturating_sub(1);
        let fixed = Layout {
            prg: [0, 1, 2, 3],
            chr: std::array::from_fn(|i| i),
            ram: Some(0),
            ram_protected: false,
            mirroring: header.mirroring,
        };
        match *self {
            Mapper::Nrom => fixed,
            Mapper::Mmc1(ref mmc1) => mmc1.layout(header, last_16k),
            Mapper::Uxrom { bank } => Layout {
                prg: prg_16k(bank as usize, last_16k),
                ..fixed
            },
            Mapper::Cnrom { bank } => Layout {
                chr: std::array::from_fn(|i| bank as usize * 8 + i),
                ..fixed
            },
            Mapper::Mmc3(ref mmc3) => mmc3.layout(header),
            Mapper::Axrom { register } => Layout {
                prg: prg_32k(register as usize & 0x0F),
                mirroring: if register & 0x10 != 0 {
                    Mirroring::SingleHigh
                } else {
                    Mirroring::SingleLow
                },
                ..fixed
            },
        }
    }
}

fn prg_16k(low: usize, high: usize) -> [usize; 4] {
    [low * 2, low * 2 + 1, high * 2, high * 2 + 1]
}

fn prg_32k(bank: usize) -> [usize; 4] {
    std::array::from_fn(|i| bank * 4 + i)
}

/// Nintendo's MMC1, whose four registers of 5 bits are written one bit at a time.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Mmc1 {
    /// The bits written so far, below a 1 that marks how many are missing.
    shifter: u8,
    last_write: Option<u64>,
    control: u8,
    chr: [u8; 2],
    prg: u8,
}

impl Mmc1 {
    const EMPTY: u8 = 0x10;

    fn new() -> Self {
        Mmc1 {
            shifter: Self::EMPTY,
            last_write: None,
            // The last bank is at 0xC000, where the reset vector is.
            control: 0x0C,
            chr: [0; 2],
            prg: 0,
        }
    }

    fn write(&mut self, addr: u16, value: u8, cycle: u64) {
        // The second write of an instruction such as INC comes too soon and is ignored.
        let previous = self.last_write.replace(cycle);
        if previous.is_some_and(|previous| previous + 1 == cycle) {
            return;
        }
        if value & 0x80 != 0 {
            self.shifter = Self::EMPTY;
            self.control |= 0x0C;
            return;
        }
        let complete = self.shifter & 1 != 0;
        self.shifter = self.shifter >> 1 | (value & 1) << 4;
        if complete {
            let register = match addr >> 13 & 3 {
                0 => &mut self.control,
                1 => &mut self.chr[0],
                2 => &mut self.chr[1],
                _ => &mut self.prg,
            };
            *register = self.shifter;
            self.shifter = Self::EMPTY;
        }
    }

    fn layout(&self, header: &Header, last_16k: usize) -> Layout {
        let chr = self.chr.map(usize::from);
        // Boards with 512 KiB of PRG ROM use a CHR bit to choose one half of it.
        let half = if header.prg_rom_size > 0x40000 {
            chr[0] & 0x10
        } else {
            0
        };
        let last = half | (last_16k & 0x0F);
        let bank = half | (self.prg as usize & 0x0F);
        let prg = match self.control >> 2 & 3 {
            0 | 1 => prg_32k(bank >> 1),
            2 => prg_16k(half, bank),
            _ => prg_16k(bank, last),
        };
        let chr_4k = if self.control & 0x10 != 0 {
            chr
        } else {
            [chr[0] & 0x1E, chr[0] | 1]
        };
        // Boards with more than 8 KiB of RAM use other CHR bits for that.
        let ram = match header.prg_ram_size {
            0x8000.. => chr[0] >> 2 & 3,
            0x4000.. => chr[0] >> 3 & 1,
            _ => 0,
        };
        Layout {
            prg,
            chr: std::array::from_fn(|i| chr_4k[i / 4] * 4 + i % 4),
            ram: (self.prg & 0x10 == 0).then_some(ram),
            ram_protected: false,
            mirroring: match self.control & 3 {
                0 => Mirroring::SingleLow,
                1 => Mirroring::SingleHigh,
                2 => Mirroring::Vertical,
                _ => Mirroring::Horizontal,
            },
        }
    }
}
