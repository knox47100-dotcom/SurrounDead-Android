//! Fail-closed x86-64 to AArch64 instruction translator prototype.
//!
//! This deliberately supports only a tiny, verifiable subset. It is not a
//! whole-function recompiler and must never be used on unsupported code.
use iced_x86::{Decoder, DecoderOptions, MemorySize, Mnemonic, OpKind, Register};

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

#[cfg(test)]
mod tests {
    use super::*;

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
    fn rejects_memory_arithmetic_and_conditional_control_flow() {
        // A simple memory load is supported; arithmetic and conditional flow are not.
        assert!(translate_x64_subset(&[0x48, 0x8B, 0x01], 0x1000).is_ok());
        assert!(translate_x64_subset(&[0x48, 0x01, 0xD0], 0x1000).is_err());
        assert!(translate_x64_subset(&[0x74, 0x00], 0x1000).is_err());
    }
}
