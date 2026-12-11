pub mod api_set_v6;
pub mod code_cache;
pub mod control_flow;
pub mod pak_probe;
/// Bounded parser for the fixed header of Unreal IoStore .utoc containers.
pub mod iostore_toc;
/// Bounded read-only reader for compressed IoStore chunk payloads and UCAS partitions.
pub mod iostore_reader;
/// Bounded IoStore chunk reconstruction with fail-closed codec handling.
pub mod iostore_decode;
#[rustfmt::skip]
pub mod arm64;
pub mod base_reloc;
#[rustfmt::skip]
pub mod import_plan;
#[rustfmt::skip]
pub mod pe_image;
/// Bounded PE32+ export-name, ordinal and forwarder parser.
pub mod pe_exports;
#[rustfmt::skip]
pub mod page_plan;
pub mod abi_bridge;
pub mod abi_marshalling;
pub mod api_requirements;
pub mod dynamic_load_probe;
pub mod graphics_profile;
pub mod guest_memory;
/// Maps validated PE images into checked Windows guest virtual memory.
pub mod guest_pe_loader;
/// Guest DLL export registry with bounded forwarder resolution.
pub mod guest_dll_registry;
/// Ordered DLL process/thread attach and detach coordinator.
pub mod guest_dll_lifecycle;
pub mod guest_execution;
/// Per-module, per-thread guest static-TLS block allocation and detach lifecycle.
pub mod guest_tls;
/// Per-thread guest Windows x64 TEB and TLS-vector memory model.
pub mod guest_teb;
/// Minimal process environment block with API-set namespace mapping.
pub mod guest_peb;
/// Coordinated guest PEB/TEB, stack and initial-thread bootstrap (no guest startup execution).
pub mod guest_process;
/// Recursive PE/DLL dependency closure planner with cycle and missing-module reports.
pub mod guest_dependency_graph;
/// Two-phase, rollback-capable loader for a complete guest PE dependency closure.
pub mod guest_module_set_loader;
/// Bounded recursive PE module discovery over an abstract game-folder provider.
pub mod guest_module_discovery;
/// Validated per-module Windows x64 runtime-function and UNWIND_INFO registry.
pub mod guest_unwind;
/// Guest virtual stack bounds and exact architectural RSP updates.
pub mod guest_stack;
/// Per-thread guest registers, stack pointer, LastError and identity state.
pub mod guest_thread;
pub mod resource_budget;
pub mod runtime_loader;
pub mod runtime_memory;
pub mod tls;
pub mod tls_runtime;
pub mod unwind_info;
pub mod x64_flags;
/// Bounded interpreter; checked guest memory, stack, register and immediate operations.
pub mod interpreter;
pub mod dispatcher;
/// Checked guest-call registry for bounded memory and virtual-memory APIs; arbitrary host pointers are never invoked.
pub mod win32_services;
/// Strict allowlist mapping supported PE imports to intercepted guest Win32 thunk tokens.
pub mod win32_imports;
/// Guest VA allocation, release and transactional protection bookkeeping backed by sparse pages.
pub mod guest_virtual_memory;
/// Bounded guest heap arenas for Windows Heap* services.
pub mod guest_heap;

