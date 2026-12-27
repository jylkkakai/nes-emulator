//! What the instructions do to registers and flags.

use super::decode::Op;
use super::{Cpu, FLAG_B, FLAG_C, FLAG_D, FLAG_I, FLAG_N, FLAG_U, FLAG_V, FLAG_Z};

/// ANE and LXA mix in a value that varies between chips and with temperature. For ANE this is the
/// one that the SingleStepTests data uses, and for LXA the one that blargg's instr_test-v5 found
/// on a real NES.
const ANE_MAGIC: u8 = 0xEE;
const LXA_MAGIC: u8 = 0xFF;

impl Cpu {
    pub(super) fn flag(&self, flag: u8) -> bool {
        self.regs.p & flag != 0
    }

    fn set_flag(&mut self, flag: u8, on: bool) {
        if on {
            self.regs.p |= flag;
        } else {
            self.regs.p &= !flag;
        }
    }

    pub(super) fn set_nz(&mut self, value: u8) {
        self.set_flag(FLAG_N, value & 0x80 != 0);
        self.set_flag(FLAG_Z, value == 0);
    }

    /// Loads P from a stacked copy.
    pub(super) fn set_status(&mut self, value: u8) {
        self.regs.p = (value | FLAG_U) & !FLAG_B;
    }

    pub(super) fn branch_taken(&self) -> bool {
        match self.op {
            Op::Bpl => !self.flag(FLAG_N),
            Op::Bmi => self.flag(FLAG_N),
            Op::Bvc => !self.flag(FLAG_V),
            Op::Bvs => self.flag(FLAG_V),
            Op::Bcc => !self.flag(FLAG_C),
            Op::Bcs => self.flag(FLAG_C),
            Op::Bne => !self.flag(FLAG_Z),
            Op::Beq => self.flag(FLAG_Z),
            op => unreachable!("{op:?} is not a branch"),
        }
    }

    /// Instructions without a memory operand.
    pub(super) fn execute_implied(&mut self) {
        match self.op {
            Op::Asl | Op::Lsr | Op::Rol | Op::Ror => self.regs.a = self.modify(self.regs.a),
            Op::Clc => self.set_flag(FLAG_C, false),
            Op::Sec => self.set_flag(FLAG_C, true),
            Op::Cli => self.set_flag(FLAG_I, false),
            Op::Sei => self.set_flag(FLAG_I, true),
            Op::Cld => self.set_flag(FLAG_D, false),
            Op::Sed => self.set_flag(FLAG_D, true),
            Op::Clv => self.set_flag(FLAG_V, false),
            Op::Txs => self.regs.sp = self.regs.x,
            Op::Tax => self.load_x(self.regs.a),
            Op::Tsx => self.load_x(self.regs.sp),
            Op::Inx => self.load_x(self.regs.x.wrapping_add(1)),
            Op::Dex => self.load_x(self.regs.x.wrapping_sub(1)),
            Op::Tay => self.load_y(self.regs.a),
            Op::Iny => self.load_y(self.regs.y.wrapping_add(1)),
            Op::Dey => self.load_y(self.regs.y.wrapping_sub(1)),
            Op::Txa => self.load_a(self.regs.x),
            Op::Tya => self.load_a(self.regs.y),
            Op::Nop => {}
            op => unreachable!("{op:?} has an operand"),
        }
    }

    /// Instructions that only read their operand.
    pub(super) fn execute_read(&mut self, value: u8) {
        match self.op {
            Op::Lda => self.load_a(value),
            Op::Ldx => self.load_x(value),
            Op::Ldy => self.load_y(value),
            Op::Lax => {
                self.regs.a = value;
                self.load_x(value);
            }
            Op::Ora => self.load_a(self.regs.a | value),
            Op::And => self.load_a(self.regs.a & value),
            Op::Eor => self.load_a(self.regs.a ^ value),
            Op::Adc => self.adc(value),
            Op::Sbc => self.sbc(value),
            Op::Cmp => self.compare(self.regs.a, value),
            Op::Cpx => self.compare(self.regs.x, value),
            Op::Cpy => self.compare(self.regs.y, value),
            Op::Bit => {
                self.set_flag(FLAG_N, value & 0x80 != 0);
                self.set_flag(FLAG_V, value & 0x40 != 0);
                self.set_flag(FLAG_Z, self.regs.a & value == 0);
            }
            Op::Nop => {}
            Op::Anc => {
                self.load_a(self.regs.a & value);
                self.set_flag(FLAG_C, self.flag(FLAG_N));
            }
            Op::Alr => {
                let masked = self.regs.a & value;
                self.regs.a = self.shift_right(masked, false);
            }
            Op::Arr => self.arr(value),
            Op::Ane => self.load_a((self.regs.a | ANE_MAGIC) & self.regs.x & value),
            Op::Lxa => {
                self.load_a((self.regs.a | LXA_MAGIC) & value);
                self.regs.x = self.regs.a;
            }
            Op::Sbx => {
                let masked = self.regs.a & self.regs.x;
                self.compare(masked, value);
                self.regs.x = masked.wrapping_sub(value);
            }
            Op::Las => {
                self.regs.sp &= value;
                self.regs.x = self.regs.sp;
                self.load_a(self.regs.sp);
            }
            op => unreachable!("{op:?} does not just read"),
        }
    }

