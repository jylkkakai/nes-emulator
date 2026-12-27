//! The whole console: it owns the chips and connects them to the CPU.

use crate::bus::Bus;
use crate::cartridge::Cartridge;
use crate::controller::Controller;
use crate::cpu::Cpu;
use crate::ppu::Ppu;

/// PPU dots in a CPU cycle, before and after the CPU's bus access.
const DOTS_BEFORE_ACCESS: u32 = 2;
const DOTS_AFTER_ACCESS: u32 = 1;

pub struct Machine {
    pub cpu: Cpu,
    memory: Memory,
}

impl Machine {
    /// Switches the console on. The CPU starts with its 7-cycle reset sequence.
    pub fn new(cartridge: Cartridge) -> Self {
        Machine {
            cpu: Cpu::new(),
            memory: Memory {
                ram: [0; 0x800],
                cartridge,
                ppu: Ppu::new(),
                controllers: Default::default(),
                open_bus: 0,
                cycle: 0,
                sprite_dma: None,
            },
        }
    }

    /// Presses the reset button. Memory survives.
    pub fn reset(&mut self) {
        self.cpu.reset();
        self.memory.ppu.reset();
        self.memory.sprite_dma = None;
    }

    /// Runs one CPU cycle.
    pub fn tick(&mut self) {
        self.memory.run_ppu(DOTS_BEFORE_ACCESS);
        self.access();
        self.memory.run_ppu(DOTS_AFTER_ACCESS);
        self.cpu.sample_interrupts(false, self.memory.ppu.nmi());
        self.memory.cycle += 1;
    }

    /// The cycle's bus access, by the CPU or by sprite DMA.
    fn access(&mut self) {
        let Some(dma) = self.memory.sprite_dma else {
            return self.cpu.access(&mut self.memory, true);
        };
        // DMA reads in even cycles and writes in odd ones.
        let read_cycle = self.memory.cycle.is_multiple_of(2);
        match dma.state {
            DmaState::Waiting => {
                // The CPU can only be stopped when it reads. It repeats that read.
                if !self.cpu.next_is_write() {
                    self.memory.sprite_dma = Some(dma.next(DmaState::Read(0)));
                }
                self.cpu.access(&mut self.memory, false);
            }
            DmaState::Read(_) if !read_cycle => self.cpu.access(&mut self.memory, false),
            DmaState::Read(index) => {
                let value = self.memory.read((dma.page as u16) << 8 | index as u16);
                self.memory.sprite_dma = Some(dma.next(DmaState::Write(index, value)));
            }
            DmaState::Write(index, value) => {
                self.memory.write(0x2004, value);
                self.memory.sprite_dma = index
                    .checked_add(1)
                    .map(|index| dma.next(DmaState::Read(index)));
            }
        }
    }

    /// True when the next cycle fetches an opcode (or starts an interrupt or reset).
    pub fn at_instruction_start(&self) -> bool {
        self.cpu.at_instruction_start() && self.memory.sprite_dma.is_none()
    }

    /// Runs up to the start of the next instruction, or for one cycle if the CPU has locked up.
    /// Sprite DMA counts as part of the instruction that started it.
    pub fn step_instruction(&mut self) {
        self.tick();
        while !self.at_instruction_start() && !self.cpu.is_jammed() {
            self.tick();
        }
    }

    /// Runs until the PPU has finished a picture.
    pub fn run_frame(&mut self) {
        let frame = self.memory.ppu.frame();
        while self.memory.ppu.frame() == frame {
            self.tick();
        }
    }

    /// CPU cycles since power-on.
    pub fn cycle(&self) -> u64 {
        self.memory.cycle
    }

    pub fn cartridge(&self) -> &Cartridge {
        &self.memory.cartridge
    }

    pub fn cartridge_mut(&mut self) -> &mut Cartridge {
        &mut self.memory.cartridge
    }

    pub fn ppu(&self) -> &Ppu {
        &self.memory.ppu
    }

    /// Sets which buttons are down on controller 0 or 1, as bits from
    /// [`crate::controller::button`].
    pub fn set_buttons(&mut self, controller: usize, buttons: u8) {
        self.memory.controllers[controller].buttons = buttons;
    }

    /// Looks at RAM or the cartridge without side effects. Returns `None` for registers and
    /// addresses where there is nothing.
    pub fn peek(&self, addr: u16) -> Option<u8> {
        self.memory.lookup(addr)
    }

    /// Looks at video memory without side effects.
    pub fn peek_video(&self, addr: u16) -> u8 {
        self.memory.ppu.peek(addr, &self.memory.cartridge)
    }

