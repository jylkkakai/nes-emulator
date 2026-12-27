//! A running game and its files.

use nes_core::machine::Machine;
use nes_files::SaveFile;
use std::path::{Path, PathBuf};

pub struct Session {
    pub machine: Machine,
    name: String,
    save: SaveFile,
    /// Where the state of the whole machine is saved.
    state: PathBuf,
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
            state: rom.with_extension("state"),
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn save_state(&self) -> Result<String, String> {
        nes_files::save_state(&self.machine, &self.state)
            .map(|()| "state saved".into())
            .map_err(|e| e.to_string())
    }

    pub fn load_state(&mut self) -> Result<String, String> {
        if !self.state.exists() {
            return Err("no state saved yet".into());
        }
        nes_files::load_state(&mut self.machine, &self.state)
            .map(|()| "state loaded".into())
            .map_err(|e| e.to_string())
    }

    /// Writes the battery RAM to its file, if the game has changed it.
    pub fn write_save(&mut self) -> Result<(), String> {
        self.save
            .store(self.machine.cartridge_mut())
            .map_err(|e| e.to_string())
    }
}