    /// Value to store. The SHA family also corrupts the address when indexing crossed a page.
    pub(super) fn store_value(&mut self) -> u8 {
        let source = match self.op {
            Op::Sta => return self.regs.a,
            Op::Stx => return self.regs.x,
            Op::Sty => return self.regs.y,
            Op::Sax => return self.regs.a & self.regs.x,
            Op::Shx => self.regs.x,
            Op::Shy => self.regs.y,
            Op::Sha => self.regs.a & self.regs.x,
            Op::Tas => {
                self.regs.sp = self.regs.a & self.regs.x;
                self.regs.sp
            }
            op => unreachable!("{op:?} does not store"),
        };
        let base_high = (self.base >> 8) as u8;
        let value = source & base_high.wrapping_add(1);
        if (self.addr >> 8) as u8 != base_high {
            self.addr = (value as u16) << 8 | (self.addr & 0x00FF);
        }
        // The stored value loses this effect if RDY held the CPU just before the write.
        if self.held_while_indexing {
            source
        } else {
            value
        }
    }

    /// Result of a read-modify-write instruction.
    pub(super) fn modify(&mut self, value: u8) -> u8 {
        let carry = self.flag(FLAG_C);
        match self.op {
            Op::Asl => self.shift_left(value, false),
            Op::Rol => self.shift_left(value, carry),
            Op::Lsr => self.shift_right(value, false),
            Op::Ror => self.shift_right(value, carry),
            Op::Inc => {
                let result = value.wrapping_add(1);
                self.set_nz(result);
                result
            }
            Op::Dec => {
                let result = value.wrapping_sub(1);
                self.set_nz(result);
                result
            }
            Op::Slo => {
                let result = self.shift_left(value, false);
                self.load_a(self.regs.a | result);
                result
            }
            Op::Rla => {
                let result = self.shift_left(value, carry);
                self.load_a(self.regs.a & result);
                result
            }
            Op::Sre => {
                let result = self.shift_right(value, false);
                self.load_a(self.regs.a ^ result);
                result
            }
            Op::Rra => {
                let result = self.shift_right(value, carry);
                self.adc(result);
                result
            }
            Op::Dcp => {
                let result = value.wrapping_sub(1);
                self.compare(self.regs.a, result);
                result
            }
            Op::Isc => {
                let result = value.wrapping_add(1);
                self.sbc(result);
                result
            }
            op => unreachable!("{op:?} does not modify memory"),
        }
    }

    fn load_a(&mut self, value: u8) {
        self.regs.a = value;
        self.set_nz(value);
    }

    fn load_x(&mut self, value: u8) {
        self.regs.x = value;
        self.set_nz(value);
    }

    fn load_y(&mut self, value: u8) {
        self.regs.y = value;
        self.set_nz(value);
    }

    fn compare(&mut self, register: u8, value: u8) {
        self.set_flag(FLAG_C, register >= value);
        self.set_nz(register.wrapping_sub(value));
    }

    fn shift_left(&mut self, value: u8, carry_in: bool) -> u8 {
        let result = value << 1 | carry_in as u8;
        self.set_flag(FLAG_C, value & 0x80 != 0);
        self.set_nz(result);
        result
    }

    fn shift_right(&mut self, value: u8, carry_in: bool) -> u8 {
        let result = value >> 1 | (carry_in as u8) << 7;
        self.set_flag(FLAG_C, value & 0x01 != 0);
        self.set_nz(result);
        result
    }

    fn adc(&mut self, value: u8) {
        let a = self.regs.a;
        let sum = a as u16 + value as u16 + self.flag(FLAG_C) as u16;
        self.set_flag(FLAG_C, sum > 0xFF);
        self.set_flag(FLAG_V, !(a ^ value) & (a ^ sum as u8) & 0x80 != 0);
        self.load_a(sum as u8);
    }

    fn sbc(&mut self, value: u8) {
        self.adc(!value);
    }

    fn arr(&mut self, value: u8) {
        let result = (self.regs.a & value) >> 1 | (self.flag(FLAG_C) as u8) << 7;
        self.set_flag(FLAG_C, result & 0x40 != 0);
        self.set_flag(FLAG_V, (result ^ result << 1) & 0x40 != 0);
        self.load_a(result);
    }
}