use iced_x86::{
    Decoder, DecoderOptions, FlowControl, InstructionInfoFactory, Mnemonic, RflagsBits,
};
use std::collections::{BTreeMap, BTreeSet};
#[cfg(feature = "unicorn-backend")]
use surroundead_unicorn_backend::{AArch64Context, AArch64Cpu, CpuContext, X64Cpu};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeFunction {
    pub begin_rva: u32,
    pub end_rva: u32,
    pub unwind_info_rva: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeFunctionTableReport {
    pub entries: Vec<RuntimeFunction>,
    pub records_examined: usize,
    pub invalid_records: usize,
    pub overlapping_records: usize,
    pub truncated: bool,
    pub trailing_bytes: usize,
}

/// Parses PE x64 .pdata without silently presenting a capped prefix as complete.
/// A zero record terminates the table; malformed records are counted and skipped.
pub fn parse_runtime_function_table_report(
    bytes: &[u8],
    max_entries: usize,
) -> RuntimeFunctionTableReport {
    let complete_records = bytes.len() / 12;
    let mut report = RuntimeFunctionTableReport {
        entries: Vec::new(),
        records_examined: 0,
        invalid_records: 0,
        overlapping_records: 0,
        truncated: false,
        trailing_bytes: bytes.len() % 12,
    };
    for record in bytes.chunks_exact(12) {
        let begin_rva = u32::from_le_bytes(record[0..4].try_into().unwrap());
        let end_rva = u32::from_le_bytes(record[4..8].try_into().unwrap());
        let unwind_info_rva = u32::from_le_bytes(record[8..12].try_into().unwrap());
        if begin_rva == 0 && end_rva == 0 && unwind_info_rva == 0 {
            break;
        }
        report.records_examined += 1;
        if report.entries.len() >= max_entries {
            report.truncated = true;
            break;
        }
        if begin_rva < end_rva && unwind_info_rva != 0 {
            if report.entries.iter().any(|existing: &RuntimeFunction| {
                begin_rva < existing.end_rva && existing.begin_rva < end_rva
            }) {
                report.overlapping_records += 1;
            }
            report.entries.push(RuntimeFunction {
                begin_rva,
                end_rva,
                unwind_info_rva,
            });
        } else {
            report.invalid_records += 1;
        }
    }
    if !report.truncated && report.records_examined == complete_records && report.entries.len() >= max_entries && complete_records > max_entries {
        report.truncated = true;
    }
    report
}

/// Compatibility wrapper for callers that only need the accepted records.
pub fn parse_runtime_function_table(bytes: &[u8], max_entries: usize) -> Vec<RuntimeFunction> {
    parse_runtime_function_table_report(bytes, max_entries).entries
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

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SemanticReport {
    pub instruction_count: u64,
    pub memory_instruction_count: u64,
    pub memory_operand_count: u64,
    pub rip_relative_memory_count: u64,
    pub flag_read_instruction_count: u64,
    pub flag_write_instruction_count: u64,
}

pub fn inventory_semantics_x64(bytes: &[u8], ip: u64) -> SemanticReport {
    let mut decoder = Decoder::with_ip(64, bytes, ip, DecoderOptions::NONE);
    let mut info_factory = InstructionInfoFactory::new();
    let mut report = SemanticReport::default();

    while decoder.can_decode() {
        let instruction = decoder.decode();
        if instruction.is_invalid() {
            continue;
        }
        report.instruction_count += 1;
        let info = info_factory.info(&instruction);
        if !info.used_memory().is_empty() {
            report.memory_instruction_count += 1;
            report.memory_operand_count += info.used_memory().len() as u64;
        }
        if instruction.is_ip_rel_memory_operand() {
            report.rip_relative_memory_count += 1;
        }
        if instruction.rflags_read() != RflagsBits::NONE {
            report.flag_read_instruction_count += 1;
        }
        if instruction.rflags_written() != RflagsBits::NONE {
            report.flag_write_instruction_count += 1;
        }
    }
    report
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RipRelativeReference {
    pub instruction_offset: usize,
    pub instruction_len: usize,
    pub target_address: u64,
    pub mnemonic: String,
}

/// Enumerates RIP-relative memory references in a bounded x64 code range.
/// The returned target is the original x64 virtual address; it must be mapped
/// to the corresponding runtime data address by a future PE loader/relocator.
pub fn collect_rip_relative_references(bytes: &[u8], ip: u64) -> Vec<RipRelativeReference> {
    let mut decoder = Decoder::with_ip(64, bytes, ip, DecoderOptions::NONE);
    let mut references = Vec::new();
    while decoder.can_decode() {
        let instruction = decoder.decode();
        if instruction.is_invalid() || !instruction.is_ip_rel_memory_operand() {
            continue;
        }
        references.push(RipRelativeReference {
            instruction_offset: (instruction.ip() - ip) as usize,
            instruction_len: instruction.len(),
            target_address: instruction.ip_rel_memory_address(),
            mnemonic: format!("{:?}", instruction.mnemonic()),
        });
    }
    references
}

/// Maps preferred-image virtual addresses to the address at which a PE image
/// is loaded in the Android process. This is a checked address calculation
/// primitive only; it does not map sections, apply PE base relocations, or
/// make an x64 instruction safe to execute after translation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageAddressMap {
    pub preferred_base: u64,
    pub mapped_base: u64,
    pub image_size: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressMapError {
    EmptyImage,
    PreferredRangeOverflow,
    MappedRangeOverflow,
    AddressOutsideImage,
    MappedAddressOverflow,
    RelativeDisplacementOutOfRange,
}

impl ImageAddressMap {
    pub fn new(
        preferred_base: u64,
        mapped_base: u64,
        image_size: u64,
    ) -> Result<Self, AddressMapError> {
        if image_size == 0 {
            return Err(AddressMapError::EmptyImage);
        }
        preferred_base
            .checked_add(image_size)
            .ok_or(AddressMapError::PreferredRangeOverflow)?;
        mapped_base
            .checked_add(image_size)
            .ok_or(AddressMapError::MappedRangeOverflow)?;
        Ok(Self {
            preferred_base,
            mapped_base,
            image_size,
        })
    }

    /// Translate an original preferred-base VA into the corresponding mapped
    /// runtime VA, rejecting addresses outside SizeOfImage.
    pub fn map_va(&self, original_va: u64) -> Result<u64, AddressMapError> {
        let end = self.preferred_base + self.image_size;
        if original_va < self.preferred_base || original_va >= end {
            return Err(AddressMapError::AddressOutsideImage);
        }
        self.mapped_base
            .checked_add(original_va - self.preferred_base)
            .ok_or(AddressMapError::MappedAddressOverflow)
    }

    /// Map an RVA to its runtime address, including the valid image-end check.
    pub fn map_rva(&self, rva: u64) -> Result<u64, AddressMapError> {
        if rva >= self.image_size {
            return Err(AddressMapError::AddressOutsideImage);
        }
        self.mapped_base
            .checked_add(rva)
            .ok_or(AddressMapError::MappedAddressOverflow)
    }

    /// Map a bounded RVA range. Empty ranges are allowed at any RVA up to
    /// SizeOfImage; non-empty ranges must fit entirely inside the image.
    pub fn map_rva_range(
        &self,
        rva: u64,
        length: u64,
    ) -> Result<std::ops::Range<u64>, AddressMapError> {
        if rva > self.image_size || length > self.image_size - rva {
            return Err(AddressMapError::AddressOutsideImage);
        }
        let start = self
            .mapped_base
            .checked_add(rva)
            .ok_or(AddressMapError::MappedAddressOverflow)?;
        let end = start
            .checked_add(length)
            .ok_or(AddressMapError::MappedAddressOverflow)?;
        Ok(start..end)
    }

    /// Resolve an x64 RIP-relative target after moving the image. The result is
    /// the new signed disp32 from the translated instruction's next address.
    /// Callers must still validate the target's section/permissions and choose
    /// an instruction sequence that preserves x64 semantics.
    pub fn relocated_rip_disp32(
        &self,
        original_target_va: u64,
        translated_next_ip: u64,
    ) -> Result<i32, AddressMapError> {
        let mapped_target = self.map_va(original_target_va)?;
        let delta = mapped_target as i128 - translated_next_ip as i128;
        i32::try_from(delta).map_err(|_| AddressMapError::RelativeDisplacementOutOfRange)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BasicBlock {
    pub start_ip: u64,
    pub end_ip: u64,
    pub instruction_count: usize,
    pub successors: Vec<u64>,
}

#[derive(Debug, Clone, Copy)]
struct DecodedSpan {
    ip: u64,
    next_ip: u64,
    flow: FlowControl,
    direct_target: Option<u64>,
}

/// Builds a conservative basic-block map for one bounded byte range.
/// Indirect branches, jump tables, and code/data ambiguity remain unresolved.
pub fn build_basic_blocks(bytes: &[u8], ip: u64) -> Vec<BasicBlock> {
    let end = ip.saturating_add(bytes.len() as u64);
    let mut decoder = Decoder::with_ip(64, bytes, ip, DecoderOptions::NONE);
    let mut spans = Vec::new();
    let mut boundaries = BTreeSet::new();
    boundaries.insert(ip);

    while decoder.can_decode() {
        let instruction = decoder.decode();
        let start = instruction.ip();
        let next = instruction.next_ip();
        if instruction.is_invalid() {
            boundaries.insert(next);
            continue;
        }
        let flow = instruction.flow_control();
        let direct_target = match flow {
            FlowControl::Call
            | FlowControl::ConditionalBranch
            | FlowControl::UnconditionalBranch
            | FlowControl::XbeginXabortXend => Some(instruction.near_branch_target()),
            _ => None,
        };
        if let Some(target) = direct_target {
            if target >= ip && target < end {
                boundaries.insert(target);
            }
        }
        if !matches!(flow, FlowControl::Next) && next < end {
            boundaries.insert(next);
        }
        spans.push(DecodedSpan {
            ip: start,
            next_ip: next,
            flow,
            direct_target,
        });
    }

    let mut blocks: Vec<BasicBlock> = Vec::new();
    for span in &spans {
        let starts_new =
            boundaries.contains(&span.ip) || blocks.last().map_or(true, |b| b.end_ip != span.ip);
        if starts_new {
            blocks.push(BasicBlock {
                start_ip: span.ip,
                end_ip: span.next_ip,
                instruction_count: 1,
                successors: Vec::new(),
            });
        } else if let Some(block) = blocks.last_mut() {
            block.end_ip = span.next_ip;
            block.instruction_count += 1;
        }
    }

    for index in 0..blocks.len() {
        let block_end = blocks[index].end_ip;
        let Some(last) = spans.iter().find(|s| s.next_ip == block_end) else {
            continue;
        };
        let mut successors = Vec::new();
        if let Some(target) = last.direct_target {
            if target >= ip && target < end {
                successors.push(target);
            }
        }
        let terminates = matches!(
            last.flow,
            FlowControl::UnconditionalBranch
                | FlowControl::IndirectBranch
                | FlowControl::Return
                | FlowControl::Interrupt
                | FlowControl::Exception
        );
        if !terminates && index + 1 < blocks.len() {
            let fallthrough = blocks[index + 1].start_ip;
            if fallthrough == block_end {
                successors.push(fallthrough);
            }
        }
        successors.sort_unstable();
        successors.dedup();
        blocks[index].successors = successors;
    }
    blocks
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
    fn maps_preferred_image_addresses_with_bounds_checks() {
        let map = ImageAddressMap::new(0x140000000, 0x7000000000, 0x200000).unwrap();
        assert_eq!(map.map_va(0x140001234), Ok(0x7000001234));
        assert_eq!(
            map.map_va(0x13fffffff),
            Err(AddressMapError::AddressOutsideImage)
        );
        assert_eq!(
            map.map_va(0x140200000),
            Err(AddressMapError::AddressOutsideImage)
        );
    }

    #[test]
    fn maps_rva_and_ranges_with_full_bounds_checks() {
        let map = ImageAddressMap::new(0x140000000, 0x7000000000, 0x2000).unwrap();
        assert_eq!(map.map_rva(0x1234), Ok(0x7000001234));
        assert_eq!(
            map.map_rva(0x2000),
            Err(AddressMapError::AddressOutsideImage)
        );
        assert_eq!(
            map.map_rva_range(0x100, 0x200),
            Ok(0x7000000100..0x7000000300)
        );
        assert_eq!(
            map.map_rva_range(0x1ff0, 0x20),
            Err(AddressMapError::AddressOutsideImage)
        );
        assert_eq!(map.map_rva_range(0x2000, 0), Ok(0x7000002000..0x7000002000));
    }

    #[test]
    fn computes_relocated_rip_disp32_from_translated_next_ip() {
        let map = ImageAddressMap::new(0x140000000, 0x7000000000, 0x10000).unwrap();
        assert_eq!(
            map.relocated_rip_disp32(0x140001000, 0x7000000100),
            Ok(0xF00)
        );
        assert_eq!(
            map.relocated_rip_disp32(0x140001000, 0x9000000000),
            Err(AddressMapError::RelativeDisplacementOutOfRange)
        );
        assert_eq!(
            map.relocated_rip_disp32(0x140010000, 0x7000000100),
            Err(AddressMapError::AddressOutsideImage)
        );
    }

    #[test]
    fn rejects_invalid_image_address_map_ranges() {
        assert_eq!(
            ImageAddressMap::new(0, 0, 0),
            Err(AddressMapError::EmptyImage)
        );
        assert_eq!(
            ImageAddressMap::new(u64::MAX - 3, 0, 8),
            Err(AddressMapError::PreferredRangeOverflow)
        );
        assert_eq!(
            ImageAddressMap::new(0, u64::MAX - 3, 8),
            Err(AddressMapError::MappedRangeOverflow)
        );
    }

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
    fn collects_rip_relative_memory_targets_without_rewriting_code() {
        // mov rax, [rip+0x10] at 0x1000; target = next_ip + 0x10.
        let refs = collect_rip_relative_references(&[0x48, 0x8B, 0x05, 0x10, 0, 0, 0], 0x1000);
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].instruction_offset, 0);
        assert_eq!(refs[0].instruction_len, 7);
        assert_eq!(refs[0].target_address, 0x1017);
        assert_eq!(refs[0].mnemonic, "Mov");

        // lea rcx, [rip-4] resolves to the next instruction minus four.
        let lea =
            collect_rip_relative_references(&[0x48, 0x8D, 0x0D, 0xFC, 0xFF, 0xFF, 0xFF], 0x2000);
        assert_eq!(lea.len(), 1);
        assert_eq!(lea[0].target_address, 0x2003);
        assert_eq!(lea[0].mnemonic, "Lea");
    }

    #[test]
    fn builds_blocks_and_successors_for_conditional_branch() {
        // test eax,eax; jz +2; inc eax; ret
        let bytes = [0x85, 0xc0, 0x74, 0x02, 0xff, 0xc0, 0xc3];
        let blocks = build_basic_blocks(&bytes, 0x2000);
        assert_eq!(blocks.len(), 3);
        assert_eq!(blocks[0].start_ip, 0x2000);
        assert_eq!(blocks[0].successors, vec![0x2004, 0x2006]);
        assert_eq!(blocks[1].start_ip, 0x2004);
        assert_eq!(blocks[1].successors, vec![0x2006]);
        assert_eq!(blocks[2].start_ip, 0x2006);
        assert!(blocks[2].successors.is_empty());
    }

    #[test]
    fn runtime_function_report_exposes_invalid_trailing_and_truncated_data() {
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
        bytes.push(0xAA);
        let report = parse_runtime_function_table_report(&bytes, 1);
        assert_eq!(report.entries.len(), 1);
        assert_eq!(report.records_examined, 2);
        assert_eq!(report.invalid_records, 0);
        assert!(report.truncated);
        assert_eq!(report.trailing_bytes, 1);
    }

    #[test]
    fn runtime_function_report_counts_malformed_records_without_hiding_them() {
        let mut bytes = Vec::new();
        for (begin, end, unwind) in [
            (0x1100u32, 0x10ffu32, 0x2010u32),
            (0x1200, 0x1240, 0x2020),
        ] {
            bytes.extend_from_slice(&begin.to_le_bytes());
            bytes.extend_from_slice(&end.to_le_bytes());
            bytes.extend_from_slice(&unwind.to_le_bytes());
        }
        let report = parse_runtime_function_table_report(&bytes, 10);
        assert_eq!(report.records_examined, 2);
        assert_eq!(report.invalid_records, 1);
        assert_eq!(report.entries.len(), 1);
        assert!(!report.truncated);
    }

    #[test]
    fn runtime_function_report_detects_overlapping_code_ranges() {
        let mut bytes = Vec::new();
        for (begin, end, unwind) in [
            (0x1000u32, 0x1040u32, 0x2000u32),
            (0x1020, 0x1060, 0x2010),
            (0x1080, 0x10A0, 0x2020),
        ] {
            bytes.extend_from_slice(&begin.to_le_bytes());
            bytes.extend_from_slice(&end.to_le_bytes());
            bytes.extend_from_slice(&unwind.to_le_bytes());
        }
        let report = parse_runtime_function_table_report(&bytes, 10);
        assert_eq!(report.overlapping_records, 1);
        assert_eq!(report.entries.len(), 3);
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



/// Stable summary returned when a PE image is mapped into the Rust guest address
/// space. Guest addresses remain integers; no guest pointer is exposed to C++.
#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
pub struct RuntimePeLoadSummary {
    pub guest_base: u64,
    pub entry_point: u64,
    pub image_size: u64,
    pub mapped_region_count: u64,
    pub normal_import_count: u64,
    pub delay_import_count: u64,
    pub imports_bound: u32,
    pub reserved: u32,
}

/// C-compatible input record for one file already obtained from the selected
/// Android game folder. Names are UTF-8 basenames (no path separators).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RuntimeModuleFile {
    pub name: *const u8,
    pub name_length: usize,
    pub data: *const u8,
    pub data_length: usize,
}

/// Summary for a transactional executable + dependency-closure load.
#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
pub struct RuntimeModuleSetSummary {
    pub module_count: u64,
    pub cycle_edge_count: u64,
    pub unresolved_module_count: u64,
    pub total_file_bytes: u64,
    pub root_entry_point: u64,
    pub root_image_size: u64,
}

struct RuntimePeHandle {
    memory: guest_memory::GuestMemory,
    virtual_memory: guest_virtual_memory::GuestVirtualMemory,
    heaps: guest_heap::GuestHeapManager,
    loaded: Vec<guest_pe_loader::GuestLoadedPeRuntime>,
    module_sets: Vec<guest_module_set_loader::LoadedGuestModuleSet>,
    /// Bounded executable-only code map derived from the retained module set.
    /// It is not a permission to start guest process initialization.
    program: Option<dispatcher::GuestProgram>,
    /// Explicit Windows guest process/initial-thread structures, created only
    /// after the caller supplies a validated API-set namespace.
    process_runtime: Option<guest_process::GuestProcessRuntime>,
    /// Retains process/thread DLL notification state for this guest session.
    dll_lifecycle: guest_dll_lifecycle::GuestDllLifecycle,
    process_bootstrap_attempted: bool,
    process_start_attempted: bool,
    process_resume_allowed: bool,
    initial_thread_id: Option<u32>,
}

/// Create an isolated guest address space for the JNI bridge.
/// Returns null if allocation panics.
#[no_mangle]
pub extern "C" fn surroundead_runtime_create() -> *mut std::ffi::c_void {
    match std::panic::catch_unwind(|| {
        Box::into_raw(Box::new(RuntimePeHandle {
            memory: guest_memory::GuestMemory::new(),
            virtual_memory: guest_virtual_memory::GuestVirtualMemory::default(),
            heaps: guest_heap::GuestHeapManager::new(),
            loaded: Vec::new(),
            module_sets: Vec::new(),
            program: None,
            process_runtime: None,
            dll_lifecycle: guest_dll_lifecycle::GuestDllLifecycle::new(),
            process_bootstrap_attempted: false,
            process_start_attempted: false,
            process_resume_allowed: false,
            initial_thread_id: None,
        })) as *mut std::ffi::c_void
    }) {
        Ok(handle) => handle,
        Err(_) => std::ptr::null_mut(),
    }
}

/// Map one AMD64 PE through the Rust PE loader and checked Win32 import
/// allowlist. This maps/relocates pages and binds only explicitly implemented
/// imports; it never calls the PE entry point or executes guest instructions.
/// Status: 0 success, 1 invalid arguments/limits, 2 loader rejected image,
/// 3 caught panic.
#[no_mangle]
pub unsafe extern "C" fn surroundead_runtime_load_pe(
    handle: *mut std::ffi::c_void,
    data: *const u8,
    length: usize,
    guest_base: u64,
    output: *mut RuntimePeLoadSummary,
) -> i32 {
    const MAX_PE_FILE_BYTES: usize = 256 * 1024 * 1024;
    if handle.is_null() || data.is_null() || output.is_null()
        || length < 256 || length > MAX_PE_FILE_BYTES
    {
        return 1;
    }
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let runtime = &mut *(handle as *mut RuntimePeHandle);
        if !runtime.module_sets.is_empty() { return 1; }
        let bytes = std::slice::from_raw_parts(data, length);
        let loaded = match guest_pe_loader::load_pe_into_guest_with_win32_imports(
            bytes, guest_base, &mut runtime.memory,
        ) {
            Ok(loaded) => loaded,
            Err(_) => return 2,
        };
        let summary = RuntimePeLoadSummary {
            guest_base: loaded.image.guest_base,
            entry_point: loaded.image.entry_point,
            image_size: loaded.image.image_size as u64,
            mapped_region_count: loaded.image.mapped_regions.len() as u64,
            normal_import_count: loaded.image.normal_import_count as u64,
            delay_import_count: loaded.image.delay_import_count as u64,
            imports_bound: if loaded.image.imports_bound { 1 } else { 0 },
            reserved: 0,
        };
        runtime.loaded.push(loaded);
        std::ptr::write(output, summary);
        0
    }));
    result.unwrap_or(3)
}

#[cfg(feature = "unicorn-backend")]
/// Execute a bounded x64 slice against the persistent runtime's authoritative
/// GuestMemory. CPU registers/vector state are copied in and back out atomically;
/// lazy page faults map only committed guest pages, and writable pages are synced
/// back before this call returns.
/// Status: 0 success, 1 invalid state/limits, 2 CPU or guest-memory fault, 3 panic.
#[no_mangle]
pub unsafe extern "C" fn surroundead_runtime_execute_x64(
    handle: *mut std::ffi::c_void,
    state: *mut guest_thread::GuestCpuState,
    max_instructions: u64,
    timeout_micros: u64,
) -> i32 {
    const MAX_INSTRUCTIONS: u64 = 100_000;
    const MAX_TIMEOUT_MICROS: u64 = 5_000_000;
    if handle.is_null() || state.is_null()
        || max_instructions == 0 || max_instructions > MAX_INSTRUCTIONS
        || timeout_micros > MAX_TIMEOUT_MICROS
    {
        return 1;
    }
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let runtime = &mut *(handle as *mut RuntimePeHandle);
        if runtime.memory.region_count() == 0 { return 1; }
        let input = std::ptr::read(state);
        if input.rip == 0 { return 1; }
        let context = CpuContext {
            gpr: input.gpr,
            rip: input.rip,
            rflags: input.rflags,
            ymm: input.ymm,
            mxcsr: input.mxcsr,
            fs_base: input.fs_base,
            gs_base: input.gs_base,
        };
        let mut cpu = match X64Cpu::with_memory_provider(&mut runtime.memory) {
            Ok(cpu) => cpu,
            Err(_) => return 2,
        };
        if cpu.write_context(&context).is_err() { return 2; }
        let instruction_limit = match usize::try_from(max_instructions) {
            Ok(limit) => limit,
            Err(_) => return 1,
        };
        let execution = cpu.run(input.rip, u64::MAX, timeout_micros, instruction_limit);
        let output = match cpu.read_context() {
            Ok(output) => output,
            Err(_) => return 2,
        };
        std::ptr::write(state, guest_thread::GuestCpuState {
            gpr: output.gpr,
            rip: output.rip,
            rflags: output.rflags,
            ymm: output.ymm,
            mxcsr: output.mxcsr,
            fs_base: output.fs_base,
            gs_base: output.gs_base,
        });
        if execution.is_ok() { 0 } else { 2 }
    }));
    result.unwrap_or(3)
}


