//! Interrupt, reset and RDY timing, which the external suites don't cover. Expected values
//! follow the documented NMOS 6502 behaviour.

use nes_core::bus::FlatRam;
use nes_core::cpu::{Cpu, FLAG_B, FLAG_I, FLAG_U, Pins, Registers};

const IRQ_HANDLER: u16 = 0x9000;
const NMI_HANDLER: u16 = 0xA000;
const NOP: u8 = 0xEA;

struct Machine {
    cpu: Cpu,
    ram: FlatRam,
}

impl Machine {
    /// Memory full of NOPs, with `program` at 0x1000.
    fn new(program: &[u8], p: u8) -> Self {
        let mut ram = FlatRam::new();
        ram.0.fill(NOP);
        ram.0[0x1000..0x1000 + program.len()].copy_from_slice(program);
        ram.0[0xFFFA..].copy_from_slice(&[0x00, 0xA0, 0x00, 0x80, 0x00, 0x90]);
        let mut cpu = Cpu::new();
        cpu.set_registers(Registers {
            pc: 0x1000,
            a: 0,
            x: 0,
            y: 0,
            sp: 0xFF,
            p,
        });
        Machine { cpu, ram }
    }

    /// Runs `cycles` cycles and returns the PC of each instruction started. `pins` gets the
    /// cycle number, counted from 1.
    fn trace(&mut self, cycles: u32, pins: impl Fn(u32) -> Pins) -> Vec<(u32, u16)> {
        let mut starts = Vec::new();
        for cycle in 1..=cycles {
            if self.cpu.at_instruction_start() {
                starts.push((cycle, self.cpu.registers().pc));
            }
            self.cpu.tick(&mut self.ram, pins(cycle));
        }
        starts
    }

    /// The cycle in which `handler` started.
    fn entry(&mut self, handler: u16, pins: impl Fn(u32) -> Pins) -> Option<u32> {
        self.trace(40, pins)
            .into_iter()
            .find(|s| s.1 == handler)
            .map(|s| s.0)
    }
}

fn irq_from(first: u32) -> impl Fn(u32) -> Pins {
    move |cycle| Pins {
        irq: cycle >= first,
        ..Pins::default()
    }
}

fn nmi_from(first: u32) -> impl Fn(u32) -> Pins {
    move |cycle| Pins {
        nmi: cycle >= first,
        ..Pins::default()
    }
}

#[test]
fn reset_takes_seven_cycles_and_writes_nothing() {
    let mut ram = FlatRam::new();
    ram.0[0xFFFD] = 0x80;
    let before = ram.0.clone();
    let mut cpu = Cpu::new();
    for _ in 0..7 {
        cpu.tick(&mut ram, Pins::default());
    }
    assert!(cpu.at_instruction_start());
    let regs = cpu.registers();
    assert_eq!((regs.pc, regs.sp, regs.p), (0x8000, 0xFD, FLAG_U | FLAG_I));
    assert!(ram.0 == before);
}

#[test]
fn reset_recovers_a_jammed_cpu() {
    let mut m = Machine::new(&[0x02], 0);
    m.trace(1000, irq_from(1));
    assert!(m.cpu.is_jammed());
    m.cpu.reset();
    m.trace(7, |_| Pins::default());
    assert!(!m.cpu.is_jammed());
    assert_eq!(m.cpu.registers().pc, 0x8000);
}

#[test]
fn irq_is_seen_up_to_the_second_to_last_cycle() {
    // NOPs start at cycles 1, 3, 5... The sequence itself takes 7 cycles.
    assert_eq!(
        Machine::new(&[], 0).entry(IRQ_HANDLER, irq_from(1)),
        Some(10)
    );
    assert_eq!(
        Machine::new(&[], 0).entry(IRQ_HANDLER, irq_from(2)),
        Some(12)
    );
    assert_eq!(
        Machine::new(&[], FLAG_I).entry(IRQ_HANDLER, irq_from(1)),
        None
    );
}

#[test]
fn irq_is_level_triggered() {
    // Released before the poll, so never noticed.
    let pulse = |cycle| Pins {
        irq: cycle == 2,
        ..Pins::default()
    };
    assert_eq!(Machine::new(&[], 0).entry(IRQ_HANDLER, pulse), None);
}

