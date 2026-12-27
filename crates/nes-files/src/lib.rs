//! Loading and saving files, for everything that isn't the emulated machine itself.

use nes_core::cartridge::Cartridge;
use nes_core::ppu::{HEIGHT, Ppu, WIDTH};
use nes_core::video::rgb_palette;
use std::error::Error;
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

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
