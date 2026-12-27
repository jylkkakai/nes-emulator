use nes_core::cartridge::Cartridge;
use nes_files::SaveFile;
use std::path::PathBuf;

fn cartridge(battery: bool) -> Cartridge {
    let mut file = b"NES\x1A\x01\0\0\0\0\0\0\0\0\0\0\0".to_vec();
    file[6] = if battery { 2 } else { 0 };
    file.resize(16 + 0x4000, 0);
    Cartridge::from_bytes(&file).unwrap()
}

/// A new, empty folder.
fn folder(name: &str) -> PathBuf {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

#[test]
fn a_save_comes_back() {
    let folder = folder("comes-back");
    let save = SaveFile::next_to(&folder.join("game.nes"));
    let mut c = cartridge(true);
    save.load(&mut c).unwrap();
    for value in [1, 2] {
        c.cpu_write(0x6000, value, 0);
        save.store(&mut c).unwrap();
        let mut c = cartridge(true);
        save.load(&mut c).unwrap();
        assert_eq!(c.cpu_read(0x6000), Some(value));
    }
    let files: Vec<_> = std::fs::read_dir(&folder).unwrap().collect();
    assert_eq!(files.len(), 1);
}

#[test]
fn nothing_is_written_without_a_change_or_battery() {
    let folder = folder("nothing");
    let save = SaveFile::next_to(&folder.join("game.nes"));
    save.store(&mut cartridge(true)).unwrap();
    let mut plain = cartridge(false);
    plain.cpu_write(0x6000, 1, 0);
    save.store(&mut plain).unwrap();
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
}

#[test]
fn a_file_of_another_size_is_refused_and_kept() {
    let folder = folder("refused");
    std::fs::write(folder.join("game.sav"), "something else").unwrap();
    let save = SaveFile::next_to(&folder.join("game.nes"));
    assert!(save.load(&mut cartridge(true)).is_err());
    let kept = std::fs::read(folder.join("game.sav")).unwrap();
    assert_eq!(kept, b"something else");
}

#[test]
fn a_failed_save_is_tried_again() {
    let folder = folder("again");
    let save = SaveFile::next_to(&folder.join("missing/game.nes"));
    let mut c = cartridge(true);
    c.cpu_write(0x6000, 5, 0);
    assert!(save.store(&mut c).is_err());
    std::fs::create_dir(folder.join("missing")).unwrap();
    save.store(&mut c).unwrap();
    assert!(folder.join("missing/game.sav").exists());
}