#[cfg(feature = "unicorn-backend")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TranslatedArm64Execution {
    pub translated_guest_instructions: usize,
    pub translated_code_bytes: usize,
    pub return_address: u64,
}

/// Execute one bounded x64 function by translating it and running the emitted
/// AArch64 instructions in the isolated ARM64 CPU backend. Internal direct
/// conditional/unconditional branches are supported; execution must eventually
/// reach a plain RET. This is not automatic whole-process dispatch.
#[cfg(feature = "unicorn-backend")]
pub fn execute_translated_x64_function_arm64(
    memory: &mut guest_memory::GuestMemory,
    state: &mut guest_thread::GuestCpuState,
    x64_code: &[u8],
    max_guest_instructions: usize,
    timeout_micros: u64,
) -> Result<TranslatedArm64Execution, &'static str> {
    if state.rip == 0 || x64_code.is_empty() || x64_code.len() > 1024 * 1024 {
        return Err("invalid translated ARM64 execution limits or state");
    }
    let translated = arm64::translate_x64_function_subset(x64_code, state.rip)
        .map_err(|_| "x64 function is outside the verified ARM64 translation subset")?;
    execute_translated_x64_function_arm64_with_translation(
        memory, state, x64_code, &translated, max_guest_instructions, timeout_micros,
    )
}

