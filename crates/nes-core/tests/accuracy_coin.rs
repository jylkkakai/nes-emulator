//! Runs AccuracyCoin, a collection of tests in one ROM, and reads the result of each.

use nes_core::cartridge::Cartridge;
use nes_core::controller::button;
use nes_core::machine::Machine;

const FRAME_LIMIT: u32 = 8000;

/// The error code, as the ROM prints it.
fn code(result: u8) -> char {
    char::from_digit(result as u32 >> 2, 36)
        .unwrap()
        .to_ascii_uppercase()
}

#[test]
fn accuracy_coin() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../test-data/accuracy-coin/AccuracyCoin.nes"
    );
    let rom = std::fs::read(path)
        .unwrap_or_else(|e| panic!("{path}: {e}\nRun scripts/fetch-test-data.ps1 first."));
    let mut machine = Machine::new(Cartridge::from_bytes(&rom).unwrap());
    let tests: Vec<(u16, &str)> = include_str!("accuracy-coin.txt")
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split_once(' ').unwrap())
        .map(|(addr, name)| (u16::from_str_radix(addr, 16).unwrap(), name))
        .collect();

    // In the menu, Start runs everything.
    for (frames, buttons) in [(60, 0), (5, button::START), (1, 0)] {
        machine.set_buttons(0, buttons);
        for _ in 0..frames {
            machine.run_frame();
        }
    }
    let last = tests.last().unwrap().0;
    let done = (0..FRAME_LIMIT).any(|_| {
        machine.run_frame();
        machine.peek(last) != Some(0)
    });
    assert!(done, "still running after {FRAME_LIMIT} frames");

    let failures: Vec<String> = tests
        .iter()
        .map(|&(addr, name)| (name, machine.peek(addr).unwrap()))
        // Bit 0 is a pass and bit 1 a failure.
        .filter(|(_, result)| result & 3 != 1)
        .map(|(name, result)| format!("{name}: code {}", code(result)))
        .collect();
    assert!(failures.is_empty(), "failures: {failures:#?}");
}