    /// The first nametable as text, for test programs whose tile numbers are ASCII codes.
    pub fn screen_text(&self) -> String {
        let mut text = String::new();
        for row in 0..30 {
            let line: String = (0..32)
                .map(|column| match self.peek_video(0x2000 + row * 32 + column) {
                    tile @ 0x20..0x7F => tile as char,
                    _ => ' ',
                })
                .collect();
            text += line.trim_end();
            text.push('\n');
        }
        text
    }
}

/// A copy of a page of memory to the PPU's sprite memory, started by writing to $4014.
#[derive(Clone, Copy)]
struct SpriteDma {
    page: u8,
    state: DmaState,
}

#[derive(Clone, Copy)]
enum DmaState {
    Waiting,
    Read(u8),
    Write(u8, u8),
}

impl SpriteDma {
    fn next(self, state: DmaState) -> Self {
        SpriteDma { state, ..self }
    }
}

struct Memory {
    ram: [u8; 0x800],
    cartridge: Cartridge,
    ppu: Ppu,
    controllers: [Controller; 2],
    /// The last value on the data bus, which is what reading an unused address gives.
    open_bus: u8,
    cycle: u64,
    sprite_dma: Option<SpriteDma>,
}

impl Memory {
    fn run_ppu(&mut self, dots: u32) {
        for _ in 0..dots {
            self.ppu.tick(&mut self.cartridge);
        }
    }

    fn lookup(&self, addr: u16) -> Option<u8> {
        match addr {
            0x0000..0x2000 => Some(self.ram[addr as usize % 0x800]),
            0x2000..0x4020 => None,
            _ => self.cartridge.cpu_read(addr),
        }
    }
}

impl Bus for Memory {
    fn read(&mut self, addr: u16) -> u8 {
        self.open_bus = match addr {
            0x2000..0x4000 => self.ppu.read(addr % 8, &mut self.cartridge),
            // The controllers only drive the lowest bits.
            0x4016 | 0x4017 => {
                let controller = &mut self.controllers[addr as usize - 0x4016];
                (self.open_bus & 0xE0) | controller.read(self.cycle)
            }
            // The APU doesn't exist yet.
            _ => self.lookup(addr).unwrap_or(self.open_bus),
        };
        self.open_bus
    }

    fn write(&mut self, addr: u16, value: u8) {
        self.open_bus = value;
        match addr {
            0x0000..0x2000 => self.ram[addr as usize % 0x800] = value,
            0x2000..0x4000 => self.ppu.write(addr % 8, value, &mut self.cartridge),
            0x4014 => {
                self.sprite_dma = Some(SpriteDma {
                    page: value,
                    state: DmaState::Waiting,
                });
            }
            0x4016 => {
                for controller in &mut self.controllers {
                    controller.set_strobe(value & 1 != 0);
                }
            }
            0x4000..0x4020 => {}
            _ => self.cartridge.cpu_write(addr, value, self.cycle),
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
    fn sprite_dma_takes_513_or_514_cycles() {
        // STA $4014 takes 4 cycles itself. NOP takes 2, so the second DMA starts in the other
        // half of a read and write pair.
        let mut m = machine(&[0x8D, 0x14, 0x40, 0xEA, 0x8D, 0x14, 0x40]);
        let mut step = || {
            let start = m.cycle();
            m.step_instruction();
            m.cycle() - start
        };
        let (first, _, second) = (step(), step(), step());
        let mut lengths = [first - 4, second - 4];
        lengths.sort();
        assert_eq!(lengths, [513, 514]);
    }

    #[test]
    fn controller_gives_one_button_per_read() {
        use crate::controller::button;
        // Strobe on and off, then LDA $4016; STA $00; LDA $4016; STA $01...
        let mut program = vec![0xA9, 1, 0x8D, 0x16, 0x40, 0xA9, 0, 0x8D, 0x16, 0x40];
        for i in 0..9 {
            program.extend([0xAD, 0x16, 0x40, 0x85, i]);
        }
        let mut m = machine(&program);
        m.set_buttons(0, button::B | button::START | button::RIGHT);
        for _ in 0..4 + 2 * 9 {
            m.step_instruction();
        }
        // Bit 6 is left over from the address on the bus.
        let read: Vec<u8> = (0..9).map(|i| m.peek(i).unwrap()).collect();
        assert_eq!(read, [0, 1, 0, 1, 0, 0, 0, 1, 1].map(|bit| 0x40 | bit));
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
