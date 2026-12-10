//! Fail-closed x86-64 to AArch64 instruction translator prototype.
//!
//! This deliberately supports only a tiny, verifiable subset. It is not a
//! whole-function recompiler and must never be used on unsupported code.
use iced_x86::{Decoder, DecoderOptions, Mnemonic, OpKind, Register};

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
        Register::RAX => 0, Register::RCX => 1, Register::RDX => 2,
        Register::RBX => 3, Register::RSP => 4, Register::RBP => 5,
        Register::RSI => 6, Register::RDI => 7, Register::R8 => 8,
        Register::R9 => 9, Register::R10 => 10, Register::R11 => 11,
        Register::R12 => 12, Register::R13 => 13, Register::R14 => 14,
        Register::R15 => 15, _ => return None,
    })
}

fn emit_word(out: &mut Vec<u8>, word: u32) {
    out.extend_from_slice(&word.to_le_bytes());
}

fn emit_mov_imm64(out: &mut Vec<u8>, rd: u32, value: u64) {
    let chunks = [
        value as u16,
        (value >> 16) as u16,
        (value >> 32) as u16,
        (value >> 48) as u16,
    ];
    let first = chunks.iter().position(|v| *v != 0).unwrap_or(0);
    emit_word(out, 0xD2800000 | ((chunks[first] as u32) << 5) | (first as u32 << 21) | rd);
    for (hw, imm) in chunks.iter().enumerate() {
        if hw != first && *imm != 0 {
            emit_word(out, 0xF2800000 | ((*imm as u32) << 5) | ((hw as u32) << 21) | rd);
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
            return Err(TranslationError { offset, reason: "invalid x86-64 instruction" });
        }
        let op0 = ins.op0_register();
        match ins.mnemonic() {
            Mnemonic::Nop if ins.op_count() == 0 => emit_word(&mut out, 0xD503201F),
            Mnemonic::Ret if ins.op_count() == 0 => emit_word(&mut out, 0xD65F03C0),
            Mnemonic::Mov if ins.op_count() == 2 && ins.op0_kind() == OpKind::Register => {
                let rd = gpr64(op0).ok_or(TranslationError { offset, reason: "destination is not a 64-bit GPR" })?;
                match ins.op1_kind() {
                    OpKind::Register => {
                        let rm = gpr64(ins.op1_register()).ok_or(TranslationError { offset, reason: "source is not a 64-bit GPR" })?;
                        // ORR Xd, XZR, Xm (the AArch64 register-move alias).
                        emit_word(&mut out, 0xAA0003E0 | (rm << 16) | rd);
                    }
                    OpKind::Immediate64 => emit_mov_imm64(&mut out, rd, ins.immediate64()),
                    _ => return Err(TranslationError { offset, reason: "unsupported MOV operand form" }),
                }
            }
            Mnemonic::Add | Mnemonic::Sub
                if ins.op_count() == 2
                    && ins.op0_kind() == OpKind::Register
                    && ins.op1_kind() == OpKind::Register =>
            {
                let rd = gpr64(op0).ok_or(TranslationError { offset, reason: "destination is not a 64-bit GPR" })?;
                let rm = gpr64(ins.op1_register()).ok_or(TranslationError { offset, reason: "source is not a 64-bit GPR" })?;
                // x86 two-operand ADD/SUB writes dst = dst +/- src.
                let base = if ins.mnemonic() == Mnemonic::Add { 0x8B000000 } else { 0xCB000000 };
                emit_word(&mut out, base | (rm << 16) | (rd << 5) | rd);
            }
            _ => return Err(TranslationError { offset, reason: "instruction is outside the supported translation subset" }),
        }
        count += 1;
    }
    Ok(Translation { code: out, instruction_count: count })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_nop_ret() {
        let result = translate_x64_subset(&[0x90, 0xC3], 0x1000).unwrap();
        assert_eq!(result.instruction_count, 2);
        assert_eq!(result.code, [0x1f,0x20,0x03,0xd5, 0xc0,0x03,0x5f,0xd6]);
    }

    #[test]
    fn translates_register_move_and_add() {
        // mov rax, rcx; add rax, rdx
        let result = translate_x64_subset(&[0x48,0x89,0xc8, 0x48,0x01,0xd0], 0x1000).unwrap();
        assert_eq!(result.instruction_count, 2);
        assert_eq!(result.code.len(), 8);
        let mov = u32::from_le_bytes(result.code[0..4].try_into().unwrap());
        let add = u32::from_le_bytes(result.code[4..8].try_into().unwrap());
        assert_eq!(mov, 0xAA0103E0);
        assert_eq!(add, 0x8B020000);
    }

    #[test]
    fn translates_full_width_immediate() {
        // mov rax, 0x1122334455667788
        let bytes = [0x48,0xB8,0x88,0x77,0x66,0x55,0x44,0x33,0x22,0x11];
        let result = translate_x64_subset(&bytes, 0x1000).unwrap();
        assert_eq!(result.instruction_count, 1);
        assert_eq!(result.code.len(), 16);
    }

    #[test]
    fn rejects_memory_and_conditional_control_flow() {
        // mov rax, [rcx] and jz +0 are intentionally not guessed.
        assert!(translate_x64_subset(&[0x48,0x8B,0x01], 0x1000).is_err());
        assert!(translate_x64_subset(&[0x74,0x00], 0x1000).is_err());
    }
}
