//! Loading and saving files, for everything that isn't the emulated machine itself.

use nes_core::cartridge::Cartridge;
use nes_core::ppu::{HEIGHT, Ppu, WIDTH};
use nes_core::video::rgb_palette;
use std::error::Error;
use std::fs::File;
use std::io::{BufWriter, ErrorKind};
use std::path::{Path, PathBuf};

pub fn load_cartridge(path: &Path) -> Result<Cartridge, Box<dyn Error>> {
    let describe = |e: &dyn Error| format!("{}: {e}", path.display());
    let file = std::fs::read(path).map_err(|e| describe(&e))?;
    Ok(Cartridge::from_bytes(&file).map_err(|e| describe(&e))?)
}

/// Saves the picture as a PNG file.
pub fn save_picture(ppu: &Ppu, path: &Path) -> Result<(), Box<dyn Error>> {
    let palette = rgb_palette();
    let pixels: Vec<u8> = ppu
        .picture()
        .iter()
        .flat_map(|&value| palette[value as usize])
        .collect();
    let file = File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), WIDTH as u32, HEIGHT as u32);
    encoder.set_color(png::ColorType::Rgb);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&pixels)?;
    writer.finish()?;
    Ok(())
}

/// The file that keeps a cartridge's battery RAM, in the plain format that other emulators use.
pub struct SaveFile(PathBuf);

impl SaveFile {
    /// `game.sav` for `game.nes`.
    pub fn next_to(rom: &Path) -> Self {
        SaveFile(rom.with_extension("sav"))
    }

    /// Puts the saved RAM into the cartridge, if it has a battery and there is a file.
    ///
    /// A file of the wrong size is an error: playing on would replace it, and it may be
    /// somebody's saved game.
    pub fn load(&self, cartridge: &mut Cartridge) -> Result<(), Box<dyn Error>> {
        if cartridge.save().is_none() {
            return Ok(());
        }
        let save = match std::fs::read(&self.0) {
            Ok(save) => save,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(format!("{}: {e}", self.0.display()).into()),
        };
        if !cartridge.load_save(&save) {
            return Err(format!("{}: not a save of this game", self.0.display()).into());
        }
        Ok(())
    }

    /// Writes the RAM if it was changed. The old file stays until the new one is complete.
    pub fn store(&self, cartridge: &mut Cartridge) -> Result<(), Box<dyn Error>> {
        let Some(save) = cartridge.take_save() else {
            return Ok(());
        };
        let new = self.0.with_extension("sav.new");
        let result = std::fs::write(&new, save).and_then(|()| std::fs::rename(&new, &self.0));
        if result.is_err() {
            cartridge.save_failed();
        }
        result.map_err(|e| format!("{}: {e}", self.0.display()).into())
    }
}

/// Saves sound (one channel, values from -1 to 1) as a 16-bit WAV file.
pub fn save_sound(path: &Path, sample_rate: u32, samples: &[f32]) -> Result<(), Box<dyn Error>> {
    let size = samples.len() as u32 * 2;
    let mut data = Vec::with_capacity(44 + size as usize);
    data.extend(b"RIFF");
    data.extend((36 + size).to_le_bytes());
    data.extend(b"WAVEfmt ");
    data.extend(16u32.to_le_bytes());
    // Uncompressed, one channel.
    data.extend([1, 0, 1, 0]);
    data.extend(sample_rate.to_le_bytes());
    data.extend((sample_rate * 2).to_le_bytes());
    data.extend([2, 0, 16, 0]);
    data.extend(b"data");
    data.extend(size.to_le_bytes());
    for &sample in samples {
        data.extend(((sample * 32767.0) as i16).to_le_bytes());
    }
    std::fs::write(path, data).map_err(|e| format!("{}: {e}", path.display()).into())
}
