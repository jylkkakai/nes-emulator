//! The whole console: it owns the chips and connects them to the CPU.

use crate::apu::{Apu, Fetch};
use crate::bus::Bus;
use crate::cartridge::Cartridge;
use crate::controller::Controller;
use crate::cpu::Cpu;
use crate::ppu::Ppu;
use serde::{Deserialize, Serialize};

/// PPU dots in a CPU cycle, before and after the CPU's bus access.
const DOTS_BEFORE_ACCESS: u32 = 2;
const DOTS_AFTER_ACCESS: u32 = 1;

/// Addresses inside the CPU chip.
const REGISTERS: std::ops::Range<u16> = 0x4000..0x4020;

#[derive(Serialize, Deserialize)]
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
                apu: Apu::new(),
                controllers: Default::default(),
                open_bus: 0,
                cpu_bus: 0,
                cpu_address: 0,
                cycle: 0,
                sprite_dma: None,
                sample_dma: None,
                strobe: false,
            },
        }
    }

    /// Presses the reset button. Memory survives.
    pub fn reset(&mut self) {
        self.cpu.reset();
        self.memory.ppu.reset();
        self.memory.apu.reset(self.memory.is_read_cycle());
        self.memory.sprite_dma = None;
        self.memory.sample_dma = None;
    }

    /// Takes over a loaded state, and keeps what isn't part of it.
    pub(crate) fn replace_state(&mut self, mut new: Machine) {
        new.memory.cartridge.take_rom(&mut self.memory.cartridge);
        new.memory.apu.take_output(&mut self.memory.apu);
        *self = new;
    }

    /// Runs one CPU cycle.
    pub fn tick(&mut self) {
        self.memory.run_ppu(DOTS_BEFORE_ACCESS);
        self.access();
        self.memory.run_ppu(DOTS_AFTER_ACCESS);
        self.memory.cartridge.end_cpu_cycle();
        let irq = self.memory.apu.irq() || self.memory.cartridge.irq();
        self.cpu.sample_interrupts(irq, self.memory.ppu.nmi());
        // The CPU sees interrupts from the APU one cycle late, so this comes after.
        self.memory.apu.tick(self.memory.is_read_cycle());
        // DMA can still be given up after its first cycle, but not later.
        if self.memory.apu.fetch_is_late() && self.memory.sample_dma != Some(SampleDma::Ready) {
            self.memory.apu.cancel_fetch();
            self.memory.sample_dma = None;
        }
        if self.memory.is_read_cycle() {
            for controller in &mut self.memory.controllers {
                controller.set_strobe(self.memory.strobe);
            }
        }
        self.memory.cycle += 1;
    }

    /// The cycle's bus access, by the CPU or by DMA.
    fn access(&mut self) {
        let read_cycle = self.memory.is_read_cycle();
        let memory = &mut self.memory;
        if let Some((fetch, _)) = memory.apu.fetch()
            && memory.sample_dma.is_none()
            && (fetch == Fetch::Start) == read_cycle
        {
            memory.sample_dma = Some(SampleDma::Waiting);
        }
        if memory.sprite_dma.is_none() && memory.sample_dma.is_none() {
            return self.cpu.access(memory, true);
        }

        // The CPU can only be stopped when it reads.
        if self.cpu.next_is_write() {
            return self.cpu.access(memory, false);
        }
        let sample_ready = memory.sample_dma == Some(SampleDma::Ready);
        memory.sample_dma = memory.sample_dma.map(SampleDma::next);
        let Some(sprites) = &mut memory.sprite_dma else {
            if sample_ready && read_cycle {
                memory.fetch_sample();
            } else {
                // The stopped CPU repeats its read whenever DMA doesn't use the bus.
                self.cpu.access(memory, false);
            }
            return;
        };
        let stopped = std::mem::replace(&mut sprites.stopped, true);
        let (addr, value) = (
            (sprites.page as u16) << 8 | sprites.index as u16,
            sprites.value.take(),
        );
        if sample_ready && read_cycle {
            memory.fetch_sample();
        } else if stopped && read_cycle {
            let value = memory.dma_read(addr);
            if let Some(sprites) = &mut memory.sprite_dma {
                sprites.value = Some(value);
            }
        } else if let Some(value) = value {
            memory.write_bus(0x2004, value);
            match &mut memory.sprite_dma {
                Some(sprites) if sprites.index < 0xFF => sprites.index += 1,
                sprites => *sprites = None,
            }
        } else {
            self.cpu.access(memory, false);
        }
    }

    /// True when the next cycle fetches an opcode (or starts an interrupt or reset).
    pub fn at_instruction_start(&self) -> bool {
        self.cpu.at_instruction_start()
            && self.memory.sprite_dma.is_none()
            && self.memory.sample_dma.is_none()
    }

    /// Runs up to the start of the next instruction, or for one cycle if the CPU has locked up.
    /// DMA counts as part of the instruction that started it.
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

    /// Starts making sound at this many samples per second. Later calls change the rate, for small
    /// corrections.
    pub fn set_sample_rate(&mut self, rate: f64) {
        self.memory.apu.set_sample_rate(rate);
    }

    /// The sound since the last call, from -1 to 1.
    pub fn take_samples(&mut self) -> Vec<f32> {
        self.memory.apu.take_samples()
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
#[derive(Serialize, Deserialize)]
struct SpriteDma {
    page: u8,
    index: u8,
    /// Read, but not yet written.
    value: Option<u8>,
    /// The CPU was stopped for this, which takes a cycle.
    stopped: bool,
}

/// Reading a byte for the APU's sample channel.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
enum SampleDma {
    /// Has to stop the CPU, unless sprite DMA has already done so.
    Waiting,
    /// One more cycle that does nothing.
    Stopped,
    Ready,
}

impl SampleDma {
    fn next(self) -> Self {
        match self {
            SampleDma::Waiting => SampleDma::Stopped,
            _ => SampleDma::Ready,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Memory {
    #[serde(with = "crate::state::bytes")]
    ram: [u8; 0x800],
    cartridge: Cartridge,
    ppu: Ppu,
    apu: Apu,
    controllers: [Controller; 2],
    /// The last value on the data bus, which is what reading an unused address gives.
    open_bus: u8,
    /// The same inside the CPU chip, for the CPU itself. DMA doesn't change it.
    cpu_bus: u8,
    /// The address that the CPU has on its own lines, also while DMA uses the outer ones.
    cpu_address: u16,
    cycle: u64,
    sprite_dma: Option<SpriteDma>,
    sample_dma: Option<SampleDma>,
    /// The controllers only see this at the end of each read cycle.
    strobe: bool,
}

impl Memory {
    fn run_ppu(&mut self, dots: u32) {
        for _ in 0..dots {
            self.ppu.tick(&mut self.cartridge);
        }
    }

    /// DMA reads in even cycles and writes in odd ones.
    fn is_read_cycle(&self) -> bool {
        self.cycle.is_multiple_of(2)
    }

    fn fetch_sample(&mut self) {
        self.sample_dma = None;
        if let Some((_, addr)) = self.apu.fetch() {
            let value = self.dma_read(addr);
            self.apu.supply(value);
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
        self.cpu_address = addr;
        self.cpu_bus = if REGISTERS.contains(&addr) {
            self.read_register(addr, self.cpu_bus)
        } else {
            self.read_outside(addr)
        };
        self.cpu_bus
    }

    fn write(&mut self, addr: u16, value: u8) {
        self.cpu_address = addr;
        self.cpu_bus = value;
        self.write_bus(addr, value);
    }
}

impl Memory {
    /// DMA has the registers in the way whenever the CPU's own address selects them. They then
    /// answer at every 32nd address, together with the memory there.
    fn dma_read(&mut self, addr: u16) -> u8 {
        let value = if REGISTERS.contains(&addr) {
            self.open_bus
        } else {
            self.read_outside(addr)
        };
        if REGISTERS.contains(&self.cpu_address) {
            self.read_register(addr, value)
        } else {
            value
        }
    }

    /// Everything outside the CPU chip.
    fn read_outside(&mut self, addr: u16) -> u8 {
        self.open_bus = match addr {
            0x2000..0x4000 => self.ppu.read(addr % 8, &mut self.cartridge),
            _ => self.lookup(addr).unwrap_or(self.open_bus),
        };
        self.open_bus
    }

    /// The CPU chip's own registers. Bits that don't exist in $4015 come from `floating`.
    fn read_register(&mut self, addr: u16, floating: u8) -> u8 {
        match addr % 0x20 {
            // This value never reaches the outer bus.
            0x15 => return self.apu.read_status() | (floating & 0x20),
            // The controllers only drive the lowest bits.
            port @ (0x16 | 0x17) => {
                let controller = &mut self.controllers[port as usize - 0x16];
                self.open_bus = (self.open_bus & 0xE0) | controller.read(self.cycle);
            }
            _ => {}
        }
        self.open_bus
    }

    fn write_bus(&mut self, addr: u16, value: u8) {
        self.open_bus = value;
        match addr {
            0x0000..0x2000 => self.ram[addr as usize % 0x800] = value,
            0x2000..0x4000 => self.ppu.write(addr % 8, value, &mut self.cartridge),
            0x4014 => {
                self.sprite_dma = Some(SpriteDma {
                    page: value,
                    index: 0,
                    value: None,
                    stopped: false,
                });
            }
            0x4016 => {
                self.strobe = value & 1 != 0;
            }
            0x4000..0x4020 => self.apu.write(addr, value, self.is_read_cycle()),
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
