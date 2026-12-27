//! Runs Kevin Horton's `nestest` and compares every instruction with the log of a correct run.

use nes_core::cartridge::Cartridge;
use nes_core::cpu::Registers;
use nes_core::machine::Machine;

fn test_data(name: &str) -> Vec<u8> {
    let path = format!(
        "{}/../../test-data/nes-test-roms/other/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read(&path)
        .unwrap_or_else(|e| panic!("{path}: {e}\nRun scripts/fetch-test-data.ps1 first."))
}

#[derive(PartialEq, Debug)]
struct Entry {
    regs: Registers,
    code: Vec<u8>,
    /// Line and dot of the PPU.
    beam: (u16, u16),
    cycle: u64,
}

/// Reads `C000  4C F5 C5  JMP $C5F5  A:00 X:00 Y:00 P:24 SP:FD PPU:  0, 21 CYC:7`.
fn parse(line: &str) -> Entry {
    let hex = |text: &str| u8::from_str_radix(text, 16).unwrap();
    let field = |name: &str| {
        let start = line.find(name).unwrap() + name.len();
        hex(&line[start..start + 2])
    };
    let beam = line.find("PPU:").unwrap() + 4;
    let number = |start: usize| line[start..start + 3].trim().parse().unwrap();
    Entry {
        beam: (number(beam), number(beam + 4)),
        regs: Registers {
            pc: u16::from_str_radix(&line[..4], 16).unwrap(),
            a: field(" A:"),
            x: field(" X:"),
            y: field(" Y:"),
            sp: field(" SP:"),
            p: field(" P:"),
        },
        code: line[6..15].split_whitespace().map(hex).collect(),
        cycle: line.rsplit_once("CYC:").unwrap().1.trim().parse().unwrap(),
    }
}

#[test]
fn matches_the_reference_log() {
    let log = String::from_utf8(test_data("nestest.log")).unwrap();
    let mut machine = Machine::new(Cartridge::from_bytes(&test_data("nestest.nes")).unwrap());
    machine.step_instruction();
    // From here the ROM runs all of its tests without needing a screen.
    let regs = machine.cpu.registers();
    machine.cpu.set_registers(Registers { pc: 0xC000, ..regs });

    let mut lines = 0;
    for line in log.lines() {
        let expected = parse(line);
        let regs = machine.cpu.registers();
        let actual = Entry {
            regs,
            code: (0..expected.code.len() as u16)
                .map(|i| machine.peek(regs.pc.wrapping_add(i)).unwrap())
                .collect(),
            beam: machine.ppu().position(),
            cycle: machine.cycle(),
        };
        lines += 1;
        assert_eq!(actual, expected, "line {lines}: {line}");
        machine.step_instruction();
    }
    assert_eq!(lines, 8991);
    // The ROM's own error codes for documented and undocumented opcodes.
    assert_eq!((machine.peek(2), machine.peek(3)), (Some(0), Some(0)));
}