#[test]
fn irq_pushes_state_without_b() {
    let mut m = Machine::new(&[], 0);
    m.trace(9, irq_from(1));
    let regs = m.cpu.registers();
    assert_eq!((regs.pc, regs.sp), (IRQ_HANDLER, 0xFC));
    assert_eq!(regs.p, FLAG_U | FLAG_I);
    assert_eq!(m.ram.0[0x1FD..=0x1FF], [FLAG_U, 0x01, 0x10]);
}

#[test]
fn nmi_is_edge_triggered_and_ignores_i() {
    let mut m = Machine::new(&[], FLAG_I);
    let starts = m.trace(60, nmi_from(1));
    assert_eq!(starts.iter().filter(|s| s.1 == NMI_HANDLER).count(), 1);

    let pulse = |cycle| Pins {
        nmi: cycle == 2,
        ..Pins::default()
    };
    assert_eq!(
        Machine::new(&[], FLAG_I).entry(NMI_HANDLER, pulse),
        Some(12)
    );
}

#[test]
fn cli_delays_a_pending_irq_by_one_instruction() {
    // CLI, then one NOP runs (cycles 3-4) before the interrupt.
    assert_eq!(
        Machine::new(&[0x58], FLAG_I).entry(IRQ_HANDLER, irq_from(1)),
        Some(12)
    );
}

#[test]
fn sei_is_too_late_to_stop_an_irq() {
    let mut m = Machine::new(&[0x78], 0);
    assert_eq!(m.entry(IRQ_HANDLER, irq_from(1)), Some(10));
    assert_eq!(m.ram.0[0x1FD] & FLAG_I, FLAG_I);
}

#[test]
fn rti_restores_i_in_time_for_its_own_poll() {
    let mut m = Machine::new(&[0x40], FLAG_I);
    m.ram.0[0x100..=0x102].copy_from_slice(&[0x00, 0x00, 0x20]); // P, PCL, PCH
    // RTI takes cycles 1-6, and the interrupt follows at once.
    assert_eq!(m.entry(IRQ_HANDLER, irq_from(1)), Some(14));
}

#[test]
fn taken_branch_within_a_page_ignores_a_late_irq() {
    // BCC +0 takes cycles 1-3. An IRQ in cycle 1 is seen by its only poll.
    assert_eq!(
        Machine::new(&[0x90, 0x00], 0).entry(IRQ_HANDLER, irq_from(1)),
        Some(11)
    );
    // In cycle 2 it is missed, although an ordinary 3-cycle instruction would see it.
    assert_eq!(
        Machine::new(&[0x90, 0x00], 0).entry(IRQ_HANDLER, irq_from(2)),
        Some(13)
    );
    assert_eq!(
        Machine::new(&[0x24, 0x00], 0).entry(IRQ_HANDLER, irq_from(2)),
        Some(11)
    );
}

#[test]
fn branch_across_a_page_polls_again() {
    // BCC -128 lands in the previous page and takes cycles 1-4.
    assert_eq!(
        Machine::new(&[0x90, 0x80], 0).entry(IRQ_HANDLER, irq_from(3)),
        Some(12)
    );
}

#[test]
fn nmi_hijacks_brk() {
    // BRK pushes P in cycle 5, so an NMI seen by cycle 4 takes its vector.
    let mut m = Machine::new(&[0x00], 0);
    assert_eq!(m.entry(NMI_HANDLER, nmi_from(4)), Some(8));
    assert_eq!(m.ram.0[0x1FD], FLAG_U | FLAG_B);

    // One cycle later BRK uses its own vector, and the NMI follows after one instruction.
    let starts = Machine::new(&[0x00], 0).trace(20, nmi_from(5));
    assert!(starts.contains(&(8, IRQ_HANDLER)));
    assert!(starts.contains(&(17, NMI_HANDLER)));
}

#[test]
fn rdy_stops_reads_but_not_writes() {
    // PHA takes cycles 1-3 and writes in the last one.
    let rdy_until = |last| {
        move |cycle| Pins {
            rdy: cycle <= last,
            ..Pins::default()
        }
    };
    let mut m = Machine::new(&[0x48], 0);
    m.trace(20, rdy_until(2));
    assert_eq!((m.cpu.registers().sp, m.cpu.registers().pc), (0xFE, 0x1001));

    let mut m = Machine::new(&[0x48], 0);
    m.trace(20, rdy_until(1));
    assert_eq!(m.cpu.registers().sp, 0xFF);
}
