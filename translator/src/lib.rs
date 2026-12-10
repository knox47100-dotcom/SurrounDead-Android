use iced_x86::{Decoder, DecoderOptions, FlowControl, Mnemonic};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeFunction {
    pub begin_rva: u32,
    pub end_rva: u32,
    pub unwind_info_rva: u32,
}

pub fn parse_runtime_function_table(bytes: &[u8], max_entries: usize) -> Vec<RuntimeFunction> {
    let mut entries = Vec::new();
    for record in bytes.chunks_exact(12).take(max_entries) {
        let begin_rva = u32::from_le_bytes(record[0..4].try_into().unwrap());
        let end_rva = u32::from_le_bytes(record[4..8].try_into().unwrap());
        let unwind_info_rva = u32::from_le_bytes(record[8..12].try_into().unwrap());
        if begin_rva == 0 && end_rva == 0 && unwind_info_rva == 0 {
            break;
        }
        if begin_rva < end_rva && unwind_info_rva != 0 {
            entries.push(RuntimeFunction {
                begin_rva,
                end_rva,
                unwind_info_rva,
            });
        }
    }
    entries
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodeReport {
    pub instruction_count: u64,
    pub invalid_count: u64,
    pub control_flow_count: u64,
    pub direct_branch_count: u64,
    pub internal_branch_count: u64,
    pub byte_count: usize,
    pub mnemonic_counts: BTreeMap<String, u64>,
}

pub fn inventory_x64(bytes: &[u8], ip: u64) -> DecodeReport {
    let mut decoder = Decoder::with_ip(64, bytes, ip, DecoderOptions::NONE);
    let mut report = DecodeReport {
        instruction_count: 0,
        invalid_count: 0,
        control_flow_count: 0,
        direct_branch_count: 0,
        internal_branch_count: 0,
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
        match instruction.flow_control() {
            FlowControl::Call
            | FlowControl::ConditionalBranch
            | FlowControl::UnconditionalBranch => {
                let target = instruction.near_branch_target();
                report.direct_branch_count += 1;
                if target >= ip && target < ip.saturating_add(bytes.len() as u64) {
                    report.internal_branch_count += 1;
                }
            }
            _ => {}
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
        assert_eq!(report.direct_branch_count, 0);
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
    fn records_direct_calls_and_internal_conditional_branches() {
        // call back to the first byte; jz back to its own address.
        let bytes = [0xe8, 0xfb, 0xff, 0xff, 0xff, 0x74, 0xfe];
        let report = inventory_x64(&bytes, 0x1000);
        assert_eq!(report.instruction_count, 2);
        assert_eq!(report.direct_branch_count, 2);
        assert_eq!(report.internal_branch_count, 2);
    }

    #[test]
    fn parses_bounded_runtime_function_records() {
        let mut bytes = Vec::new();
        for (begin, end, unwind) in [
            (0x1000u32, 0x1020u32, 0x2000u32),
            (0x1100, 0x10ff, 0x2010),
            (0x1200, 0x1240, 0x2020),
        ] {
            bytes.extend_from_slice(&begin.to_le_bytes());
            bytes.extend_from_slice(&end.to_le_bytes());
            bytes.extend_from_slice(&unwind.to_le_bytes());
        }
        bytes.extend_from_slice(&[0u8; 12]);
        let entries = parse_runtime_function_table(&bytes, 10);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].begin_rva, 0x1000);
        assert_eq!(entries[1].end_rva, 0x1240);
    }

    #[test]
    fn identifies_control_flow() {
        assert!(is_control_flow(Mnemonic::Call));
        assert!(is_control_flow(Mnemonic::Ret));
        assert!(!is_control_flow(Mnemonic::Mov));
    }
}
