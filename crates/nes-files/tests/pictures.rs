//! Compares pictures with approved ones in `tests/pictures`. When a picture differs, the new one
//! is saved in `target/pictures`. Look at it before copying it over the approved one.

use nes_core::controller::button;
use nes_core::machine::Machine;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn start(rom: &str) -> Machine {
    let path = root().join("test-data/nes-test-roms").join(rom);
    let cartridge = nes_files::load_cartridge(&path)
        .unwrap_or_else(|e| panic!("{e}\nRun scripts/fetch-test-data.ps1 first."));
    Machine::new(cartridge)
}

fn run(machine: &mut Machine, buttons: u8, frames: u32) {
    machine.set_buttons(0, buttons);
    for _ in 0..frames {
        machine.run_frame();
    }
}

fn pixels(path: &Path) -> Option<Vec<u8>> {
    let file = std::io::BufReader::new(std::fs::File::open(path).ok()?);
    let mut reader = png::Decoder::new(file).read_info().ok()?;
    let mut pixels = vec![0; reader.output_buffer_size()?];
    reader.next_frame(&mut pixels).ok()?;
    Some(pixels)
}

fn check(machine: &Machine, name: &str) {
    let folder = root().join("target/pictures");
    std::fs::create_dir_all(&folder).unwrap();
    let actual = folder.join(name);
    nes_files::save_picture(machine.ppu(), &actual).unwrap();
    let approved = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/pictures")
        .join(name);
    assert!(
        pixels(&actual) == pixels(&approved),
        "the picture differs from the approved {name}: see {}",
        actual.display()
    );
}

/// Every error in the timing of writes during the picture shows up as a star on the right.
#[test]
fn changes_in_the_middle_of_a_line() {
    let mut machine = start("scanline/scanline.nes");
    run(&mut machine, 0, 120);
    check(&machine, "scanline.png");
}

/// Goes to the second menu of nestest and runs all its tests with the controller.
#[test]
fn nestest_with_the_controller() {
    let mut machine = start("other/nestest.nes");
    for (buttons, frames) in [(0, 60), (button::SELECT, 5), (0, 60), (button::START, 5)] {
        run(&mut machine, buttons, frames);
    }
    run(&mut machine, 0, 200);
    check(&machine, "nestest.png");
}

#[test]
fn the_same_input_gives_the_same_pictures() {
    let play = || {
        let mut machine = start("other/nestest.nes");
        let mut pictures = Vec::new();
        for i in 0..200_u32 {
            let buttons = if i % 20 < 5 { (i / 20 * 37) as u8 } else { 0 };
            run(&mut machine, buttons, 1);
            pictures.push(machine.ppu().picture().to_vec());
        }
        (pictures, machine.cycle(), machine.cpu.registers())
    };
    assert!(play() == play());
}
