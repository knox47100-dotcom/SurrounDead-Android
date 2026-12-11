//! Guest-side registration and lookup of Windows x64 .pdata / UNWIND_INFO.
//!
//! This stores validated unwind metadata and applies the supported Windows x64
//! frame-unwind operations to guest register/stack state. It is not a complete
//! Windows unwinder: only common ADD/LEA + POP + RET/JMP epilogue suffixes are
//! simulated; other epilogue forms, all version-2 epilogue scopes, ContextPointers,
//! SEH dispatch, and language-specific exception personalities remain unsupported.
use std::collections::{BTreeMap, BTreeSet};
use iced_x86::{Decoder, DecoderOptions, Mnemonic, OpKind, Register};

use crate::{parse_runtime_function_table_report, RuntimeFunction};
use crate::unwind_info::{parse_unwind_info, UnwindError, UnwindInfo};
use crate::guest_memory::{GuestMemory, GuestMemoryError};
use crate::guest_thread::{GuestThreadContext, ThreadExecutionError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuestUnwindError {
    EmptyModule,
    DuplicateModule(u64),
    UnknownModule(u64),
    NoFunctionForIp(u64),
    TruncatedTable,
    InvalidTable,
    OverlappingFunctions,
    FunctionOutsideImage,
    InvalidUnwindInfo { rva: u32, error: UnwindError },
    InvalidChainTarget { rva: u32 },
    InvalidChainFrameState { rva: u32 },
    AddressOverflow,
    UnsupportedUnwindOperation(u8),
    InvalidSavedRegister(u8),
    ChainedUnwindUnsupported,
    ChainedUnwindCycle,
    ChainedUnwindDepthExceeded,
    XmmContextRequired,
    InvalidXmmRegister(u8),
    UnsupportedEpilogue,
    Memory(GuestMemoryError),
    Thread(ThreadExecutionError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestUnwindFunction {
    pub function: RuntimeFunction,
    pub info: UnwindInfo,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestXmmContext { pub xmm: [u128; 16] }

impl Default for GuestXmmContext { fn default() -> Self { Self { xmm: [0; 16] } } }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuestLanguageHandlerKind { Exception, Unwind, ExceptionAndUnwind }

/// Result of one supervisor-side Windows x64 virtual-unwind operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuestVirtualUnwindResult {
    pub image_base: u64,
    pub function: RuntimeFunction,
    pub return_address: u64,
    /// Undefined by Windows while ControlPc is in an epilogue.
    pub establisher_frame: Option<u64>,
    pub language_handler: Option<GuestLanguageHandler>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuestLanguageHandler {
    pub module_id: u64,
    pub function_begin_rva: u32,
    pub handler_address: u64,
    /// Guest pointer to the scope/personality data following the handler RVA.
    pub handler_data_address: u64,
    pub kind: GuestLanguageHandlerKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestUnwindModule {
    pub module_id: u64,
    pub image_base: u64,
    pub image_size: usize,
    /// RVA of the original IMAGE_DIRECTORY_ENTRY_EXCEPTION table (.pdata).
    pub pdata_rva: u32,
    pub functions: Vec<GuestUnwindFunction>,
}

#[derive(Debug, Default, Clone)]
pub struct GuestUnwindRegistry {
    modules: BTreeMap<u64, GuestUnwindModule>,
}

impl GuestUnwindRegistry {
    pub fn new() -> Self { Self::default() }
    pub fn module_count(&self) -> usize { self.modules.len() }
    pub fn module(&self, module_id: u64) -> Option<&GuestUnwindModule> { self.modules.get(&module_id) }

    pub fn register_module(
        &mut self,
        module_id: u64,
        image_base: u64,
        image: &[u8],
        pdata: &[u8],
        max_functions: usize,
        max_unwind_codes: usize,
    ) -> Result<&GuestUnwindModule, GuestUnwindError> {
        self.register_module_at(module_id, image_base, image, 0, pdata, max_functions, max_unwind_codes)
    }

    /// Register validated unwind records while retaining their real guest .pdata
    /// location. This lets an ABI bridge return a guest RUNTIME_FUNCTION pointer
    /// instead of leaking a host address or a copied temporary record.
    pub fn register_module_at(
        &mut self,
        module_id: u64,
        image_base: u64,
        image: &[u8],
        pdata_rva: u32,
        pdata: &[u8],
        max_functions: usize,
        max_unwind_codes: usize,
    ) -> Result<&GuestUnwindModule, GuestUnwindError> {
        if image.is_empty() || pdata.is_empty() { return Err(GuestUnwindError::EmptyModule); }
        let pdata_end = u64::from(pdata_rva).checked_add(pdata.len() as u64)
            .ok_or(GuestUnwindError::AddressOverflow)?;
        if pdata_end > image.len() as u64 { return Err(GuestUnwindError::FunctionOutsideImage); }
        if self.modules.contains_key(&module_id) { return Err(GuestUnwindError::DuplicateModule(module_id)); }
        image_base.checked_add(image.len() as u64).ok_or(GuestUnwindError::AddressOverflow)?;

        let report = parse_runtime_function_table_report(pdata, max_functions);
        if report.truncated || report.trailing_bytes != 0 { return Err(GuestUnwindError::TruncatedTable); }
        if report.invalid_records != 0 || report.records_examined != report.entries.len() {
            return Err(GuestUnwindError::InvalidTable);
        }
        if report.overlapping_records != 0 { return Err(GuestUnwindError::OverlappingFunctions); }

        let mut functions = Vec::with_capacity(report.entries.len());
        let mut previous_end = 0u32;
        for function in report.entries {
            if function.begin_rva < previous_end { return Err(GuestUnwindError::OverlappingFunctions); }
            if function.end_rva as u64 > image.len() as u64
                || function.unwind_info_rva as u64 >= image.len() as u64 {
                return Err(GuestUnwindError::FunctionOutsideImage);
            }
            let info = parse_unwind_info(image, function.unwind_info_rva as usize, max_unwind_codes)
                .map_err(|error| GuestUnwindError::InvalidUnwindInfo { rva: function.unwind_info_rva, error })?;
            previous_end = function.end_rva;
            functions.push(GuestUnwindFunction { function, info });
        }

        // Chained UNWIND_INFO must reference an exact registered runtime-function
        // record in this image; do not follow unchecked RVAs at exception time.
        for entry in &functions {
            if let Some(chain) = entry.info.chained_function {
                let found = functions.iter().any(|candidate| {
                    candidate.function.begin_rva == chain.begin_rva
                        && candidate.function.end_rva == chain.end_rva
                        && candidate.function.unwind_info_rva == chain.unwind_info_rva
                });
                if !found { return Err(GuestUnwindError::InvalidChainTarget { rva: chain.unwind_info_rva }); }
            }
        }

        // Windows requires chained records to preserve the primary frame
        // register/offset. Validate the full chain now, not during exception
        // dispatch, and reject cycles or pathological chains at registration.
        const MAX_REGISTERED_CHAIN_DEPTH: usize = 32;
        for entry in &functions {
            let mut current = entry;
            let mut visited = BTreeSet::new();
            for depth in 0..MAX_REGISTERED_CHAIN_DEPTH {
                let identity = (current.function.begin_rva, current.function.end_rva,
                    current.function.unwind_info_rva);
                if !visited.insert(identity) {
                    return Err(GuestUnwindError::ChainedUnwindCycle);
                }
                let Some(chain) = current.info.chained_function else { break; };
                let parent = functions.iter().find(|candidate| {
                    candidate.function.begin_rva == chain.begin_rva
                        && candidate.function.end_rva == chain.end_rva
                        && candidate.function.unwind_info_rva == chain.unwind_info_rva
                }).ok_or(GuestUnwindError::InvalidChainTarget { rva: chain.unwind_info_rva })?;
                if current.info.frame_register != parent.info.frame_register
                    || current.info.frame_offset != parent.info.frame_offset {
                    return Err(GuestUnwindError::InvalidChainFrameState {
                        rva: current.function.unwind_info_rva,
                    });
                }
                if depth + 1 == MAX_REGISTERED_CHAIN_DEPTH {
                    return Err(GuestUnwindError::ChainedUnwindDepthExceeded);
                }
                current = parent;
            }
        }

        let module = GuestUnwindModule { module_id, image_base, image_size: image.len(), pdata_rva, functions };
        self.modules.insert(module_id, module);
        Ok(self.modules.get(&module_id).expect("module inserted"))
    }

    /// Return validated EHANDLER/UHANDLER metadata for the function containing IP.
    /// This identifies a guest handler address; it does not execute or emulate SEH.
    pub fn language_handler_for_ip(&self, instruction_pointer: u64) -> Option<GuestLanguageHandler> {
        let (module, entry) = self.lookup(instruction_pointer)?;
        let control_offset = u32::try_from(instruction_pointer.checked_sub(module.image_base)?).ok()?
            .checked_sub(entry.function.begin_rva)?;
        // Windows does not invoke a language handler while the instruction
        // pointer is still in the function prologue.
        if control_offset <= u32::from(entry.info.prolog_size) {
            return None;
        }
        let rva = entry.info.handler_or_chain_rva?;
        let kind = match entry.info.flags & 3 {
            1 => GuestLanguageHandlerKind::Exception,
            2 => GuestLanguageHandlerKind::Unwind,
            3 => GuestLanguageHandlerKind::ExceptionAndUnwind,
            _ => return None,
        };
        Some(GuestLanguageHandler {
            module_id: module.module_id,
            function_begin_rva: entry.function.begin_rva,
            handler_address: module.image_base.checked_add(u64::from(rva))?,
            handler_data_address: module.image_base.checked_add(u64::from(entry.info.handler_data_rva?))?,
            kind,
        })
    }

    /// Windows RtlLookupFunctionEntry-style lookup over the validated guest .pdata registry.
    /// Returns a copied RUNTIME_FUNCTION record and the guest image base; no host pointer
    /// or reference into untrusted PE bytes escapes the registry.
    pub fn rtl_lookup_function_entry(&self, control_pc: u64) -> Option<(RuntimeFunction, u64)> {
        let (module, entry) = self.lookup(control_pc)?;
        Some((entry.function, module.image_base))
    }

    /// Guest virtual address of the matching 12-byte RUNTIME_FUNCTION entry in
    /// the original mapped .pdata table, suitable for the Windows x64 ABI.
    pub fn rtl_lookup_function_entry_address(&self, control_pc: u64) -> Option<(u64, u64)> {
        let (module, entry) = self.lookup(control_pc)?;
        let index = module.functions.iter().position(|candidate|
            candidate.function == entry.function)?;
        let byte_offset = u64::try_from(index).ok()?.checked_mul(12)?;
        let address = module.image_base
            .checked_add(u64::from(module.pdata_rva))?
            .checked_add(byte_offset)?;
        Some((address, module.image_base))
    }

    /// Compute the x64 establisher-frame value for a supplied guest register set.
    /// For a body PC this is RSP when no frame register is declared, otherwise
    /// the frame register minus the encoded 16-byte-scaled frame offset.
    pub fn establisher_frame_for_ip(&self, control_pc: u64, gpr: &[u64; 16]) -> Option<u64> {
        let (module, entry) = self.lookup(control_pc)?;
        let register = usize::from(entry.info.frame_register);
        if register == 0 {
            return Some(gpr[4]);
        }
        let control_offset = u32::try_from(control_pc.checked_sub(module.image_base)?).ok()?
            .checked_sub(entry.function.begin_rva)?;
        let frame_register_is_established = entry.info.codes.iter()
            .find(|code| code.operation == 3)
            .map(|code| control_offset >= u32::from(code.code_offset))
            .unwrap_or(true);
        if !frame_register_is_established {
            return Some(gpr[4]);
        }
        let displacement = u64::from(entry.info.frame_offset).checked_mul(16)?;
        gpr.get(register)?.checked_sub(displacement)
    }

    /// Supervisor-side RtlVirtualUnwind equivalent for the supported x64 unwind
    /// operations. Restores integer and nonvolatile XMM state transactionally and
    /// returns the validated language-handler address, if this frame declares one.
    /// Language-handler execution / MSVC personality dispatch remains a separate step.
    pub fn rtl_virtual_unwind(
        &self,
        thread: &mut GuestThreadContext,
        memory: &GuestMemory,
    ) -> Result<GuestVirtualUnwindResult, GuestUnwindError> {
        let (module, entry) = self.lookup(thread.rip)
            .ok_or(GuestUnwindError::NoFunctionForIp(thread.rip))?;
        let image_base = module.image_base;
        let function = entry.function;
        if let Some(return_address) = try_unwind_epilogue(thread, image_base, entry, memory)? {
            return Ok(GuestVirtualUnwindResult {
                image_base,
                function,
                return_address,
                establisher_frame: None,
                language_handler: None,
            });
        }
        let establisher_frame = self.establisher_frame_for_ip(thread.rip, &thread.gpr);
        let handler = self.language_handler_for_ip(thread.rip);
        let mut xmm = GuestXmmContext::default();
        for index in 0..16 {
            xmm.xmm[index] = u128::from_le_bytes(
                thread.ymm[index][..16].try_into().expect("XMM low half has fixed size")
            );
        }
        let return_address = self.unwind_one_frame_with_simd(thread, &mut xmm, memory)?;
        for index in 0..16 {
            thread.ymm[index][..16].copy_from_slice(&xmm.xmm[index].to_le_bytes());
        }
        Ok(GuestVirtualUnwindResult {
            image_base,
            function,
            return_address,
            establisher_frame,
            language_handler: handler,
        })
    }

    pub fn lookup(&self, instruction_pointer: u64) -> Option<(&GuestUnwindModule, &GuestUnwindFunction)> {
        for module in self.modules.values() {
            let Some(offset) = instruction_pointer.checked_sub(module.image_base) else { continue; };
            if offset >= module.image_size as u64 { continue; }
            let rva = u32::try_from(offset).ok()?;
            let index = module.functions.partition_point(|entry| entry.function.begin_rva <= rva);
            if index == 0 { continue; }
            let function = &module.functions[index - 1];
            if rva < function.function.end_rva { return Some((module, function)); }
        }
        None
    }

    /// Apply one Windows x64 frame unwind for the validated operations currently
    /// implemented (integer saves, stack allocation, chained records, machine
    /// frames and optional XMM saves). The thread context is committed only if
    /// the whole frame succeeds. Language-handler dispatch remains separate.
    pub fn unwind_one_frame(
        &self,
        thread: &mut GuestThreadContext,
        memory: &GuestMemory,
    ) -> Result<u64, GuestUnwindError> {
        self.unwind_one_frame_internal(thread, None, memory)
    }

    /// Unwind a frame while restoring the Windows nonvolatile XMM6-XMM15 bank.
    pub fn unwind_one_frame_with_simd(
        &self,
        thread: &mut GuestThreadContext,
        simd: &mut GuestXmmContext,
        memory: &GuestMemory,
    ) -> Result<u64, GuestUnwindError> {
        self.unwind_one_frame_internal(thread, Some(simd), memory)
    }

    fn unwind_one_frame_internal(
        &self,
        thread: &mut GuestThreadContext,
        simd: Option<&mut GuestXmmContext>,
        memory: &GuestMemory,
    ) -> Result<u64, GuestUnwindError> {
        const MAX_CHAIN_DEPTH: usize = 32;
        let (module, initial) = self.lookup(thread.rip)
            .ok_or(GuestUnwindError::NoFunctionForIp(thread.rip))?;
        let module_id = module.module_id;
        let image_base = module.image_base;
        let mut next = thread.clone();
        let mut next_simd = simd.as_deref().cloned();
        let mut machine_frame_return = None;
        let mut current = initial;
        let mut control_offset = u32::try_from(thread.rip - image_base)
            .map_err(|_| GuestUnwindError::AddressOverflow)?
            .saturating_sub(current.function.begin_rva);
        let mut visited = BTreeSet::new();

        for depth in 0..MAX_CHAIN_DEPTH {
            let identity = (current.function.begin_rva, current.function.end_rva,
                current.function.unwind_info_rva);
            if !visited.insert(identity) {
                return Err(GuestUnwindError::ChainedUnwindCycle);
            }
            apply_unwind_codes(
                &current.info, control_offset, &mut next, &mut next_simd,
                &mut machine_frame_return, memory,
            )?;

            let Some(chain) = current.info.chained_function else { break; };
            if depth + 1 == MAX_CHAIN_DEPTH {
                return Err(GuestUnwindError::ChainedUnwindDepthExceeded);
            }
            let module = self.modules.get(&module_id)
                .ok_or(GuestUnwindError::UnknownModule(module_id))?;
            current = module.functions.iter().find(|candidate| {
                candidate.function.begin_rva == chain.begin_rva
                    && candidate.function.end_rva == chain.end_rva
                    && candidate.function.unwind_info_rva == chain.unwind_info_rva
            }).ok_or(GuestUnwindError::InvalidChainTarget { rva: chain.unwind_info_rva })?;
            // A chained record describes the parent function's unwind state.
            // Its prolog is assumed complete once execution has reached the
            // chained fragment; apply every parent unwind operation.
            control_offset = u32::from(current.info.prolog_size);
        }

        let return_address = if let Some(machine_rip) = machine_frame_return {
            machine_rip
        } else {
            let address = memory.read_u64(next.gpr[4]).map_err(GuestUnwindError::Memory)?;
            advance_rsp(&mut next, 8)?;
            address
        };
        next.rip = return_address;
        *thread = next;
        if let (Some(target), Some(restored)) = (simd, next_simd) { *target = restored; }
        Ok(return_address)
    }

    /// Unwind a bounded sequence of guest frames until IP leaves registered
    /// function metadata or max_frames is reached.
    pub fn unwind_stack(
        &self, thread: &mut GuestThreadContext, memory: &GuestMemory, max_frames: usize,
    ) -> Result<Vec<u64>, GuestUnwindError> {
        let mut returns = Vec::new();
        for _ in 0..max_frames {
            if self.lookup(thread.rip).is_none() { break; }
            returns.push(self.unwind_one_frame(thread, memory)?);
        }
        Ok(returns)
    }

    /// SIMD-aware bounded stack unwind for frames that save XMM6-XMM15.
    pub fn unwind_stack_with_simd(
        &self, thread: &mut GuestThreadContext, simd: &mut GuestXmmContext,
        memory: &GuestMemory, max_frames: usize,
    ) -> Result<Vec<u64>, GuestUnwindError> {
        let mut returns = Vec::new();
        for _ in 0..max_frames {
            if self.lookup(thread.rip).is_none() { break; }
            returns.push(self.unwind_one_frame_with_simd(thread, simd, memory)?);
        }
        Ok(returns)
    }

    pub fn unregister_module(&mut self, module_id: u64) -> Result<GuestUnwindModule, GuestUnwindError> {
        self.modules.remove(&module_id).ok_or(GuestUnwindError::UnknownModule(module_id))
    }
}

fn guest_gpr_index(register: Register) -> Option<usize> {
    Some(match register {
        Register::RAX => 0, Register::RCX => 1, Register::RDX => 2, Register::RBX => 3,
        Register::RSP => 4, Register::RBP => 5, Register::RSI => 6, Register::RDI => 7,
        Register::R8 => 8, Register::R9 => 9, Register::R10 => 10, Register::R11 => 11,
        Register::R12 => 12, Register::R13 => 13, Register::R14 => 14, Register::R15 => 15,
        _ => return None,
    })
}

fn add_signed(base: u64, displacement: i64) -> Option<u64> {
    if displacement >= 0 { base.checked_add(displacement as u64) }
    else { base.checked_sub(displacement.unsigned_abs()) }
}

/// Recognize and simulate the remaining suffix of a legal Windows x64 epilogue.
/// Returns None when the current PC does not begin a recognized epilogue.
fn try_unwind_epilogue(
    thread: &mut GuestThreadContext,
    image_base: u64,
    entry: &GuestUnwindFunction,
    memory: &GuestMemory,
) -> Result<Option<u64>, GuestUnwindError> {
    let start = thread.rip;
    let function_start = image_base.checked_add(u64::from(entry.function.begin_rva))
        .ok_or(GuestUnwindError::AddressOverflow)?;
    let function_end = image_base.checked_add(u64::from(entry.function.end_rva))
        .ok_or(GuestUnwindError::AddressOverflow)?;
    if start < function_start || start >= function_end { return Ok(None); }
    let available = usize::try_from((function_end - start).min(64))
        .map_err(|_| GuestUnwindError::AddressOverflow)?;
    let bytes = memory.read(start, available).map_err(GuestUnwindError::Memory)?;
    let mut decoder = Decoder::with_ip(64, &bytes, start, DecoderOptions::NONE);
    let mut next = thread.clone();
    let mut began = false;
    let mut stack_adjusted = false;
    let mut popped = false;

    for _ in 0..16 {
        if !decoder.can_decode() { break; }
        let instruction = decoder.decode();
        if instruction.is_invalid() || instruction.len() == 0 {
            return if began { Err(GuestUnwindError::UnsupportedEpilogue) } else { Ok(None) };
        }
        let is_terminal = instruction.mnemonic() == Mnemonic::Ret || instruction.mnemonic() == Mnemonic::Jmp;
        match instruction.mnemonic() {
            Mnemonic::Add if !stack_adjusted && !popped
                && instruction.op_count() == 2
                && instruction.op0_kind() == OpKind::Register
                && instruction.op0_register() == Register::RSP
                && matches!(instruction.op1_kind(), OpKind::Immediate8to64 | OpKind::Immediate32to64) =>
            {
                let amount = if instruction.op1_kind() == OpKind::Immediate8to64 {
                    instruction.immediate8to64()
                } else { instruction.immediate32to64() };
                if amount <= 0 {
                    return if began { Err(GuestUnwindError::UnsupportedEpilogue) } else { Ok(None) };
                }
                began = true;
                stack_adjusted = true;
                let rsp = next.gpr[4].checked_add(amount as u64)
                    .ok_or(GuestUnwindError::AddressOverflow)?;
                next.write_gpr_value(4, rsp, 64).map_err(GuestUnwindError::Thread)?;
            }
            Mnemonic::Lea if !stack_adjusted && !popped
                && instruction.op_count() == 2
                && instruction.op0_kind() == OpKind::Register
                && instruction.op0_register() == Register::RSP
                && instruction.op1_kind() == OpKind::Memory
                && instruction.memory_index() == Register::None =>
            {
                let Some(base_index) = guest_gpr_index(instruction.memory_base()) else {
                    return Ok(None);
                };
                let rsp = add_signed(next.gpr[base_index], instruction.memory_displacement64() as i64)
                    .ok_or(GuestUnwindError::AddressOverflow)?;
                began = true;
                stack_adjusted = true;
                next.write_gpr_value(4, rsp, 64).map_err(GuestUnwindError::Thread)?;
            }
            Mnemonic::Pop if !is_terminal && instruction.op_count() == 1
                && instruction.op0_kind() == OpKind::Register =>
            {
                let Some(register) = guest_gpr_index(instruction.op0_register()) else {
                    return Ok(None);
                };
                if register == 4 {
                    return Err(GuestUnwindError::UnsupportedEpilogue);
                }
                began = true;
                popped = true;
                let value = memory.read_u64(next.gpr[4]).map_err(GuestUnwindError::Memory)?;
                let rsp = next.gpr[4].checked_add(8).ok_or(GuestUnwindError::AddressOverflow)?;
                next.write_gpr_value(4, rsp, 64).map_err(GuestUnwindError::Thread)?;
                next.gpr[register] = value;
            }
            Mnemonic::Ret => {
                if instruction.op_count() > 1 { return Err(GuestUnwindError::UnsupportedEpilogue); }
                let return_address = memory.read_u64(next.gpr[4]).map_err(GuestUnwindError::Memory)?;
                let extra = if instruction.op_count() == 1 {
                    if instruction.op0_kind() != OpKind::Immediate16 {
                        return Err(GuestUnwindError::UnsupportedEpilogue);
                    }
                    u64::from(instruction.immediate16())
                } else { 0 };
                let rsp = next.gpr[4].checked_add(8).and_then(|v| v.checked_add(extra))
                    .ok_or(GuestUnwindError::AddressOverflow)?;
                next.write_gpr_value(4, rsp, 64).map_err(GuestUnwindError::Thread)?;
                next.rip = return_address;
                *thread = next;
                return Ok(Some(return_address));
            }
            Mnemonic::Jmp => {
                let target = match instruction.op0_kind() {
                    OpKind::NearBranch16 | OpKind::NearBranch32 | OpKind::NearBranch64 =>
                        instruction.near_branch_target(),
                    OpKind::Register => {
                        let index = guest_gpr_index(instruction.op0_register())
                            .ok_or(GuestUnwindError::UnsupportedEpilogue)?;
                        next.gpr[index]
                    }
                    OpKind::Memory if instruction.memory_index() == Register::None => {
                        let base = if instruction.memory_base() == Register::RIP {
                            instruction.next_ip()
                        } else if let Some(index) = guest_gpr_index(instruction.memory_base()) {
                            next.gpr[index]
                        } else {
                            return Ok(None);
                        };
                        let address = add_signed(base, instruction.memory_displacement64() as i64)
                            .ok_or(GuestUnwindError::AddressOverflow)?;
                        memory.read_u64(address).map_err(GuestUnwindError::Memory)?
                    }
                    _ => return Ok(None),
                };
                if target >= function_start && target < function_end {
                    return if began { Err(GuestUnwindError::UnsupportedEpilogue) } else { Ok(None) };
                }
                next.rip = target;
                *thread = next;
                return Ok(Some(target));
            }
            _ => return Ok(None),
        }
    }
    if began { Err(GuestUnwindError::UnsupportedEpilogue) } else { Ok(None) }
}

fn apply_unwind_codes(
    info: &UnwindInfo,
    control_offset: u32,
    next: &mut GuestThreadContext,
    next_simd: &mut Option<GuestXmmContext>,
    machine_frame_return: &mut Option<u64>,
    memory: &GuestMemory,
) -> Result<(), GuestUnwindError> {
    for code in &info.codes {
        if control_offset < u32::from(code.code_offset) { continue; }
        match code.operation {
            0 => {
                validate_nonvolatile_register(code.info)?;
                let value = memory.read_u64(next.gpr[4]).map_err(GuestUnwindError::Memory)?;
                next.gpr[usize::from(code.info)] = value;
                advance_rsp(next, 8)?;
            }
            1 => {
                let size = if code.info == 0 {
                    u64::from(code.extra) * 8
                } else if code.info == 1 {
                    u64::from(code.extra)
                } else {
                    return Err(GuestUnwindError::UnsupportedUnwindOperation(code.operation));
                };
                advance_rsp(next, size)?;
            }
            2 => advance_rsp(next, u64::from(code.info) * 8 + 8)?,
            3 => {
                validate_nonvolatile_register(info.frame_register)?;
                let reg = usize::from(info.frame_register);
                let frame = *next.gpr.get(reg)
                    .ok_or(GuestUnwindError::InvalidSavedRegister(info.frame_register))?;
                let displacement = u64::from(info.frame_offset) * 16;
                let rsp = frame.checked_sub(displacement).ok_or(GuestUnwindError::AddressOverflow)?;
                next.write_gpr_value(4, rsp, 64).map_err(GuestUnwindError::Thread)?;
            }
            4 | 5 => {
                validate_nonvolatile_register(code.info)?;
                let displacement = if code.operation == 4 {
                    u64::from(code.extra) * 8
                } else { u64::from(code.extra) };
                let base = unwind_frame_base(info, next)?;
                let address = base.checked_add(displacement)
                    .ok_or(GuestUnwindError::AddressOverflow)?;
                next.gpr[usize::from(code.info)] =
                    memory.read_u64(address).map_err(GuestUnwindError::Memory)?;
            }
            8 | 9 => {
                if !(6..=15).contains(&code.info) {
                    return Err(GuestUnwindError::InvalidXmmRegister(code.info));
                }
                let xmm = next_simd.as_mut().ok_or(GuestUnwindError::XmmContextRequired)?;
                let displacement = if code.operation == 8 {
                    u64::from(code.extra).checked_mul(16).ok_or(GuestUnwindError::AddressOverflow)?
                } else { u64::from(code.extra) };
                let base = unwind_frame_base(info, next)?;
                let address = base.checked_add(displacement)
                    .ok_or(GuestUnwindError::AddressOverflow)?;
                let bytes = memory.read(address, 16).map_err(GuestUnwindError::Memory)?;
                let mut value = [0u8; 16];
                value.copy_from_slice(&bytes);
                xmm.xmm[usize::from(code.info)] = u128::from_le_bytes(value);
            }
            10 => {
                let offset = match code.info {
                    0 => 0u64, 1 => 8u64,
                    _ => return Err(GuestUnwindError::UnsupportedUnwindOperation(code.operation)),
                };
                let rip_address = next.gpr[4].checked_add(offset)
                    .ok_or(GuestUnwindError::AddressOverflow)?;
                let rsp_address = rip_address.checked_add(24)
                    .ok_or(GuestUnwindError::AddressOverflow)?;
                let machine_rip = memory.read_u64(rip_address).map_err(GuestUnwindError::Memory)?;
                let flags_address = rip_address.checked_add(16).ok_or(GuestUnwindError::AddressOverflow)?;
                let flags_bytes = memory.read(flags_address, 4).map_err(GuestUnwindError::Memory)?;
                let machine_flags = u32::from_le_bytes(flags_bytes.try_into().unwrap());
                let machine_rsp = memory.read_u64(rsp_address).map_err(GuestUnwindError::Memory)?;
                next.rflags = u64::from(machine_flags);
                next.write_gpr_value(4, machine_rsp, 64).map_err(GuestUnwindError::Thread)?;
                *machine_frame_return = Some(machine_rip);
            }
            _ => return Err(GuestUnwindError::UnsupportedUnwindOperation(code.operation)),
        }
    }
    Ok(())
}

fn unwind_frame_base(info: &UnwindInfo, thread: &GuestThreadContext) -> Result<u64, GuestUnwindError> {
    if info.frame_register == 0 {
        return Ok(thread.gpr[4]);
    }
    validate_nonvolatile_register(info.frame_register)?;
    let frame = thread.gpr[usize::from(info.frame_register)];
    let displacement = u64::from(info.frame_offset) * 16;
    frame.checked_sub(displacement).ok_or(GuestUnwindError::AddressOverflow)
}

fn validate_nonvolatile_register(register: u8) -> Result<(), GuestUnwindError> {
    if matches!(register, 3 | 5 | 6 | 7 | 12 | 13 | 14 | 15) {
        Ok(())
    } else {
        Err(GuestUnwindError::InvalidSavedRegister(register))
    }
}

fn advance_rsp(thread: &mut GuestThreadContext, amount: u64) -> Result<(), GuestUnwindError> {
    let rsp = thread.gpr[4].checked_add(amount).ok_or(GuestUnwindError::AddressOverflow)?;
    thread.write_gpr_value(4, rsp, 64).map_err(GuestUnwindError::Thread)
}


/// One validated MSVC x64 SCOPE_TABLE record used by __C_specific_handler.
/// All addresses are image-relative RVAs, never host pointers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuestSehScope {
    pub begin_rva: u32,
    pub end_rva: u32,
    /// Filter funclet RVA; zero denotes a cleanup/finally or catch-all record.
    pub filter_rva: u32,
    /// Continuation/landing-pad RVA; zero denotes a cleanup-only record.
    pub jump_target_rva: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuestSehScopeKind {
    Filter,
    Finally,
}

impl GuestSehScope {
    /// A zero HandlerAddress denotes a termination/finally funclet regardless
    /// of JumpTarget. Catch-all behavior is a filter return value and cannot
    /// be inferred from the scope-table record alone.
    pub fn kind(self) -> GuestSehScopeKind {
        if self.filter_rva == 0 {
            GuestSehScopeKind::Finally
        } else {
            GuestSehScopeKind::Filter
        }
    }
}

/// Return scope records covering ControlPc, preserving compiler table order.
/// The caller must evaluate filter funclets and must not infer catch-all
/// semantics from metadata; a filter's returned EXCEPTION_EXECUTE_HANDLER
/// determines that decision.
pub fn matching_guest_seh_scopes<'a>(
    scopes: &'a [GuestSehScope],
    function: RuntimeFunction,
    image_base: u64,
    control_pc: u64,
) -> Result<Vec<&'a GuestSehScope>, GuestSehScopeTableError> {
    let rva = control_pc.checked_sub(image_base)
        .ok_or(GuestSehScopeTableError::AddressOverflow)?;
    let rva = u32::try_from(rva).map_err(|_| GuestSehScopeTableError::AddressOverflow)?;
    if rva < function.begin_rva || rva >= function.end_rva {
        return Err(GuestSehScopeTableError::ScopeOutsideFunction);
    }
    Ok(scopes.iter().filter(|scope| {
        rva >= scope.begin_rva && rva < scope.end_rva
    }).collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuestSehScopeTableError {
    MissingHandlerData,
    Truncated,
    TooManyScopes,
    EmptyOrReversedRange,
    ScopeOutsideFunction,
    FilterOutsideImage,
    JumpTargetOutsideFunction,
    AddressOverflow,
}

fn read_scope_u32(image: &[u8], offset: usize) -> Result<u32, GuestSehScopeTableError> {
    let end = offset.checked_add(4).ok_or(GuestSehScopeTableError::AddressOverflow)?;
    let bytes = image.get(offset..end).ok_or(GuestSehScopeTableError::Truncated)?;
    Ok(u32::from_le_bytes(bytes.try_into().expect("four-byte slice")))
}

/// Parse the x64 MSVC SCOPE_TABLE consumed by __C_specific_handler.
///
/// The table begins with a u32 count followed by 16-byte records:
/// BeginAddress, EndAddress, HandlerAddress, JumpTarget. All are RVAs
/// relative to the image base. The parser is bounded and validates every
/// scope against the owning RUNTIME_FUNCTION before exposing any record.
/// This is metadata validation only; filter/finally funclets are not invoked.
pub fn parse_guest_seh_scope_table(
    image: &[u8],
    handler_data_rva: Option<u32>,
    function: RuntimeFunction,
    max_scopes: usize,
) -> Result<Vec<GuestSehScope>, GuestSehScopeTableError> {
    let table_rva = handler_data_rva.ok_or(GuestSehScopeTableError::MissingHandlerData)?;
    let table = usize::try_from(table_rva).map_err(|_| GuestSehScopeTableError::AddressOverflow)?;
    let count = usize::try_from(read_scope_u32(image, table)?)
        .map_err(|_| GuestSehScopeTableError::AddressOverflow)?;
    if count > max_scopes {
        return Err(GuestSehScopeTableError::TooManyScopes);
    }
    let records_start = table.checked_add(4).ok_or(GuestSehScopeTableError::AddressOverflow)?;
    let records_bytes = count.checked_mul(16).ok_or(GuestSehScopeTableError::AddressOverflow)?;
    let records_end = records_start.checked_add(records_bytes)
        .ok_or(GuestSehScopeTableError::AddressOverflow)?;
    if records_end > image.len() {
        return Err(GuestSehScopeTableError::Truncated);
    }

    let mut scopes = Vec::with_capacity(count);
    for index in 0..count {
        let offset = records_start.checked_add(index.checked_mul(16)
            .ok_or(GuestSehScopeTableError::AddressOverflow)?)
            .ok_or(GuestSehScopeTableError::AddressOverflow)?;
        let scope = GuestSehScope {
            begin_rva: read_scope_u32(image, offset)?,
            end_rva: read_scope_u32(image, offset + 4)?,
            filter_rva: read_scope_u32(image, offset + 8)?,
            jump_target_rva: read_scope_u32(image, offset + 12)?,
        };
        if scope.begin_rva >= scope.end_rva {
            return Err(GuestSehScopeTableError::EmptyOrReversedRange);
        }
        if scope.begin_rva < function.begin_rva || scope.end_rva > function.end_rva {
            return Err(GuestSehScopeTableError::ScopeOutsideFunction);
        }
        if scope.filter_rva != 0 && scope.filter_rva as u64 >= image.len() as u64 {
            return Err(GuestSehScopeTableError::FilterOutsideImage);
        }
        if scope.jump_target_rva != 0
            && (scope.jump_target_rva < function.begin_rva
                || scope.jump_target_rva >= function.end_rva)
        {
            return Err(GuestSehScopeTableError::JumpTargetOutsideFunction);
        }
        scopes.push(scope);
    }
    Ok(scopes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_and_classifies_bounded_msvc_seh_scope_table() {
        let mut image = vec![0u8; 0x200];
        // Count=3; filter, finally, and catch-all records.
        image[0x100..0x104].copy_from_slice(&3u32.to_le_bytes());
        let records = [
            (0x20u32, 0x30u32, 0xA0u32, 0x40u32),
            (0x30, 0x38, 0, 0),
            (0x38, 0x50, 0, 0x48),
        ];
        for (i, (begin, end, filter, jump)) in records.into_iter().enumerate() {
            let at = 0x104 + i * 16;
            image[at..at + 4].copy_from_slice(&begin.to_le_bytes());
            image[at + 4..at + 8].copy_from_slice(&end.to_le_bytes());
            image[at + 8..at + 12].copy_from_slice(&filter.to_le_bytes());
            image[at + 12..at + 16].copy_from_slice(&jump.to_le_bytes());
        }
        let parsed = parse_guest_seh_scope_table(
            &image, Some(0x100),
            RuntimeFunction { begin_rva: 0x20, end_rva: 0x60, unwind_info_rva: 0x80 },
            8,
        ).unwrap();
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].kind(), GuestSehScopeKind::Filter);
        assert_eq!(parsed[1].kind(), GuestSehScopeKind::Finally);
        assert_eq!(parsed[2].kind(), GuestSehScopeKind::Finally);
    }

    #[test]
    fn seh_scope_matching_preserves_table_order_and_does_not_guess_filter_result() {
        let scopes = vec![
            GuestSehScope { begin_rva: 0x20, end_rva: 0x50, filter_rva: 0xA0, jump_target_rva: 0x40 },
            GuestSehScope { begin_rva: 0x30, end_rva: 0x38, filter_rva: 0, jump_target_rva: 0x48 },
            GuestSehScope { begin_rva: 0x38, end_rva: 0x60, filter_rva: 0xB0, jump_target_rva: 0x50 },
        ];
        let function = RuntimeFunction { begin_rva: 0x20, end_rva: 0x60, unwind_info_rva: 0x80 };
        let matches = matching_guest_seh_scopes(&scopes, function, 0x1400_0000, 0x1400_0035).unwrap();
        assert_eq!(matches.len(), 2);
        assert_eq!(matches[0].filter_rva, 0xA0);
        assert_eq!(matches[1].kind(), GuestSehScopeKind::Finally);
        assert!(matches_guest_seh_scopes_outside_function(&scopes, function));
    }

    fn matches_guest_seh_scopes_outside_function(
        scopes: &[GuestSehScope], function: RuntimeFunction,
    ) -> bool {
        matching_guest_seh_scopes(scopes, function, 0x1400_0000, 0x1400_0060).is_err()
    }

    #[test]
    fn seh_scope_table_rejects_truncation_limits_and_out_of_function_targets() {
        let mut image = vec![0u8; 0x120];
        image[0x100..0x104].copy_from_slice(&1u32.to_le_bytes());
        let function = RuntimeFunction { begin_rva: 0x20, end_rva: 0x60, unwind_info_rva: 0x80 };
        assert_eq!(
            parse_guest_seh_scope_table(&image, Some(0x100), function, 0),
            Err(GuestSehScopeTableError::TooManyScopes),
        );
        assert_eq!(
            parse_guest_seh_scope_table(&image, Some(0x11C), function, 8),
            Err(GuestSehScopeTableError::Truncated),
        );
        image[0x104..0x108].copy_from_slice(&0x10u32.to_le_bytes());
        image[0x108..0x10C].copy_from_slice(&0x30u32.to_le_bytes());
        image[0x10C..0x110].copy_from_slice(&0u32.to_le_bytes());
        image[0x110..0x114].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(
            parse_guest_seh_scope_table(&image, Some(0x100), function, 8),
            Err(GuestSehScopeTableError::ScopeOutsideFunction),
        );
    }


    fn put_u32(bytes: &mut [u8], at: usize, value: u32) {
        bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }

    #[test]
    fn registers_validated_runtime_functions_and_looks_up_guest_ip() {
        let mut image = vec![0u8; 0x200];
        image[0x80..0x88].copy_from_slice(&[1, 1, 1, 0, 1, 0x30, 0, 0]);
        let mut pdata = vec![0u8; 12];
        put_u32(&mut pdata, 0, 0x20);
        put_u32(&mut pdata, 4, 0x60);
        put_u32(&mut pdata, 8, 0x80);
        let mut registry = GuestUnwindRegistry::new();
        let module = registry.register_module(4, 0x1400_0000, &image, &pdata, 16, 32).unwrap();
        assert_eq!(module.functions.len(), 1);
        let (found, function) = registry.lookup(0x1400_0030).unwrap();
        assert_eq!(found.module_id, 4);
        assert_eq!(function.function.begin_rva, 0x20);
        assert_eq!(registry.lookup(0x1400_0060), None);
    }

    #[test]
    fn unwinds_supported_push_nonvolatile_frame_and_restores_guest_rip() {
        use crate::guest_memory::{GuestMemory, GuestMemoryAccess};
        use crate::guest_stack::GuestStack;
        use crate::guest_thread::{GuestThreadContext, ThreadState};
        let mut image = vec![0u8; 0x200];
        image[0x80..0x88].copy_from_slice(&[1, 1, 1, 0, 1, 0x30, 0, 0]);
        let mut pdata = vec![0u8; 12];
        put_u32(&mut pdata, 0, 0x20);
        put_u32(&mut pdata, 4, 0x60);
        put_u32(&mut pdata, 8, 0x80);
        let mut registry = GuestUnwindRegistry::new();
        registry.register_module(8, 0x1400_0000, &image, &pdata, 8, 16).unwrap();

        let mut memory = GuestMemory::new();
        memory.map(0x7000, 0x2000, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        memory.write_u64(0x8000, 0xBEEF_BEEF_BEEF_BEEF).unwrap(); // saved RBX
        memory.write_u64(0x8008, 0x1400_9000).unwrap(); // caller return address
        let mut thread = GuestThreadContext::new(
            0x1400_0030,
            GuestStack::new(0x7000, 0x2000, 0x9000).unwrap(),
            8,
            3,
        );
        thread.stack.rsp = 0x8000;
        thread.gpr[4] = 0x8000;
        assert_eq!(registry.unwind_one_frame(&mut thread, &memory), Ok(0x1400_9000));
        assert_eq!(thread.gpr[3], 0xBEEF_BEEF_BEEF_BEEF);
        assert_eq!(thread.gpr[4], 0x8010);
        assert_eq!(thread.rip, 0x1400_9000);
        assert_eq!(thread.state, ThreadState::Running);
    }

    #[test]
    fn saved_nonvolatile_register_uses_frame_register_base_after_dynamic_rsp_change() {
        use crate::guest_memory::{GuestMemory, GuestMemoryAccess};
        use crate::guest_stack::GuestStack;
        use crate::guest_thread::GuestThreadContext;
        let info = UnwindInfo {
            version: 1,
            flags: 0,
            prolog_size: 1,
            code_count: 1,
            frame_register: 5,
            frame_offset: 1,
            codes: vec![crate::unwind_info::UnwindCode {
                code_offset: 1, operation: 4, info: 3, extra: 0x10,
            }],
            handler_or_chain_rva: None,
            handler_data_rva: None,
            chained_function: None,
        };
        let mut memory = GuestMemory::new();
        memory.map(0x7000, 0x300, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        memory.write_u64(0x7080, 0xAABB_CCDD).unwrap();
        memory.write_u64(0x7180, 0x1122_3344).unwrap();
        let mut thread = GuestThreadContext::new(
            0x1000, GuestStack::new(0x7000, 0x300, 0x7100).unwrap(), 1, 1,
        );
        thread.gpr[4] = 0x7100; // dynamic alloca moved RSP
        thread.gpr[5] = 0x7010; // fixed frame base is RBP - 16 = 0x7000
        let mut simd = None;
        let mut machine_frame = None;
        apply_unwind_codes(&info, 1, &mut thread, &mut simd, &mut machine_frame, &memory).unwrap();
        assert_eq!(thread.gpr[3], 0xAABB_CCDD);
    }

    #[test]
    fn establisher_frame_tracks_rsp_until_prologue_sets_frame_register() {
        let mut image = vec![0u8; 0x100];
        // Version 1, one-byte prologue, one UWOP_SET_FPREG (RBP, offset 1 * 16).
        image[0x30..0x38].copy_from_slice(&[1, 1, 1, 0x15, 1, 0x03, 0, 0]);
        let pdata = [0x10, 0, 0, 0, 0x20, 0, 0, 0, 0x30, 0, 0, 0];
        let mut registry = GuestUnwindRegistry::new();
        registry.register_module_at(42, 0x100000, &image, 0x80, &pdata, 8, 8).unwrap();
        let mut gpr = [0u64; 16];
        gpr[4] = 0x7000;
        gpr[5] = 0x7100;
        assert_eq!(registry.establisher_frame_for_ip(0x100010, &gpr), Some(0x7000));
        assert_eq!(registry.establisher_frame_for_ip(0x100011, &gpr), Some(0x70f0));
    }

    #[test]
    fn rtl_lookup_function_entry_returns_guest_record_and_image_base() {
        let mut image = vec![0u8; 0x200];
        image[0x80..0x84].copy_from_slice(&[1, 0, 0, 0]);
        let mut pdata = vec![0u8; 12];
        put_u32(&mut pdata, 0, 0x20);
        put_u32(&mut pdata, 4, 0x60);
        put_u32(&mut pdata, 8, 0x80);
        let mut registry = GuestUnwindRegistry::new();
        registry.register_module(41, 0x1400_0000, &image, &pdata, 8, 16).unwrap();
        assert_eq!(registry.rtl_lookup_function_entry(0x1400_0030), Some((
            RuntimeFunction { begin_rva: 0x20, end_rva: 0x60, unwind_info_rva: 0x80 },
            0x1400_0000,
        )));
        assert_eq!(registry.rtl_lookup_function_entry(0x1500_0000), None);
    }

    #[test]
    fn language_handler_is_not_exposed_from_inside_the_function_prologue() {
        let mut image = vec![0u8; 0x200];
        image[0x80..0x8c].copy_from_slice(&[9, 1, 1, 0, 1, 0x50, 0, 0, 0xA0, 0, 0, 0]);
        let mut pdata = vec![0u8; 12];
        put_u32(&mut pdata, 0, 0x20);
        put_u32(&mut pdata, 4, 0x60);
        put_u32(&mut pdata, 8, 0x80);
        let mut registry = GuestUnwindRegistry::new();
        registry.register_module(24, 0x1400_0000, &image, &pdata, 8, 16).unwrap();
        assert_eq!(registry.language_handler_for_ip(0x1400_0020), None);
        assert_eq!(registry.language_handler_for_ip(0x1400_0021), None);
        assert!(registry.language_handler_for_ip(0x1400_0022).is_some());
    }

    #[test]
    fn rtl_virtual_unwind_simulates_add_pop_ret_epilogue_suffix() {
        use crate::guest_memory::{GuestMemory, GuestMemoryAccess};
        use crate::guest_stack::GuestStack;
        use crate::guest_thread::GuestThreadContext;
        let mut image = vec![0u8; 0x200];
        image[0x30..0x36].copy_from_slice(&[0x48, 0x83, 0xC4, 0x20, 0x5B, 0xC3]);
        image[0x80..0x84].copy_from_slice(&[1, 0, 0, 0]);
        let mut pdata = vec![0u8; 12];
        put_u32(&mut pdata, 0, 0x20);
        put_u32(&mut pdata, 4, 0x60);
        put_u32(&mut pdata, 8, 0x80);
        let mut registry = GuestUnwindRegistry::new();
        registry.register_module(55, 0x1400_0000, &image, &pdata, 8, 16).unwrap();

        let mut memory = GuestMemory::new();
        memory.map(0x1400_0000, image.len(), GuestMemoryAccess::READ_EXECUTE, &image).unwrap();
        memory.map(0x7000, 0x1000, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        memory.write_u64(0x7820, 0xBEEF_CAFE).unwrap(); // POP RBX
        memory.write_u64(0x7828, 0x1500_0000).unwrap(); // RET target
        let mut thread = GuestThreadContext::new(
            0x1400_0030, GuestStack::new(0x7000, 0x1000, 0x7800).unwrap(), 1, 1,
        );
        let result = registry.rtl_virtual_unwind(&mut thread, &memory).unwrap();
        assert_eq!(result.return_address, 0x1500_0000);
        assert_eq!(thread.gpr[3], 0xBEEF_CAFE);
        assert_eq!(thread.gpr[4], 0x7830);
        assert_eq!(thread.rip, 0x1500_0000);
        assert_eq!(result.language_handler, None);
        assert_eq!(result.establisher_frame, None);
    }

    #[test]
    fn rtl_virtual_unwind_restores_guest_xmm_and_returns_frame_metadata() {
        use crate::guest_memory::{GuestMemory, GuestMemoryAccess};
        use crate::guest_stack::GuestStack;
        use crate::guest_thread::GuestThreadContext;
        let mut image = vec![0u8; 0x200];
        // SAVE_XMM128 XMM6 at [RSP+0x10], plus EHANDLER with handler RVA 0xA0.
        image[0x80..0x90].copy_from_slice(&[9, 1, 2, 0, 1, 0x68, 1, 0, 0xA0, 0, 0, 0, 0, 0, 0, 0]);
        let mut pdata = vec![0u8; 12];
        put_u32(&mut pdata, 0, 0x20); put_u32(&mut pdata, 4, 0x60); put_u32(&mut pdata, 8, 0x80);
        let mut registry = GuestUnwindRegistry::new();
        registry.register_module(42, 0x1400_0000, &image, &pdata, 8, 16).unwrap();
        let mut memory = GuestMemory::new();
        memory.map(0x1400_0000, image.len(), GuestMemoryAccess::READ_EXECUTE, &image).unwrap();
        memory.map(0x7000, 0x2000, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        memory.write(0x8010, &0x1122_3344_5566_7788_99AA_BBCC_DDEE_FF00u128.to_le_bytes()).unwrap();
        memory.write_u64(0x8000, 0x1400_9000).unwrap();
        let mut thread = GuestThreadContext::new(0x1400_0030, GuestStack::new(0x7000, 0x2000, 0x8000).unwrap(), 1, 2);
        thread.gpr[4] = 0x8000;
        thread.ymm[6][..16].copy_from_slice(&0u128.to_le_bytes());
        let result = registry.rtl_virtual_unwind(&mut thread, &memory).unwrap();
        assert_eq!(result.image_base, 0x1400_0000);
        assert_eq!(result.function.begin_rva, 0x20);
        assert_eq!(result.return_address, 0x1400_9000);
        assert_eq!(result.language_handler.unwrap().handler_address, 0x1400_00A0);
        assert_eq!(u128::from_le_bytes(thread.ymm[6][..16].try_into().unwrap()),
            0x1122_3344_5566_7788_99AA_BBCC_DDEE_FF00u128);
    }

    #[test]
    fn failed_unwind_does_not_mutate_guest_thread_context() {
        use crate::guest_memory::GuestMemory;
        use crate::guest_stack::GuestStack;
        use crate::guest_thread::GuestThreadContext;
        let mut image = vec![0u8; 0x200];
        image[0x80..0x88].copy_from_slice(&[1, 1, 1, 0, 1, 0x30, 0, 0]);
        let mut pdata = vec![0u8; 12];
        put_u32(&mut pdata, 0, 0x20);
        put_u32(&mut pdata, 4, 0x60);
        put_u32(&mut pdata, 8, 0x80);
        let mut registry = GuestUnwindRegistry::new();
        registry.register_module(9, 0x1400_0000, &image, &pdata, 8, 16).unwrap();
        let memory = GuestMemory::new();
        let mut thread = GuestThreadContext::new(
            0x1400_0030,
            GuestStack::new(0x7000, 0x1000, 0x8000).unwrap(),
            9,
            4,
        );
        let before = thread.clone();
        assert!(matches!(registry.unwind_one_frame(&mut thread, &memory), Err(GuestUnwindError::Memory(_))));
        assert_eq!(thread, before);
    }

    #[test]
    fn rejects_overlapping_or_truncated_runtime_function_tables() {
        let image = vec![0u8; 0x200];
        let mut overlapping = vec![0u8; 24];
        put_u32(&mut overlapping, 0, 0x20);
        put_u32(&mut overlapping, 4, 0x60);
        put_u32(&mut overlapping, 8, 0x80);
        put_u32(&mut overlapping, 12, 0x40);
        put_u32(&mut overlapping, 16, 0x70);
        put_u32(&mut overlapping, 20, 0x90);
        let mut registry = GuestUnwindRegistry::new();
        assert_eq!(registry.register_module(1, 0x1000, &image, &overlapping, 8, 8), Err(GuestUnwindError::OverlappingFunctions));
        assert_eq!(registry.module_count(), 0);
        assert_eq!(registry.register_module(2, 0x1000, &image, &[1, 2, 3], 8, 8), Err(GuestUnwindError::TruncatedTable));
    }

    #[test]
    fn rejects_chained_unwind_records_that_do_not_resolve_inside_module() {
        let mut image = vec![0u8; 0x200];
        image[0x80..0x90].copy_from_slice(&[0x21, 1, 0, 0, 0x20, 0, 0, 0, 0x60, 0, 0, 0, 0x90, 0, 0, 0]);
        let mut pdata = vec![0u8; 12];
        put_u32(&mut pdata, 0, 0x20);
        put_u32(&mut pdata, 4, 0x60);
        put_u32(&mut pdata, 8, 0x80);
        let mut registry = GuestUnwindRegistry::new();
        assert!(matches!(registry.register_module(1, 0x1000, &image, &pdata, 8, 8), Err(GuestUnwindError::InvalidChainTarget { .. })));
    }
    #[test]
    fn unwinds_chained_function_and_parent_records_in_sequence() {
        use crate::guest_memory::{GuestMemory, GuestMemoryAccess};
        use crate::guest_stack::GuestStack;
        use crate::guest_thread::GuestThreadContext;

        let mut image = vec![0u8; 0x240];
        // Parent function: PUSH_NONVOL RBX at prolog offset 1.
        image[0x80..0x88].copy_from_slice(&[1, 1, 1, 0, 1, 0x30, 0, 0]);
        // Chained fragment: PUSH_NONVOL RSI, followed by CHAININFO to parent.
        image[0x90..0xA4].copy_from_slice(&[
            0x21, 1, 1, 0, 1, 0x60, 0, 0,
            0x20, 0, 0, 0, 0x60, 0, 0, 0, 0x80, 0, 0, 0,
        ]);
        let mut pdata = vec![0u8; 24];
        put_u32(&mut pdata, 0, 0x20);
        put_u32(&mut pdata, 4, 0x60);
        put_u32(&mut pdata, 8, 0x80);
        put_u32(&mut pdata, 12, 0x60);
        put_u32(&mut pdata, 16, 0x90);
        put_u32(&mut pdata, 20, 0x90);

        let mut registry = GuestUnwindRegistry::new();
        registry.register_module(30, 0x1400_0000, &image, &pdata, 8, 16).unwrap();
        let mut memory = GuestMemory::new();
        memory.map(0x7000, 0x2000, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        memory.write_u64(0x8000, 0x1111_2222_3333_4444).unwrap(); // saved RSI
        memory.write_u64(0x8008, 0xAAAA_BBBB_CCCC_DDDD).unwrap(); // saved RBX
        memory.write_u64(0x8010, 0x1400_A000).unwrap(); // caller return
        let mut thread = GuestThreadContext::new(
            0x1400_0070, GuestStack::new(0x7000, 0x2000, 0x9000).unwrap(), 30, 4,
        );
        thread.gpr[4] = 0x8000;
        thread.stack.rsp = 0x8000;

        assert_eq!(registry.unwind_one_frame(&mut thread, &memory), Ok(0x1400_A000));
        assert_eq!(thread.gpr[6], 0x1111_2222_3333_4444);
        assert_eq!(thread.gpr[3], 0xAAAA_BBBB_CCCC_DDDD);
        assert_eq!(thread.gpr[4], 0x8018);
    }

    #[test]
    fn partial_prolog_unwind_skips_operations_not_yet_executed() {
        use crate::guest_memory::{GuestMemory, GuestMemoryAccess};
        use crate::guest_stack::GuestStack;
        use crate::guest_thread::GuestThreadContext;

        let mut image = vec![0u8; 0x200];
        // PUSH RBX occurs at prolog offset 2; control PC is at offset 1.
        image[0x80..0x88].copy_from_slice(&[1, 2, 1, 0, 2, 0x30, 0, 0]);
        let mut pdata = vec![0u8; 12];
        put_u32(&mut pdata, 0, 0x20);
        put_u32(&mut pdata, 4, 0x60);
        put_u32(&mut pdata, 8, 0x80);
        let mut registry = GuestUnwindRegistry::new();
        registry.register_module(32, 0x1400_0000, &image, &pdata, 8, 16).unwrap();

        let mut memory = GuestMemory::new();
        memory.map(0x7000, 0x2000, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        memory.write_u64(0x8000, 0x1400_A000).unwrap();
        let mut thread = GuestThreadContext::new(
            0x1400_0021, GuestStack::new(0x7000, 0x2000, 0x9000).unwrap(), 32, 6,
        );
        thread.gpr[4] = 0x8000;
        thread.stack.rsp = 0x8000;
        thread.gpr[3] = 0xDEAD_BEEF;

        assert_eq!(registry.unwind_one_frame(&mut thread, &memory), Ok(0x1400_A000));
        assert_eq!(thread.gpr[3], 0xDEAD_BEEF);
        assert_eq!(thread.gpr[4], 0x8008);
    }

    #[test]
    fn rejects_chained_unwind_cycles_during_module_registration() {
        let mut image = vec![0u8; 0x240];
        image[0x80..0x90].copy_from_slice(&[
            0x21, 0, 0, 0, 0x60, 0, 0, 0, 0x90, 0, 0, 0, 0x90, 0, 0, 0,
        ]);
        image[0x90..0xA0].copy_from_slice(&[
            0x21, 0, 0, 0, 0x20, 0, 0, 0, 0x60, 0, 0, 0, 0x80, 0, 0, 0,
        ]);
        let mut pdata = vec![0u8; 24];
        put_u32(&mut pdata, 0, 0x20); put_u32(&mut pdata, 4, 0x60); put_u32(&mut pdata, 8, 0x80);
        put_u32(&mut pdata, 12, 0x60); put_u32(&mut pdata, 16, 0x90); put_u32(&mut pdata, 20, 0x90);
        let mut registry = GuestUnwindRegistry::new();
        assert_eq!(
            registry.register_module(31, 0x1400_0000, &image, &pdata, 8, 16),
            Err(GuestUnwindError::ChainedUnwindCycle),
        );
        assert_eq!(registry.module_count(), 0);
    }

    #[test]
    fn restores_nonvolatile_xmm_register_with_simd_context() {
        use crate::guest_memory::{GuestMemory, GuestMemoryAccess};
        use crate::guest_stack::GuestStack;
        use crate::guest_thread::GuestThreadContext;
        let mut image = vec![0u8; 0x200];
        image[0x80..0x88].copy_from_slice(&[1, 1, 2, 0, 1, 0x68, 1, 0]);
        let mut pdata = vec![0u8; 12];
        put_u32(&mut pdata, 0, 0x20); put_u32(&mut pdata, 4, 0x60); put_u32(&mut pdata, 8, 0x80);
        let mut registry = GuestUnwindRegistry::new();
        registry.register_module(12, 0x1400_0000, &image, &pdata, 8, 16).unwrap();
        let mut memory = GuestMemory::new();
        memory.map(0x7000, 0x2000, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        memory.write(0x8010, &0x1122_3344_5566_7788_99AA_BBCC_DDEE_FF00u128.to_le_bytes()).unwrap();
        memory.write_u64(0x8000, 0x1400_9000).unwrap();
        let mut thread = GuestThreadContext::new(0x1400_0030, GuestStack::new(0x7000, 0x2000, 0x8000).unwrap(), 1, 2);
        let mut simd = GuestXmmContext::default();
        assert_eq!(registry.unwind_one_frame_with_simd(&mut thread, &mut simd, &memory), Ok(0x1400_9000));
        assert_eq!(simd.xmm[6], 0x1122_3344_5566_7788_99AA_BBCC_DDEE_FF00);
    }

    #[test]
    fn restores_windows_machine_frame_rip_and_rsp() {
        use crate::guest_memory::{GuestMemory, GuestMemoryAccess};
        use crate::guest_stack::GuestStack;
        use crate::guest_thread::GuestThreadContext;
        let mut image = vec![0u8; 0x200];
        image[0x80..0x88].copy_from_slice(&[1, 1, 1, 0, 1, 0x0A, 0, 0]);
        let mut pdata = vec![0u8; 12];
        put_u32(&mut pdata, 0, 0x20); put_u32(&mut pdata, 4, 0x60); put_u32(&mut pdata, 8, 0x80);
        let mut registry = GuestUnwindRegistry::new();
        registry.register_module(13, 0x1400_0000, &image, &pdata, 8, 16).unwrap();
        let mut memory = GuestMemory::new();
        memory.map(0x7000, 0x2000, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        memory.write_u64(0x8000, 0x1400_A000).unwrap();
        memory.write_u64(0x8010, 0x246).unwrap();
        memory.write_u64(0x8018, 0x8800).unwrap();
        let mut thread = GuestThreadContext::new(0x1400_0030, GuestStack::new(0x7000, 0x2000, 0x8000).unwrap(), 1, 3);
        assert_eq!(registry.unwind_one_frame(&mut thread, &memory), Ok(0x1400_A000));
        assert_eq!(thread.gpr[4], 0x8800);
        assert_eq!(thread.rflags, 0x246);
        assert_eq!(thread.rip, 0x1400_A000);
    }

    #[test]
    fn returns_validated_guest_language_handler_metadata_without_executing_it() {
        let mut image = vec![0u8; 0x200];
        image[0x80..0x88].copy_from_slice(&[9, 1, 0, 0, 0xA0, 0, 0, 0]);
        let mut pdata = vec![0u8; 12];
        put_u32(&mut pdata, 0, 0x20); put_u32(&mut pdata, 4, 0x60); put_u32(&mut pdata, 8, 0x80);
        let mut registry = GuestUnwindRegistry::new();
        registry.register_module(21, 0x1400_0000, &image, &pdata, 8, 16).unwrap();
        assert_eq!(registry.language_handler_for_ip(0x1400_0030), Some(GuestLanguageHandler {
            module_id: 21,
            function_begin_rva: 0x20,
            handler_address: 0x1400_00A0,
            handler_data_address: 0x1400_0088,
            kind: GuestLanguageHandlerKind::Exception,
        }));
    }

    #[test]
    fn unwinds_multiple_registered_guest_frames_with_a_frame_budget() {
        use crate::guest_memory::{GuestMemory, GuestMemoryAccess};
        use crate::guest_stack::GuestStack;
        use crate::guest_thread::GuestThreadContext;
        let mut image = vec![0u8; 0x200];
        image[0x80..0x84].copy_from_slice(&[1, 0, 0, 0]);
        let mut pdata = vec![0u8; 24];
        put_u32(&mut pdata, 0, 0x20); put_u32(&mut pdata, 4, 0x60); put_u32(&mut pdata, 8, 0x80);
        put_u32(&mut pdata, 12, 0x60); put_u32(&mut pdata, 16, 0x90); put_u32(&mut pdata, 20, 0x80);
        let mut registry = GuestUnwindRegistry::new();
        registry.register_module(22, 0x1400_0000, &image, &pdata, 8, 16).unwrap();
        let mut memory = GuestMemory::new();
        memory.map(0x7000, 0x2000, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        memory.write_u64(0x8000, 0x1400_0070).unwrap();
        memory.write_u64(0x8008, 0x1500_0000).unwrap();
        let mut thread = GuestThreadContext::new(0x1400_0030, GuestStack::new(0x7000, 0x2000, 0x8000).unwrap(), 1, 1);
        assert_eq!(registry.unwind_stack(&mut thread, &memory, 8), Ok(vec![0x1400_0070, 0x1500_0000]));
        assert_eq!(thread.rip, 0x1500_0000);
        assert_eq!(thread.gpr[4], 0x8010);
    }

    #[test]
    fn returns_original_guest_pdata_entry_address_for_windows_abi() {
        let mut image = vec![0u8; 0x200];
        image[0x80..0x84].copy_from_slice(&[1, 0, 0, 0]);
        let mut pdata = vec![0u8; 12];
        put_u32(&mut pdata, 0, 0x20);
        put_u32(&mut pdata, 4, 0x60);
        put_u32(&mut pdata, 8, 0x80);
        image[0x180..0x18C].copy_from_slice(&pdata);
        let mut registry = GuestUnwindRegistry::new();
        registry.register_module_at(
            44, 0x1_4000_0000, &image, 0x180, &pdata, 8, 16,
        ).unwrap();
        assert_eq!(
            registry.rtl_lookup_function_entry_address(0x1_4000_0030),
            Some((0x1_4000_0180, 0x1_4000_0000)),
        );
    }

    #[test]
    fn rejects_guest_pdata_range_outside_image() {
        let image = vec![0u8; 0x100];
        let pdata = vec![0u8; 12];
        let mut registry = GuestUnwindRegistry::new();
        assert_eq!(
            registry.register_module_at(45, 0x1_4000_0000, &image, 0xFC, &pdata, 8, 16),
            Err(GuestUnwindError::FunctionOutsideImage),
        );
        assert_eq!(registry.module_count(), 0);
    }

}
