//! Cartridges, loaded from iNES and NES 2.0 files.

mod header;
#[cfg(test)]
mod tests;

pub use header::{Header, Mirroring};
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

/// A cartridge without bank switching (NROM, mapper 0), so far the only kind.
#[derive(Clone, Debug)]
pub struct Cartridge {
    header: Header,
    prg_rom: Vec<u8>,
    prg_ram: Vec<u8>,
    /// CHR ROM, or RAM if the header has no ROM.
    chr: Vec<u8>,
}

impl Cartridge {
    /// Reads the contents of a `.nes` file.
    pub fn from_bytes(file: &[u8]) -> Result<Self, LoadError> {
        let header = Header::parse(file)?;
        if header.mapper != 0 {
            return Err(LoadError::UnsupportedMapper(header.mapper));
        }
        if header.prg_rom_size > 0x8000 {
            return Err(LoadError::BadHeader(
                "mapper 0 has at most 32 KiB of PRG ROM",
            ));
        }
        if header.chr_rom_size > 0x2000 {
            return Err(LoadError::BadHeader(
                "mapper 0 has at most 8 KiB of CHR ROM",
            ));
        }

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
        let chr = if header.chr_rom_size > 0 {
            file[prg_end..expected].to_vec()
        } else {
            vec![0; header.chr_ram_size.min(0x2000)]
        };
        Ok(Cartridge {
            chr,
            prg_rom: file[prg_start..prg_end].to_vec(),
            prg_ram,
            header,
        })
    }

    pub fn header(&self) -> &Header {
        &self.header
    }

    /// What the cartridge puts on the bus, or `None` where it leaves the bus alone.
    pub fn cpu_read(&self, addr: u16) -> Option<u8> {
        match addr {
            0x8000.. => Some(self.prg_rom[(addr as usize - 0x8000) % self.prg_rom.len()]),
            0x6000..0x8000 if !self.prg_ram.is_empty() => {
                Some(self.prg_ram[(addr as usize - 0x6000) % self.prg_ram.len()])
            }
            _ => None,
        }
    }

    pub fn cpu_write(&mut self, addr: u16, value: u8) {
        if (0x6000..0x8000).contains(&addr) && !self.prg_ram.is_empty() {
            let index = (addr as usize - 0x6000) % self.prg_ram.len();
            self.prg_ram[index] = value;
        }
    }

    /// Pattern data, at 0 to 0x1FFF.
    pub fn ppu_read(&self, addr: u16) -> u8 {
        if self.chr.is_empty() {
            return 0;
        }
        self.chr[addr as usize % self.chr.len()]
    }

    pub fn ppu_write(&mut self, addr: u16, value: u8) {
        if self.header.chr_rom_size == 0 && !self.chr.is_empty() {
            let index = addr as usize % self.chr.len();
            self.chr[index] = value;
        }
    }

    /// Where in video RAM a nametable address (0x2000 to 0x3FFF) is.
    pub fn nametable_index(&self, addr: u16) -> usize {
        let addr = addr as usize & 0x0FFF;
        match self.header.mirroring {
            Mirroring::Horizontal => (addr >> 1 & 0x400) | (addr & 0x3FF),
            Mirroring::Vertical => addr & 0x7FF,
            Mirroring::FourScreen => addr,
        }
    }
}
