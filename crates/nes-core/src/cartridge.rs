//! Cartridges, loaded from iNES and NES 2.0 files.

mod header;
mod mapper;
mod mmc3;
#[cfg(test)]
mod tests;

pub use header::{Header, Mirroring};
use mapper::{CHR_BANK, Layout, Mapper, PRG_BANK};
use serde::{Deserialize, Serialize};
use std::fmt;

const TRAINER_SIZE: usize = 512;

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum LoadError {
    /// The file doesn't start with an iNES header.
    NotINes,
    /// The file is shorter than its header says.
    Truncated {
        expected: usize,
        actual: usize,
    },
    /// The header has impossible sizes.
    BadHeader(&'static str),
    UnsupportedMapper(u16),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            LoadError::NotINes => write!(f, "not an iNES (.nes) file"),
            LoadError::Truncated { expected, actual } => write!(
                f,
                "the file is incomplete: it has {actual} bytes and needs {expected}"
            ),
            LoadError::BadHeader(what) => write!(f, "bad header: {what}"),
            LoadError::UnsupportedMapper(mapper) => write!(f, "mapper {mapper} isn't supported"),
        }
    }
}

impl std::error::Error for LoadError {}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Cartridge {
    #[serde(skip)]
    header: Header,
    #[serde(skip)]
    prg_rom: Vec<u8>,
    prg_ram: Vec<u8>,
    #[serde(skip)]
    chr_rom: Vec<u8>,
    /// Empty if there is CHR ROM.
    chr_ram: Vec<u8>,
    mapper: Mapper,
    /// What `mapper` shows at the moment.
    #[serde(skip)]
    layout: Layout,
    /// PRG RAM was written since [`Cartridge::take_save`].
    #[serde(skip)]
    ram_changed: bool,
}

impl Cartridge {
    /// Reads the contents of a `.nes` file.
    pub fn from_bytes(file: &[u8]) -> Result<Self, LoadError> {
        let header = Header::parse(file)?;
        let mapper = Mapper::new(&header)?;

        let trainer_size = if header.trainer { TRAINER_SIZE } else { 0 };
        let prg_start = header::SIZE + trainer_size;
        let prg_end = prg_start.saturating_add(header.prg_rom_size);
        let expected = prg_end.saturating_add(header.chr_rom_size);
        if file.len() < expected {
            return Err(LoadError::Truncated {
                expected,
                actual: file.len(),
            });
        }

        let mut prg_ram = vec![0; header.prg_ram_size];
        if header.trainer && prg_ram.len() >= 0x1000 + TRAINER_SIZE {
            // A trainer is a patch that appears at 0x7000.
            prg_ram[0x1000..0x1000 + TRAINER_SIZE].copy_from_slice(&file[header::SIZE..prg_start]);
        }
        let chr_ram_size = if header.chr_rom_size > 0 {
            0
        } else {
            header.chr_ram_size
        };
        Ok(Cartridge {
            chr_rom: file[prg_end..expected].to_vec(),
            chr_ram: vec![0; chr_ram_size],
            prg_rom: file[prg_start..prg_end].to_vec(),
            prg_ram,
            layout: mapper.layout(&header),
            mapper,
            ram_changed: false,
            header,
        })
    }

    pub fn header(&self) -> &Header {
        &self.header
    }

    /// Tells games apart.
    pub(crate) fn identity(&self) -> [u8; 8] {
        let mapper = [self.header.mapper as u8, self.header.submapper];
        let ram_sizes =
            [self.prg_ram.len() as u32, self.chr_ram.len() as u32].map(u32::to_le_bytes);
        crate::state::hash(&[
            &mapper,
            ram_sizes.as_flattened(),
            &self.prg_rom,
            &self.chr_rom,
        ])
    }

    /// Completes a loaded cartridge with what isn't part of the state, from the same cartridge.
    pub(crate) fn take_rom(&mut self, old: &mut Cartridge) {
        self.ram_changed = old.ram_changed || self.prg_ram != old.prg_ram;
        self.header = std::mem::take(&mut old.header);
        self.prg_rom = std::mem::take(&mut old.prg_rom);
        self.chr_rom = std::mem::take(&mut old.chr_rom);
        self.layout = self.mapper.layout(&self.header);
    }