/// Execute previously translated bytes. The caller must ensure that the
/// translation was produced from the exact source bytes and guest entry address.
#[cfg(feature = "unicorn-backend")]
pub(crate) fn execute_translated_x64_function_arm64_with_translation(
    memory: &mut guest_memory::GuestMemory,
    state: &mut guest_thread::GuestCpuState,
    x64_code: &[u8],
    translated: &arm64::Translation,
    max_guest_instructions: usize,
    timeout_micros: u64,
) -> Result<TranslatedArm64Execution, &'static str> {
    const CODE_BASE: u64 = 0x0000_7000_0000_0000;
    const MAX_CODE_BYTES: usize = 1024 * 1024;
    const PAGE: usize = 4096;
    if state.rip == 0 || x64_code.is_empty() || x64_code.len() > MAX_CODE_BYTES
        || max_guest_instructions == 0 || max_guest_instructions > 100_000
        || timeout_micros > 5_000_000
    {
        return Err("invalid translated ARM64 execution limits or state");
    }

    let mut decoder = Decoder::with_ip(64, x64_code, state.rip, DecoderOptions::NONE);
    let mut last = None;
    let mut last_is_internal_unconditional_branch = false;
    let mut flags_written = false;
    let mut carry_inverted = false;
    let function_end = state.rip.checked_add(x64_code.len() as u64)
        .ok_or("translated function address range overflow")?;
    while decoder.can_decode() {
        let instruction = decoder.decode();
        if instruction.is_invalid() {
            return Err("invalid x64 instruction in translated function");
        }
        match instruction.mnemonic() {
            Mnemonic::Add => { flags_written = true; carry_inverted = false; }
            Mnemonic::Sub | Mnemonic::Cmp => { flags_written = true; carry_inverted = true; }
            Mnemonic::And | Mnemonic::Or | Mnemonic::Xor | Mnemonic::Test => {
                flags_written = true;
                carry_inverted = false;
            }
            _ => {}
        }
        last = Some((instruction.mnemonic(), instruction.op_count()));
        last_is_internal_unconditional_branch =
            instruction.mnemonic() == Mnemonic::Jmp
            && instruction.op_count() == 1
            && instruction.flow_control() == FlowControl::UnconditionalBranch
            && matches!(instruction.op0_kind(),
                iced_x86::OpKind::NearBranch16
                | iced_x86::OpKind::NearBranch32
                | iced_x86::OpKind::NearBranch64)
            && instruction.near_branch_target() >= state.rip
            && instruction.near_branch_target() < function_end;
    }
    if last != Some((Mnemonic::Ret, 0)) && !last_is_internal_unconditional_branch {
        return Err("translated function must terminate with RET or an internal direct JMP");
    }

    if translated.code.is_empty() || translated.code.len() % 4 != 0 {
        return Err("translator produced an invalid AArch64 code buffer");
    }
    let mapped_size = translated.code.len()
        .checked_add(PAGE - 1)
        .ok_or("translated code size overflow")? / PAGE * PAGE;
    let mapped_size_u64 = u64::try_from(mapped_size)
        .map_err(|_| "translated code mapping size overflow")?;
    let stop_pc = CODE_BASE.checked_add(translated.code.len() as u64)
        .ok_or("translated stop address overflow")?;
    let max_host_instructions = max_guest_instructions
        .checked_mul(64)
        .and_then(|value| value.checked_add(16))
        .ok_or("translated instruction budget overflow")?;

    let mut cpu = AArch64Cpu::with_memory_provider(memory)
        .map_err(|_| "could not initialize AArch64 execution backend")?;
    cpu.map_memory(CODE_BASE, mapped_size_u64, true, false, true)
        .map_err(|_| "could not map translated AArch64 code")?;
    cpu.write_memory(CODE_BASE, &translated.code)
        .map_err(|_| "could not copy translated AArch64 code")?;

    let rflags = state.rflags;
    let nzcv = (((rflags >> 7) & 1) << 31)
        | (((rflags >> 6) & 1) << 30)
        | ((rflags & 1) << 29)
        | (((rflags >> 11) & 1) << 28);
    let context = AArch64Context {
        gpr: state.gpr,
        pc: CODE_BASE,
        lr: stop_pc,
        nzcv,
    };
    cpu.write_context(&context)
        .map_err(|_| "could not initialize AArch64 guest registers")?;
    cpu.run(CODE_BASE, stop_pc, timeout_micros, max_host_instructions)
        .map_err(|_| "translated AArch64 execution faulted or exhausted its budget")?;
    let output = cpu.read_context()
        .map_err(|_| "could not read AArch64 guest registers")?;
    if output.pc != stop_pc {
        return Err("translated AArch64 block did not reach its return sentinel");
    }
    drop(cpu);

    let return_address = memory.read_u64(output.gpr[4])
        .map_err(|_| "guest RET return address is not readable")?;
    let next_rsp = output.gpr[4].checked_add(8)
        .ok_or("guest RSP overflow at translated RET")?;
    let nzcv = output.nzcv;
    let mut new_flags = state.rflags;
    if flags_written {
        // AArch64 SUBS/CMP sets C for "no borrow", opposite to x86 CF.
        // ADD and logical operations use the direct carry mapping.
        let host_carry = (nzcv >> 29) & 1;
        let guest_carry = if carry_inverted { host_carry ^ 1 } else { host_carry };
        let flag_mask = (1u64 << 0) | (1u64 << 6) | (1u64 << 7) | (1u64 << 11);
        new_flags = (new_flags & !flag_mask)
            | (guest_carry << 0)
            | (((nzcv >> 30) & 1) << 6)
            | (((nzcv >> 31) & 1) << 7)
            | (((nzcv >> 28) & 1) << 11);
    }
    state.gpr = output.gpr;
    state.gpr[4] = next_rsp;
    state.rip = return_address;
    state.rflags = new_flags;

    Ok(TranslatedArm64Execution {
        translated_guest_instructions: translated.instruction_count,
        translated_code_bytes: translated.code.len(),
        return_address,
    })
}

/// C ABI entry point for bounded translated ARM64 execution.
/// Status: 0 success, 1 invalid arguments, 2 translation/CPU/memory failure,
/// 3 caught panic. State is written back only after successful completion.
#[cfg(feature = "unicorn-backend")]
#[no_mangle]
pub unsafe extern "C" fn surroundead_runtime_execute_translated_arm64(
    handle: *mut std::ffi::c_void,
    state: *mut guest_thread::GuestCpuState,
    x64_code: *const u8,
    x64_code_length: usize,
    max_guest_instructions: u64,
    timeout_micros: u64,
) -> i32 {
    const MAX_CODE_BYTES: usize = 1024 * 1024;
    if handle.is_null() || state.is_null() || x64_code.is_null()
        || x64_code_length == 0 || x64_code_length > MAX_CODE_BYTES
        || max_guest_instructions == 0 || max_guest_instructions > 100_000
        || timeout_micros > 5_000_000
    {
        return 1;
    }
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let runtime = &mut *(handle as *mut RuntimePeHandle);
        let mut input = std::ptr::read(state);
        let code = std::slice::from_raw_parts(x64_code, x64_code_length);
        match execute_translated_x64_function_arm64(
            &mut runtime.memory,
            &mut input,
            code,
            max_guest_instructions as usize,
            timeout_micros,
        ) {
            Ok(_) => {
                std::ptr::write(state, input);
                0
            }
            Err(_) => 2,
        }
    }));
    result.unwrap_or(3)
}

/// Load an executable and a caller-supplied inventory of candidate DLLs as
/// one rollback-capable dependency closure. The caller (Android SAF layer)
/// performs bounded file discovery; Rust validates every PE and resolves the
/// transitive graph before mapping. Missing system DLLs are accepted only when
/// every import is covered by the checked Win32 bridge allowlist.
/// Status: 0 success, 1 invalid arguments/limits, 2 discovery or load rejected,
/// 3 caught panic. This does not invoke TLS/DllMain or the process entry point.
#[no_mangle]
pub unsafe extern "C" fn surroundead_runtime_load_module_set(
    handle: *mut std::ffi::c_void,
    root_name: *const u8,
    root_name_length: usize,
    files: *const RuntimeModuleFile,
    file_count: usize,
    output: *mut RuntimeModuleSetSummary,
) -> i32 {
    const MAX_MODULES: usize = 256;
    const MAX_FILE_BYTES: usize = 256 * 1024 * 1024;
    const MAX_SET_BYTES: usize = 768 * 1024 * 1024;
    if handle.is_null() || root_name.is_null() || files.is_null() || output.is_null()
        || root_name_length == 0 || root_name_length > 260
        || file_count == 0 || file_count > MAX_MODULES
    { return 1; }
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let root = match std::str::from_utf8(std::slice::from_raw_parts(root_name, root_name_length)) {
            Ok(value) if !value.trim().is_empty() => value,
            _ => return 1,
        };
        let inputs = std::slice::from_raw_parts(files, file_count);
        let mut owned = Vec::<(String, Vec<u8>)>::with_capacity(file_count);
        let mut total = 0usize;
        for input in inputs {
            if input.name.is_null() || input.data.is_null()
                || input.name_length == 0 || input.name_length > 260
                || input.data_length < 256 || input.data_length > MAX_FILE_BYTES
            { return 1; }
            let name = match std::str::from_utf8(std::slice::from_raw_parts(input.name, input.name_length)) {
                Ok(value) if !value.trim().is_empty() => value.to_owned(),
                _ => return 1,
            };
            total = match total.checked_add(input.data_length) {
                Some(value) if value <= MAX_SET_BYTES => value,
                _ => return 1,
            };
            let bytes = std::slice::from_raw_parts(input.data, input.data_length).to_vec();
            owned.push((name, bytes));
        }

        let mut graph = guest_dependency_graph::GuestDependencyGraph::new();
        for (name, bytes) in &owned {
            if graph.insert_pe_file(name, bytes).is_err() { return 2; }
        }
        let sources: Vec<guest_module_set_loader::GuestModuleSource<'_>> = owned.iter()
            .map(|(name, bytes)| guest_module_set_loader::GuestModuleSource { name, bytes })
            .collect();
        let runtime = &mut *(handle as *mut RuntimePeHandle);
        // A session owns one coherent address-space load mode. Mixing individual
        // PE maps with module-set transactions could otherwise overlap guest VA ranges.
        if !runtime.loaded.is_empty() || !runtime.module_sets.is_empty() { return 1; }
        let (loaded, addresses) = match guest_module_set_loader::load_dependency_closure_auto(
            &graph, &[root], &sources, &mut runtime.memory, 65_536, 0x0000_0001_0000_0000,
        ) {
            Ok(value) => value,
            Err(_) => return 2,
        };
        let root_key = if root.to_ascii_lowercase().ends_with(".exe") {
            root.to_ascii_lowercase()
        } else { format!("{}.exe", root.to_ascii_lowercase()) };
        let root_image = match addresses.iter().find(|item| item.name == root_key) {
            Some(value) => value,
            None => return 2,
        };
        let root_entry = loaded.modules.iter().find(|item| item.name == root_key)
            .map(|item| item.loaded.image.entry_point)
            .unwrap_or(0);
        let images: Vec<guest_pe_loader::GuestLoadedPeImage> = loaded.modules.iter()
            .map(|item| item.loaded.image.clone())
            .collect();
        let program = match dispatcher::GuestProgram::from_loaded_images(&runtime.memory, &images) {
            Ok(value) => value,
            Err(_) => {
                let _ = guest_module_set_loader::unload_dependency_closure(loaded, &mut runtime.memory);
                return 2;
            }
        };
        let summary = RuntimeModuleSetSummary {
            module_count: loaded.modules.len() as u64,
            cycle_edge_count: loaded.cycle_edges.len() as u64,
            unresolved_module_count: graph.plan([root]).map(|p| p.missing_modules.len() as u64).unwrap_or(0),
            total_file_bytes: total as u64,
            root_entry_point: root_entry,
            root_image_size: root_image.image_size,
        };
        runtime.module_sets.push(loaded);
        runtime.program = Some(program);
        std::ptr::write(output, summary);
        0
    }));
    result.unwrap_or(3)
}

