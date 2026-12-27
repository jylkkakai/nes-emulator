//! The whole console: it owns the chips and connects them to the CPU.

use crate::bus::Bus;
use crate::cartridge::Cartridge;
use crate::cpu::{Cpu, Pins};

pub struct Machine {
    pub cpu: Cpu,
    memory: Memory,
    cycle: u64,
}

impl Machine {
    /// Switches the console on. The CPU starts with its 7-cycle reset sequence.
    pub fn new(cartridge: Cartridge) -> Self {
        Machine {
            cpu: Cpu::new(),
            memory: Memory {
                ram: [0; 0x800],
                cartridge,
                open_bus: 0,
            },
            cycle: 0,
        }
    }

    /// Runs one CPU cycle.
    pub fn tick(&mut self) {
        self.cpu.tick(&mut self.memory, Pins::default());
        self.cycle += 1;
    }

    /// Runs up to the start of the next instruction, or for one cycle if the CPU has locked up.
    pub fn step_instruction(&mut self) {
        self.tick();
        while !self.cpu.at_instruction_start() && !self.cpu.is_jammed() {
            self.tick();
        }
    }

    /// CPU cycles since power-on.
    pub fn cycle(&self) -> u64 {
        self.cycle
    }

    /// Looks at RAM or the cartridge without side effects. Returns `None` for registers and
    /// addresses where there is nothing.
    pub fn peek(&self, addr: u16) -> Option<u8> {
        self.memory.lookup(addr)
    }
}

struct Memory {
    ram: [u8; 0x800],
    cartridge: Cartridge,
    /// The last value on the data bus, which is what reading an unused address gives.
    open_bus: u8,
}

impl Memory {
    fn lookup(&self, addr: u16) -> Option<u8> {
        match addr {
            0x0000..0x2000 => Some(self.ram[addr as usize % 0x800]),
            // The PPU and APU registers don't exist yet.
            0x2000..0x4020 => None,
            _ => self.cartridge.cpu_read(addr),
        }
    }
}

impl Bus for Memory {
    fn read(&mut self, addr: u16) -> u8 {
        if let Some(value) = self.lookup(addr) {
            self.open_bus = value;
        }
        self.open_bus
    }

    fn write(&mut self, addr: u16, value: u8) {
        self.open_bus = value;
        match addr {
            0x0000..0x2000 => self.ram[addr as usize % 0x800] = value,
            0x2000..0x4020 => {}
            _ => self.cartridge.cpu_write(addr, value),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A machine with `program` at 0x8000, after the reset sequence.
    fn machine(program: &[u8]) -> Machine {
        let mut file = b"NES\x1A\x01\0\0\0\0\0\0\0\0\0\0\0".to_vec();
        file.resize(16 + 0x4000 + 0x2000, 0);
        file[16..16 + program.len()].copy_from_slice(program);
        file[5] = 1;
        file[16 + 0x3FFC..16 + 0x3FFE].copy_from_slice(&[0x00, 0x80]);
        let mut m = Machine::new(Cartridge::from_bytes(&file).unwrap());
        m.step_instruction();
        m
    }

    #[test]
    fn starts_at_the_reset_vector() {
        let m = machine(&[]);
        assert_eq!((m.cpu.registers().pc, m.cycle()), (0x8000, 7));
    }

    #[test]
    fn ram_repeats_every_2k() {
        // LDA #$5A; STA $1801
        let mut m = machine(&[0xA9, 0x5A, 0x8D, 0x01, 0x18]);
        m.step_instruction();
        m.step_instruction();
        for addr in [0x0001, 0x0801, 0x1001, 0x1801] {
            assert_eq!(m.peek(addr), Some(0x5A));
        }
        assert_eq!(m.peek(0x0000), Some(0));
        assert_eq!(m.peek(0x2001), None);
    }

    #[test]
    fn unused_addresses_give_the_last_bus_value() {
        // LDA $5432: the last byte before the read is the address's high byte.
        let mut m = machine(&[0xAD, 0x32, 0x54]);
        m.step_instruction();
        assert_eq!(m.cpu.registers().a, 0x54);
    }

    #[test]
    fn a_locked_up_cpu_does_not_hang_the_host() {
        let mut m = machine(&[0x02]);
        for _ in 0..10 {
            m.step_instruction();
        }
        assert!(m.cpu.is_jammed());
    }
}
