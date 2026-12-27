//! A running game and its save file.

use nes_core::machine::Machine;
use nes_files::SaveFile;
use std::path::Path;

pub struct Session {
    pub machine: Machine,
    name: String,
    save: SaveFile,
}

impl Session {
    pub fn start(rom: &Path) -> Result<Self, String> {
        let mut cartridge = nes_files::load_cartridge(rom).map_err(|e| e.to_string())?;
        let save = SaveFile::next_to(rom);
        save.load(&mut cartridge).map_err(|e| e.to_string())?;
        let name = rom.file_stem().unwrap_or(rom.as_os_str());
        Ok(Session {
            machine: Machine::new(cartridge),
            name: name.to_string_lossy().into_owned(),
            save,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Writes the battery RAM to its file, if the game has changed it.
    pub fn write_save(&mut self) -> Result<(), String> {
        self.save
            .store(self.machine.cartridge_mut())
            .map_err(|e| e.to_string())
    }
}