/// Validate a caller-supplied Windows API-set v6 namespace without mutating a runtime.
#[no_mangle]
pub unsafe extern "C" fn surroundead_runtime_validate_api_set_namespace(
    api_set_data: *const u8,
    api_set_length: usize,
) -> i32 {
    const MAX_API_SET_BYTES: usize = 16 * 1024 * 1024;
    if api_set_data.is_null() || api_set_length < api_set_v6::API_SET_V6_HEADER_SIZE
        || api_set_length > MAX_API_SET_BYTES || api_set_length % 2 != 0
    {
        return 1;
    }
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let bytes = std::slice::from_raw_parts(api_set_data, api_set_length);
        if api_set_v6::ApiSetNamespaceV6::parse(bytes).is_ok() { 0 } else { 1 }
    }));
    result.unwrap_or(1)
}

/// Result of creating guest PEB/TEB/stack structures. No guest startup code ran.
#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
pub struct RuntimeProcessBootstrapSummary {
    pub process_id: u32,
    pub thread_id: u32,
    pub peb_base: u64,
    pub api_set_base: u64,
    pub teb_base: u64,
    pub tls_vector_base: u64,
    pub stack_base: u64,
    pub stack_size: u64,
    pub static_tls_module_count: u64,
    pub attached_tls_block_count: u64,
}

/// Create one guest process and its initial thread around a previously loaded
/// executable module set. API-set bytes must come from the caller; no synthetic
/// Windows namespace is fabricated. TLS templates are registered as a batch
/// and attached to the initial thread. This still does not invoke callbacks,
/// DllMain or the executable entry point.
///
/// Status: 0 success, 1 invalid arguments/state/limits, 2 guest bootstrap
/// rejected (session is closed to another bootstrap attempt), 3 caught panic.
#[no_mangle]
pub unsafe extern "C" fn surroundead_runtime_bootstrap_process(
    handle: *mut std::ffi::c_void,
    process_id: u32,
    thread_id: u32,
    peb_base: u64,
    api_set_base: u64,
    api_set_data: *const u8,
    api_set_length: usize,
    stack_base: u64,
    stack_size: u64,
    output: *mut RuntimeProcessBootstrapSummary,
) -> i32 {
    const MAX_API_SET_BYTES: usize = 16 * 1024 * 1024;
    const MIN_STACK_BYTES: u64 = 64 * 1024;
    const MAX_STACK_BYTES: u64 = 8 * 1024 * 1024;
    if handle.is_null() || api_set_data.is_null() || output.is_null()
        || process_id == 0 || thread_id == 0 || peb_base == 0 || api_set_base == 0
        || api_set_length < 16 || api_set_length > MAX_API_SET_BYTES
        || stack_size < MIN_STACK_BYTES || stack_size > MAX_STACK_BYTES
        || stack_size % 0x1000 != 0 || stack_base % 0x1000 != 0
    { return 1; }
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let runtime = &mut *(handle as *mut RuntimePeHandle);
        if runtime.process_bootstrap_attempted || runtime.process_runtime.is_some()
            || runtime.module_sets.len() != 1 || runtime.program.is_none()
        { return 1; }
        runtime.process_bootstrap_attempted = true;
        let namespace = std::slice::from_raw_parts(api_set_data, api_set_length);
        let mut process = guest_process::GuestProcessRuntime::new(
            0x0000_7000_0000_0000,
            guest_process::DEFAULT_GUEST_TLS_SLOTS,
            guest_tls::DEFAULT_GUEST_TLS_BASE,
        );
        let record = match process.create_process(
            process_id, peb_base, api_set_base, namespace, &mut runtime.memory,
        ) {
            Ok(value) => value,
            Err(_) => return 2,
        };
        let entry = runtime.module_sets[0].modules.iter()
            .find(|module| module.name.to_ascii_lowercase().ends_with(".exe"))
            .map(|module| module.loaded.image.entry_point)
            .unwrap_or(0);
        if entry == 0 {
            let _ = process.destroy_process(process_id, &mut runtime.memory);
            return 2;
        }
        if process.create_thread(
            process_id, thread_id, entry, stack_base, stack_size, &mut runtime.memory,
        ).is_err() {
            let _ = process.destroy_process(process_id, &mut runtime.memory);
            return 2;
        }
        let tls_count = match process.register_loaded_module_set_tls(
            &runtime.module_sets[0], &mut runtime.memory,
        ) {
            Ok(count) => count,
            Err(_) => {
                let _ = process.destroy_thread(thread_id, &mut runtime.memory);
                let _ = process.destroy_process(process_id, &mut runtime.memory);
                return 2;
            }
        };
        // TLS blocks, TLS callbacks and DLL_PROCESS_ATTACH must be one ordered
        // operation. Do not pre-attach TLS here: the lifecycle coordinator owns it.
        if process.attach_loaded_module_set(
            &runtime.module_sets[0], &mut runtime.dll_lifecycle, thread_id,
            &mut runtime.memory, runtime.program.as_ref().expect("program checked above"),
            100_000, &mut runtime.virtual_memory, &mut runtime.heaps,
        ).is_err() {
            let _ = process.destroy_thread(thread_id, &mut runtime.memory);
            let _ = process.destroy_process(process_id, &mut runtime.memory);
            return 2;
        }
        let attached = tls_count as u64;
        let thread = match process.thread(thread_id) {
            Some(value) => value,
            None => {
                let _ = process.destroy_thread(thread_id, &mut runtime.memory);
                let _ = process.destroy_process(process_id, &mut runtime.memory);
                return 2;
            }
        };
        std::ptr::write(output, RuntimeProcessBootstrapSummary {
            process_id,
            thread_id,
            peb_base: record.peb_base,
            api_set_base: record.api_set_base,
            teb_base: thread.teb.teb_base,
            tls_vector_base: thread.teb.tls_vector_base,
            stack_base,
            stack_size,
            static_tls_module_count: tls_count as u64,
            attached_tls_block_count: attached,
        });
        runtime.process_runtime = Some(process);
        runtime.initial_thread_id = Some(thread_id);
        0
    }));
    result.unwrap_or(3)
}

/// Result of one bounded attempt to enter the PE executable startup routine.
#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
pub struct RuntimeProcessStartSummary {
    /// 1 = returned to the private sentinel; 2 = unresolved external target;
    /// 3 = executable code ended; 4 = instruction budget exhausted.
    pub stop_kind: u32,
    pub reserved: u32,
    pub steps: u64,
    pub guest_rip: u64,
    pub guest_rsp: u64,
    pub guest_rax: u64,
    pub stop_target: u64,
}

/// Dispatch the already bootstrapped EXE entry point once. This is deliberately
/// separate from process bootstrap: the caller chooses when guest code begins.
/// No external target is invoked as a host pointer. An unresolved import is
/// reported as stop_kind=2, not as successful game startup.
///
/// Status: 0 = dispatch reached a bounded stop (inspect stop_kind);
/// 1 = invalid state/arguments; 2 = guest execution fault; 3 = caught panic.
#[no_mangle]
pub unsafe extern "C" fn surroundead_runtime_start_process(
    handle: *mut std::ffi::c_void,
    instruction_budget: u64,
    output: *mut RuntimeProcessStartSummary,
) -> i32 {
    const MAX_START_BUDGET: u64 = 10_000_000;
    if handle.is_null() || output.is_null()
        || instruction_budget == 0 || instruction_budget > MAX_START_BUDGET
    { return 1; }
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let runtime = &mut *(handle as *mut RuntimePeHandle);
        if runtime.process_start_attempted || runtime.process_runtime.is_none()
            || runtime.module_sets.len() != 1 || runtime.program.is_none()
        { return 1; }
        runtime.process_start_attempted = true;
        let entry = runtime.module_sets[0].modules.iter()
            .find(|module| module.name.to_ascii_lowercase().ends_with(".exe"))
            .map(|module| module.loaded.image.entry_point)
            .filter(|entry| *entry != 0);
        let Some(entry) = entry else { return 1; };
        let guest_thread_id = match runtime.initial_thread_id {
            Some(value) => value,
            None => return 1,
        };
        let process = runtime.process_runtime.as_mut().expect("checked above");
        let Some(thread) = process.thread_mut(guest_thread_id) else { return 1; };
        let gs_base = thread.teb.teb_base;
        let program = runtime.program.as_ref().expect("checked above");
        let module_set = &runtime.module_sets[0];
        let stop = match program.run_executable_entry_point_with_runtime(
            &mut thread.context, &mut runtime.memory, entry, instruction_budget,
            &module_set.win32_services, &mut runtime.virtual_memory, &mut runtime.heaps,
            &module_set.dll_registry, gs_base,
        ) {
            Ok(value) => value,
            Err(_) => return 2,
        };
        let (stop_kind, stop_target, steps) = match stop {
            dispatcher::DispatchStop::ExternalTarget { target, steps } if target == 0xFFFF_FFFF_FFFF_FFF0 =>
                (1, target, steps),
            dispatcher::DispatchStop::ExternalTarget { target, steps } => (2, target, steps),
            dispatcher::DispatchStop::CodeEnd { rip, steps } => (3, rip, steps),
            dispatcher::DispatchStop::InstructionBudgetExhausted { rip, steps } => (4, rip, steps),
        };
        runtime.process_resume_allowed = stop_kind == 4;
        std::ptr::write(output, RuntimeProcessStartSummary {
            stop_kind,
            reserved: 0,
            steps,
            guest_rip: thread.context.rip,
            guest_rsp: thread.context.gpr[4],
            guest_rax: thread.context.gpr[0],
            stop_target,
        });
        0
    }));
    result.unwrap_or(3)
}

