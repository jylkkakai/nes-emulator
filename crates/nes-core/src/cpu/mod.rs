//! Cycle-stepped 2A03 core (an NMOS 6502 without decimal arithmetic). Each call to
//! [`Cpu::tick`] is one clock cycle and makes exactly one bus access.

mod alu;
mod decode;

use crate::bus::Bus;
use decode::{Access, Mode, OPCODES, Op};
use serde::{Deserialize, Serialize};

pub const FLAG_C: u8 = 0x01;
pub const FLAG_Z: u8 = 0x02;
pub const FLAG_I: u8 = 0x04;
pub const FLAG_D: u8 = 0x08;
/// Exists only in the copy of P pushed on the stack.
pub const FLAG_B: u8 = 0x10;
/// Always reads as 1.
pub const FLAG_U: u8 = 0x20;
pub const FLAG_V: u8 = 0x40;
pub const FLAG_N: u8 = 0x80;

const NMI_VECTOR: u16 = 0xFFFA;
const RESET_VECTOR: u16 = 0xFFFC;
const IRQ_VECTOR: u16 = 0xFFFE;

/// State of the input pins during one cycle.
#[derive(Clone, Copy, Debug)]
pub struct Pins {
    /// True while a device requests an IRQ (the physical line is low).
    pub irq: bool,
    /// True while a device requests an NMI. The CPU reacts to the change to true.
    pub nmi: bool,
    /// When false, the CPU stops at its next read cycle and repeats that read. Writes still
    /// complete.
    pub rdy: bool,
}

