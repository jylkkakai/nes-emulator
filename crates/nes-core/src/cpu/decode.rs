//! Opcode table for the NMOS 6502 family, including the undocumented opcodes.

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub(super) enum Mode {
    /// No operand, or the accumulator.
    Imp,
    Imm,
    Zp,
    ZpX,
    ZpY,
    Abs,
    AbsX,
    AbsY,
    IndX,
    IndY,
    // The rest have their own cycle sequences.
    Rel,
    Brk,
    Jsr,
    Rts,
    Rti,
    JmpAbs,
    JmpInd,
    Push,
    Pull,
    Jam,
}

/// What an instruction does with its memory operand.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Access {
    Read,
    Write,
    Rmw,
}

#[rustfmt::skip]
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub(super) enum Op {
    Adc, And, Asl, Bcc, Bcs, Beq, Bit, Bmi, Bne, Bpl, Brk, Bvc, Bvs, Clc, Cld, Cli, Clv, Cmp,
    Cpx, Cpy, Dec, Dex, Dey, Eor, Inc, Inx, Iny, Jmp, Jsr, Lda, Ldx, Ldy, Lsr, Nop, Ora, Pha,
    Php, Pla, Plp, Rol, Ror, Rti, Rts, Sbc, Sec, Sed, Sei, Sta, Stx, Sty, Tax, Tay, Tsx, Txa,
    Txs, Tya,
    // Undocumented.
    Alr, Anc, Ane, Arr, Dcp, Isc, Jam, Las, Lax, Lxa, Rla, Rra, Sax, Sbx, Sha, Shx, Shy, Slo,
    Sre, Tas,
}

impl Op {
    pub(super) fn access(self) -> Access {
        use Op::*;
        match self {
            Sta | Stx | Sty | Sax | Sha | Shx | Shy | Tas => Access::Write,
            Asl | Lsr | Rol | Ror | Inc | Dec | Slo | Rla | Sre | Rra | Dcp | Isc => Access::Rmw,
            _ => Access::Read,
        }
    }
}

use Mode::*;
use Op::*;
use serde::{Deserialize, Serialize};

