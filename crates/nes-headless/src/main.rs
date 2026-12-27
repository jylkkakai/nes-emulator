//! Runs a ROM without a window, for tests and debugging.

use nes_core::cartridge::Cartridge;
use nes_core::cpu::Registers;
use nes_core::machine::Machine;
use std::io::{BufWriter, Write};
use std::process::ExitCode;

const USAGE: &str = "\
Usage: nes-headless [options] game.nes

  --cycles N        run for at least N CPU cycles (default 1000000)
  --pc ADDR         start at this address instead of the reset vector
  --trace           print the registers before each instruction
  --dump ADDR LEN   print memory at the end

ADDR and LEN are hexadecimal.";

struct Options {
    rom: String,
    cycles: u64,
    pc: Option<u16>,
    trace: bool,
    dump: Option<(u16, u16)>,
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Options, String> {
    let mut rom = None;
    let mut options = Options {
        rom: String::new(),
        cycles: 1_000_000,
        pc: None,
        trace: false,
        dump: None,
    };
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--cycles" => {
                let text = value()?;
                options.cycles = text.parse().map_err(|_| format!("bad number '{text}'"))?;
            }
            "--pc" => options.pc = Some(hex(&value()?)?),
            "--trace" => options.trace = true,
            "--dump" => options.dump = Some((hex(&value()?)?, hex(&value()?)?)),
            _ if arg.starts_with('-') => return Err(format!("unknown option {arg}")),
            _ if rom.is_some() => return Err("give only one ROM".into()),
            _ => rom = Some(arg),
        }
    }
    options.rom = rom.ok_or("no ROM given")?;
    Ok(options)
}

fn hex(text: &str) -> Result<u16, String> {
    let digits = text.trim_start_matches("0x").trim_start_matches('$');
    u16::from_str_radix(digits, 16).map_err(|_| format!("bad hexadecimal number '{text}'"))
}

fn run(options: &Options, out: &mut impl Write) -> Result<(), Box<dyn std::error::Error>> {
    let file = std::fs::read(&options.rom).map_err(|e| format!("{}: {e}", options.rom))?;
    let cartridge = Cartridge::from_bytes(&file).map_err(|e| format!("{}: {e}", options.rom))?;
    let mut machine = Machine::new(cartridge);
    machine.step_instruction();
    if let Some(pc) = options.pc {
        let regs = machine.cpu.registers();
        machine.cpu.set_registers(Registers { pc, ..regs });
    }

    while machine.cycle() < options.cycles && !machine.cpu.is_jammed() {
        if options.trace {
            trace(&machine, out)?;
        }
        machine.step_instruction();
    }
    if machine.cpu.is_jammed() {
        let pc = machine.cpu.registers().pc;
        writeln!(out, "The CPU locked up just before {pc:04X}.")?;
    }
    if let Some((start, length)) = options.dump {
        dump(&machine, start, length, out)?;
    }
    out.flush()?;
    Ok(())
}

fn byte(machine: &Machine, addr: u16) -> String {
    machine
        .peek(addr)
        .map_or("--".into(), |value| format!("{value:02X}"))
}

fn trace(machine: &Machine, out: &mut impl Write) -> std::io::Result<()> {
    let r = machine.cpu.registers();
    let opcode = byte(machine, r.pc);
    writeln!(
        out,
        "{:04X}  {opcode}  A:{:02X} X:{:02X} Y:{:02X} P:{:02X} SP:{:02X} CYC:{}",
        r.pc,
        r.a,
        r.x,
        r.y,
        r.p,
        r.sp,
        machine.cycle()
    )
}

fn dump(machine: &Machine, start: u16, length: u16, out: &mut impl Write) -> std::io::Result<()> {
    for offset in 0..length {
        let addr = start.wrapping_add(offset);
        if offset % 16 == 0 {
            write!(out, "{}{addr:04X}:", if offset == 0 { "" } else { "\n" })?;
        }
        write!(out, " {}", byte(machine, addr))?;
    }
    writeln!(out)
}

fn main() -> ExitCode {
    let options = match parse_args(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("{message}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(&options, &mut BufWriter::new(std::io::stdout().lock())) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
