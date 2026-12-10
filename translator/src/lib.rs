use iced_x86::{Decoder, DecoderOptions, Mnemonic};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodeReport {
    pub instruction_count: u64,
    pub invalid_count: u64,
    pub control_flow_count: u64,
    pub byte_count: usize,
    pub mnemonic_counts: BTreeMap<String, u64>,
}

pub fn inventory_x64(bytes: &[u8], ip: u64) -> DecodeReport {
    let mut decoder = Decoder::with_ip(64, bytes, ip, DecoderOptions::NONE);
    let mut report = DecodeReport {
        instruction_count: 0,
        invalid_count: 0,
        control_flow_count: 0,
        byte_count: bytes.len(),
        mnemonic_counts: BTreeMap::new(),
    };

    while decoder.can_decode() {
        let instruction = decoder.decode();
        report.instruction_count += 1;
        if instruction.is_invalid() {
            report.invalid_count += 1;
            continue;
        }
        if is_control_flow(instruction.mnemonic()) {
            report.control_flow_count += 1;
        }
        let name = format!("{:?}", instruction.mnemonic());
        *report.mnemonic_counts.entry(name).or_insert(0) += 1;
    }
    report
}

pub fn is_control_flow(mnemonic: Mnemonic) -> bool {
    matches!(
        mnemonic,
        Mnemonic::Call
            | Mnemonic::Jmp
            | Mnemonic::Jo
            | Mnemonic::Jno
            | Mnemonic::Jb
            | Mnemonic::Jae
            | Mnemonic::Je
            | Mnemonic::Jne
            | Mnemonic::Jbe
            | Mnemonic::Ja
            | Mnemonic::Js
            | Mnemonic::Jns
            | Mnemonic::Jp
            | Mnemonic::Jnp
            | Mnemonic::Jl
            | Mnemonic::Jge
            | Mnemonic::Jle
            | Mnemonic::Jg
            | Mnemonic::Loop
            | Mnemonic::Loope
            | Mnemonic::Loopne
            | Mnemonic::Jcxz
            | Mnemonic::Jecxz
            | Mnemonic::Jrcxz
            | Mnemonic::Ret
            | Mnemonic::Retf
            | Mnemonic::Iret
            | Mnemonic::Iretd
            | Mnemonic::Iretq
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_basic_x64_sequence() {
        // mov rax, rbx; xor rax, rax; ret
        let bytes = [0x48, 0x89, 0xd8, 0x48, 0x31, 0xc0, 0xc3];
        let report = inventory_x64(&bytes, 0x140001000);
        assert_eq!(report.instruction_count, 3);
        assert_eq!(report.invalid_count, 0);
        assert_eq!(report.control_flow_count, 1);
        assert_eq!(report.mnemonic_counts.get("Mov"), Some(&1));
        assert_eq!(report.mnemonic_counts.get("Xor"), Some(&1));
        assert_eq!(report.mnemonic_counts.get("Ret"), Some(&1));
    }

    #[test]
    fn marks_invalid_opcode_without_panicking() {
        // LOCK ADD register,register is an invalid x64 encoding.
        let bytes = [0xf0, 0x01, 0xce];
        let report = inventory_x64(&bytes, 0x1000);
        assert_eq!(report.instruction_count, 1);
        assert_eq!(report.invalid_count, 1);
    }

    #[test]
    fn identifies_control_flow() {
        assert!(is_control_flow(Mnemonic::Call));
        assert!(is_control_flow(Mnemonic::Ret));
        assert!(!is_control_flow(Mnemonic::Mov));
    }
}
