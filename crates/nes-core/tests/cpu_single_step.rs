//! SingleStepTests: 10,000 random cases per opcode, checking registers, memory and the bus
//! access made on every single cycle.

use nes_core::bus::Bus;
use nes_core::cpu::{Cpu, FLAG_N, FLAG_Z, Pins, Registers};
use serde::Deserialize;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Deserialize)]
struct Case {
    name: String,
    initial: State,
    #[serde(rename = "final")]
    expected: State,
    cycles: Vec<(u16, u8, Kind)>,
}

#[derive(Deserialize)]
struct State {
    pc: u16,
    s: u8,
    a: u8,
    x: u8,
    y: u8,
    p: u8,
    ram: Vec<(u16, u8)>,
}

#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Read,
    Write,
}

impl State {
    fn registers(&self) -> Registers {
        // Bits 4 and 5 of P don't physically exist, and the data sets them inconsistently.
        let p = (self.p | 0x20) & !0x10;
        Registers {
            pc: self.pc,
            a: self.a,
            x: self.x,
            y: self.y,
            sp: self.s,
            p,
        }
    }
}

struct Recorder {
    ram: Vec<u8>,
    log: Vec<(u16, u8, Kind)>,
}

impl Bus for Recorder {
    fn read(&mut self, addr: u16) -> u8 {
        let value = self.ram[addr as usize];
        self.log.push((addr, value, Kind::Read));
        value
    }

    fn write(&mut self, addr: u16, value: u8) {
        self.ram[addr as usize] = value;
        self.log.push((addr, value, Kind::Write));
    }
}

/// Runs one case. With `stall`, RDY goes low in a pseudo-random pattern, which must
/// repeat reads without changing anything else.
fn run(case: &Case, bus: &mut Recorder, stall: &mut Option<u32>) -> Result<(), String> {
    for &(addr, value) in &case.initial.ram {
        bus.ram[addr as usize] = value;
    }
    bus.log.clear();
    let mut cpu = Cpu::new();
    cpu.set_registers(case.initial.registers());

    while bus.log.len() < case.cycles.len() {
        let rdy = match stall {
            Some(seed) => {
                *seed ^= *seed << 13;
                *seed ^= *seed >> 17;
                *seed ^= *seed << 5;
                *seed & 0x100 != 0
            }
            None => true,
        };
        let (accesses, write) = (bus.log.len(), cpu.next_is_write());
        cpu.tick(
            bus,
            Pins {
                rdy,
                ..Pins::default()
            },
        );
        if bus.log.len() != accesses + 1 {
            return Err(format!(
                "cycle {accesses} didn't make exactly one bus access"
            ));
        }
        if (bus.log[accesses].2 == Kind::Write) != write {
            return Err(format!("next_is_write() was wrong before cycle {accesses}"));
        }
        if !rdy && !write {
            // A held cycle makes the same read as the cycle that follows it.
            if bus.log[accesses] != case.cycles[accesses] {
                return Err(format!("held cycle {accesses} made another access"));
            }
            bus.log.pop();
        } else if cpu.at_instruction_start() {
            break;
        }
    }

    if bus.log != case.cycles {
        return Err(format!(
            "cycles\n  got      {:?}\n  expected {:?}",
            bus.log, case.cycles
        ));
    }
    if !cpu.at_instruction_start() && !cpu.is_jammed() {
        return Err("the instruction took too many cycles".into());
    }
    let mut expected = case.expected.registers();
    if case.cycles[0].1 == 0xAB {
        // Our constant for LXA is 0xFF, and the test data's is 0xEE.
        let value = case.cycles[1].1;
        (expected.a, expected.x) = (value, value);
        expected.p = (expected.p & !(FLAG_N | FLAG_Z)) | (value & FLAG_N);
        if value == 0 {
            expected.p |= FLAG_Z;
        }
    }
    if cpu.registers() != expected {
        return Err(format!(
            "registers\n  got      {:02X?}\n  expected {:02X?}",
            cpu.registers(),
            expected
        ));
    }
    for &(addr, value) in &case.expected.ram {
        if bus.ram[addr as usize] != value {
            return Err(format!("memory at {addr:04X}"));
        }
    }
    Ok(())
}

fn check_opcode(opcode: u8) -> Result<usize, String> {
    let path = format!(
        "{}/../../test-data/singlestep/nes6502/v1/{opcode:02x}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read(&path)
        .map_err(|e| format!("{path}: {e}\nRun scripts/fetch-test-data.ps1 first."))?;
    let cases: Vec<Case> = serde_json::from_slice(&text).map_err(|e| format!("{path}: {e}"))?;
    let mut bus = Recorder {
        ram: vec![0; 0x10000],
        log: Vec::new(),
    };
    // A stall changes the result of these: SHA, SHX, SHY and TAS.
    let unstable = matches!(opcode, 0x93 | 0x9B | 0x9C | 0x9E | 0x9F);
    let stalls: &[_] = &[None, Some(0x2545_F491)][..if unstable { 1 } else { 2 }];
    for &(mut stall) in stalls {
        for case in &cases {
            let stalled = stall.is_some();
            run(case, &mut bus, &mut stall).map_err(|e| {
                format!("{opcode:02X}, case '{}', stalled {stalled}: {e}", case.name)
            })?;
        }
    }
    Ok(cases.len())
}

#[test]
fn all_opcodes() {
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .min(16);
    let results: Vec<Result<usize, String>> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut results = Vec::new();
                    loop {
                        let opcode = next.fetch_add(1, Ordering::Relaxed);
                        if opcode > 0xFF {
                            return results;
                        }
                        results.push(check_opcode(opcode as u8));
                    }
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().unwrap())
            .collect()
    });

    assert_eq!(results.len(), 256);
    let cases: usize = results.iter().flatten().sum();
    let failures: Vec<_> = results.into_iter().filter_map(Result::err).collect();
    println!("{cases} cases, {} opcodes failed", failures.len());
    assert!(
        failures.is_empty(),
        "{} opcodes failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