/// Continue the initial guest thread only when the previous bounded run exhausted
/// its instruction budget while still inside mapped guest code. It never retries
/// an unresolved external import or a returned/ended process entry point.
/// Status: 0 = bounded stop (inspect summary), 1 = invalid state, 2 = guest fault,
/// 3 = caught panic.
#[no_mangle]
pub unsafe extern "C" fn surroundead_runtime_resume_process(
    handle: *mut std::ffi::c_void,
    instruction_budget: u64,
    output: *mut RuntimeProcessStartSummary,
) -> i32 {
    const MAX_RESUME_BUDGET: u64 = 10_000_000;
    if handle.is_null() || output.is_null()
        || instruction_budget == 0 || instruction_budget > MAX_RESUME_BUDGET
    { return 1; }
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let runtime = &mut *(handle as *mut RuntimePeHandle);
        if !runtime.process_start_attempted || !runtime.process_resume_allowed
            || runtime.module_sets.len() != 1 || runtime.program.is_none()
        { return 1; }
        let guest_thread_id = match runtime.initial_thread_id { Some(value) => value, None => return 1 };
        let process = match runtime.process_runtime.as_mut() { Some(value) => value, None => return 1 };
        let thread = match process.thread_mut(guest_thread_id) { Some(value) => value, None => return 1 };
        let gs_base = thread.teb.teb_base;
        let program = runtime.program.as_ref().expect("checked above");
        let module_set = &runtime.module_sets[0];
        let stop = match program.run_with_services_and_runtime_and_dll_registry_and_gs_base(
            &mut thread.context, &mut runtime.memory, instruction_budget,
            &module_set.win32_services, &mut runtime.virtual_memory, &mut runtime.heaps,
            &module_set.dll_registry, gs_base,
        ) { Ok(value) => value, Err(_) => return 2 };
        let (stop_kind, stop_target, steps) = match stop {
            dispatcher::DispatchStop::ExternalTarget { target, steps } if target == 0xFFFF_FFFF_FFFF_FFF0 =>
                (1, target, steps),
            dispatcher::DispatchStop::ExternalTarget { target, steps } => (2, target, steps),
            dispatcher::DispatchStop::CodeEnd { rip, steps } => (3, rip, steps),
            dispatcher::DispatchStop::InstructionBudgetExhausted { rip, steps } => (4, rip, steps),
        };
        runtime.process_resume_allowed = stop_kind == 4;
        std::ptr::write(output, RuntimeProcessStartSummary {
            stop_kind, reserved: 0, steps,
            guest_rip: thread.context.rip,
            guest_rsp: thread.context.gpr[4],
            guest_rax: thread.context.gpr[0],
            stop_target,
        });
        0
    }));
    result.unwrap_or(3)
}

/// Destroy the isolated guest address space and its retained import registries.
#[no_mangle]
pub unsafe extern "C" fn surroundead_runtime_destroy(handle: *mut std::ffi::c_void) {
    if !handle.is_null() {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            drop(Box::from_raw(handle as *mut RuntimePeHandle));
        }));
    }
}

/// Stable C ABI summary for the Android JNI bridge. This only reports decoder
/// metadata; it does not execute guest instructions or imply full ISA coverage.
#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
pub struct RuntimeDecodeSummary {
    pub instruction_count: u64,
    pub invalid_count: u64,
    pub control_flow_count: u64,
    pub direct_branch_count: u64,
    pub internal_branch_count: u64,
}

#[no_mangle]
pub extern "C" fn surroundead_runtime_abi_version() -> u32 { 1 }

/// Decode a bounded x64 byte range through the Rust translator library.
/// Returns 0 on success, 1 for invalid pointers/length, 2 if a panic is caught.
#[no_mangle]
pub unsafe extern "C" fn surroundead_runtime_inventory_x64(
    data: *const u8,
    length: usize,
    instruction_pointer: u64,
    output: *mut RuntimeDecodeSummary,
) -> i32 {
    if data.is_null() || output.is_null() || length == 0 || length > 16 * 1024 * 1024 {
        return 1;
    }
    let result = std::panic::catch_unwind(|| {
        let bytes = std::slice::from_raw_parts(data, length);
        let report = inventory_x64(bytes, instruction_pointer);
        std::ptr::write(output, RuntimeDecodeSummary {
            instruction_count: report.instruction_count,
            invalid_count: report.invalid_count,
            control_flow_count: report.control_flow_count,
            direct_branch_count: report.direct_branch_count,
            internal_branch_count: report.internal_branch_count,
        });
    });
    if result.is_ok() { 0 } else { 2 }
}


#[cfg(test)]
mod android_ffi_tests {
    use super::*;

    #[test]
    fn c_abi_decoder_inventory_accepts_known_x64_sequence() {
        let bytes = [0x48, 0x89, 0xD8, 0xC3]; // mov rax, rbx; ret
        let mut output = RuntimeDecodeSummary::default();
        let status = unsafe {
            surroundead_runtime_inventory_x64(bytes.as_ptr(), bytes.len(), 0x1000, &mut output)
        };
        assert_eq!(status, 0);
        assert_eq!(output.instruction_count, 2);
        assert_eq!(output.invalid_count, 0);
        assert_eq!(surroundead_runtime_abi_version(), 1);
    }