impl Default for Pins {
    fn default() -> Self {
        Pins {
            irq: false,
            nmi: false,
            rdy: true,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Registers {
    pub pc: u16,
    pub a: u8,
    pub x: u8,
    pub y: u8,
    pub sp: u8,
    /// Status flags. Bit 5 is always set and bit 4 (B) is always clear.
    pub p: u8,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
enum Stage {
    /// Fetching an opcode.
    Fetch,
    /// Cycle `n` of the instruction, counted from the opcode fetch at 0.
    Address(u8),
    /// Cycle `n` of accessing the operand at `addr`.
    Operand(u8),
}

/// Why the BRK sequence is running.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
enum Sequence {
    Software,
    Interrupt,
    Reset,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Cpu {
    regs: Registers,
    op: Op,
    mode: Mode,
    stage: Stage,
    sequence: Sequence,
    /// Effective address.
    addr: u16,
    /// Pointer, branch offset or read-modify-write value.
    data: u8,
    /// Address before indexing, needed by the SHA family.
    base: u16,
    /// RDY held the CPU just before this cycle.
    held: bool,
    /// Result of the interrupt poll when that began.
    held_poll: bool,
    /// The same for the cycle that corrected the address.
    held_while_indexing: bool,

    /// IRQ line at the end of the previous cycle.
    irq_sampled: bool,
    nmi_line: bool,
    /// A new NMI has been seen and not yet serviced.
    nmi_pending: bool,
    /// Result of the interrupt poll a branch made before its second cycle.
    branch_poll: bool,
    /// The next opcode fetch starts an interrupt instead.
    interrupt_next: bool,
}

impl Default for Cpu {
    fn default() -> Self {
        Self::new()
    }
}

impl Cpu {
    /// A CPU about to run its 7-cycle reset sequence.
    pub fn new() -> Self {
        Cpu {
            regs: Registers {
                pc: 0,
                a: 0,
                x: 0,
                y: 0,
                sp: 0,
                p: FLAG_U | FLAG_I,
            },
            op: Op::Brk,
            mode: Mode::Brk,
            stage: Stage::Fetch,
            sequence: Sequence::Reset,
            addr: 0,
            data: 0,
            base: 0,
            held: false,
            held_poll: false,
            held_while_indexing: false,
            irq_sampled: false,
            nmi_line: false,
            nmi_pending: false,
            branch_poll: false,
            interrupt_next: false,
        }
    }

    /// Restarts the CPU, as the RESET line does. Registers survive, except as changed by the
    /// reset sequence itself.
    pub fn reset(&mut self) {
        self.stage = Stage::Fetch;
        self.sequence = Sequence::Reset;
        self.nmi_pending = false;
        self.interrupt_next = false;
    }

    pub fn registers(&self) -> Registers {
        self.regs
    }

    /// Replaces the registers and abandons any instruction in progress; the next cycle fetches
    /// an opcode from `regs.pc`.
    pub fn set_registers(&mut self, regs: Registers) {
        self.regs = Registers {
            p: (regs.p | FLAG_U) & !FLAG_B,
            ..regs
        };
        self.stage = Stage::Fetch;
        self.sequence = Sequence::Software;
        self.interrupt_next = false;
    }

    /// True when the next cycle fetches an opcode (or starts an interrupt or reset).
    pub fn at_instruction_start(&self) -> bool {
        self.stage == Stage::Fetch
    }

    /// True once a JAM opcode has locked up the CPU. Only a reset recovers it.
    pub fn is_jammed(&self) -> bool {
        self.mode == Mode::Jam && self.stage != Stage::Fetch
    }

    /// True if the next cycle writes. RDY cannot stop such a cycle.
    pub fn next_is_write(&self) -> bool {
        match self.stage {
            Stage::Fetch => false,
            Stage::Address(n) => match self.mode {
                Mode::Push => n == 2,
                Mode::Jsr => n == 3 || n == 4,
                Mode::Brk => (2..=4).contains(&n) && self.sequence != Sequence::Reset,
                _ => false,
            },
            Stage::Operand(n) => match self.op.access() {
                Access::Read => false,
                Access::Write => true,
                Access::Rmw => n > 0,
            },
        }
    }

    /// Runs one clock cycle.
    pub fn tick(&mut self, bus: &mut impl Bus, pins: Pins) {
        self.access(bus, pins.rdy);
        self.sample_interrupts(pins.irq, pins.nmi);
    }

    /// The first part of a cycle: its bus access.
    pub(crate) fn access(&mut self, bus: &mut impl Bus, rdy: bool) {
        if rdy || self.next_is_write() {
            // Interrupts are polled just before an instruction's last cycle, so each cycle that
            // turns out to be the last uses the lines and I flag as they were before it.
            let poll = self.poll();
            self.step(bus, poll);
            self.held = false;
        } else {
            if !self.held {
                self.held_poll = self.poll();
            }
            self.held = true;
            // The held CPU keeps its read on the bus. A copy makes the access, so that it always
            // is the one that the next cycle would make.
            self.clone().step(bus, false);
        }
    }

    /// The end of a cycle, when the CPU looks at the interrupt lines.
    pub(crate) fn sample_interrupts(&mut self, irq: bool, nmi: bool) {
        self.irq_sampled = irq;
        if nmi && !self.nmi_line {
            self.nmi_pending = true;
        }
        self.nmi_line = nmi;
    }

    /// Whether an interrupt is waiting.
    fn poll(&self) -> bool {
        self.nmi_pending || (self.irq_sampled && !self.flag(FLAG_I))
    }

    fn step(&mut self, bus: &mut impl Bus, poll: bool) {
        match self.stage {
            Stage::Fetch => self.fetch(bus),
            Stage::Address(n) => {
                self.stage = Stage::Address(n + 1);
                self.address_cycle(bus, n, poll);
            }
            Stage::Operand(n) => {
                self.stage = Stage::Operand(n + 1);
                self.operand_cycle(bus, n, poll);
            }
        }
    }

    fn fetch(&mut self, bus: &mut impl Bus) {
        let opcode = bus.read(self.regs.pc);
        self.stage = Stage::Address(1);
        if self.sequence == Sequence::Reset {
            (self.op, self.mode) = (Op::Brk, Mode::Brk);
        } else if self.interrupt_next {
            self.interrupt_next = false;
            self.sequence = Sequence::Interrupt;
            (self.op, self.mode) = (Op::Brk, Mode::Brk);
        } else {
            self.regs.pc = self.regs.pc.wrapping_add(1);
            (self.op, self.mode) = OPCODES[opcode as usize];
        }
    }

    fn finish(&mut self, poll: bool) {
        self.interrupt_next = poll;
        self.stage = Stage::Fetch;
    }

    fn fetch_operand(&mut self, bus: &mut impl Bus) -> u8 {
        let value = bus.read(self.regs.pc);
        self.regs.pc = self.regs.pc.wrapping_add(1);
        value
    }

    fn push(&mut self, bus: &mut impl Bus, value: u8) {
        bus.write(self.stack_addr(), value);
        self.regs.sp = self.regs.sp.wrapping_sub(1);
    }

    fn stack_addr(&self) -> u16 {
        0x0100 | self.regs.sp as u16
    }

    fn set_pc_low(&mut self, value: u8) {
        self.regs.pc = (self.regs.pc & 0xFF00) | value as u16;
    }

    fn set_pc_high(&mut self, value: u8) {
        self.regs.pc = (self.regs.pc & 0x00FF) | (value as u16) << 8;
    }

    /// Cycles that work out the effective address, and all of the irregular instructions.
    fn address_cycle(&mut self, bus: &mut impl Bus, n: u8, poll: bool) {
        match (self.mode, n) {
            (Mode::Imp, _) => {
                bus.read(self.regs.pc);
                self.execute_implied();
                // When RDY held the CPU here, CLI and SEI have already changed the flag for the
                // last poll. An interrupt that was accepted before that still happens.
                let changes_i = matches!(self.op, Op::Cli | Op::Sei);
                if self.held && changes_i {
                    self.finish(self.held_poll || self.poll());
                } else {
                    self.finish(poll);
                }
            }
            (Mode::Imm, _) => {
                let value = self.fetch_operand(bus);
                self.execute_read(value);
                self.finish(poll);
            }

            (Mode::Zp, _) => {
                self.addr = self.fetch_operand(bus) as u16;
                self.stage = Stage::Operand(0);
            }
            (Mode::ZpX | Mode::ZpY, 1) => self.addr = self.fetch_operand(bus) as u16,
            (Mode::ZpX | Mode::ZpY, _) => {
                bus.read(self.addr);
                let index = if self.mode == Mode::ZpX {
                    self.regs.x
                } else {
                    self.regs.y
                };
                self.addr = (self.addr as u8).wrapping_add(index) as u16;
                self.stage = Stage::Operand(0);
            }

            (Mode::Abs | Mode::AbsX | Mode::AbsY | Mode::JmpAbs | Mode::JmpInd, 1) => {
                self.addr = self.fetch_operand(bus) as u16;
            }
            (Mode::Abs, _) => {
                self.addr |= (self.fetch_operand(bus) as u16) << 8;
                self.stage = Stage::Operand(0);
            }
            (Mode::AbsX | Mode::AbsY, 2) => self.addr |= (self.fetch_operand(bus) as u16) << 8,
            (Mode::AbsX, _) => self.index_cycle(bus, self.regs.x, poll),
            (Mode::AbsY, _) => self.index_cycle(bus, self.regs.y, poll),

            (Mode::IndX | Mode::IndY, 1) => self.data = self.fetch_operand(bus),
            (Mode::IndX, 2) => {
                bus.read(self.data as u16);
                self.data = self.data.wrapping_add(self.regs.x);
            }
            (Mode::IndX, 3) | (Mode::IndY, 2) => self.addr = bus.read(self.data as u16) as u16,
            (Mode::IndX, _) => {
                self.addr |= (bus.read(self.data.wrapping_add(1) as u16) as u16) << 8;
                self.stage = Stage::Operand(0);
            }
            (Mode::IndY, 3) => {
                self.addr |= (bus.read(self.data.wrapping_add(1) as u16) as u16) << 8;
            }
            (Mode::IndY, _) => self.index_cycle(bus, self.regs.y, poll),

            (Mode::Rel, 1) => {
                self.data = self.fetch_operand(bus);
                self.branch_poll = poll;
                if !self.branch_taken() {
                    self.finish(poll);
                }
            }
            (Mode::Rel, 2) => {
                bus.read(self.regs.pc);
                let target = self.regs.pc.wrapping_add_signed(self.data as i8 as i16);
                self.addr = target;
                self.set_pc_low(target as u8);
                if self.regs.pc == target {
                    // A taken branch within the page doesn't poll before this cycle.
                    self.finish(self.branch_poll);
                }
            }
            (Mode::Rel, _) => {
                bus.read(self.regs.pc);
                self.regs.pc = self.addr;
                self.finish(poll || self.branch_poll);
            }

            (Mode::JmpAbs, _) => {
                let high = bus.read(self.regs.pc);
                self.regs.pc = self.addr | (high as u16) << 8;
                self.finish(poll);
            }
            (Mode::JmpInd, 2) => self.addr |= (self.fetch_operand(bus) as u16) << 8,
            (Mode::JmpInd, 3) => self.data = bus.read(self.addr),
            (Mode::JmpInd, _) => {
                // The pointer's high byte isn't incremented: JMP ($xxFF) wraps in its page.
                let high_addr = (self.addr & 0xFF00) | (self.addr as u8).wrapping_add(1) as u16;
                let high = bus.read(high_addr);
                self.regs.pc = (high as u16) << 8 | self.data as u16;
                self.finish(poll);
            }

            (Mode::Jsr, 1) => self.addr = self.fetch_operand(bus) as u16,
            (Mode::Jsr, 2) => {
                bus.read(self.stack_addr());
            }
            (Mode::Jsr, 3) => self.push(bus, (self.regs.pc >> 8) as u8),
            (Mode::Jsr, 4) => self.push(bus, self.regs.pc as u8),
            (Mode::Jsr, _) => {
                let high = bus.read(self.regs.pc);
                self.regs.pc = self.addr | (high as u16) << 8;
                self.finish(poll);
            }

            (Mode::Rts | Mode::Rti | Mode::Push | Mode::Pull, 1) => {
                bus.read(self.regs.pc);
            }
            (Mode::Rts | Mode::Rti | Mode::Pull, 2) => {
                bus.read(self.stack_addr());
                self.regs.sp = self.regs.sp.wrapping_add(1);
            }

            (Mode::Rts, 3) | (Mode::Rti, 4) => {
                let low = bus.read(self.stack_addr());
                self.set_pc_low(low);
                self.regs.sp = self.regs.sp.wrapping_add(1);
            }
            (Mode::Rts, 4) => {
                let high = bus.read(self.stack_addr());
                self.set_pc_high(high);
            }
            (Mode::Rts, _) => {
                self.fetch_operand(bus);
                self.finish(poll);
            }

            (Mode::Rti, 3) => {
                let p = bus.read(self.stack_addr());
                self.set_status(p);
                self.regs.sp = self.regs.sp.wrapping_add(1);
            }
            (Mode::Rti, _) => {
                let high = bus.read(self.stack_addr());
                self.set_pc_high(high);
                self.finish(poll);
            }

            (Mode::Push, _) => {
                let value = if self.op == Op::Pha {
                    self.regs.a
                } else {
                    self.regs.p | FLAG_B
                };
                self.push(bus, value);
                self.finish(poll);
            }
            (Mode::Pull, _) => {
                let value = bus.read(self.stack_addr());
                if self.op == Op::Pla {
                    self.regs.a = value;
                    self.set_nz(value);
                } else {
                    self.set_status(value);
                }
                self.finish(poll);
            }

            (Mode::Brk, _) => self.brk_cycle(bus, n),

            (Mode::Jam, 1) => {
                bus.read(self.regs.pc);
            }
            (Mode::Jam, _) => {
                bus.read(if n == 3 || n == 4 { 0xFFFE } else { 0xFFFF });
                self.stage = Stage::Address(n.saturating_add(1).min(5));
            }
        }
    }

    /// BRK, IRQ, NMI and reset share one 7-cycle sequence.
    fn brk_cycle(&mut self, bus: &mut impl Bus, n: u8) {
        match n {
            1 => {
                bus.read(self.regs.pc);
                if self.sequence == Sequence::Software {
                    self.regs.pc = self.regs.pc.wrapping_add(1);
                }
            }
            2..=4 if self.sequence == Sequence::Reset => {
                // Reset turns the three pushes into reads.
                bus.read(self.stack_addr());
                self.regs.sp = self.regs.sp.wrapping_sub(1);
                self.addr = RESET_VECTOR;
            }
            2 => self.push(bus, (self.regs.pc >> 8) as u8),
            3 => self.push(bus, self.regs.pc as u8),
            4 => {
                // An NMI that arrived by now takes over the vector, even from a BRK.
                self.addr = if self.nmi_pending {
                    NMI_VECTOR
                } else {
                    IRQ_VECTOR
                };
                self.nmi_pending = false;
                let b = if self.sequence == Sequence::Software {
                    FLAG_B
                } else {
                    0
                };
                self.push(bus, self.regs.p | b);
            }
            5 => {
                self.data = bus.read(self.addr);
                self.regs.p |= FLAG_I;
            }
            _ => {
                let high = bus.read(self.addr + 1);
                self.regs.pc = (high as u16) << 8 | self.data as u16;
                self.sequence = Sequence::Software;
                // No poll here: the handler's first instruction always runs.
                self.finish(false);
            }
        }
    }

    /// Adds the index register. The first access uses the uncorrected high byte, and reads
    /// that didn't cross a page are done at that point.
    fn index_cycle(&mut self, bus: &mut impl Bus, index: u8, poll: bool) {
        self.base = self.addr;
        self.addr = self.base.wrapping_add(index as u16);
        let uncorrected = (self.base & 0xFF00) | (self.addr & 0x00FF);
        let value = bus.read(uncorrected);
        if self.op.access() == Access::Read && uncorrected == self.addr {
            self.execute_read(value);
            self.finish(poll);
        } else {
            self.stage = Stage::Operand(0);
            self.held_while_indexing = self.held;
        }
    }

    fn operand_cycle(&mut self, bus: &mut impl Bus, n: u8, poll: bool) {
        match (self.op.access(), n) {
            (Access::Read, _) => {
                let value = bus.read(self.addr);
                self.execute_read(value);
                self.finish(poll);
            }
            (Access::Write, _) => {
                let value = self.store_value();
                bus.write(self.addr, value);
                self.finish(poll);
            }
            (Access::Rmw, 0) => self.data = bus.read(self.addr),
            // The unmodified value is written back first; some mappers and games notice.
            (Access::Rmw, 1) => bus.write(self.addr, self.data),
            (Access::Rmw, _) => {
                let value = self.modify(self.data);
                bus.write(self.addr, value);
                self.finish(poll);
            }
        }
    }
}
