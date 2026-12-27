//! The 16-byte header of `.nes` files, in the original iNES format and its successor NES 2.0.

use super::LoadError;

pub(super) const SIZE: usize = 16;

/// How the console's 2 KiB of video RAM appears as four nametables.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Mirroring {
    /// The left and right nametables are the same, for vertical scrolling.
    #[default]
    Horizontal,
    /// The top and bottom nametables are the same, for horizontal scrolling.
    Vertical,
    /// The cartridge has extra RAM, so that all four are different.
    FourScreen,
    /// All four are the same, in the first or second half of the RAM. Only mappers do this.
    SingleLow,
    SingleHigh,
}

#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Header {
    pub nes2: bool,
    pub mapper: u16,
    /// Variant of the mapper. Always 0 in iNES files, which can't tell.
    pub submapper: u8,
    pub mirroring: Mirroring,
    /// The PRG RAM keeps its contents when the power is off.
    pub battery: bool,
    pub trainer: bool,
    pub prg_rom_size: usize,
    /// 0 if the cartridge has CHR RAM instead.
    pub chr_rom_size: usize,
    /// Includes the part with a battery.
    pub prg_ram_size: usize,
    /// Includes the part with a battery.
    pub chr_ram_size: usize,
}

impl Header {
    pub fn parse(file: &[u8]) -> Result<Self, LoadError> {
        if !file.starts_with(b"NES\x1A") {
            return Err(LoadError::NotINes);
        }
        let h: &[u8; SIZE] = file.first_chunk().ok_or(LoadError::Truncated {
            expected: SIZE,
            actual: file.len(),
        })?;

        let nes2 = h[7] & 0x0C == 0x08;
        // Old tools wrote text over the end of the header. Then byte 7 is text too.
        let clean = nes2 || h[12..16] == [0; 4];
        let mut mapper = (h[6] >> 4) as u16;
        if clean {
            mapper |= (h[7] & 0xF0) as u16;
        }

        let mut header = Header {
            nes2,
            mapper,
            submapper: 0,
            mirroring: match h[6] {
                flags if flags & 0x08 != 0 => Mirroring::FourScreen,
                flags if flags & 0x01 != 0 => Mirroring::Vertical,
                _ => Mirroring::Horizontal,
            },
            battery: h[6] & 0x02 != 0,
            trainer: h[6] & 0x04 != 0,
            prg_rom_size: h[4] as usize * 0x4000,
            chr_rom_size: h[5] as usize * 0x2000,
            // iNES files rarely say how much RAM there is, so assume the usual amount.
            prg_ram_size: 0x2000,
            chr_ram_size: if h[5] == 0 { 0x2000 } else { 0 },
        };
        if nes2 {
            header.mapper |= ((h[8] & 0x0F) as u16) << 8;
            header.submapper = h[8] >> 4;
            header.prg_rom_size = rom_size(h[4], h[9] & 0x0F, 0x4000)?;
            header.chr_rom_size = rom_size(h[5], h[9] >> 4, 0x2000)?;
            header.prg_ram_size = ram_size(h[10] & 0x0F) + ram_size(h[10] >> 4);
            header.chr_ram_size = ram_size(h[11] & 0x0F) + ram_size(h[11] >> 4);
        }
        if header.prg_rom_size == 0 {
            return Err(LoadError::BadHeader("there is no PRG ROM"));
        }
        Ok(header)
    }
}

/// NES 2.0 ROM sizes are a 12-bit number of units, or a small float for odd sizes.
fn rom_size(low: u8, high: u8, unit: usize) -> Result<usize, LoadError> {
    if high < 0x0F {
        return Ok(((high as usize) << 8 | low as usize) * unit);
    }
    let multiplier = (low & 0x03) as usize * 2 + 1;
    1usize
        .checked_shl((low >> 2) as u32)
        .and_then(|size| size.checked_mul(multiplier))
        .ok_or(LoadError::BadHeader("the ROM size is too large"))
}

fn ram_size(shift: u8) -> usize {
    if shift == 0 { 0 } else { 64 << shift }
}