    fn minimal_import_free_pe64() -> Vec<u8> {
        let mut bytes = vec![0u8; 0x400];
        bytes[0..2].copy_from_slice(b"MZ");
        bytes[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        bytes[0x80..0x84].copy_from_slice(b"PE\0\0");
        bytes[0x84..0x86].copy_from_slice(&0x8664u16.to_le_bytes());
        bytes[0x86..0x88].copy_from_slice(&1u16.to_le_bytes());
        bytes[0x94..0x96].copy_from_slice(&240u16.to_le_bytes());
        let optional = 0x98;
        bytes[optional..optional + 2].copy_from_slice(&0x20bu16.to_le_bytes());
        bytes[optional + 16..optional + 20].copy_from_slice(&0x1000u32.to_le_bytes());
        bytes[optional + 24..optional + 32].copy_from_slice(&0x1_4000_0000u64.to_le_bytes());
        bytes[optional + 32..optional + 36].copy_from_slice(&0x1000u32.to_le_bytes());
        bytes[optional + 36..optional + 40].copy_from_slice(&0x200u32.to_le_bytes());
        bytes[optional + 56..optional + 60].copy_from_slice(&0x2000u32.to_le_bytes());
        bytes[optional + 60..optional + 64].copy_from_slice(&0x200u32.to_le_bytes());
        bytes[optional + 108..optional + 112].copy_from_slice(&16u32.to_le_bytes());
        let section = optional + 240;
        bytes[section..section + 5].copy_from_slice(b".text");
        bytes[section + 8..section + 12].copy_from_slice(&0x1000u32.to_le_bytes());
        bytes[section + 12..section + 16].copy_from_slice(&0x1000u32.to_le_bytes());
        bytes[section + 16..section + 20].copy_from_slice(&0x200u32.to_le_bytes());
        bytes[section + 20..section + 24].copy_from_slice(&0x200u32.to_le_bytes());
        bytes[section + 36..section + 40].copy_from_slice(&0x6000_0020u32.to_le_bytes());
        bytes[0x200..0x202].copy_from_slice(&[0x90, 0xC3]);
        bytes
    }

    #[test]
    fn c_abi_module_set_loads_root_transactionally_and_retains_module_registry() {
        let bytes = minimal_import_free_pe64();
        let name = b"root.exe";
        let input = RuntimeModuleFile {
            name: name.as_ptr(),
            name_length: name.len(),
            data: bytes.as_ptr(),
            data_length: bytes.len(),
        };
        let handle = surroundead_runtime_create();
        assert!(!handle.is_null());
        let mut summary = RuntimeModuleSetSummary::default();
        let status = unsafe {
            surroundead_runtime_load_module_set(
                handle, name.as_ptr(), name.len(), &input, 1, &mut summary,
            )
        };
        assert_eq!(status, 0);
        assert_eq!(summary.module_count, 1);
        assert_eq!(summary.root_entry_point, 0x1_4000_1000);
        assert_eq!(summary.root_image_size, 0x2000);
        assert_eq!(summary.total_file_bytes, bytes.len() as u64);
        let runtime = unsafe { &*(handle as *mut RuntimePeHandle) };
        assert_eq!(runtime.module_sets.len(), 1);
        assert!(runtime.program.is_some());
        assert_eq!(runtime.module_sets[0].modules.len(), 1);
        assert!(runtime.memory.region_count() > 0);
        unsafe { surroundead_runtime_destroy(handle); }
    }

    #[test]
    fn c_abi_api_set_validation_does_not_require_or_mutate_runtime() {
        let valid = minimal_api_set_namespace();
        assert_eq!(unsafe {
            surroundead_runtime_validate_api_set_namespace(valid.as_ptr(), valid.len())
        }, 0);
        let malformed = [0u8; 32];
        assert_eq!(unsafe {
            surroundead_runtime_validate_api_set_namespace(malformed.as_ptr(), malformed.len())
        }, 1);
        assert_eq!(unsafe {
            surroundead_runtime_validate_api_set_namespace(std::ptr::null(), 32)
        }, 1);
    }

    fn minimal_api_set_namespace() -> Vec<u8> {
        let mut bytes = vec![0u8; 72];
        fn put32(bytes: &mut [u8], at: usize, value: u32) {
            bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
        fn append_utf16(bytes: &mut Vec<u8>, value: &str) -> (u32, u32) {
            let offset = bytes.len() as u32;
            for unit in value.encode_utf16() { bytes.extend_from_slice(&unit.to_le_bytes()); }
            (offset, bytes.len() as u32 - offset)
        }
        put32(&mut bytes, 0, 6);
        put32(&mut bytes, 12, 1);
        put32(&mut bytes, 16, 28);
        let (name, name_len) = append_utf16(&mut bytes, "api-ms-win-core-file-l1-1-0");
        let (host, host_len) = append_utf16(&mut bytes, "kernelbase.dll");
        let size = bytes.len() as u32;
        put32(&mut bytes, 4, size);
        put32(&mut bytes, 32, name);
        put32(&mut bytes, 36, name_len);
        put32(&mut bytes, 40, name_len);
        put32(&mut bytes, 44, 52);
        put32(&mut bytes, 48, 1);
        put32(&mut bytes, 64, host);
        put32(&mut bytes, 68, host_len);
        bytes
    }

    #[test]
    fn c_abi_bootstraps_guest_process_initial_thread_and_static_tls_lifecycle() {
        let bytes = minimal_import_free_pe64();
        let name = b"root.exe";
        let input = RuntimeModuleFile {
            name: name.as_ptr(), name_length: name.len(),
            data: bytes.as_ptr(), data_length: bytes.len(),
        };
        let handle = surroundead_runtime_create();
        let mut set_summary = RuntimeModuleSetSummary::default();
        assert_eq!(unsafe {
            surroundead_runtime_load_module_set(
                handle, name.as_ptr(), name.len(), &input, 1, &mut set_summary,
            )
        }, 0);
        let api_set = minimal_api_set_namespace();
        let mut summary = RuntimeProcessBootstrapSummary::default();
        let status = unsafe {
            surroundead_runtime_bootstrap_process(
                handle, 101, 202, 0x3000_0000, 0x3100_0000,
                api_set.as_ptr(), api_set.len(), 0x3200_0000, 1024 * 1024,
                &mut summary,
            )
        };
        assert_eq!(status, 0);
        assert_eq!(summary.process_id, 101);
        assert_eq!(summary.thread_id, 202);
        assert_ne!(summary.peb_base, 0);
        assert_ne!(summary.teb_base, 0);
        assert_ne!(summary.tls_vector_base, 0);
        assert_eq!(summary.static_tls_module_count, 0);
        assert_eq!(summary.attached_tls_block_count, 0);
        let runtime = unsafe { &*(handle as *mut RuntimePeHandle) };
        let process = runtime.process_runtime.as_ref().unwrap();
        assert_eq!(process.process_count(), 1);
        assert_eq!(process.thread_count(), 1);
        assert_eq!(process.thread(202).unwrap().context.rip, set_summary.root_entry_point);
        unsafe { surroundead_runtime_destroy(handle); }
    }

    #[test]
    fn c_abi_bootstrap_rejects_invalid_api_set_without_leaking_process_structures() {
        let bytes = minimal_import_free_pe64();
        let name = b"root.exe";
        let input = RuntimeModuleFile {
            name: name.as_ptr(), name_length: name.len(),
            data: bytes.as_ptr(), data_length: bytes.len(),
        };
        let handle = surroundead_runtime_create();
        let mut set_summary = RuntimeModuleSetSummary::default();
        assert_eq!(unsafe {
            surroundead_runtime_load_module_set(
                handle, name.as_ptr(), name.len(), &input, 1, &mut set_summary,
            )
        }, 0);
        let invalid_namespace = [0u8; 32];
        let mut summary = RuntimeProcessBootstrapSummary::default();
        assert_eq!(unsafe {
            surroundead_runtime_bootstrap_process(
                handle, 11, 12, 0x3000_0000, 0x3100_0000,
                invalid_namespace.as_ptr(), invalid_namespace.len(),
                0x3200_0000, 1024 * 1024, &mut summary,
            )
        }, 2);
        let runtime = unsafe { &*(handle as *mut RuntimePeHandle) };
        assert!(runtime.process_runtime.is_none());
        assert_eq!(runtime.memory.region_size(0x3000_0000), Err(guest_memory::GuestMemoryError::UnmappedAddress));
        assert_eq!(runtime.memory.region_size(0x3200_0000), Err(guest_memory::GuestMemoryError::UnmappedAddress));
        unsafe { surroundead_runtime_destroy(handle); }
    }

    #[test]
    fn c_abi_module_set_rejects_bad_inputs_without_creating_a_session() {
        let bytes = minimal_import_free_pe64();
        let name = b"root.exe";
        let input = RuntimeModuleFile {
            name: name.as_ptr(),
            name_length: name.len(),
            data: bytes.as_ptr(),
            data_length: bytes.len(),
        };
        let handle = surroundead_runtime_create();
        let mut summary = RuntimeModuleSetSummary::default();
        let status = unsafe {
            surroundead_runtime_load_module_set(
                handle, name.as_ptr(), name.len(), &input, 0, &mut summary,
            )
        };
        assert_eq!(status, 1);
        let runtime = unsafe { &*(handle as *mut RuntimePeHandle) };
        assert!(runtime.module_sets.is_empty());
        assert_eq!(runtime.memory.region_count(), 0);
        unsafe { surroundead_runtime_destroy(handle); }
    }

    #[test]
    fn c_abi_runtime_rejects_mixed_and_repeated_address_space_load_modes() {
        let bytes = minimal_import_free_pe64();
        let name = b"root.exe";
        let input = RuntimeModuleFile {
            name: name.as_ptr(),
            name_length: name.len(),
            data: bytes.as_ptr(),
            data_length: bytes.len(),
        };

        // Module-set mode is exclusive: neither another module set nor a
        // standalone PE map may mutate the same guest address space.
        let module_handle = surroundead_runtime_create();
        let mut set_summary = RuntimeModuleSetSummary::default();
        assert_eq!(unsafe {
            surroundead_runtime_load_module_set(
                module_handle, name.as_ptr(), name.len(), &input, 1, &mut set_summary,
            )
        }, 0);
        assert_eq!(unsafe {
            surroundead_runtime_load_module_set(
                module_handle, name.as_ptr(), name.len(), &input, 1, &mut set_summary,
            )
        }, 1);
        let mut pe_summary = RuntimePeLoadSummary::default();
        assert_eq!(unsafe {
            surroundead_runtime_load_pe(
                module_handle, bytes.as_ptr(), bytes.len(), 0x1_5000_0000, &mut pe_summary,
            )
        }, 1);
        let module_runtime = unsafe { &*(module_handle as *mut RuntimePeHandle) };
        assert_eq!(module_runtime.module_sets.len(), 1);
        assert!(module_runtime.loaded.is_empty());
        unsafe { surroundead_runtime_destroy(module_handle); }

        // Standalone mode also prevents a later dependency-closure transaction.
        let pe_handle = surroundead_runtime_create();
        assert_eq!(unsafe {
            surroundead_runtime_load_pe(
                pe_handle, bytes.as_ptr(), bytes.len(), 0x1_4000_0000, &mut pe_summary,
            )
        }, 0);
        assert_eq!(unsafe {
            surroundead_runtime_load_module_set(
                pe_handle, name.as_ptr(), name.len(), &input, 1, &mut set_summary,
            )
        }, 1);
        let pe_runtime = unsafe { &*(pe_handle as *mut RuntimePeHandle) };
        assert_eq!(pe_runtime.loaded.len(), 1);
        assert!(pe_runtime.module_sets.is_empty());
        unsafe { surroundead_runtime_destroy(pe_handle); }
    }

    #[test]
    fn c_abi_pe_loader_maps_image_and_reports_guest_metadata() {
        let bytes = minimal_import_free_pe64();
        let handle = surroundead_runtime_create();
        assert!(!handle.is_null());
        let mut summary = RuntimePeLoadSummary::default();
        let status = unsafe {
            surroundead_runtime_load_pe(
                handle, bytes.as_ptr(), bytes.len(), 0x1_4000_0000, &mut summary,
            )
        };
        assert_eq!(status, 0);
        assert_eq!(summary.guest_base, 0x1_4000_0000);
        assert_eq!(summary.entry_point, 0x1_4000_1000);
        assert_eq!(summary.image_size, 0x2000);
        assert!(summary.mapped_region_count > 0);
        assert_eq!(summary.imports_bound, 1);

        // The opaque handle owns the mapped image after the load call returns.
        let runtime = unsafe { &*(handle as *mut RuntimePeHandle) };
        assert_eq!(runtime.loaded.len(), 1);
        assert!(runtime.memory.region_count() > 0);

        // A second mapping at the same guest base is rejected without losing
        // the first image retained by this persistent session.
        let second_status = unsafe {
            surroundead_runtime_load_pe(
                handle, bytes.as_ptr(), bytes.len(), 0x1_4000_0000, &mut summary,
            )
        };
        assert_eq!(second_status, 2);
        let runtime = unsafe { &*(handle as *mut RuntimePeHandle) };
        assert_eq!(runtime.loaded.len(), 1);
        assert!(runtime.memory.region_count() > 0);
        unsafe { surroundead_runtime_destroy(handle) };
    }

    #[test]
    fn c_abi_pe_loader_rejects_invalid_input_without_panicking() {
        let handle = surroundead_runtime_create();
        assert!(!handle.is_null());
        let mut summary = RuntimePeLoadSummary::default();
        assert_eq!(unsafe {
            surroundead_runtime_load_pe(
                handle, std::ptr::null(), 0, 0x1_4000_0000, &mut summary,
            )
        }, 1);
        unsafe { surroundead_runtime_destroy(handle) };
    }

    #[test]
    fn c_abi_executes_x64_against_persistent_guest_memory() {
        let handle = surroundead_runtime_create();
        assert!(!handle.is_null());
        let runtime = unsafe { &mut *(handle as *mut RuntimePeHandle) };
        let code = [
            0xC7, 0x04, 0x25, 0x00, 0x20, 0x00, 0x00,
            0x78, 0x56, 0x34, 0x12,
        ];
        runtime.memory.map(
            0x1000,
            0x1000,
            guest_memory::GuestMemoryAccess::READ_EXECUTE,
            &code,
        ).unwrap();
        runtime.memory.map(
            0x2000,
            0x1000,
            guest_memory::GuestMemoryAccess::READ_WRITE,
            &[],
        ).unwrap();

        let mut state = guest_thread::GuestCpuState::default();
        state.rip = 0x1000;
        let status = unsafe {
            surroundead_runtime_execute_x64(handle, &mut state, 1, 0)
        };
        assert_eq!(status, 0);
        assert_eq!(state.rip, 0x100B);
        let runtime = unsafe { &*(handle as *mut RuntimePeHandle) };
        assert_eq!(runtime.memory.read(0x2000, 4).unwrap(), 0x1234_5678u32.to_le_bytes());
        unsafe { surroundead_runtime_destroy(handle); }
    }

    #[cfg(feature = "unicorn-backend")]
    #[test]
    fn executes_translated_arm64_code_and_commits_guest_return_state() {
        let mut memory = guest_memory::GuestMemory::new();
        memory.map(
            0x2000,
            0x1000,
            guest_memory::GuestMemoryAccess::READ_WRITE,
            &[],
        ).unwrap();
        memory.write_u64(0x2800, 0x1_4000_1234).unwrap();

        // mov eax, 42; ret — translated to real AArch64 instructions and run
        // by the ARM64 CPU backend, with guest RSP/return state committed.
        let code = [0xB8, 0x2A, 0x00, 0x00, 0x00, 0xC3];
        let mut state = guest_thread::GuestCpuState::default();
        state.rip = 0x1_4000_1000;
        state.gpr[4] = 0x2800;
        let report = execute_translated_x64_function_arm64(
            &mut memory, &mut state, &code, 16, 0,
        ).unwrap();

        assert_eq!(report.translated_guest_instructions, 2);
        assert_eq!(report.translated_code_bytes, 8);
        assert_eq!(report.return_address, 0x1_4000_1234);
        assert_eq!(state.gpr[0], 42);
        assert_eq!(state.gpr[4], 0x2808);
        assert_eq!(state.rip, 0x1_4000_1234);
    }

    #[cfg(feature = "unicorn-backend")]
    #[test]
    fn translated_arm64_conditional_branch_preserves_x64_compare_flags() {
        let mut memory = guest_memory::GuestMemory::new();
        memory.map(0x2000, 0x1000, guest_memory::GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        memory.write_u64(0x2800, 0x1_4000_6789).unwrap();

        // mov eax,1; cmp eax,1; je +5; mov eax,2; ret
        let code = [
            0xB8, 0x01, 0x00, 0x00, 0x00,
            0x39, 0xC0,
            0x74, 0x05,
            0xB8, 0x02, 0x00, 0x00, 0x00,
            0xC3,
        ];
        let mut state = guest_thread::GuestCpuState::default();
        state.rip = 0x1_4000_3000;
        state.gpr[4] = 0x2800;
        execute_translated_x64_function_arm64(&mut memory, &mut state, &code, 32, 0).unwrap();

        assert_eq!(state.gpr[0], 1, "JE must take the translated AArch64 branch");
        assert_ne!(state.rflags & (1 << 6), 0, "x64 ZF must be restored");
        assert_eq!(state.rflags & 1, 0, "x64 CF must invert AArch64 CMP carry");
        assert_eq!(state.rip, 0x1_4000_6789);
    }

    #[cfg(feature = "unicorn-backend")]
    #[test]
    fn translated_arm64_accepts_internal_conditional_and_terminal_jump_paths() {
        let mut memory = guest_memory::GuestMemory::new();
        memory.map(0x2000, 0x1000, guest_memory::GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        memory.write_u64(0x2800, 0x1_4000_7788).unwrap();

        // JE reaches an internal JMP, which then reaches the RET at offset 2.
        let code = [0x74, 0x02, 0xC3, 0x90, 0xEB, 0xFC];
        let mut state = guest_thread::GuestCpuState::default();
        state.rip = 0x1_4000_4000;
        state.gpr[4] = 0x2800;
        state.rflags |= 1 << 6;
        let report = execute_translated_x64_function_arm64(&mut memory, &mut state, &code, 16, 0).unwrap();

        assert_eq!(report.translated_guest_instructions, 4);
        assert_eq!(report.return_address, 0x1_4000_7788);
        assert_eq!(state.rip, 0x1_4000_7788);
        assert_eq!(state.gpr[4], 0x2808);
    }

    #[cfg(feature = "unicorn-backend")]
    #[test]
    fn translated_arm64_memory_writes_are_committed_to_guest_memory() {
        let mut memory = guest_memory::GuestMemory::new();
        memory.map(0x2000, 0x1000, guest_memory::GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        memory.map(0x3000, 0x1000, guest_memory::GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        memory.write_u64(0x2800, 0x1_4000_5678).unwrap();

        // mov qword ptr [rcx], rax; ret
        let code = [0x48, 0x89, 0x01, 0xC3];
        let mut state = guest_thread::GuestCpuState::default();
        state.rip = 0x1_4000_2000;
        state.gpr[0] = 0x1122_3344_5566_7788;
        state.gpr[1] = 0x3000;
        state.gpr[4] = 0x2800;
        execute_translated_x64_function_arm64(&mut memory, &mut state, &code, 16, 0).unwrap();

        assert_eq!(memory.read_u64(0x3000).unwrap(), 0x1122_3344_5566_7788);
        assert_eq!(state.rip, 0x1_4000_5678);
        assert_eq!(state.gpr[4], 0x2808);
    }

    #[test]
    fn c_abi_decoder_inventory_rejects_null_and_oversized_inputs() {
        let mut output = RuntimeDecodeSummary::default();
        assert_eq!(unsafe {
            surroundead_runtime_inventory_x64(std::ptr::null(), 4, 0x1000, &mut output)
        }, 1);
        let bytes = [0x90u8];
        assert_eq!(unsafe {
            surroundead_runtime_inventory_x64(bytes.as_ptr(), 16 * 1024 * 1024 + 1, 0x1000, &mut output)
        }, 1);
    }
    #[test]
    fn c_abi_load_bootstrap_and_start_executable_entry_end_to_end() {
        let bytes = minimal_import_free_pe64(); // entry bytes are NOP; RET
        let name = b"root.exe";
        let input = RuntimeModuleFile {
            name: name.as_ptr(),
            name_length: name.len(),
            data: bytes.as_ptr(),
            data_length: bytes.len(),
        };
        let handle = surroundead_runtime_create();
        assert!(!handle.is_null());

        let mut module_summary = RuntimeModuleSetSummary::default();
        assert_eq!(unsafe {
            surroundead_runtime_load_module_set(
                handle, name.as_ptr(), name.len(), &input, 1, &mut module_summary,
            )
        }, 0);

        let api_set = minimal_api_set_namespace();
        let mut bootstrap_summary = RuntimeProcessBootstrapSummary::default();
        assert_eq!(unsafe {
            surroundead_runtime_bootstrap_process(
                handle, 501, 502, 0x3000_0000, 0x3100_0000,
                api_set.as_ptr(), api_set.len(), 0x3200_0000, 1024 * 1024,
                &mut bootstrap_summary,
            )
        }, 0);

        let mut start_summary = RuntimeProcessStartSummary::default();
        assert_eq!(unsafe {
            surroundead_runtime_start_process(handle, 1, &mut start_summary)
        }, 0);
        assert_eq!(start_summary.stop_kind, 4, "one instruction must stop between NOP and RET");
        assert_eq!(start_summary.steps, 1);
        assert_eq!(start_summary.guest_rip, module_summary.root_entry_point + 1);

        // Resume continues the retained initial thread and consumes RET exactly once.
        assert_eq!(unsafe {
            surroundead_runtime_resume_process(handle, 8, &mut start_summary)
        }, 0);
        assert_eq!(start_summary.stop_kind, 1, "RET must return to the private sentinel");
        assert_eq!(start_summary.steps, 1);
        assert_eq!(start_summary.guest_rip, 0xFFFF_FFFF_FFFF_FFF0);
        assert_eq!(start_summary.guest_rsp, bootstrap_summary.stack_base + bootstrap_summary.stack_size - 0x20);

        // A returned entry point cannot be resumed or dispatched a second time.
        assert_eq!(unsafe {
            surroundead_runtime_resume_process(handle, 8, &mut start_summary)
        }, 1);
        assert_eq!(unsafe {
            surroundead_runtime_start_process(handle, 8, &mut start_summary)
        }, 1);
        unsafe { surroundead_runtime_destroy(handle); }
    }

}

/// Android builds omit Unicorn until its native C backend is cross-built for ARM64.
/// Keep the ABI stable and fail closed instead of claiming guest execution.
#[cfg(not(feature = "unicorn-backend"))]
#[no_mangle]
pub unsafe extern "C" fn surroundead_runtime_execute_x64(
    _handle: *mut std::ffi::c_void,
    _state: *mut guest_thread::GuestCpuState,
    _max_instructions: u64,
    _timeout_micros: u64,
) -> i32 {
    4 // execution backend unavailable in this build
}

/// Stable C ABI when the optional Unicorn CPU backends are disabled.
#[cfg(not(feature = "unicorn-backend"))]
#[no_mangle]
pub unsafe extern "C" fn surroundead_runtime_execute_translated_arm64(
    _handle: *mut std::ffi::c_void,
    _state: *mut guest_thread::GuestCpuState,
    _x64_code: *const u8,
    _x64_code_length: usize,
    _max_guest_instructions: u64,
    _timeout_micros: u64,
) -> i32 {
    4 // translated ARM64 execution backend unavailable in this build
}
