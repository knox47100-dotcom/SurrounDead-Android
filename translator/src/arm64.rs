//! Fail-closed x86-64 to AArch64 instruction translator prototype.
//!
//! This deliberately supports only a tiny, verifiable subset. It is not a
//! whole-function recompiler and must never be used on unsupported code.
use iced_x86::{Decoder, DecoderOptions, FlowControl, MemorySize, Mnemonic, OpKind, Register};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Translation {
    pub code: Vec<u8>,
    pub instruction_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslationError {
    pub offset: usize,
    pub reason: &'static str,
}

fn gpr64(reg: Register) -> Option<u32> {
    Some(match reg {
        Register::RAX => 0,
        Register::RCX => 1,
        Register::RDX => 2,
        Register::RBX => 3,
        Register::RSP => 4,
        Register::RBP => 5,
        Register::RSI => 6,
        Register::RDI => 7,
        Register::R8 => 8,
        Register::R9 => 9,
        Register::R10 => 10,
        Register::R11 => 11,
        Register::R12 => 12,
        Register::R13 => 13,
        Register::R14 => 14,
        Register::R15 => 15,
        _ => return None,
    })
}

fn gpr32(reg: Register) -> Option<u32> {
    Some(match reg {
        Register::EAX => 0,
        Register::ECX => 1,
        Register::EDX => 2,
        Register::EBX => 3,
        Register::ESP => 4,
        Register::EBP => 5,
        Register::ESI => 6,
        Register::EDI => 7,
        Register::R8D => 8,
        Register::R9D => 9,
        Register::R10D => 10,
        Register::R11D => 11,
        Register::R12D => 12,
        Register::R13D => 13,
        Register::R14D => 14,
        Register::R15D => 15,
        _ => return None,
    })
}

fn emit_word(out: &mut Vec<u8>, word: u32) {
    out.extend_from_slice(&word.to_le_bytes());
}

fn emit_add_imm(out: &mut Vec<u8>, rd: u32, rn: u32, value: u32, is_64: bool) {
    let (base, shift_bit) = if is_64 {
        (0x91000000u32, 0x00400000u32)
    } else {
        (0x11000000u32, 0x00400000u32)
    };
    let (imm12, shift) = if value <= 0xFFF {
        (value, 0)
    } else {
        (value >> 12, shift_bit)
    };
    emit_word(out, base | shift | (imm12 << 10) | (rn << 5) | rd);
}

fn emit_mov_imm32(out: &mut Vec<u8>, rd: u32, value: u32) {
    let low = value as u16;
    emit_word(out, 0x52800000 | ((low as u32) << 5) | rd);
    let high = (value >> 16) as u16;
    if high != 0 {
        emit_word(out, 0x72A00000 | ((high as u32) << 5) | rd);
    }
}

fn emit_mov_imm64(out: &mut Vec<u8>, rd: u32, value: u64) {
    let chunks = [
        value as u16,
        (value >> 16) as u16,
        (value >> 32) as u16,
        (value >> 48) as u16,
    ];
    let first = chunks.iter().position(|v| *v != 0).unwrap_or(0);
    emit_word(
        out,
        0xD2800000 | ((chunks[first] as u32) << 5) | ((first as u32) << 21) | rd,
    );
    for (hw, imm) in chunks.iter().enumerate() {
        if hw != first && *imm != 0 {
            emit_word(
                out,
                0xF2800000 | ((*imm as u32) << 5) | ((hw as u32) << 21) | rd,
            );
        }
    }
}

/// Translate supported instructions; any unsupported opcode or operand fails closed.
pub fn translate_x64_subset(bytes: &[u8], ip: u64) -> Result<Translation, TranslationError> {
    let mut decoder = Decoder::with_ip(64, bytes, ip, DecoderOptions::NONE);
    let mut out = Vec::new();
    let mut count = 0usize;
    while decoder.can_decode() {
        let ins = decoder.decode();
        let offset = (ins.ip() - ip) as usize;
        if ins.is_invalid() {
            return Err(TranslationError {
                offset,
                reason: "invalid x86-64 instruction",
            });
        }
        match ins.mnemonic() {
            Mnemonic::Lea
                if ins.op_count() == 2
                    && ins.op1_kind() == OpKind::Memory
                    && ins.memory_index() == Register::None
                    && (ins.memory_displacement64() <= 0xFFF
                        || (ins.memory_displacement64() % 4096 == 0
                            && ins.memory_displacement64() / 4096 <= 0xFFF)) =>
            {
                let rn = gpr64(ins.memory_base()).ok_or(TranslationError {
                    offset,
                    reason: "LEA base must be a 64-bit GPR without index",
                })?;
                let displacement = ins.memory_displacement64() as u32;
                let rd64 = gpr64(ins.op0_register());
                let rd32 = gpr32(ins.op0_register());
                if let Some(rd) = rd64 {
                    if displacement == 0 {
                        emit_word(&mut out, 0xAA0003E0 | (rn << 16) | rd);
                    } else {
                        emit_add_imm(&mut out, rd, rn, displacement, true);
                    }
                } else if let Some(rd) = rd32 {
                    if displacement == 0 {
                        emit_word(&mut out, 0x2A0003E0 | (rn << 16) | rd);
                    } else {
                        emit_add_imm(&mut out, rd, rn, displacement, false);
                    }
                } else {
                    return Err(TranslationError {
                        offset,
                        reason: "LEA destination must be a 32-bit or 64-bit GPR",
                    });
                }
            }
            Mnemonic::Nop if ins.op_count() == 0 => emit_word(&mut out, 0xD503201F),
            Mnemonic::Ret if ins.op_count() == 0 => emit_word(&mut out, 0xD65F03C0),
            Mnemonic::Mov if ins.op_count() == 2 && ins.op0_kind() == OpKind::Register => {
                if let Some(rd) = gpr64(ins.op0_register()) {
                    match ins.op1_kind() {
                        OpKind::Register => {
                            let rm = gpr64(ins.op1_register()).ok_or(TranslationError {
                                offset,
                                reason: "source is not a 64-bit GPR",
                            })?;
                            emit_word(&mut out, 0xAA0003E0 | (rm << 16) | rd);
                        }
                        OpKind::Immediate64 => emit_mov_imm64(&mut out, rd, ins.immediate64()),
                        // x86-64 C7 /0 sign-extends its imm32 to the 64-bit
                        // destination. Materialize the exact two's-complement
                        // result rather than accidentally zero-extending it.
                        OpKind::Immediate32to64 => emit_mov_imm64(
                            &mut out,
                            rd,
                            (ins.immediate32() as i32 as i64) as u64,
                        ),
                        OpKind::Memory
                            if ins.memory_size() == MemorySize::UInt64
                                && ins.memory_index() == Register::None
                                && ins.memory_displacement64() <= 32760
                                && ins.memory_displacement64() % 8 == 0 =>
                        {
                            let rn = gpr64(ins.memory_base()).ok_or(TranslationError {
                                offset,
                                reason: "memory base must be a 64-bit GPR without index",
                            })?;
                            let scaled_offset = (ins.memory_displacement64() as u32 / 8) << 10;
                            emit_word(&mut out, 0xF9400000 | scaled_offset | (rn << 5) | rd);
                        }
                        _ => {
                            return Err(TranslationError {
                                offset,
                                reason: "unsupported 64-bit MOV operand form",
                            })
                        }
                    }
                } else if let Some(rd) = gpr32(ins.op0_register()) {
                    match ins.op1_kind() {
                        OpKind::Register => {
                            let rm = gpr32(ins.op1_register()).ok_or(TranslationError {
                                offset,
                                reason: "source is not a 32-bit GPR",
                            })?;
                            emit_word(&mut out, 0x2A0003E0 | (rm << 16) | rd);
                        }
                        OpKind::Immediate32 => emit_mov_imm32(&mut out, rd, ins.immediate32()),
                        OpKind::Memory
                            if ins.memory_size() == MemorySize::UInt32
                                && ins.memory_index() == Register::None
                                && ins.memory_displacement64() <= 16380
                                && ins.memory_displacement64() % 4 == 0 =>
                        {
                            let rn = gpr64(ins.memory_base()).ok_or(TranslationError {
                                offset,
                                reason: "32-bit memory base must be a 64-bit GPR without index",
                            })?;
                            let scaled_offset = (ins.memory_displacement64() as u32 / 4) << 10;
                            emit_word(&mut out, 0xB9400000 | scaled_offset | (rn << 5) | rd);
                        }
                        _ => {
                            return Err(TranslationError {
                                offset,
                                reason: "unsupported 32-bit MOV operand form",
                            })
                        }
                    }
                } else {
                    return Err(TranslationError {
                        offset,
                        reason: "destination is not a supported GPR",
                    });
                }
            }
            Mnemonic::Mov
                if ins.op_count() == 2
                    && ins.op0_kind() == OpKind::Memory
                    && ins.op1_kind() == OpKind::Register
                    && ins.memory_index() == Register::None
                    && ins.memory_displacement64() <= 32760 =>
            {
                let rn = gpr64(ins.memory_base()).ok_or(TranslationError {
                    offset,
                    reason: "memory base must be a 64-bit GPR without index",
                })?;
                let (rt, scale, opcode) = match ins.memory_size() {
                    MemorySize::UInt64 if ins.memory_displacement64() % 8 == 0 => (
                        gpr64(ins.op1_register()).ok_or(TranslationError {
                            offset,
                            reason: "source must be a 64-bit GPR",
                        })?,
                        8u64,
                        0xF9000000u32,
                    ),
                    MemorySize::UInt32
                        if ins.memory_displacement64() <= 16380
                            && ins.memory_displacement64() % 4 == 0 =>
                    {
                        (
                            gpr32(ins.op1_register()).ok_or(TranslationError {
                                offset,
                                reason: "source must be a 32-bit GPR",
                            })?,
                            4u64,
                            0xB9000000u32,
                        )
                    }
                    _ => {
                        return Err(TranslationError {
                            offset,
                            reason: "unsupported store width or displacement",
                        });
                    }
                };
                let scaled_offset = ((ins.memory_displacement64() / scale) as u32) << 10;
                emit_word(&mut out, opcode | scaled_offset | (rn << 5) | rt);
            }
            // Arithmetic is intentionally rejected: x86 condition flags do not
            // map directly to AArch64 NZCV (notably carry/borrow and parity).
            _ => {
                return Err(TranslationError {
                    offset,
                    reason: "instruction is outside the supported translation subset",
                });
            }
        }
        count += 1;
    }
    Ok(Translation {
        code: out,
        instruction_count: count,
    })
}

fn arm64_condition(mnemonic: Mnemonic) -> Option<u32> {
    Some(match mnemonic {
        Mnemonic::Je => 0,   // EQ
        Mnemonic::Jne => 1,  // NE
        Mnemonic::Jae => 2,  // HS: x86 CF=0 after CMP
        Mnemonic::Jb => 3,   // LO: x86 CF=1 after CMP
        Mnemonic::Jns => 5,  // PL
        Mnemonic::Js => 4,   // MI
        Mnemonic::Jno => 7,  // VC
        Mnemonic::Jo => 6,   // VS
        Mnemonic::Ja => 8,   // HI
        Mnemonic::Jbe => 9,  // LS
        Mnemonic::Jge => 10, // GE
        Mnemonic::Jl => 11,  // LT
        Mnemonic::Jg => 12,  // GT
        Mnemonic::Jle => 13, // LE
        _ => return None,
    })
}

fn emit_sub_registers(
    out: &mut Vec<u8>,
    dst: Register,
    rhs: Register,
    is_64: bool,
    offset: usize,
) -> Result<(), TranslationError> {
    let rd = if is_64 { gpr64(dst) } else { gpr32(dst) }.ok_or(TranslationError {
        offset,
        reason: "SUB destination must be a supported GPR",
    })?;
    let rn = rd;
    let rm = if is_64 { gpr64(rhs) } else { gpr32(rhs) }.ok_or(TranslationError {
        offset,
        reason: "SUB source must be a supported GPR",
    })?;
    let base = if is_64 { 0xEB000000u32 } else { 0x6B000000u32 };
    emit_word(out, base | (rm << 16) | (rn << 5) | rd);
    Ok(())
}

fn emit_add_registers(
    out: &mut Vec<u8>,
    dst: Register,
    rhs: Register,
    is_64: bool,
    offset: usize,
) -> Result<(), TranslationError> {
    let rd = if is_64 { gpr64(dst) } else { gpr32(dst) }.ok_or(TranslationError {
        offset,
        reason: "ADD destination must be a supported GPR",
    })?;
    let rn = rd;
    let rm = if is_64 { gpr64(rhs) } else { gpr32(rhs) }.ok_or(TranslationError {
        offset,
        reason: "ADD source must be a supported GPR",
    })?;
    // ADDS updates NZCV with the same carry/overflow meanings needed by
    // x86 ADD's CF/OF/ZF/SF for the supported Jcc conditions.
    let base = if is_64 { 0xAB000000u32 } else { 0x2B000000u32 };
    emit_word(out, base | (rm << 16) | (rn << 5) | rd);
    Ok(())
}

/// Emit ADD/SUBS with a small immediate. The supported x86 forms are
/// deliberately restricted to values representable by AArch64's imm12 field;
/// signed x86 immediates are normalized to ADD or SUB without changing flags.
fn emit_add_sub_immediate(
    out: &mut Vec<u8>,
    dst: Register,
    is_64: bool,
    add: bool,
    magnitude: u32,
    offset: usize,
) -> Result<(), TranslationError> {
    if magnitude > 0xFFF {
        return Err(TranslationError {
            offset,
            reason: "arithmetic immediate exceeds the supported AArch64 imm12 range",
        });
    }
    let rd = if is_64 { gpr64(dst) } else { gpr32(dst) }.ok_or(TranslationError {
        offset,
        reason: "arithmetic immediate destination must be a supported GPR",
    })?;
    let base = match (add, is_64) {
        (true, true) => 0xB1000000u32,  // ADDS Xd, Xd, #imm
        (true, false) => 0x31000000u32, // ADDS Wd, Wd, #imm
        (false, true) => 0xF1000000u32, // SUBS Xd, Xd, #imm
        (false, false) => 0x71000000u32, // SUBS Wd, Wd, #imm
    };
    emit_word(out, base | (magnitude << 10) | (rd << 5) | rd);
    Ok(())
}

/// Preserve x86 arithmetic flags for negative immediates. Rewriting
/// ADD r, -N as SUB r, N produces the same value but not the same carry flag.
/// X16/W16 is reserved as a translator scratch register (never an x64 GPR).
fn emit_add_sub_negative_immediate(
    out: &mut Vec<u8>,
    dst: Register,
    is_64: bool,
    add: bool,
    raw: i64,
    offset: usize,
) -> Result<(), TranslationError> {
    let rd = if is_64 { gpr64(dst) } else { gpr32(dst) }.ok_or(TranslationError {
        offset,
        reason: "arithmetic immediate destination must be a supported GPR",
    })?;
    if is_64 {
        emit_mov_imm64(out, 16, raw as u64);
    } else {
        emit_mov_imm32(out, 16, raw as u32);
    }
    let base = match (add, is_64) {
        (true, true) => 0xAB000000u32,  // ADDS Xd, Xd, X16
        (true, false) => 0x2B000000u32, // ADDS Wd, Wd, W16
        (false, true) => 0xEB000000u32, // SUBS Xd, Xd, X16
        (false, false) => 0x6B000000u32, // SUBS Wd, Wd, W16
    };
    emit_word(out, base | (16 << 16) | (rd << 5) | rd);
    Ok(())
}

fn emit_cmp_registers(
    out: &mut Vec<u8>,
    lhs: Register,
    rhs: Register,
    is_64: bool,
    offset: usize,
) -> Result<(), TranslationError> {
    let rn = if is_64 { gpr64(lhs) } else { gpr32(lhs) }.ok_or(TranslationError {
        offset,
        reason: "CMP left operand must be a supported GPR",
    })?;
    let rm = if is_64 { gpr64(rhs) } else { gpr32(rhs) }.ok_or(TranslationError {
        offset,
        reason: "CMP right operand must be a supported GPR",
    })?;
    let base = if is_64 { 0xEB00001Fu32 } else { 0x6B00001Fu32 };
    emit_word(out, base | (rm << 16) | (rn << 5));
    Ok(())
}

fn emit_logical_registers(
    out: &mut Vec<u8>,
    dst: Register,
    rhs: Register,
    is_64: bool,
    mnemonic: Mnemonic,
    offset: usize,
) -> Result<(), TranslationError> {
    let rd = if is_64 { gpr64(dst) } else { gpr32(dst) }.ok_or(TranslationError {
        offset,
        reason: "logical destination must be a supported GPR",
    })?;
    let rn = rd;
    let rm = if is_64 { gpr64(rhs) } else { gpr32(rhs) }.ok_or(TranslationError {
        offset,
        reason: "logical source must be a supported GPR",
    })?;
    let base = match (mnemonic, is_64) {
        (Mnemonic::And, true) => 0xEA000000u32,  // ANDS Xd, Xn, Xm
        (Mnemonic::And, false) => 0x6A000000u32, // ANDS Wd, Wn, Wm
        (Mnemonic::Or, true) => 0xAA000000u32,   // ORR Xd, Xn, Xm
        (Mnemonic::Or, false) => 0x2A000000u32,  // ORR Wd, Wn, Wm
        (Mnemonic::Xor, true) => 0xCA000000u32,  // EOR Xd, Xn, Xm
        (Mnemonic::Xor, false) => 0x4A000000u32, // EOR Wd, Wn, Wm
        _ => {
            return Err(TranslationError {
                offset,
                reason: "unsupported logical operation",
            })
        }
    };
    emit_word(out, base | (rm << 16) | (rn << 5) | rd);

    // x86 logical instructions clear CF/OF and set ZF/SF from the result.
    // ANDS does this directly for AND. ORR/EOR do not set flags on AArch64,
    // so follow them with TST (ANDS XZR/WZR, result, result).
    if mnemonic != Mnemonic::And {
        let tst_base = if is_64 { 0xEA00001Fu32 } else { 0x6A00001Fu32 };
        emit_word(out, tst_base | (rd << 16) | (rd << 5));
    }
    Ok(())
}

/// Translate a bounded, self-contained function containing the existing
/// instruction subset and direct branches whose destinations are instruction
/// boundaries inside the same function. The final instruction must terminate
/// control flow (RET or an unconditional internal JMP); accepting fall-through
/// would let execution run beyond the generated buffer. This is still a code
/// translation primitive, not an executable x64 ABI or guest dispatcher.
pub fn translate_x64_function_subset(
    bytes: &[u8],
    ip: u64,
) -> Result<Translation, TranslationError> {
    if bytes.is_empty() {
        return Err(TranslationError {
            offset: 0,
            reason: "bounded function is empty",
        });
    }
    let mut decoder = Decoder::with_ip(64, bytes, ip, DecoderOptions::NONE);
    let mut out = Vec::new();
    let mut source_to_dest = BTreeMap::<u64, usize>::new();
    let mut pending_branches = Vec::<(u64, usize, usize, Option<u32>)>::new();
    let mut count = 0usize;
    let mut final_instruction_terminates = false;

    while decoder.can_decode() {
        let ins = decoder.decode();
        let source_offset = (ins.ip() - ip) as usize;
        if ins.is_invalid() {
            return Err(TranslationError {
                offset: source_offset,
                reason: "invalid x86-64 instruction",
            });
        }
        source_to_dest.insert(ins.ip(), out.len());
        final_instruction_terminates = ins.mnemonic() == Mnemonic::Ret
            || ins.mnemonic() == Mnemonic::Jmp
                && ins.flow_control() == FlowControl::UnconditionalBranch;

        let is_direct_branch = matches!(
            ins.op0_kind(),
            OpKind::NearBranch16 | OpKind::NearBranch32 | OpKind::NearBranch64
        ) && ins.op_count() == 1;
        if is_direct_branch
            && ins.flow_control() == FlowControl::UnconditionalBranch
            && ins.mnemonic() == Mnemonic::Jmp
        {
            let branch_offset = out.len();
            emit_word(&mut out, 0x14000000); // B; immediate fixed up below.
            pending_branches.push((ins.near_branch_target(), branch_offset, source_offset, None));
        } else if is_direct_branch && ins.flow_control() == FlowControl::ConditionalBranch {
            let condition = arm64_condition(ins.mnemonic()).ok_or(TranslationError {
                offset: source_offset,
                reason: "conditional branch is not in the supported CMP/Jcc subset",
            })?;
            let branch_offset = out.len();
            emit_word(&mut out, 0x54000000 | condition); // B.cond
            pending_branches.push((
                ins.near_branch_target(),
                branch_offset,
                source_offset,
                Some(condition),
            ));
        } else if ins.mnemonic() == Mnemonic::Push
            && ins.op_count() == 1
            && matches!(
                ins.op0_kind(),
                OpKind::Immediate8to64 | OpKind::Immediate32to64
            )
        {
            // PUSH imm8/imm32 sign-extends the encoded immediate to 64 bits.
            // X16 is reserved as a translator scratch register.
            let value = match ins.op0_kind() {
                OpKind::Immediate8to64 => ins.immediate8() as i8 as i64 as u64,
                OpKind::Immediate32to64 => ins.immediate32() as i32 as i64 as u64,
                _ => unreachable!(),
            };
            emit_mov_imm64(&mut out, 16, value);
            emit_word(&mut out, 0xD1002084); // SUB X4, X4, #8
            emit_word(&mut out, 0xF9000090); // STR X16, [X4]
        } else if ins.mnemonic() == Mnemonic::Push
            && ins.op_count() == 1
            && ins.op0_kind() == OpKind::Register
        {
            // x86 PUSH RSP stores the pre-decrement value. Snapshot it
            // before changing the guest stack pointer.
            let source = gpr64(ins.op0_register()).ok_or(TranslationError {
                offset: source_offset,
                reason: "PUSH currently supports only 64-bit GPR sources",
            })?;
            if source == 4 {
                emit_word(&mut out, 0xAA0403F0); // MOV X16, X4
            }
            emit_word(&mut out, 0xD1002084); // SUB X4, X4, #8
            emit_word(
                &mut out,
                0xF9000000 | (4 << 5) | if source == 4 { 16 } else { source },
            ); // STR Xt, [X4]
        } else if ins.mnemonic() == Mnemonic::Pop
            && ins.op_count() == 1
            && ins.op0_kind() == OpKind::Register
        {
            // POP RSP replaces RSP with the popped value; it is not incremented.
            let destination = gpr64(ins.op0_register()).ok_or(TranslationError {
                offset: source_offset,
                reason: "POP currently supports only 64-bit GPR destinations",
            })?;
            emit_word(&mut out, 0xF9400000 | (4 << 5) | destination); // LDR Xd, [X4]
            if destination != 4 {
                emit_word(&mut out, 0x91002084); // ADD X4, X4, #8
            }
        } else if ins.mnemonic() == Mnemonic::Leave && ins.op_count() == 0 {
            // LEAVE is MOV RSP,RBP followed by POP RBP.
            emit_word(&mut out, 0xAA0503E4); // MOV X4, X5
            emit_word(&mut out, 0xF9400085); // LDR X5, [X4]
            emit_word(&mut out, 0x91002084); // ADD X4, X4, #8
        } else if ins.mnemonic() == Mnemonic::Ret
            && ins.op_count() == 1
            && ins.op0_kind() == OpKind::Immediate16
        {
            // RET imm16: pop the return target, discard stack bytes, branch via X16.
            let discard = 8u32 + ins.immediate16() as u32;
            emit_word(&mut out, 0xF9400090); // LDR X16, [X4]
            let high = discard >> 12;
            let low = discard & 0xFFF;
            if high != 0 {
                emit_word(&mut out, 0x91400000 | (high << 10) | (4 << 5) | 4);
            }
            if low != 0 {
                emit_word(&mut out, 0x91000000 | (low << 10) | (4 << 5) | 4);
            }
            emit_word(&mut out, 0xD61F0200); // BR X16
        } else if ins.mnemonic() == Mnemonic::Cdqe && ins.op_count() == 0 {
            // CDQE sign-extends EAX into RAX. In this bounded register map,
            // RAX/EAX both map to AArch64 register 0.
            let rd = gpr64(Register::RAX).ok_or(TranslationError {
                offset: source_offset,
                reason: "CDQE destination register mapping is unavailable",
            })?;
            let rn = gpr32(Register::EAX).ok_or(TranslationError {
                offset: source_offset,
                reason: "CDQE source register mapping is unavailable",
            })?;
            emit_word(&mut out, 0x93407C00 | (rn << 5) | rd); // SXTW X0, W0
        } else if matches!(ins.mnemonic(), Mnemonic::And | Mnemonic::Or | Mnemonic::Xor)
            && ins.op_count() == 2
            && ins.op0_kind() == OpKind::Register
            && ins.op1_kind() == OpKind::Register
        {
            let dst = ins.op0_register();
            let rhs = ins.op1_register();
            if gpr64(dst).is_some() && gpr64(rhs).is_some() {
                emit_logical_registers(&mut out, dst, rhs, true, ins.mnemonic(), source_offset)?;
            } else if gpr32(dst).is_some() && gpr32(rhs).is_some() {
                emit_logical_registers(&mut out, dst, rhs, false, ins.mnemonic(), source_offset)?;
            } else {
                return Err(TranslationError {
                    offset: source_offset,
                    reason: "logical register width is unsupported",
                });
            }
        } else if ins.mnemonic() == Mnemonic::Movsxd
            && ins.op_count() == 2
            && ins.op0_kind() == OpKind::Register
            && matches!(ins.op1_kind(), OpKind::Register | OpKind::Memory)
        {
            // MOVSXD r64, r/m32. Register sources use SXTW; the bounded
            // base-plus-positive-displacement memory form uses LDRSW.
            let rd = gpr64(ins.op0_register()).ok_or(TranslationError {
                offset: source_offset,
                reason: "MOVSXD destination must be a 64-bit GPR",
            })?;
            match ins.op1_kind() {
                OpKind::Register => {
                    let rn = gpr32(ins.op1_register()).ok_or(TranslationError {
                        offset: source_offset,
                        reason: "MOVSXD source must be a 32-bit GPR",
                    })?;
                    emit_word(&mut out, 0x93407C00 | (rn << 5) | rd);
                }
                OpKind::Memory
                    if ins.memory_size() == MemorySize::Int32
                        && ins.memory_index() == Register::None
                        && ins.memory_displacement64() <= 16380
                        && ins.memory_displacement64() % 4 == 0 =>
                {
                    let rn = gpr64(ins.memory_base()).ok_or(TranslationError {
                        offset: source_offset,
                        reason: "MOVSXD memory base must be a 64-bit GPR without index",
                    })?;
                    let scaled_offset = (ins.memory_displacement64() as u32 / 4) << 10;
                    emit_word(&mut out, 0xB9800000 | scaled_offset | (rn << 5) | rd);
                }
                _ => {
                    return Err(TranslationError {
                        offset: source_offset,
                        reason: "unsupported MOVSXD source addressing form",
                    });
                }
            }
        } else if ins.mnemonic() == Mnemonic::Not
            && ins.op_count() == 1
            && ins.op0_kind() == OpKind::Register
        {
            // NOT changes every destination bit but leaves all x86 flags unchanged.
            // AArch64 ORN with XZR/WZR as the first source is the exact bitwise
            // complement operation and does not modify NZCV.
            let dst = ins.op0_register();
            if let Some(rd) = gpr64(dst) {
                emit_word(&mut out, 0xAA2003E0 | (rd << 16) | rd); // ORN Xd, XZR, Xd
            } else if let Some(rd) = gpr32(dst) {
                emit_word(&mut out, 0x2A2003E0 | (rd << 16) | rd); // ORN Wd, WZR, Wd
            } else {
                return Err(TranslationError {
                    offset: source_offset,
                    reason: "NOT register width is unsupported",
                });
            }
        } else if ins.mnemonic() == Mnemonic::Test
            && ins.op_count() == 2
            && ins.op0_kind() == OpKind::Register
            && matches!(
                ins.op1_kind(),
                OpKind::Immediate8to32
                    | OpKind::Immediate8to64
                    | OpKind::Immediate32
                    | OpKind::Immediate32to64
            )
        {
            // TEST updates ZF/SF and clears CF/OF without changing its operand.
            // Materialize the correctly extended immediate in X16/W16, then
            // use ANDS to the zero register to reproduce those defined flags.
            let lhs = ins.op0_register();
            let is_64 = gpr64(lhs).is_some();
            let is_32 = gpr32(lhs).is_some();
            if !is_64 && !is_32 {
                return Err(TranslationError {
                    offset: source_offset,
                    reason: "TEST immediate destination width is unsupported",
                });
            }
            let immediate = match ins.op1_kind() {
                OpKind::Immediate8to32 => ins.immediate8() as i8 as i32 as u32 as u64,
                OpKind::Immediate8to64 => ins.immediate8() as i8 as i64 as u64,
                OpKind::Immediate32 => ins.immediate32() as u64,
                OpKind::Immediate32to64 => ins.immediate32() as i32 as i64 as u64,
                _ => unreachable!(),
            };
            let rn = if is_64 { gpr64(lhs) } else { gpr32(lhs) }
                .ok_or(TranslationError {
                    offset: source_offset,
                    reason: "TEST immediate source register is unsupported",
                })?;
            if is_64 {
                emit_mov_imm64(&mut out, 16, immediate);
                emit_word(&mut out, 0xEA10001F | (rn << 5)); // ANDS XZR, Xn, X16
            } else {
                emit_mov_imm32(&mut out, 16, immediate as u32);
                emit_word(&mut out, 0x6A10001F | (rn << 5)); // ANDS WZR, Wn, W16
            }
        } else if ins.mnemonic() == Mnemonic::Test
            && ins.op_count() == 2
            && ins.op0_kind() == OpKind::Register
            && ins.op1_kind() == OpKind::Register
        {
            // TEST computes a bitwise AND only for flags: x86 clears CF/OF
            // and sets ZF/SF. AArch64 ANDS to the zero register has matching
            // N/Z behavior and clears C/V.
            let lhs = ins.op0_register();
            let rhs = ins.op1_register();
            if let (Some(rn), Some(rm)) = (gpr64(lhs), gpr64(rhs)) {
                emit_word(&mut out, 0xEA00001F | (rm << 16) | (rn << 5));
            } else if let (Some(rn), Some(rm)) = (gpr32(lhs), gpr32(rhs)) {
                emit_word(&mut out, 0x6A00001F | (rm << 16) | (rn << 5));
            } else {
                return Err(TranslationError {
                    offset: source_offset,
                    reason: "TEST register width is unsupported",
                });
            }
        } else if matches!(ins.mnemonic(), Mnemonic::Add | Mnemonic::Sub)
            && ins.op_count() == 2
            && ins.op0_kind() == OpKind::Register
            && matches!(
                ins.op1_kind(),
                OpKind::Immediate8
                    | OpKind::Immediate32
                    | OpKind::Immediate8to32
                    | OpKind::Immediate8to64
                    | OpKind::Immediate32to64
            )
        {
            let dst = ins.op0_register();
            let is_64 = gpr64(dst).is_some();
            let is_32 = gpr32(dst).is_some();
            if !is_64 && !is_32 {
                return Err(TranslationError {
                    offset: source_offset,
                    reason: "arithmetic immediate destination width is unsupported",
                });
            }
            let raw = match ins.op1_kind() {
                OpKind::Immediate8to64 => ins.immediate8() as i8 as i64,
                OpKind::Immediate32to64 => ins.immediate32() as i32 as i64,
                OpKind::Immediate8to32 => ins.immediate8() as i8 as i64,
                OpKind::Immediate8 => ins.immediate8() as i64,
                OpKind::Immediate32 => {
                    let value = ins.immediate32();
                    if value > 0xFFF {
                        return Err(TranslationError {
                            offset: source_offset,
                            reason: "32-bit arithmetic immediate exceeds the supported imm12 range",
                        });
                    }
                    value as i64
                }
                _ => unreachable!(),
            };
            let add = ins.mnemonic() == Mnemonic::Add;
            if raw < 0 {
                // Keep the original ADD/SUB operation: changing a negative
                // immediate into the opposite operation changes x86 CF/OF.
                emit_add_sub_negative_immediate(
                    &mut out,
                    dst,
                    is_64,
                    add,
                    raw,
                    source_offset,
                )?;
            } else {
                let magnitude = u32::try_from(raw).map_err(|_| TranslationError {
                    offset: source_offset,
                    reason: "arithmetic immediate magnitude is unsupported",
                })?;
                emit_add_sub_immediate(
                    &mut out,
                    dst,
                    is_64,
                    add,
                    magnitude,
                    source_offset,
                )?;
            }
        } else if ins.mnemonic() == Mnemonic::Add
            && ins.op_count() == 2
            && ins.op0_kind() == OpKind::Register
            && ins.op1_kind() == OpKind::Register
        {
            let dst = ins.op0_register();
            let rhs = ins.op1_register();
            if gpr64(dst).is_some() && gpr64(rhs).is_some() {
                emit_add_registers(&mut out, dst, rhs, true, source_offset)?;
            } else if gpr32(dst).is_some() && gpr32(rhs).is_some() {
                emit_add_registers(&mut out, dst, rhs, false, source_offset)?;
            } else {
                return Err(TranslationError {
                    offset: source_offset,
                    reason: "ADD register width is unsupported",
                });
            }
        } else if ins.mnemonic() == Mnemonic::Sub
            && ins.op_count() == 2
            && ins.op0_kind() == OpKind::Register
            && ins.op1_kind() == OpKind::Register
        {
            let dst = ins.op0_register();
            let rhs = ins.op1_register();
            if gpr64(dst).is_some() && gpr64(rhs).is_some() {
                emit_sub_registers(&mut out, dst, rhs, true, source_offset)?;
            } else if gpr32(dst).is_some() && gpr32(rhs).is_some() {
                emit_sub_registers(&mut out, dst, rhs, false, source_offset)?;
            } else {
                return Err(TranslationError {
                    offset: source_offset,
                    reason: "SUB register width is unsupported",
                });
            }
        } else if ins.mnemonic() == Mnemonic::Cmp
            && ins.op_count() == 2
            && ins.op0_kind() == OpKind::Register
            && matches!(
                ins.op1_kind(),
                OpKind::Immediate8
                    | OpKind::Immediate8to32
                    | OpKind::Immediate8to64
                    | OpKind::Immediate32
                    | OpKind::Immediate32to64
            )
        {
            // x86 CMP r/m, imm8 sign-extends imm8 to the operand width;
            // CMP r64, imm32 likewise sign-extends imm32. Materialize that
            // exact value in reserved X16/W16, then use SUBS-to-ZR so NZCV
            // represents the comparison without changing the guest operand.
            let lhs = ins.op0_register();
            let is_64 = gpr64(lhs).is_some();
            let is_32 = gpr32(lhs).is_some();
            if !is_64 && !is_32 {
                return Err(TranslationError {
                    offset: source_offset,
                    reason: "CMP immediate destination width is unsupported",
                });
            }
            let immediate = match ins.op1_kind() {
                OpKind::Immediate8 => ins.immediate8() as u64,
                OpKind::Immediate8to32 => ins.immediate8() as i8 as i32 as u32 as u64,
                OpKind::Immediate8to64 => ins.immediate8() as i8 as i64 as u64,
                OpKind::Immediate32 => ins.immediate32() as u64,
                OpKind::Immediate32to64 => ins.immediate32() as i32 as i64 as u64,
                _ => unreachable!(),
            };
            let rn = if is_64 { gpr64(lhs) } else { gpr32(lhs) }
                .ok_or(TranslationError {
                    offset: source_offset,
                    reason: "CMP immediate source register is unsupported",
                })?;
            if is_64 {
                emit_mov_imm64(&mut out, 16, immediate);
                emit_word(&mut out, 0xEB10001F | (rn << 5)); // SUBS XZR, Xn, X16
            } else {
                emit_mov_imm32(&mut out, 16, immediate as u32);
                emit_word(&mut out, 0x6B10001F | (rn << 5)); // SUBS WZR, Wn, W16
            }
        } else if ins.mnemonic() == Mnemonic::Cmp
            && ins.op_count() == 2
            && ins.op0_kind() == OpKind::Register
            && ins.op1_kind() == OpKind::Register
        {
            let lhs = ins.op0_register();
            let rhs = ins.op1_register();
            if gpr64(lhs).is_some() && gpr64(rhs).is_some() {
                emit_cmp_registers(&mut out, lhs, rhs, true, source_offset)?;
            } else if gpr32(lhs).is_some() && gpr32(rhs).is_some() {
                emit_cmp_registers(&mut out, lhs, rhs, false, source_offset)?;
            } else {
                return Err(TranslationError {
                    offset: source_offset,
                    reason: "CMP register width is unsupported",
                });
            }
        } else {
            let end_offset = (ins.next_ip() - ip) as usize;
            let translated = translate_x64_subset(&bytes[source_offset..end_offset], ins.ip())
                .map_err(|mut error| {
                    error.offset += source_offset;
                    error
                })?;
            out.extend_from_slice(&translated.code);
        }
        count += 1;
    }

    if !final_instruction_terminates {
        return Err(TranslationError {
            offset: bytes.len(),
            reason: "bounded function falls through past the supplied byte range",
        });
    }

    for (target_ip, branch_offset, source_offset, condition) in pending_branches {
        let target_offset = source_to_dest
            .get(&target_ip)
            .copied()
            .ok_or(TranslationError {
                offset: source_offset,
                reason:
                    "direct branch target is outside the function or not an instruction boundary",
            })?;
        let delta_bytes = target_offset as i64 - branch_offset as i64;
        if delta_bytes % 4 != 0 {
            return Err(TranslationError {
                offset: source_offset,
                reason: "AArch64 branch target is not word-aligned",
            });
        }
        let delta_words = delta_bytes / 4;
        let word = if let Some(condition) = condition {
            if !(-(1 << 18)..(1 << 18)).contains(&delta_words) {
                return Err(TranslationError {
                    offset: source_offset,
                    reason: "AArch64 conditional branch is outside the imm19 range",
                });
            }
            0x54000000 | (((delta_words as i32 as u32) & 0x7FFFF) << 5) | condition
        } else {
            if !(-(1 << 25)..(1 << 25)).contains(&delta_words) {
                return Err(TranslationError {
                    offset: source_offset,
                    reason: "AArch64 direct branch is outside the imm26 range",
                });
            }
            0x14000000 | ((delta_words as i32 as u32) & 0x03FF_FFFF)
        };
        out[branch_offset..branch_offset + 4].copy_from_slice(&word.to_le_bytes());
    }

    Ok(Translation {
        code: out,
        instruction_count: count,
    })
}


/// Translate one RIP-relative LEA or MOV using an explicitly supplied mapped
/// target address. X16 is reserved as a temporary address register for memory
/// operations. The caller must obtain mapped_target from the PE image mapper;
/// this helper never assumes the x64 preferred VA equals the Android address.
pub fn translate_rip_relative_one(
    bytes: &[u8],
    source_ip: u64,
    mapped_target: u64,
) -> Result<Translation, TranslationError> {
    let mut decoder = Decoder::with_ip(64, bytes, source_ip, DecoderOptions::NONE);
    if !decoder.can_decode() {
        return Err(TranslationError { offset: 0, reason: "empty RIP-relative instruction" });
    }
    let ins = decoder.decode();
    if ins.is_invalid() || ins.len() != bytes.len() || decoder.can_decode()
        || ins.op_count() != 2 || !ins.is_ip_rel_memory_operand()
        || ins.memory_base() != Register::RIP || ins.memory_index() != Register::None
    {
        return Err(TranslationError { offset: 0, reason: "expected exactly one supported RIP-relative instruction without index" });
    }

    let mut out = Vec::new();
    if ins.mnemonic() == Mnemonic::Lea {
        if let Some(rd) = gpr64(ins.op0_register()) {
            emit_mov_imm64(&mut out, rd, mapped_target);
        } else if let Some(rd) = gpr32(ins.op0_register()) {
            let value = u32::try_from(mapped_target).map_err(|_| TranslationError {
                offset: 0, reason: "32-bit LEA mapped target exceeds 32-bit address space",
            })?;
            emit_mov_imm32(&mut out, rd, value);
        } else {
            return Err(TranslationError { offset: 0, reason: "RIP-relative LEA destination must be a GPR" });
        }
    } else if ins.mnemonic() == Mnemonic::Mov && ins.op0_kind() == OpKind::Register {
        let (rt, opcode) = if ins.memory_size() == MemorySize::UInt64 {
            (gpr64(ins.op0_register()).ok_or(TranslationError { offset: 0, reason: "RIP-relative 64-bit load destination must be a GPR" })?, 0xF9400000u32)
        } else if ins.memory_size() == MemorySize::UInt32 {
            (gpr32(ins.op0_register()).ok_or(TranslationError { offset: 0, reason: "RIP-relative 32-bit load destination must be a GPR" })?, 0xB9400000u32)
        } else {
            return Err(TranslationError { offset: 0, reason: "RIP-relative load width is unsupported" });
        };
        emit_mov_imm64(&mut out, 16, mapped_target);
        emit_word(&mut out, opcode | (16 << 5) | rt);
    } else if ins.mnemonic() == Mnemonic::Mov && ins.op0_kind() == OpKind::Memory
        && ins.op1_kind() == OpKind::Register
    {
        let (rt, opcode) = if ins.memory_size() == MemorySize::UInt64 {
            (gpr64(ins.op1_register()).ok_or(TranslationError { offset: 0, reason: "RIP-relative 64-bit store source must be a GPR" })?, 0xF9000000u32)
        } else if ins.memory_size() == MemorySize::UInt32 {
            (gpr32(ins.op1_register()).ok_or(TranslationError { offset: 0, reason: "RIP-relative 32-bit store source must be a GPR" })?, 0xB9000000u32)
        } else {
            return Err(TranslationError { offset: 0, reason: "RIP-relative store width is unsupported" });
        };
        emit_mov_imm64(&mut out, 16, mapped_target);
        emit_word(&mut out, opcode | (16 << 5) | rt);
    } else {
        return Err(TranslationError { offset: 0, reason: "RIP-relative opcode is outside LEA/MOV subset" });
    }
    Ok(Translation { code: out, instruction_count: 1 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_leave_and_bounded_ret_immediate() {
        let translated = translate_x64_function_subset(
            &[0xC9, 0xC2, 0x10, 0x00], 0x19200,
        ).unwrap();
        let words: Vec<u32> = translated.code.chunks_exact(4)
            .map(|chunk| u32::from_le_bytes(chunk.try_into().unwrap()))
            .collect();
        assert_eq!(words, [
            0xAA0503E4, 0xF9400085, 0x91002084,
            0xF9400090, 0x91006084, 0xD61F0200,
        ]);
        assert_eq!(translated.instruction_count, 2);
    }

    #[test]
    fn translates_maximum_ret_immediate_with_two_stack_adjustments() {
        // ret 0xFFFF => discard 0x10007 bytes after popping the return address.
        let translated = translate_x64_function_subset(
            &[0xC2, 0xFF, 0xFF], 0x19300,
        ).unwrap();
        let words: Vec<u32> = translated.code.chunks_exact(4)
            .map(|chunk| u32::from_le_bytes(chunk.try_into().unwrap()))
            .collect();
        assert_eq!(words, [
            0xF9400090, // LDR X16, [X4]
            0x91404084, // ADD X4, X4, #16, LSL #12
            0x91001C84, // ADD X4, X4, #7
            0xD61F0200, // BR X16
        ]);
    }

    #[test]
    fn translates_register_push_pop_and_rsp_special_cases() {
        // push rax; push rsp; pop r9; pop rsp; ret
        let translated = translate_x64_function_subset(
            &[0x50, 0x54, 0x41, 0x5B, 0x5C, 0xC3],
            0x19000,
        ).unwrap();
        let words: Vec<u32> = translated.code.chunks_exact(4)
            .map(|chunk| u32::from_le_bytes(chunk.try_into().unwrap()))
            .collect();
        assert_eq!(words, [
            0xD1002084, 0xF9000080,
            0xAA0403F0, 0xD1002084, 0xF9000090,
            0xF9400089, 0x91002084, 0xF9400084, 0xD65F03C0,
        ]);
        assert_eq!(translated.instruction_count, 5);
    }

    #[test]
    fn translates_sign_extended_immediate_push_forms() {
        // push -1 (imm8); push 0x12345678 (imm32); ret
        let short = translate_x64_function_subset(
            &[0x6A, 0xFF, 0xC3], 0x19400,
        ).unwrap();
        let short_words: Vec<u32> = short.code.chunks_exact(4)
            .map(|chunk| u32::from_le_bytes(chunk.try_into().unwrap()))
            .collect();
        assert_eq!(short_words, [
            0xD29FFFEF, // MOVZ X16, #0xFFFF
            0xF2BFFFEF, // MOVK X16, #0xFFFF, LSL #16
            0xF2DFFFEF, // MOVK X16, #0xFFFF, LSL #32
            0xF2FFFFEF, // MOVK X16, #0xFFFF, LSL #48
            0xD1002084, // SUB X4, X4, #8
            0xF9000090, // STR X16, [X4]
            0xD65F03C0,
        ]);

        // Positive imm8 is zero-extended from its signed 8-bit value.
        let positive_short = translate_x64_function_subset(
            &[0x6A, 0x01, 0xC3], 0x19480,
        ).unwrap();
        let positive_short_words: Vec<u32> = positive_short.code.chunks_exact(4)
            .map(|chunk| u32::from_le_bytes(chunk.try_into().unwrap()))
            .collect();
        assert_eq!(positive_short_words, [
            0xD2800030, // MOVZ X16, #1
            0xD1002084, // SUB X4, X4, #8
            0xF9000090, // STR X16, [X4]
            0xD65F03C0,
        ]);

        // Negative imm32 must sign-extend through all 64 bits as well.
        let negative_full = translate_x64_function_subset(
            &[0x68, 0xFF, 0xFF, 0xFF, 0xFF, 0xC3], 0x194C0,
        ).unwrap();
        let negative_full_words: Vec<u32> = negative_full.code.chunks_exact(4)
            .map(|chunk| u32::from_le_bytes(chunk.try_into().unwrap()))
            .collect();
        assert_eq!(negative_full_words, [
            0xD29FFFEF, 0xF2BFFFEF, 0xF2DFFFEF, 0xF2FFFFEF,
            0xD1002084, 0xF9000090, 0xD65F03C0,
        ]);

        let full = translate_x64_function_subset(
            &[0x68, 0x78, 0x56, 0x34, 0x12, 0xC3], 0x19500,
        ).unwrap();
        let words: Vec<u32> = full.code.chunks_exact(4)
            .map(|chunk| u32::from_le_bytes(chunk.try_into().unwrap()))
            .collect();
        assert_eq!(words, [
            0xD28ACF10, // MOVZ X16, #0x5678
            0xF2A24690, // MOVK X16, #0x1234, LSL #16
            0xD1002084, 0xF9000090, 0xD65F03C0,
        ]);
    }

    #[test]
    fn rejects_non_register_and_non_64_bit_push_pop_forms() {
        // Memory PUSH/POP and operand-size-override PUSH remain unsupported.
        for bytes in [
            &[0xFF, 0x30, 0xC3][..],
            &[0x8F, 0x00, 0xC3][..],
            &[0x66, 0x50, 0xC3][..],
        ] {
            assert!(translate_x64_function_subset(bytes, 0x19100).is_err());
        }

        // PUSH imm8 is now supported and must not remain in the rejection set.
        assert!(translate_x64_function_subset(&[0x6A, 0x01, 0xC3], 0x19110).is_ok());
    }

    #[test]
    fn translates_cdqe_and_rejects_other_implicit_sign_extensions() {
        // cdqe; ret -> sxtw x0, w0; ret
        let translated = translate_x64_function_subset(&[0x48, 0x98, 0xC3], 0xA000).unwrap();
        let words: Vec<u32> = translated.code.chunks_exact(4)
            .map(|chunk| u32::from_le_bytes(chunk.try_into().unwrap()))
            .collect();
        assert_eq!(words, [0x93407C00, 0xD65F03C0]);
        assert_eq!(translated.instruction_count, 2);

        // CWDE (operand-size default) and CDQ are not silently treated as CDQE.
        assert!(translate_x64_function_subset(&[0x98, 0xC3], 0xA100).is_err());
        assert!(translate_x64_function_subset(&[0x99, 0xC3], 0xA200).is_err());
    }

    #[test]
    fn translates_register_not_without_changing_flags() {
        // not rax; not r9d; ret. ORN with the zero register computes bitwise NOT.
        let translated = translate_x64_function_subset(
            &[0x48, 0xF7, 0xD0, 0x41, 0xF7, 0xD1, 0xC3],
            0x1A000,
        ).unwrap();
        let words: Vec<u32> = translated.code.chunks_exact(4)
            .map(|chunk| u32::from_le_bytes(chunk.try_into().unwrap()))
            .collect();
        assert_eq!(words, [
            0xAA2003E0, // ORN X0, XZR, X0
            0x2A2903E9,
            0xD65F03C0,
        ]);
        assert_eq!(translated.instruction_count, 3);

        // Memory NOT is deliberately excluded until memory write semantics
        // and guest page protections are wired into this translator path.
        assert!(translate_x64_function_subset(
            &[0x48, 0xF7, 0x10, 0xC3],
            0x1A100,
        ).is_err());
    }

    #[test]
    fn translates_test_registers_and_zero_branch_condition() {
        // test rax, rbx; je +0; ret
        let translated = translate_x64_function_subset(
            &[0x48, 0x85, 0xD8, 0x74, 0x00, 0xC3],
            0x2000,
        ).unwrap();
        let words: Vec<u32> = translated.code.chunks_exact(4)
            .map(|chunk| u32::from_le_bytes(chunk.try_into().unwrap()))
            .collect();
        assert_eq!(words, [0xEA03001F, 0x54000020, 0xD65F03C0]);
        assert_eq!(translated.instruction_count, 3);
    }

    #[test]
    fn rejects_empty_or_fallthrough_bounded_functions() {
        assert_eq!(
            translate_x64_function_subset(&[], 0x1000),
            Err(TranslationError { offset: 0, reason: "bounded function is empty" })
        );
        assert_eq!(
            translate_x64_function_subset(&[0x90], 0x1000),
            Err(TranslationError {
                offset: 1,
                reason: "bounded function falls through past the supplied byte range"
            })
        );
        // A conditional branch at the end still has a fall-through path.
        assert!(translate_x64_function_subset(&[0x74, 0x00], 0x1000).is_err());
    }

    #[test]
    fn accepts_internal_terminal_loop_without_fallthrough() {
        // jmp to itself: a complete bounded control-flow region with no exit.
        let result = translate_x64_function_subset(&[0xEB, 0xFE], 0x1000).unwrap();
        assert_eq!(
            u32::from_le_bytes(result.code[..4].try_into().unwrap()),
            0x14000000
        );
    }

    #[test]
    fn translates_internal_forward_and_backward_unconditional_jumps() {
        // jmp +2; nop; nop; ret -> B +3 words; two NOPs; RET.
        let forward =
            translate_x64_function_subset(&[0xEB, 0x02, 0x90, 0x90, 0xC3], 0x1000).unwrap();
        let first = u32::from_le_bytes(forward.code[..4].try_into().unwrap());
        assert_eq!(first, 0x14000003);

        // nop; jmp -3; ret -> NOP; B -1 word; RET.
        let backward = translate_x64_function_subset(&[0x90, 0xEB, 0xFD, 0xC3], 0x2000).unwrap();
        let words: Vec<u32> = backward
            .code
            .chunks_exact(4)
            .map(|chunk| u32::from_le_bytes(chunk.try_into().unwrap()))
            .collect();
        assert_eq!(words, [0xD503201F, 0x17FFFFFF, 0xD65F03C0]);
    }

    #[test]
    fn rejects_external_or_non_boundary_jump_targets() {
        // Jump outside the supplied function.
        assert!(translate_x64_function_subset(&[0xEB, 0x7F, 0xC3], 0x3000).is_err());
        // Jump into the middle of the following multi-byte instruction.
        assert!(translate_x64_function_subset(
            &[0xEB, 0x01, 0x48, 0xB8, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC3,],
            0x4000
        )
        .is_err());
    }

    #[test]
    fn translates_cmp_and_conditional_branches() {
        // cmp rax, rcx; je +1; nop; ret
        let result =
            translate_x64_function_subset(&[0x48, 0x39, 0xC8, 0x74, 0x01, 0x90, 0xC3], 0x5000)
                .unwrap();
        let words: Vec<u32> = result
            .code
            .chunks_exact(4)
            .map(|chunk| u32::from_le_bytes(chunk.try_into().unwrap()))
            .collect();
        assert_eq!(words[0], 0xEB01001F); // SUBS XZR, X0, X1
        assert_eq!(words[1], 0x54000040); // B.EQ +2 words
        assert_eq!(words[2], 0xD503201F);
        assert_eq!(words[3], 0xD65F03C0);

        // cmp eax, ecx; jne -1 (to CMP)
        let loop_result = translate_x64_function_subset(&[0x39, 0xC8, 0x75, 0xFC, 0xEB, 0xFA], 0x6000).unwrap();
        let loop_words: Vec<u32> = loop_result
            .code
            .chunks_exact(4)
            .map(|chunk| u32::from_le_bytes(chunk.try_into().unwrap()))
            .collect();
        assert_eq!(loop_words, [0x6B01001F, 0x54FFFFE1, 0x17FFFFFE]);
    }

    #[test]
    fn translates_cmp_immediate_with_x86_sign_extension() {
        // cmp eax, 1; cmp rax, -1; cmp r9d, -128; ret.
        let result = translate_x64_function_subset(
            &[
                0x83, 0xF8, 0x01,
                0x48, 0x83, 0xF8, 0xFF,
                0x41, 0x83, 0xF9, 0x80,
                0xC3,
            ],
            0x4F00,
        ).unwrap();
        let words: Vec<u32> = result.code.chunks_exact(4)
            .map(|chunk| u32::from_le_bytes(chunk.try_into().unwrap()))
            .collect();
        assert_eq!(words, [
            0x52800030, // MOVZ W16, #1
            0x6B10001F, // SUBS WZR, W0, W16
            0xD29FFFEF, 0xF2BFFFEF, 0xF2DFFFEF, 0xF2FFFFEF, // MOV X16, -1
            0xEB10001F, // SUBS XZR, X0, X16
            0x529FF010, // MOVZ W16, #0xFF80
            0x72BFFFF0, // MOVK W16, #0xFFFF, LSL #16
            0x6B10013F, // SUBS WZR, W9, W16
            0xD65F03C0,
        ]);
        assert_eq!(result.instruction_count, 4);

        // Positive full imm32 is retained bit-for-bit for a 32-bit comparison.
        let full = translate_x64_function_subset(
            &[0x3D, 0x78, 0x56, 0x34, 0x12, 0xC3],
            0x4F80,
        ).unwrap();
        assert_eq!(full.instruction_count, 2);
        assert!(translate_x64_function_subset(
            &[0x48, 0x3D, 0xFF, 0xFF, 0xFF, 0xFF, 0xC3],
            0x4FA0,
        ).is_ok());
    }

    #[test]
    fn translates_test_immediate_with_width_correct_sign_extension() {
        // test eax, 1; test rax, -1; test r9d, -128; ret.
        let result = translate_x64_function_subset(
            &[
                0xF7, 0xC0, 0x01, 0, 0, 0,
                0x48, 0xF7, 0xC0, 0xFF, 0xFF, 0xFF, 0xFF,
                0x41, 0xF7, 0xC1, 0x80, 0xFF, 0xFF, 0xFF,
                0xC3,
            ],
            0x4E00,
        ).unwrap();
        let words: Vec<u32> = result.code.chunks_exact(4)
            .map(|chunk| u32::from_le_bytes(chunk.try_into().unwrap()))
            .collect();
        assert_eq!(words, [
            0x52800030, // MOVZ W16, #1
            0x6A10001F, // ANDS WZR, W0, W16
            0xD29FFFEF, 0xF2BFFFEF, 0xF2DFFFEF, 0xF2FFFFEF, // MOV X16, -1
            0xEA10001F, // ANDS XZR, X0, X16
            0x529FF010, 0x72BFFFF0, // MOV W16, 0xFFFFFF80
            0x6A10013F, // ANDS WZR, W9, W16
            0xD65F03C0,
        ]);
        assert_eq!(result.instruction_count, 4);
        assert!(translate_x64_function_subset(
            &[0x48, 0xF7, 0xC0, 0xFF, 0xFF, 0xFF, 0xFF, 0xC3],
            0x4E80,
        ).is_ok());
    }

    #[test]
    fn translates_register_movsxd_with_sign_extension() {
        // movsxd rax, ecx -> SXTW X0, W1
        let result = translate_x64_function_subset(
            &[0x48, 0x63, 0xC1, 0xC3],
            0x9F00,
        ).unwrap();
        let words: Vec<u32> = result.code.chunks_exact(4)
            .map(|chunk| u32::from_le_bytes(chunk.try_into().unwrap()))
            .collect();
        assert_eq!(words, [0x93407C20, 0xD65F03C0]);

        // Extended registers: movsxd r9, r8d -> SXTW X9, W8.
        let extended = translate_x64_function_subset(
            &[0x4D, 0x63, 0xC8, 0xC3],
            0x9F10,
        ).unwrap();
        assert_eq!(
            u32::from_le_bytes(extended.code[..4].try_into().unwrap()),
            0x93407D09
        );

        // movsxd rax, dword ptr [rcx+4] -> LDRSW X0, [X1, #4].
        let memory = translate_x64_function_subset(
            &[0x48, 0x63, 0x41, 0x04, 0xC3],
            0x9F20,
        ).unwrap();
        assert_eq!(
            u32::from_le_bytes(memory.code[..4].try_into().unwrap()),
            0xB9800420
        );

        // Indexed addressing and negative displacement remain rejected.
        assert!(translate_x64_function_subset(
            &[0x48, 0x63, 0x04, 0x51, 0xC3],
            0x9F30,
        ).is_err());
        assert!(translate_x64_function_subset(
            &[0x48, 0x63, 0x41, 0xFC, 0xC3],
            0x9F40,
        ).is_err());
    }

    #[test]
    fn translates_logical_register_ops_and_their_flags() {
        // and rax, rcx; or eax, ecx; xor rax, rcx
        let and_result = translate_x64_function_subset(&[0x48, 0x21, 0xC8, 0xC3], 0xA000).unwrap();
        let or_result = translate_x64_function_subset(&[0x09, 0xC8, 0xC3], 0xA100).unwrap();
        let xor_result = translate_x64_function_subset(&[0x48, 0x31, 0xC8, 0xC3], 0xA200).unwrap();
        assert_eq!(
            u32::from_le_bytes(and_result.code[..4].try_into().unwrap()),
            0xEA010000
        );
        assert_eq!(
            u32::from_le_bytes(or_result.code[..4].try_into().unwrap()),
            0x2A010000
        );
        assert_eq!(
            u32::from_le_bytes(or_result.code[4..8].try_into().unwrap()),
            0x6A00001F
        );
        assert_eq!(
            u32::from_le_bytes(xor_result.code[..4].try_into().unwrap()),
            0xCA010000
        );
        assert_eq!(
            u32::from_le_bytes(xor_result.code[4..8].try_into().unwrap()),
            0xEA00001F
        );

        // XOR itself does not set AArch64 flags: TST result,result recreates
        // x86 logical ZF/SF and cleared CF/OF before the conditional branch.
        let branch =
            translate_x64_function_subset(&[0x31, 0xC0, 0x75, 0x00, 0xC3], 0xA300).unwrap();
        let words: Vec<u32> = branch
            .code
            .chunks_exact(4)
            .map(|chunk| u32::from_le_bytes(chunk.try_into().unwrap()))
            .collect();
        assert_eq!(words, [0x4A000000, 0x6A00001F, 0x54000021, 0xD65F03C0]);
    }

    #[test]
    fn translates_add_registers_and_branches_on_add_flags() {
        // add rax, rcx; jae +0; ret
        let result = translate_x64_function_subset(
            &[0x48, 0x01, 0xC8, 0x73, 0x00, 0xC3],
            0x8800,
        ).unwrap();
        let words: Vec<u32> = result.code.chunks_exact(4)
            .map(|chunk| u32::from_le_bytes(chunk.try_into().unwrap()))
            .collect();
        assert_eq!(words, [0xAB010000, 0x54000022, 0xD65F03C0]);

        // add eax, ecx -> ADDS W0, W0, W1 (32-bit wrap and zero extension).
        let word = translate_x64_function_subset(&[0x01, 0xC8, 0xC3], 0x8900).unwrap();
        assert_eq!(
            u32::from_le_bytes(word.code[..4].try_into().unwrap()),
            0x2B010000
        );

        // Small immediate forms are supported; memory forms remain rejected.
        assert!(translate_x64_function_subset(&[0x48, 0x03, 0x01, 0xC3], 0x8A00).is_err());
        assert!(translate_x64_function_subset(&[0x48, 0x81, 0xC0, 0x00, 0x10, 0x00, 0x00, 0xC3], 0x8A10).is_err());
    }

    #[test]
    fn translates_small_signed_add_sub_immediates_and_flags() {
        // add rax, 5; sub eax, 3; add r8, -2
        let result = translate_x64_function_subset(
            &[
                0x48, 0x83, 0xC0, 0x05,
                0x83, 0xE8, 0x03,
                0x49, 0x83, 0xC0, 0xFE,
                0xC3,
            ],
            0x8B00,
        ).unwrap();
        let words: Vec<u32> = result.code.chunks_exact(4)
            .map(|chunk| u32::from_le_bytes(chunk.try_into().unwrap()))
            .collect();
        assert_eq!(words, [
            0xB1001400, // ADDS X0, X0, #5
            0x71000C00, // SUBS W0, W0, #3
            0xD29FFFD0, // MOVZ X16, #0xFFFE
            0xF2BFFFF0, // MOVK X16, #0xFFFF, LSL #48
            0xF2DFFFF0, // MOVK X16, #0xFFFF, LSL #32
            0xF2FFFFF0, // MOVK X16, #0xFFFF, LSL #16
            0xAB100108, // ADDS X8, X8, X16
            0xD65F03C0, // RET
        ]);
    }

    #[test]
    fn rejects_large_arithmetic_immediates_without_emitting_partial_code() {
        // The full imm32 form is outside the deliberately small immediate subset.
        assert!(translate_x64_function_subset(
            &[0x48, 0x05, 0x00, 0x10, 0x00, 0x00, 0xC3],
            0x8C00,
        ).is_err());
    }

    #[test]
    fn translates_sub_registers_and_branches_on_sub_flags() {
        // sub rax, rcx; jb +0; ret
        let result =
            translate_x64_function_subset(&[0x48, 0x29, 0xC8, 0x72, 0x00, 0xC3], 0x8000).unwrap();
        let words: Vec<u32> = result
            .code
            .chunks_exact(4)
            .map(|chunk| u32::from_le_bytes(chunk.try_into().unwrap()))
            .collect();
        assert_eq!(words, [0xEB010000, 0x54000023, 0xD65F03C0]);

        // sub eax, ecx -> SUBS W0, W0, W1 (zero extends X0)
        let word = translate_x64_function_subset(&[0x29, 0xC8, 0xC3], 0x9000).unwrap();
        assert_eq!(
            u32::from_le_bytes(word.code[..4].try_into().unwrap()),
            0x6B010000
        );
    }

    #[test]
    fn rejects_conditional_branches_without_supported_condition_codes() {
        // JP depends on x86 parity, which is not represented by ARM NZCV.
        assert!(translate_x64_function_subset(&[0x7A, 0x00, 0xC3], 0x7000).is_err());
    }

    #[test]
    fn translates_rip_relative_lea_load_and_store_with_rebased_target() {
        // lea rax, [rip+disp32]; the supplied mapped target is intentionally
        // different from the source x64 VA to exercise rebasing.
        let lea = translate_rip_relative_one(
            &[0x48, 0x8D, 0x05, 0x10, 0x00, 0x00, 0x00],
            0x140001000,
            0x123456789ABCDEF0,
        ).unwrap();
        let lea_words: Vec<u32> = lea.code.chunks_exact(4)
            .map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect();
        assert_eq!(lea_words.len(), 4);
        assert_eq!(lea_words[0] & 31, 0); // destination X0
        assert_eq!(lea.instruction_count, 1);

        // mov rax, [rip+disp32] -> materialize mapped address in X16, then LDR.
        let load = translate_rip_relative_one(
            &[0x48, 0x8B, 0x05, 0x10, 0x00, 0x00, 0x00],
            0x140002000,
            0x700012340,
        ).unwrap();
        let load_last = u32::from_le_bytes(load.code[load.code.len()-4..].try_into().unwrap());
        assert_eq!(load_last, 0xF9400200);

        // mov [rip+disp32], eax -> STR W0, [X16].
        let store = translate_rip_relative_one(
            &[0x89, 0x05, 0x10, 0x00, 0x00, 0x00],
            0x140003000,
            0x700056780,
        ).unwrap();
        let store_last = u32::from_le_bytes(store.code[store.code.len()-4..].try_into().unwrap());
        assert_eq!(store_last, 0xB9000200);
    }

    #[test]
    fn rejects_unsupported_or_malformed_rip_relative_forms() {
        assert!(translate_rip_relative_one(&[], 0x1000, 0x2000).is_err());
        // RIP-relative indexed addressing needs an additional register calculation.
        assert!(translate_rip_relative_one(
            &[0x48, 0x8B, 0x04, 0x05, 0x10, 0, 0, 0],
            0x1000, 0x2000
        ).is_err());
        // CALL rel32 is not a RIP-relative data operation.
        assert!(translate_rip_relative_one(&[0xE8, 0, 0, 0, 0], 0x1000, 0x2000).is_err());
    }

    #[test]
    fn translates_nop_ret() {
        let result = translate_x64_subset(&[0x90, 0xC3], 0x1000).unwrap();
        assert_eq!(result.instruction_count, 2);
        assert_eq!(
            result.code,
            [0x1f, 0x20, 0x03, 0xd5, 0xc0, 0x03, 0x5f, 0xd6]
        );
    }

    #[test]
    fn translates_register_move() {
        // mov rax, rcx
        let result = translate_x64_subset(&[0x48, 0x89, 0xc8], 0x1000).unwrap();
        assert_eq!(result.instruction_count, 1);
        assert_eq!(result.code, 0xAA0103E0u32.to_le_bytes());
    }

    #[test]
    fn translates_simple_64_bit_memory_load_and_store() {
        // mov rax, [rcx]; mov [rdx], rax
        let result = translate_x64_subset(&[0x48, 0x8B, 0x01, 0x48, 0x89, 0x02], 0x1000).unwrap();
        assert_eq!(result.instruction_count, 2);
        let words: Vec<u32> = result
            .code
            .chunks_exact(4)
            .map(|chunk| u32::from_le_bytes(chunk.try_into().unwrap()))
            .collect();
        assert_eq!(words, [0xF9400020, 0xF9000040]);
    }

    #[test]
    fn translates_scaled_positive_displacement_and_rejects_indexed_memory() {
        // mov rax, [rcx+8] -> ldr x0, [x1, #8]
        let result = translate_x64_subset(&[0x48, 0x8B, 0x41, 0x08], 0x1000).unwrap();
        assert_eq!(
            u32::from_le_bytes(result.code[..4].try_into().unwrap()),
            0xF9400420
        );
        // Indexed addressing still requires a dedicated address calculation.
        assert!(translate_x64_subset(&[0x48, 0x8B, 0x04, 0x51], 0x1000).is_err());
        // Negative displacement is deliberately rejected.
        assert!(translate_x64_subset(&[0x48, 0x8B, 0x41, 0xF8], 0x1000).is_err());
    }

    #[test]
    fn translates_32_bit_register_immediate_load_and_store() {
        // mov eax, ecx; mov edx, 0x12345678; mov eax, [rbx+4]; mov [rsi+8], eax
        let bytes = [
            0x89, 0xC8, 0xBA, 0x78, 0x56, 0x34, 0x12, 0x8B, 0x43, 0x04, 0x89, 0x46, 0x08,
        ];
        let result = translate_x64_subset(&bytes, 0x1000).unwrap();
        assert_eq!(result.instruction_count, 4);
        let words: Vec<u32> = result
            .code
            .chunks_exact(4)
            .map(|chunk| u32::from_le_bytes(chunk.try_into().unwrap()))
            .collect();
        assert_eq!(words[0], 0x2A0103E0); // ORR W0, WZR, W1
        assert_eq!(words[1], 0x528ACF02); // MOVZ W2, #0x5678
        assert_eq!(words[2], 0x72A24682); // MOVK W2, #0x1234, LSL #16
        assert_eq!(words[3], 0xB9400460); // LDR W0, [X3, #4]
        assert_eq!(words[4], 0xB90008C0); // STR W0, [X6, #8]
    }

    #[test]
    fn translates_simple_lea_base_plus_displacement() {
        // lea rax, [rcx+8] -> add x0, x1, #8
        let x64 = translate_x64_subset(&[0x48, 0x8D, 0x41, 0x08], 0x1000).unwrap();
        assert_eq!(
            u32::from_le_bytes(x64.code[..4].try_into().unwrap()),
            0x91002020
        );

        // lea eax, [rbx+4] -> add w0, w3, #4 (zero-extends to X0).
        let x32 = translate_x64_subset(&[0x8D, 0x43, 0x04], 0x1000).unwrap();
        assert_eq!(
            u32::from_le_bytes(x32.code[..4].try_into().unwrap()),
            0x11001060
        );

        // Indexed LEA and negative displacement remain unsupported.
        assert!(translate_x64_subset(&[0x48, 0x8D, 0x04, 0x51], 0x1000).is_err());
        assert!(translate_x64_subset(&[0x48, 0x8D, 0x41, 0xF8], 0x1000).is_err());
    }

    #[test]
    fn translates_full_width_immediate() {
        // mov rax, 0x1122334455667788
        let bytes = [0x48, 0xB8, 0x88, 0x77, 0x66, 0x55, 0x44, 0x33, 0x22, 0x11];
        let result = translate_x64_subset(&bytes, 0x1000).unwrap();
        assert_eq!(result.instruction_count, 1);
        assert_eq!(result.code.len(), 16);
    }

    #[test]
    fn translates_sign_extended_32_bit_immediate_to_64_bit_register() {
        // mov rax, -1 uses C7 /0 with a sign-extended imm32 in x86-64.
        let negative = translate_x64_subset(
            &[0x48, 0xC7, 0xC0, 0xFF, 0xFF, 0xFF, 0xFF],
            0x1100,
        ).unwrap();
        let words: Vec<u32> = negative.code.chunks_exact(4)
            .map(|chunk| u32::from_le_bytes(chunk.try_into().unwrap()))
            .collect();
        assert_eq!(words, [0xD29FFFE0, 0xF2BFFFE0, 0xF2DFFFE0, 0xF2FFFFE0]);

        // A positive imm32 must remain zero-extended.
        let positive = translate_x64_subset(
            &[0x48, 0xC7, 0xC0, 0x78, 0x56, 0x34, 0x12],
            0x1200,
        ).unwrap();
        let positive_words: Vec<u32> = positive.code.chunks_exact(4)
            .map(|chunk| u32::from_le_bytes(chunk.try_into().unwrap()))
            .collect();
        assert_eq!(positive_words, [0xD28ACF00, 0xF2A24680]);
    }

    #[test]
    fn rejects_memory_arithmetic_and_conditional_control_flow() {
        // A simple memory load is supported; arithmetic and conditional flow are not.
        assert!(translate_x64_subset(&[0x48, 0x8B, 0x01], 0x1000).is_ok());
        assert!(translate_x64_subset(&[0x48, 0x01, 0xD0], 0x1000).is_err());
        assert!(translate_x64_subset(&[0x74, 0x00], 0x1000).is_err());
    }
}
