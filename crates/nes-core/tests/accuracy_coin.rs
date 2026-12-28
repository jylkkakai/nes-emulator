//! Runs AccuracyCoin, a collection of tests in one ROM, and compares the failures with
//! `accuracy-coin-failing.txt`. As in `roms.rs`, a listed test that passes is an error too.

use nes_core::cartridge::Cartridge;
use nes_core::controller::button;
use nes_core::machine::Machine;
use std::collections::BTreeSet;

const FRAME_LIMIT: u32 = 8000;

fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
}

/// The error or success code, as the ROM prints it.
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
    let tests: Vec<(u16, &str)> = lines(include_str!("accuracy-coin.txt"))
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

    let known: BTreeSet<&str> = lines(include_str!("accuracy-coin-failing.txt")).collect();
    let mut failing = BTreeSet::new();
    let mut report = String::new();
    for (addr, name) in &tests {
        let result = machine.peek(*addr).unwrap();
        // Bit 0 is a pass and bit 1 a failure.
        if result & 3 == 1 {
            continue;
        }
        println!("{name}: code {}", code(result));
        failing.insert(*name);
        if !known.contains(name) {
            report += &format!("\nFAILS: {name}: code {}", code(result));
        }
    }
    println!("{} of {} pass", tests.len() - failing.len(), tests.len());
    for name in known.difference(&failing) {
        report += &format!("\nPASSES or isn't a test: {name}");
    }
    assert!(report.is_empty(), "{report}");
}