#[rustfmt::skip]
pub(super) const OPCODES: [(Op, Mode); 256] = [
    // 00
    (Op::Brk, Mode::Brk), (Ora, IndX), (Op::Jam, Mode::Jam), (Slo, IndX), (Nop, Zp), (Ora, Zp), (Asl, Zp), (Slo, Zp),
    (Php, Push), (Ora, Imm), (Asl, Imp), (Anc, Imm), (Nop, Abs), (Ora, Abs), (Asl, Abs), (Slo, Abs),
    // 10
    (Bpl, Rel), (Ora, IndY), (Op::Jam, Mode::Jam), (Slo, IndY), (Nop, ZpX), (Ora, ZpX), (Asl, ZpX), (Slo, ZpX),
    (Clc, Imp), (Ora, AbsY), (Nop, Imp), (Slo, AbsY), (Nop, AbsX), (Ora, AbsX), (Asl, AbsX), (Slo, AbsX),
    // 20
    (Op::Jsr, Mode::Jsr), (And, IndX), (Op::Jam, Mode::Jam), (Rla, IndX), (Bit, Zp), (And, Zp), (Rol, Zp), (Rla, Zp),
    (Plp, Pull), (And, Imm), (Rol, Imp), (Anc, Imm), (Bit, Abs), (And, Abs), (Rol, Abs), (Rla, Abs),
    // 30
    (Bmi, Rel), (And, IndY), (Op::Jam, Mode::Jam), (Rla, IndY), (Nop, ZpX), (And, ZpX), (Rol, ZpX), (Rla, ZpX),
    (Sec, Imp), (And, AbsY), (Nop, Imp), (Rla, AbsY), (Nop, AbsX), (And, AbsX), (Rol, AbsX), (Rla, AbsX),
    // 40
    (Op::Rti, Mode::Rti), (Eor, IndX), (Op::Jam, Mode::Jam), (Sre, IndX), (Nop, Zp), (Eor, Zp), (Lsr, Zp), (Sre, Zp),
    (Pha, Push), (Eor, Imm), (Lsr, Imp), (Alr, Imm), (Jmp, JmpAbs), (Eor, Abs), (Lsr, Abs), (Sre, Abs),
    // 50
    (Bvc, Rel), (Eor, IndY), (Op::Jam, Mode::Jam), (Sre, IndY), (Nop, ZpX), (Eor, ZpX), (Lsr, ZpX), (Sre, ZpX),
    (Cli, Imp), (Eor, AbsY), (Nop, Imp), (Sre, AbsY), (Nop, AbsX), (Eor, AbsX), (Lsr, AbsX), (Sre, AbsX),
    // 60
    (Op::Rts, Mode::Rts), (Adc, IndX), (Op::Jam, Mode::Jam), (Rra, IndX), (Nop, Zp), (Adc, Zp), (Ror, Zp), (Rra, Zp),
    (Pla, Pull), (Adc, Imm), (Ror, Imp), (Arr, Imm), (Jmp, JmpInd), (Adc, Abs), (Ror, Abs), (Rra, Abs),
    // 70
    (Bvs, Rel), (Adc, IndY), (Op::Jam, Mode::Jam), (Rra, IndY), (Nop, ZpX), (Adc, ZpX), (Ror, ZpX), (Rra, ZpX),
    (Sei, Imp), (Adc, AbsY), (Nop, Imp), (Rra, AbsY), (Nop, AbsX), (Adc, AbsX), (Ror, AbsX), (Rra, AbsX),
    // 80
    (Nop, Imm), (Sta, IndX), (Nop, Imm), (Sax, IndX), (Sty, Zp), (Sta, Zp), (Stx, Zp), (Sax, Zp),
    (Dey, Imp), (Nop, Imm), (Txa, Imp), (Ane, Imm), (Sty, Abs), (Sta, Abs), (Stx, Abs), (Sax, Abs),
    // 90
    (Bcc, Rel), (Sta, IndY), (Op::Jam, Mode::Jam), (Sha, IndY), (Sty, ZpX), (Sta, ZpX), (Stx, ZpY), (Sax, ZpY),
    (Tya, Imp), (Sta, AbsY), (Txs, Imp), (Tas, AbsY), (Shy, AbsX), (Sta, AbsX), (Shx, AbsY), (Sha, AbsY),
    // A0
    (Ldy, Imm), (Lda, IndX), (Ldx, Imm), (Lax, IndX), (Ldy, Zp), (Lda, Zp), (Ldx, Zp), (Lax, Zp),
    (Tay, Imp), (Lda, Imm), (Tax, Imp), (Lxa, Imm), (Ldy, Abs), (Lda, Abs), (Ldx, Abs), (Lax, Abs),
    // B0
    (Bcs, Rel), (Lda, IndY), (Op::Jam, Mode::Jam), (Lax, IndY), (Ldy, ZpX), (Lda, ZpX), (Ldx, ZpY), (Lax, ZpY),
    (Clv, Imp), (Lda, AbsY), (Tsx, Imp), (Las, AbsY), (Ldy, AbsX), (Lda, AbsX), (Ldx, AbsY), (Lax, AbsY),
    // C0
    (Cpy, Imm), (Cmp, IndX), (Nop, Imm), (Dcp, IndX), (Cpy, Zp), (Cmp, Zp), (Dec, Zp), (Dcp, Zp),
    (Iny, Imp), (Cmp, Imm), (Dex, Imp), (Sbx, Imm), (Cpy, Abs), (Cmp, Abs), (Dec, Abs), (Dcp, Abs),
    // D0
    (Bne, Rel), (Cmp, IndY), (Op::Jam, Mode::Jam), (Dcp, IndY), (Nop, ZpX), (Cmp, ZpX), (Dec, ZpX), (Dcp, ZpX),
    (Cld, Imp), (Cmp, AbsY), (Nop, Imp), (Dcp, AbsY), (Nop, AbsX), (Cmp, AbsX), (Dec, AbsX), (Dcp, AbsX),
    // E0
    (Cpx, Imm), (Sbc, IndX), (Nop, Imm), (Isc, IndX), (Cpx, Zp), (Sbc, Zp), (Inc, Zp), (Isc, Zp),
    (Inx, Imp), (Sbc, Imm), (Nop, Imp), (Sbc, Imm), (Cpx, Abs), (Sbc, Abs), (Inc, Abs), (Isc, Abs),
    // F0
    (Beq, Rel), (Sbc, IndY), (Op::Jam, Mode::Jam), (Isc, IndY), (Nop, ZpX), (Sbc, ZpX), (Inc, ZpX), (Isc, ZpX),
    (Sed, Imp), (Sbc, AbsY), (Nop, Imp), (Isc, AbsY), (Nop, AbsX), (Sbc, AbsX), (Inc, AbsX), (Isc, AbsX),
];
