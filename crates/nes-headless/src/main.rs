//! Runs a ROM without a window, for tests and debugging.

use nes_core::cpu::Registers;
use nes_core::machine::Machine;
use std::error::Error;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "\
Usage: nes-headless [options] game.nes [actions]

Options:
  --pc ADDR           start at this address instead of the reset vector
  --wav FILE          save the sound of the whole run
  --trace             print the registers before each instruction

Actions, done in the given order:
  --cycles N          run for at least N CPU cycles
  --frames N          run for N pictures
  --buttons LIST      hold these buttons on the first controller, until the next --buttons:
                      A, B, s (select), S (start), u, d, l, r, or - for none
  --reset             press the reset button
  --text              print the screen, if its tile numbers are ASCII codes
  --screenshot FILE   save the picture as a PNG file
  --save-state FILE   save the state of the whole machine
  --load-state FILE   continue from a saved state
  --dump ADDR LEN     print memory

ADDR and LEN are hexadecimal.";

const SAMPLE_RATE: u32 = 48_000;

enum Action {
    Cycles(u64),
    Frames(u64),
    Buttons(u8),
    Reset,
    Text,
    Screenshot(PathBuf),
    SaveState(PathBuf),
    LoadState(PathBuf),
    Dump(u16, u16),
}

struct Options {
    rom: PathBuf,
    pc: Option<u16>,
    trace: bool,
    wav: Option<PathBuf>,
    actions: Vec<Action>,
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Options, String> {
    let mut rom = None;
    let (mut pc, mut trace, mut wav, mut actions) = (None, false, None, Vec::new());
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--pc" => pc = Some(hex(&value()?)?),
            "--trace" => trace = true,
            "--wav" => wav = Some(value()?.into()),
            "--cycles" => actions.push(Action::Cycles(number(&value()?)?)),
            "--frames" => actions.push(Action::Frames(number(&value()?)?)),
            "--buttons" => actions.push(Action::Buttons(buttons(&value()?)?)),
            "--reset" => actions.push(Action::Reset),
            "--text" => actions.push(Action::Text),
            "--screenshot" => actions.push(Action::Screenshot(value()?.into())),
            "--save-state" => actions.push(Action::SaveState(value()?.into())),
            "--load-state" => actions.push(Action::LoadState(value()?.into())),
            "--dump" => actions.push(Action::Dump(hex(&value()?)?, hex(&value()?)?)),
            _ if arg.starts_with('-') => return Err(format!("unknown option {arg}")),
            _ if rom.is_some() => return Err("give only one ROM".into()),
            _ => rom = Some(arg.into()),
        }
    }
    Ok(Options {
        rom: rom.ok_or("no ROM given")?,
        pc,
        trace,
        wav,
        actions,
    })
}

fn number(text: &str) -> Result<u64, String> {
    text.parse().map_err(|_| format!("bad number '{text}'"))
}

fn hex(text: &str) -> Result<u16, String> {
    let digits = text.trim_start_matches("0x").trim_start_matches('$');
    u16::from_str_radix(digits, 16).map_err(|_| format!("bad hexadecimal number '{text}'"))
}

fn buttons(list: &str) -> Result<u8, String> {
    if list == "-" {
        return Ok(0);
    }
    list.chars().try_fold(0, |bits, name| {
        // In the order of the bits in `nes_core::controller::button`.
        let bit = "ABsSudlr"
            .find(name)
            .ok_or(format!("unknown button '{name}'"))?;
        Ok(bits | 1 << bit)
    })
}

fn run(options: &Options, out: &mut impl Write) -> Result<(), Box<dyn Error>> {
    let mut machine = Machine::new(nes_files::load_cartridge(&options.rom)?);
    if options.wav.is_some() {
        machine.set_sample_rate(SAMPLE_RATE as f64);
    }
    if let Some(pc) = options.pc {
        machine.step_instruction();
        let regs = machine.cpu.registers();
        machine.cpu.set_registers(Registers { pc, ..regs });
    }
    for action in &options.actions {
        match action {
            Action::Cycles(cycles) => {
                let end = machine.cycle() + cycles;
                run_while(&mut machine, options.trace, out, |m| m.cycle() < end)?;
            }
            Action::Frames(frames) => {
                let end = machine.ppu().frame() + frames;
                run_while(&mut machine, options.trace, out, |m| m.ppu().frame() < end)?;
            }
            Action::Buttons(buttons) => machine.set_buttons(0, *buttons),
            Action::Reset => machine.reset(),
            Action::Text => out.write_all(machine.screen_text().as_bytes())?,
            Action::Screenshot(path) => save_picture(&machine, path)?,
            Action::SaveState(path) => nes_files::save_state(&machine, path)?,
            Action::LoadState(path) => nes_files::load_state(&mut machine, path)?,
            Action::Dump(start, length) => dump(&machine, *start, *length, out)?,
        }
    }
    if let Some(path) = &options.wav {
        nes_files::save_sound(path, SAMPLE_RATE, &machine.take_samples())?;
    }
    if machine.cpu.is_jammed() {
        let pc = machine.cpu.registers().pc;
        writeln!(out, "The CPU locked up just before {pc:04X}.")?;
    }
    out.flush()?;
    Ok(())
}

fn run_while(
    machine: &mut Machine,
    trace: bool,
    out: &mut impl Write,
    condition: impl Fn(&Machine) -> bool,
) -> std::io::Result<()> {
    while condition(machine) {
        if trace && machine.at_instruction_start() {
            trace_line(machine, out)?;
        }
        machine.tick();
    }
    Ok(())
}

fn save_picture(machine: &Machine, path: &Path) -> Result<(), Box<dyn Error>> {
    nes_files::save_picture(machine.ppu(), path)
}

fn byte(machine: &Machine, addr: u16) -> String {
    machine
        .peek(addr)
        .map_or("--".into(), |value| format!("{value:02X}"))
}

fn trace_line(machine: &Machine, out: &mut impl Write) -> std::io::Result<()> {
    let r = machine.cpu.registers();
    let opcode = byte(machine, r.pc);
    let (line, dot) = machine.ppu().position();
    writeln!(
        out,
        "{:04X}  {opcode}  A:{:02X} X:{:02X} Y:{:02X} P:{:02X} SP:{:02X} PPU:{line:3},{dot:3} CYC:{}",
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