    /// What a battery keeps when the console is off, or `None` for cartridges without one.
    pub fn save(&self) -> Option<&[u8]> {
        (self.header.battery && !self.prg_ram.is_empty()).then_some(&self.prg_ram)
    }

    /// Like [`Cartridge::save`], but only if the RAM was written since the last call.
    pub fn take_save(&mut self) -> Option<&[u8]> {
        if !std::mem::take(&mut self.ram_changed) {
            return None;
        }
        self.save()
    }

    /// Makes the next [`Cartridge::take_save`] give the RAM again.
    pub fn save_failed(&mut self) {
        self.ram_changed = true;
    }

    /// Puts back what [`Cartridge::save`] gave. Returns false and changes nothing if the size
    /// is wrong or there is no battery.
    pub fn load_save(&mut self, save: &[u8]) -> bool {
        if self
            .save()
            .is_none_or(|current| current.len() != save.len())
        {
            return false;
        }
        self.prg_ram.copy_from_slice(save);
        true
    }

    /// What the cartridge puts on the bus, or `None` where it leaves the bus alone.
    pub fn cpu_read(&self, addr: u16) -> Option<u8> {
        match addr {
            0x8000.. => {
                let bank = self.layout.prg[(addr as usize - 0x8000) / PRG_BANK];
                let offset = bank * PRG_BANK + addr as usize % PRG_BANK;
                Some(self.prg_rom[offset % self.prg_rom.len()])
            }
            0x6000..0x8000 => self.ram_offset(addr).map(|offset| self.prg_ram[offset]),
            _ => None,
        }
    }

    /// A write by the CPU, in the given cycle.
    pub fn cpu_write(&mut self, addr: u16, mut value: u8, cycle: u64) {
        match addr {
            0x8000.. => {
                if self.mapper.has_bus_conflicts(&self.header) {
                    value &= self.cpu_read(addr).unwrap_or(0xFF);
                }
                self.mapper.write(addr, value, cycle);
                self.layout = self.mapper.layout(&self.header);
            }
            0x6000..0x8000 => {
                if let Some(offset) = self.ram_offset(addr)
                    && !self.layout.ram_protected
                {
                    self.prg_ram[offset] = value;
                    self.ram_changed = true;
                }
            }
            _ => {}
        }
    }

    fn ram_offset(&self, addr: u16) -> Option<usize> {
        let bank = self.layout.ram.filter(|_| !self.prg_ram.is_empty())?;
        Some((bank * 0x2000 + addr as usize % 0x2000) % self.prg_ram.len())
    }

    /// Pattern data, at 0 to 0x1FFF.
    pub fn ppu_read(&self, addr: u16) -> u8 {
        let chr = if self.chr_rom.is_empty() {
            &self.chr_ram
        } else {
            &self.chr_rom
        };
        if chr.is_empty() {
            return 0;
        }
        chr[self.chr_offset(addr, chr.len())]
    }

    pub fn ppu_write(&mut self, addr: u16, value: u8) {
        if !self.chr_ram.is_empty() {
            let offset = self.chr_offset(addr, self.chr_ram.len());
            self.chr_ram[offset] = value;
        }
    }

    /// The PPU puts this address on its bus. Some mappers watch for changes.
    pub fn ppu_address(&mut self, addr: u16) {
        self.mapper.ppu_address(addr);
    }

    pub fn end_cpu_cycle(&mut self) {
        self.mapper.end_cpu_cycle();
    }

    /// State of the interrupt line to the CPU.
    pub fn irq(&self) -> bool {
        self.mapper.irq()
    }

    fn chr_offset(&self, addr: u16, size: usize) -> usize {
        let bank = self.layout.chr[addr as usize / CHR_BANK % 8];
        (bank * CHR_BANK + addr as usize % CHR_BANK) % size
    }

    /// Where in video RAM a nametable address (0x2000 to 0x3FFF) is.
    pub fn nametable_index(&self, addr: u16) -> usize {
        let addr = addr as usize & 0x0FFF;
        match self.layout.mirroring {
            Mirroring::Horizontal => (addr >> 1 & 0x400) | (addr & 0x3FF),
            Mirroring::Vertical => addr & 0x7FF,
            Mirroring::FourScreen => addr,
            Mirroring::SingleLow => addr & 0x3FF,
            Mirroring::SingleHigh => 0x400 | (addr & 0x3FF),
        }
    }
}
