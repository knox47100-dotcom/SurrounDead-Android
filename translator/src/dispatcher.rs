//! Bounded control-flow dispatcher for guest code ranges.
//!
//! The default process path remains interpreter-backed. With `unicorn-backend`,
//! callers may explicitly execute a bounded translated x64 function on the ARM64
//! backend; this is not yet automatic whole-process or cross-function dispatch.

use crate::guest_memory::{GuestMemory, GuestMemoryError};
use crate::guest_pe_loader::GuestLoadedPeImage;
use crate::guest_heap::GuestHeapManager;
use crate::guest_thread::GuestThreadContext;
use crate::guest_virtual_memory::GuestVirtualMemory;
use crate::interpreter::{step_with_memory, step_with_memory_and_gs_base, InterpreterError, StepOutcome};
use crate::win32_services::{ServiceError, Win32MemoryServices};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestCodeRegion {
    pub start: u64,
    pub bytes: Vec<u8>,
    end: u64,
}

impl GuestCodeRegion {
    pub fn end(&self) -> u64 {
        self.end
    }

    pub fn contains(&self, ip: u64) -> bool {
        ip >= self.start && ip < self.end
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgramError {
    EmptyRegion,
    AddressOverflow,
    DuplicateRegion,
    OverlappingRegions,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProgramBuildError {
    GuestMemory(GuestMemoryError),
    InvalidImageRange,
    WritableExecutableRegion,
    MissingExecutableEntryPoint(u64),
    ExecutableByteBudgetExceeded,
    Program(ProgramError),
}

impl From<GuestMemoryError> for ProgramBuildError {
    fn from(value: GuestMemoryError) -> Self { Self::GuestMemory(value) }
}
impl From<ProgramError> for ProgramBuildError {
    fn from(value: ProgramError) -> Self { Self::Program(value) }
}

/// Upper bound for copied interpreter code in one process image. Data and
/// non-executable mappings are never copied into the dispatcher.
pub const MAX_GUEST_EXECUTABLE_BYTES: usize = 128 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DispatchStop {
    ExternalTarget { target: u64, steps: u64 },
    CodeEnd { rip: u64, steps: u64 },
    InstructionBudgetExhausted { rip: u64, steps: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DispatchError {
    Step(InterpreterError),
    Service(ServiceError),
    GuestMemory(GuestMemoryError),
    TlsCallbackDidNotReturn { target: u64 },
    InvalidCallbackStack,
    #[cfg(feature = "unicorn-backend")]
    TranslatedExecution(&'static str),
}

impl From<InterpreterError> for DispatchError {
    fn from(value: InterpreterError) -> Self {
        Self::Step(value)
    }
}

impl From<ServiceError> for DispatchError {
    fn from(value: ServiceError) -> Self { Self::Service(value) }
}

impl From<GuestMemoryError> for DispatchError {
    fn from(value: GuestMemoryError) -> Self { Self::GuestMemory(value) }
}

#[derive(Debug, Default)]
pub struct GuestProgram {
    regions: BTreeMap<u64, GuestCodeRegion>,
    translated_function_cache: std::cell::RefCell<crate::code_cache::TranslatedFunctionCache>,
}

impl GuestProgram {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.regions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.regions.is_empty()
    }

    /// Build an interpreter code map from already validated PE mappings.
    /// Only read+execute, non-writable regions are copied. Every mapping is
    /// checked against its owning image range; nonzero entry points must land
    /// inside an executable region. This does not execute startup code.
    pub fn from_loaded_images(
        memory: &GuestMemory,
        images: &[GuestLoadedPeImage],
    ) -> Result<Self, ProgramBuildError> {
        let mut program = Self::new();
        let mut total_code = 0usize;
        for image in images {
            let image_end = image.guest_base.checked_add(image.image_size as u64)
                .ok_or(ProgramBuildError::InvalidImageRange)?;
            if image.image_size == 0 || image.entry_point < image.guest_base || image.entry_point > image_end {
                return Err(ProgramBuildError::InvalidImageRange);
            }
            let mut entry_is_executable = false;
            for &base in &image.mapped_regions {
                let size = memory.region_size(base)?;
                let end = base.checked_add(size as u64).ok_or(ProgramBuildError::InvalidImageRange)?;
                if size == 0 || base < image.guest_base || end > image_end {
                    return Err(ProgramBuildError::InvalidImageRange);
                }
                let access = memory.access(base)?;
                if access.execute && access.write {
                    return Err(ProgramBuildError::WritableExecutableRegion);
                }
                if !access.execute { continue; }
                if !access.read { return Err(ProgramBuildError::GuestMemory(GuestMemoryError::AccessDenied)); }
                total_code = total_code.checked_add(size)
                    .filter(|value| *value <= MAX_GUEST_EXECUTABLE_BYTES)
                    .ok_or(ProgramBuildError::ExecutableByteBudgetExceeded)?;
                let bytes = memory.read(base, size)?;
                if image.entry_point >= base && image.entry_point < end {
                    entry_is_executable = true;
                }
                program.add_region(base, bytes)?;
            }
            if image.entry_point != image.guest_base && !entry_is_executable {
                return Err(ProgramBuildError::MissingExecutableEntryPoint(image.entry_point));
            }
        }
        if program.is_empty() {
            return Err(ProgramBuildError::MissingExecutableEntryPoint(0));
        }
        Ok(program)
    }

    pub fn add_region(&mut self, start: u64, bytes: Vec<u8>) -> Result<(), ProgramError> {
        if bytes.is_empty() {
            return Err(ProgramError::EmptyRegion);
        }
        if self.regions.contains_key(&start) {
            return Err(ProgramError::DuplicateRegion);
        }
        let size = u64::try_from(bytes.len()).map_err(|_| ProgramError::AddressOverflow)?;
        let end = start.checked_add(size).ok_or(ProgramError::AddressOverflow)?;
        if let Some((_, previous)) = self.regions.range(..start).next_back() {
            if previous.end > start {
                return Err(ProgramError::OverlappingRegions);
            }
        }
        if let Some((next_start, _)) = self.regions.range(start..).next() {
            if *next_start < end {
                return Err(ProgramError::OverlappingRegions);
            }
        }
        self.regions.insert(start, GuestCodeRegion { start, bytes, end });
        Ok(())
    }

    pub fn region_for(&self, ip: u64) -> Option<&GuestCodeRegion> {
        let (_, region) = self.regions.range(..=ip).next_back()?;
        region.contains(ip).then_some(region)
    }

    /// Run until an external target, an unmapped fall-through, or the instruction
    /// budget is reached. External targets are surfaced, never invoked as host
    /// function pointers.
    pub fn run(
        &self,
        thread: &mut GuestThreadContext,
        memory: &mut GuestMemory,
        instruction_budget: u64,
    ) -> Result<DispatchStop, DispatchError> {
        self.run_internal(thread, memory, instruction_budget, None, None, None, None)
    }

    /// Execute exactly one caller-bounded x64 function through the ARM64 translator/backend.
    /// The function bytes must be wholly contained in the registered executable region and
    /// terminate in a plain RET or an internal direct JMP path that eventually reaches RET.
    /// This is an opt-in bounded function entry, not automatic process/block dispatch.
    #[cfg(feature = "unicorn-backend")]
    pub fn run_translated_function_arm64(
        &self,
        thread: &mut GuestThreadContext,
        memory: &mut GuestMemory,
        function_length: usize,
        instruction_budget: u64,
        timeout_micros: u64,
    ) -> Result<DispatchStop, DispatchError> {
        use crate::guest_thread::GuestCpuState;
        if instruction_budget == 0 || instruction_budget > 100_000 {
            return Err(DispatchError::TranslatedExecution("invalid translated instruction budget"));
        }
        let region = self.region_for(thread.rip)
            .ok_or(DispatchError::TranslatedExecution("RIP is outside registered executable code"))?;
        let offset = usize::try_from(thread.rip - region.start)
            .map_err(|_| DispatchError::TranslatedExecution("guest code offset overflow"))?;
        let end = offset.checked_add(function_length)
            .filter(|end| *end <= region.bytes.len())
            .ok_or(DispatchError::TranslatedExecution("function crosses executable region boundary"))?;
        let mut state = GuestCpuState {
            gpr: thread.gpr,
            rip: thread.rip,
            rflags: thread.rflags,
            ymm: thread.ymm,
            mxcsr: thread.mxcsr,
            fs_base: thread.fs_base,
            gs_base: thread.gs_base,
        };
        let source = &region.bytes[offset..end];
        let cached = self.translated_function_cache.borrow()
            .get(thread.rip, source).cloned();
        let translation = match cached {
            Some(translation) => translation,
            None => {
                let translation = crate::arm64::translate_x64_function_subset(source, thread.rip)
                    .map_err(|_| DispatchError::TranslatedExecution(
                        "x64 function is outside the verified ARM64 translation subset",
                    ))?;
                // Cache pressure is non-fatal: a valid function still executes uncached.
                let _ = self.translated_function_cache.borrow_mut()
                    .insert(thread.rip, source, translation.clone());
                translation
            }
        };
        let execution = crate::execute_translated_x64_function_arm64_with_translation(
            memory, &mut state, source, &translation,
            instruction_budget as usize, timeout_micros,
        ).map_err(DispatchError::TranslatedExecution)?;
        thread.gpr = state.gpr;
        thread.rip = state.rip;
        thread.rflags = state.rflags;
        thread.ymm = state.ymm;
        thread.mxcsr = state.mxcsr;
        thread.fs_base = state.fs_base;
        thread.gs_base = state.gs_base;
        Ok(DispatchStop::ExternalTarget {
            target: execution.return_address,
            steps: execution.translated_guest_instructions as u64,
        })
    }

    /// Run guest code with an explicit per-thread guest TEB base for GS-relative operands.
    pub fn run_with_gs_base(
        &self,
        thread: &mut GuestThreadContext,
        memory: &mut GuestMemory,
        instruction_budget: u64,
        gs_base: u64,
    ) -> Result<DispatchStop, DispatchError> {
        self.run_internal(thread, memory, instruction_budget, None, None, None, Some(gs_base))
    }

    /// Run with a registry for selected checked Win32 memory-service bridge calls.
    pub fn run_with_services(
        &self,
        thread: &mut GuestThreadContext,
        memory: &mut GuestMemory,
        instruction_budget: u64,
        services: &Win32MemoryServices,
    ) -> Result<DispatchStop, DispatchError> {
        self.run_internal(thread, memory, instruction_budget, Some(services), None, None, None)
    }

    /// Begin the PE executable's process entry point using the Windows x64 call frame.
    ///
    /// Unlike DllMain, the EXE entry point receives no DLL notification arguments.
    /// The guest context is intentionally retained at the first unresolved external
    /// target or at the instruction-budget boundary for inspection. A resume API is
    /// not implemented yet. An actual return is identified only by the private sentinel.
    /// This is a bounded interpreter path, not proof that a full Windows process can start.
    pub fn run_executable_entry_point(
        &self,
        thread: &mut GuestThreadContext,
        memory: &mut GuestMemory,
        entry_point: u64,
        instruction_budget: u64,
        gs_base: u64,
    ) -> Result<DispatchStop, DispatchError> {
        const RETURN_SENTINEL: u64 = 0xFFFF_FFFF_FFFF_FFF0;
        let original = thread.clone();
        if instruction_budget == 0 || original.gpr[4] & 0xF != 0 {
            return Err(DispatchError::InvalidCallbackStack);
        }
        // Windows x64 function entry: 32-byte shadow space and RSP == 8 mod 16.
        let entry_rsp = original.gpr[4].checked_sub(0x28)
            .ok_or(DispatchError::InvalidCallbackStack)?;
        let stack_end = original.stack.end()
            .map_err(|_| DispatchError::InvalidCallbackStack)?;
        if entry_rsp < original.stack.base || entry_rsp.checked_add(0x28)
            .filter(|end| *end <= stack_end).is_none() {
            return Err(DispatchError::InvalidCallbackStack);
        }
        memory.write_u64(entry_rsp, RETURN_SENTINEL)?;
        if thread.write_gpr_value(4, entry_rsp, 64).is_err() {
            *thread = original;
            return Err(DispatchError::InvalidCallbackStack);
        }
        // PE EXE startup is not DllMain: do not pass hModule/reason/reserved.
        thread.gpr[1] = 0;
        thread.gpr[2] = 0;
        thread.gpr[8] = 0;
        thread.gpr[9] = 0;
        thread.rip = entry_point;
        match self.run_internal(thread, memory, instruction_budget, None, None, None, Some(gs_base)) {
            Ok(stop) => Ok(stop),
            Err(error) => {
                *thread = original;
                Err(error)
            }
        }
    }

    /// Start the executable with the process-wide checked Win32 service table,
    /// guest VM/heap managers, DLL export registry and per-thread GS base.
    pub fn run_executable_entry_point_with_runtime(
        &self,
        thread: &mut GuestThreadContext,
        memory: &mut GuestMemory,
        entry_point: u64,
        instruction_budget: u64,
        services: &Win32MemoryServices,
        virtual_memory: &mut GuestVirtualMemory,
        heaps: &mut GuestHeapManager,
        dll_registry: &crate::guest_dll_registry::GuestDllRegistry,
        gs_base: u64,
    ) -> Result<DispatchStop, DispatchError> {
        const RETURN_SENTINEL: u64 = 0xFFFF_FFFF_FFFF_FFF0;
        let original = thread.clone();
        if instruction_budget == 0 || original.gpr[4] & 0xF != 0 {
            return Err(DispatchError::InvalidCallbackStack);
        }
        let entry_rsp = original.gpr[4].checked_sub(0x28)
            .ok_or(DispatchError::InvalidCallbackStack)?;
        let stack_end = original.stack.end()
            .map_err(|_| DispatchError::InvalidCallbackStack)?;
        if entry_rsp < original.stack.base || entry_rsp.checked_add(0x28)
            .filter(|end| *end <= stack_end).is_none() {
            return Err(DispatchError::InvalidCallbackStack);
        }
        memory.write_u64(entry_rsp, RETURN_SENTINEL)?;
        if thread.write_gpr_value(4, entry_rsp, 64).is_err() {
            *thread = original;
            return Err(DispatchError::InvalidCallbackStack);
        }
        thread.gpr[1] = 0;
        thread.gpr[2] = 0;
        thread.gpr[8] = 0;
        thread.gpr[9] = 0;
        thread.rip = entry_point;
        match self.run_internal_with_dll_registry(
            thread, memory, instruction_budget, Some(services),
            Some(virtual_memory), Some(heaps), Some(gs_base), Some(dll_registry), None,
        ) {
            Ok(stop) => Ok(stop),
            Err(error) => {
                *thread = original;
                Err(error)
            }
        }
    }

    /// Start the executable with the full loaded-module runtime, including the
    /// process unwind registry created during dependency-closure preflight.
    /// This still uses the bounded interpreter; it is not an ARM64 translated-code path.
    pub fn run_executable_entry_point_with_loaded_runtime(
        &self,
        thread: &mut GuestThreadContext,
        memory: &mut GuestMemory,
        entry_point: u64,
        instruction_budget: u64,
        services: &Win32MemoryServices,
        virtual_memory: &mut GuestVirtualMemory,
        heaps: &mut GuestHeapManager,
        dll_registry: &crate::guest_dll_registry::GuestDllRegistry,
        unwind_registry: &crate::guest_unwind::GuestUnwindRegistry,
        gs_base: u64,
    ) -> Result<DispatchStop, DispatchError> {
        const RETURN_SENTINEL: u64 = 0xFFFF_FFFF_FFFF_FFF0;
        let original = thread.clone();
        if instruction_budget == 0 || original.gpr[4] & 0xF != 0 {
            return Err(DispatchError::InvalidCallbackStack);
        }
        let entry_rsp = original.gpr[4].checked_sub(0x28)
            .ok_or(DispatchError::InvalidCallbackStack)?;
        let stack_end = original.stack.end()
            .map_err(|_| DispatchError::InvalidCallbackStack)?;
        if entry_rsp < original.stack.base || entry_rsp.checked_add(0x28)
            .filter(|end| *end <= stack_end).is_none() {
            return Err(DispatchError::InvalidCallbackStack);
        }
        memory.write_u64(entry_rsp, RETURN_SENTINEL)?;
        if thread.write_gpr_value(4, entry_rsp, 64).is_err() {
            *thread = original;
            return Err(DispatchError::InvalidCallbackStack);
        }
        // PE EXE startup receives no DllMain notification arguments.
        thread.gpr[1] = 0;
        thread.gpr[2] = 0;
        thread.gpr[8] = 0;
        thread.gpr[9] = 0;
        thread.rip = entry_point;
        match self.run_internal_with_dll_registry(
            thread, memory, instruction_budget, Some(services),
            Some(virtual_memory), Some(heaps), Some(gs_base),
            Some(dll_registry), Some(unwind_registry),
        ) {
            Ok(stop) => Ok(stop),
            Err(error) => {
                *thread = original;
                Err(error)
            }
        }
    }

    /// Invoke a guest TLS callback with the Windows x64 callback ABI.
    /// RCX=module base, RDX=reason, R8=reserved; a guest sentinel detects RET.
    /// Invoke a TLS callback without a GS base (legacy bounded entry point).
    pub fn run_tls_callback(
        &self, thread: &mut GuestThreadContext, memory: &mut GuestMemory,
        callback: u64, module_base: u64, reason: u32, reserved: u64, instruction_budget: u64,
    ) -> Result<DispatchStop, DispatchError> {
        self.run_tls_callback_internal(thread, memory, callback, module_base, reason, reserved, instruction_budget, None, None, None, None, None, None)
    }

    /// Invoke a TLS callback with the calling guest thread's TEB as GS base.
    pub fn run_tls_callback_with_gs_base(
        &self, thread: &mut GuestThreadContext, memory: &mut GuestMemory,
        callback: u64, module_base: u64, reason: u32, reserved: u64,
        instruction_budget: u64, gs_base: u64,
    ) -> Result<DispatchStop, DispatchError> {
        self.run_tls_callback_internal(thread, memory, callback, module_base, reason, reserved, instruction_budget, Some(gs_base), None, None, None, None, None)
    }

    /// Invoke a TLS callback with Win32 services, VM/heap managers and GS context.
    pub fn run_tls_callback_with_runtime_and_gs_base(
        &self, thread: &mut GuestThreadContext, memory: &mut GuestMemory,
        callback: u64, module_base: u64, reason: u32, reserved: u64,
        instruction_budget: u64, services: &Win32MemoryServices,
        virtual_memory: &mut GuestVirtualMemory, heaps: &mut GuestHeapManager, gs_base: u64,
    ) -> Result<DispatchStop, DispatchError> {
        self.run_tls_callback_internal(thread, memory, callback, module_base, reason, reserved,
            instruction_budget, Some(gs_base), Some(services), Some(virtual_memory), Some(heaps), None, None)
    }

    /// Full TLS callback path, including dynamic DLL lookup APIs.
    pub fn run_tls_callback_with_full_runtime_and_gs_base(
        &self, thread: &mut GuestThreadContext, memory: &mut GuestMemory,
        callback: u64, module_base: u64, reason: u32, reserved: u64,
        instruction_budget: u64, services: &Win32MemoryServices,
        virtual_memory: &mut GuestVirtualMemory, heaps: &mut GuestHeapManager,
        registry: &crate::guest_dll_registry::GuestDllRegistry, gs_base: u64,
    ) -> Result<DispatchStop, DispatchError> {
        self.run_tls_callback_internal(thread, memory, callback, module_base, reason, reserved,
            instruction_budget, Some(gs_base), Some(services), Some(virtual_memory),
            Some(heaps), Some(registry), None)
    }

    fn run_tls_callback_internal(
        &self,
        thread: &mut GuestThreadContext,
        memory: &mut GuestMemory,
        callback: u64,
        module_base: u64,
        reason: u32,
        reserved: u64,
        instruction_budget: u64,
        gs_base: Option<u64>,
        services: Option<&Win32MemoryServices>,
        virtual_memory: Option<&mut GuestVirtualMemory>,
        heaps: Option<&mut GuestHeapManager>,
        dll_registry: Option<&crate::guest_dll_registry::GuestDllRegistry>,
        unwind_registry: Option<&crate::guest_unwind::GuestUnwindRegistry>,
    ) -> Result<DispatchStop, DispatchError> {
        const RETURN_SENTINEL: u64 = 0xFFFF_FFFF_FFFF_FFF0;
        let original = thread.clone();
        if original.gpr[4] & 0xF != 0 { return Err(DispatchError::InvalidCallbackStack); }
        // 32-byte shadow space plus the return-address slot; entry RSP is 8 mod 16.
        let entry_rsp = original.gpr[4].checked_sub(0x28)
            .ok_or(DispatchError::InvalidCallbackStack)?;
        let stack_end = original.stack.end().map_err(|_| DispatchError::InvalidCallbackStack)?;
        if entry_rsp < original.stack.base || entry_rsp >= stack_end {
            return Err(DispatchError::InvalidCallbackStack);
        }
        memory.write_u64(entry_rsp, RETURN_SENTINEL)?;
        thread.write_gpr_value(4, entry_rsp, 64)
            .map_err(|_| DispatchError::InvalidCallbackStack)?;
        thread.gpr[1] = module_base;
        thread.gpr[2] = u64::from(reason);
        thread.gpr[8] = reserved;
        thread.rip = callback;
        let result = match self.run_internal_with_dll_registry(thread, memory, instruction_budget, services, virtual_memory, heaps, gs_base, dll_registry, unwind_registry) {
            Ok(result) => result,
            Err(error) => {
                *thread = original;
                return Err(error);
            }
        };
        if !matches!(result, DispatchStop::ExternalTarget { target: RETURN_SENTINEL, .. }) {
            *thread = original;
            return Err(DispatchError::TlsCallbackDidNotReturn { target: callback });
        }
        let last_error = thread.last_error;
        *thread = original;
        thread.last_error = last_error;
        Ok(result)
    }

    /// Invoke a guest DLL entry point using the same Windows x64 ABI as TLS callbacks.
    /// Returns the DllMain BOOL result (nonzero means success); caller context is restored.
    /// Invoke DllMain without an explicit GS base.
    pub fn run_dll_main(
        &self, thread: &mut GuestThreadContext, memory: &mut GuestMemory,
        entry_point: u64, module_base: u64, reason: u32, reserved: u64,
        instruction_budget: u64,
    ) -> Result<(DispatchStop, bool), DispatchError> {
        self.run_dll_main_internal(thread, memory, entry_point, module_base, reason, reserved, instruction_budget, None, None, None, None, None)
    }

    /// Invoke DllMain with the calling guest thread's TEB as GS base.
    pub fn run_dll_main_with_gs_base(
        &self, thread: &mut GuestThreadContext, memory: &mut GuestMemory,
        entry_point: u64, module_base: u64, reason: u32, reserved: u64,
        instruction_budget: u64, gs_base: u64,
    ) -> Result<(DispatchStop, bool), DispatchError> {
        self.run_dll_main_internal(thread, memory, entry_point, module_base, reason, reserved, instruction_budget, Some(gs_base), None, None, None, None)
    }

    /// Invoke DllMain with services, guest VM/heap managers and GS context.
    pub fn run_dll_main_with_runtime_and_gs_base(
        &self, thread: &mut GuestThreadContext, memory: &mut GuestMemory,
        entry_point: u64, module_base: u64, reason: u32, reserved: u64,
        instruction_budget: u64, services: &Win32MemoryServices,
        virtual_memory: &mut GuestVirtualMemory, heaps: &mut GuestHeapManager, gs_base: u64,
    ) -> Result<(DispatchStop, bool), DispatchError> {
        self.run_dll_main_internal(thread, memory, entry_point, module_base, reason, reserved,
            instruction_budget, Some(gs_base), Some(services), Some(virtual_memory), Some(heaps), None)
    }

    /// Full DllMain path, including GetModuleHandle/GetProcAddress support.
    pub fn run_dll_main_with_full_runtime_and_gs_base(
        &self, thread: &mut GuestThreadContext, memory: &mut GuestMemory,
        entry_point: u64, module_base: u64, reason: u32, reserved: u64,
        instruction_budget: u64, services: &Win32MemoryServices,
        virtual_memory: &mut GuestVirtualMemory, heaps: &mut GuestHeapManager,
        registry: &crate::guest_dll_registry::GuestDllRegistry, gs_base: u64,
    ) -> Result<(DispatchStop, bool), DispatchError> {
        self.run_dll_main_internal(thread, memory, entry_point, module_base, reason, reserved,
            instruction_budget, Some(gs_base), Some(services), Some(virtual_memory),
            Some(heaps), Some(registry))
    }

    fn run_dll_main_internal(
        &self,
        thread: &mut GuestThreadContext,
        memory: &mut GuestMemory,
        entry_point: u64,
        module_base: u64,
        reason: u32,
        reserved: u64,
        instruction_budget: u64,
        gs_base: Option<u64>,
        services: Option<&Win32MemoryServices>,
        virtual_memory: Option<&mut GuestVirtualMemory>,
        heaps: Option<&mut GuestHeapManager>,
        dll_registry: Option<&crate::guest_dll_registry::GuestDllRegistry>,
    ) -> Result<(DispatchStop, bool), DispatchError> {
        const RETURN_SENTINEL: u64 = 0xFFFF_FFFF_FFFF_FFF0;
        let original = thread.clone();
        if original.gpr[4] & 0xF != 0 { return Err(DispatchError::InvalidCallbackStack); }
        let entry_rsp = original.gpr[4].checked_sub(0x28).ok_or(DispatchError::InvalidCallbackStack)?;
        let stack_end = original.stack.end().map_err(|_| DispatchError::InvalidCallbackStack)?;
        if entry_rsp < original.stack.base || entry_rsp >= stack_end { return Err(DispatchError::InvalidCallbackStack); }
        memory.write_u64(entry_rsp, RETURN_SENTINEL)?;
        thread.write_gpr_value(4, entry_rsp, 64).map_err(|_| DispatchError::InvalidCallbackStack)?;
        thread.gpr[1] = module_base;
        thread.gpr[2] = u64::from(reason);
        thread.gpr[8] = reserved;
        thread.rip = entry_point;
        let result = match self.run_internal_with_dll_registry(thread, memory, instruction_budget, services, virtual_memory, heaps, gs_base, dll_registry, None) {
            Ok(result) => result,
            Err(error) => { *thread = original; return Err(error); }
        };
        if !matches!(result, DispatchStop::ExternalTarget { target: RETURN_SENTINEL, .. }) {
            *thread = original;
            return Err(DispatchError::TlsCallbackDidNotReturn { target: entry_point });
        }
        let succeeded = thread.gpr[0] != 0;
        let last_error = thread.last_error;
        *thread = original;
        thread.last_error = last_error;
        Ok((result, succeeded))
    }

    /// Run with import services and the guest virtual-memory allocator.
    pub fn run_with_services_and_vm(
        &self,
        thread: &mut GuestThreadContext,
        memory: &mut GuestMemory,
        instruction_budget: u64,
        services: &Win32MemoryServices,
        virtual_memory: &mut GuestVirtualMemory,
    ) -> Result<DispatchStop, DispatchError> {
        self.run_internal(thread, memory, instruction_budget, Some(services), Some(virtual_memory), None, None)
    }

    /// Run with the VM allocator and guest heap manager for Windows heap APIs.
    pub fn run_with_services_and_runtime(
        &self,
        thread: &mut GuestThreadContext,
        memory: &mut GuestMemory,
        instruction_budget: u64,
        services: &Win32MemoryServices,
        virtual_memory: &mut GuestVirtualMemory,
        heaps: &mut GuestHeapManager,
    ) -> Result<DispatchStop, DispatchError> {
        self.run_internal(thread, memory, instruction_budget, Some(services), Some(virtual_memory), Some(heaps), None)
    }

    /// Run with Win32 services, guest VM/heap managers and a per-thread GS base.
    pub fn run_with_services_and_runtime_and_gs_base(
        &self, thread: &mut GuestThreadContext, memory: &mut GuestMemory,
        instruction_budget: u64, services: &Win32MemoryServices,
        virtual_memory: &mut GuestVirtualMemory, heaps: &mut GuestHeapManager,
        gs_base: u64,
    ) -> Result<DispatchStop, DispatchError> {
        self.run_internal(thread, memory, instruction_budget, Some(services),
            Some(virtual_memory), Some(heaps), Some(gs_base))
    }

    fn run_internal(
        &self,
        thread: &mut GuestThreadContext,
        memory: &mut GuestMemory,
        instruction_budget: u64,
        services: Option<&Win32MemoryServices>,
        virtual_memory: Option<&mut GuestVirtualMemory>,
        heaps: Option<&mut GuestHeapManager>,
        gs_base: Option<u64>,
    ) -> Result<DispatchStop, DispatchError> {
        self.run_internal_with_dll_registry(thread, memory, instruction_budget, services, virtual_memory, heaps, gs_base, None, None)
    }

    pub fn run_with_services_and_runtime_and_dll_registry(
        &self, thread: &mut GuestThreadContext, memory: &mut GuestMemory,
        instruction_budget: u64, services: &Win32MemoryServices,
        virtual_memory: &mut GuestVirtualMemory, heaps: &mut GuestHeapManager,
        registry: &crate::guest_dll_registry::GuestDllRegistry,
    ) -> Result<DispatchStop, DispatchError> {
        self.run_internal_with_dll_registry(thread, memory, instruction_budget, Some(services),
            Some(virtual_memory), Some(heaps), None, Some(registry), None)
    }

    /// Registry-aware runtime path that also supplies the active thread TEB as GS.
    pub fn run_with_services_and_runtime_and_dll_registry_and_gs_base(
        &self, thread: &mut GuestThreadContext, memory: &mut GuestMemory,
        instruction_budget: u64, services: &Win32MemoryServices,
        virtual_memory: &mut GuestVirtualMemory, heaps: &mut GuestHeapManager,
        registry: &crate::guest_dll_registry::GuestDllRegistry, gs_base: u64,
    ) -> Result<DispatchStop, DispatchError> {
        self.run_internal_with_dll_registry(thread, memory, instruction_budget, Some(services),
            Some(virtual_memory), Some(heaps), Some(gs_base), Some(registry), None)
    }

    /// Full guest runtime path with the exact loaded-module unwind registry.
    pub fn run_with_services_and_runtime_and_dll_registry_and_unwind_registry_and_gs_base(
        &self, thread: &mut GuestThreadContext, memory: &mut GuestMemory,
        instruction_budget: u64, services: &Win32MemoryServices,
        virtual_memory: &mut GuestVirtualMemory, heaps: &mut GuestHeapManager,
        registry: &crate::guest_dll_registry::GuestDllRegistry,
        unwind: &crate::guest_unwind::GuestUnwindRegistry, gs_base: u64,
    ) -> Result<DispatchStop, DispatchError> {
        self.run_internal_with_dll_registry(thread, memory, instruction_budget, Some(services),
            Some(virtual_memory), Some(heaps), Some(gs_base), Some(registry), Some(unwind))
    }

    fn run_internal_with_dll_registry(
        &self,
        thread: &mut GuestThreadContext,
        memory: &mut GuestMemory,
        instruction_budget: u64,
        services: Option<&Win32MemoryServices>,
        mut virtual_memory: Option<&mut GuestVirtualMemory>,
        mut heaps: Option<&mut GuestHeapManager>,
        gs_base: Option<u64>,
        dll_registry: Option<&crate::guest_dll_registry::GuestDllRegistry>,
        unwind_registry: Option<&crate::guest_unwind::GuestUnwindRegistry>,
    ) -> Result<DispatchStop, DispatchError> {
        let mut steps = 0u64;
        while steps < instruction_budget {
            let Some(region) = self.region_for(thread.rip) else {
                return Ok(DispatchStop::ExternalTarget { target: thread.rip, steps });
            };
            let outcome = if let Some(gs_base) = gs_base {
                step_with_memory_and_gs_base(thread, &region.bytes, region.start, memory, gs_base)?
            } else {
                step_with_memory(thread, &region.bytes, region.start, memory)?
            };
            steps += 1;
            match outcome {
                StepOutcome::Continue => {}
                StepOutcome::TransferOutsideCode(target) => {
                    if self.region_for(target).is_none() {
                        return Ok(DispatchStop::ExternalTarget { target, steps });
                    }
                }
                StepOutcome::CallOutsideCode(target) => {
                    if self.region_for(target).is_none() {
                        if let Some(services) = services.filter(|registry| registry.contains(target)) {
                            if let Some(dll_registry) = dll_registry {
                                if let Some(virtual_memory) = virtual_memory.as_deref_mut() {
                                    if let Some(heaps) = heaps.as_deref_mut() {
                                        if let Some(unwind) = unwind_registry {
                                            services.dispatch_call_with_runtime_and_dll_registry_and_unwind_registry(
                                                target, thread, memory, virtual_memory, heaps, dll_registry, unwind,
                                            )?;
                                        } else {
                                            services.dispatch_call_with_runtime_and_dll_registry(target, thread, memory, virtual_memory, heaps, dll_registry)?;
                                        }
                                    } else {
                                        services.dispatch_call_with_dll_registry(target, thread, memory, dll_registry)?;
                                    }
                                } else {
                                    services.dispatch_call_with_dll_registry(target, thread, memory, dll_registry)?;
                                }
                            } else if let Some(virtual_memory) = virtual_memory.as_deref_mut() {
                                if let Some(heaps) = heaps.as_deref_mut() {
                                    services.dispatch_call_with_runtime(target, thread, memory, virtual_memory, heaps)?;
                                } else {
                                    services.dispatch_call_with_virtual_memory(target, thread, memory, virtual_memory)?;
                                }
                            } else {
                                services.dispatch_call(target, thread, memory)?;
                            }
                        } else {
                            return Ok(DispatchStop::ExternalTarget { target, steps });
                        }
                    }
                }
                StepOutcome::CodeRangeEnd => {
                    if self.region_for(thread.rip).is_none() {
                        return Ok(DispatchStop::CodeEnd { rip: thread.rip, steps });
                    }
                }
            }
        }
        Ok(DispatchStop::InstructionBudgetExhausted {
            rip: thread.rip,
            steps,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guest_memory::GuestMemoryAccess;
    use crate::guest_stack::GuestStack;
    use crate::guest_thread::ThreadState;

    fn thread(rip: u64) -> GuestThreadContext {
        let mut gpr = [0; 16];
        gpr[4] = 0x8000;
        GuestThreadContext {
            gpr,
            rip,
            rflags: 2, ymm: [[0; 32]; 16], mxcsr: 0x1F80, fs_base: 0, gs_base: 0, last_error: 0,
            process_id: 1,
            thread_id: 1,
            stack: GuestStack::new(0x7000, 0x1000, 0x8000).unwrap(),
            state: ThreadState::Running,
            exit_code: None,
        }
    }

    fn stack_memory() -> GuestMemory {
        let mut memory = GuestMemory::new();
        memory.map(0x7000, 0x1000, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        memory
    }

    #[cfg(feature = "unicorn-backend")]
    #[test]
    fn dispatcher_can_opt_into_real_translated_arm64_function_execution() {
        let mut program = GuestProgram::new();
        // mov eax, 42; ret
        program.add_region(0x4000, vec![0xB8, 0x2A, 0, 0, 0, 0xC3]).unwrap();
        let mut cpu = thread(0x4000);
        cpu.gpr[4] = 0x7FF8;
        let mut memory = stack_memory();
        memory.write_u64(0x7FF8, 0x5000).unwrap();
        let stop = program.run_translated_function_arm64(&mut cpu, &mut memory, 6, 8, 100_000).unwrap();
        assert_eq!(stop, DispatchStop::ExternalTarget { target: 0x5000, steps: 2 });
        assert_eq!(cpu.gpr[0], 42);
        assert_eq!(cpu.gpr[4], 0x8000);
        assert_eq!(cpu.rip, 0x5000);
    }

    #[cfg(feature = "unicorn-backend")]
    #[test]
    fn dispatcher_executes_cmp_immediate_and_both_conditional_paths() {
        let mut program = GuestProgram::new();
        // cmp ecx, 42; je ret; mov eax, 0; ret
        program.add_region(
            0x6200,
            vec![0x83, 0xF9, 0x2A, 0x74, 0x05, 0xB8, 0, 0, 0, 0, 0xC3],
        ).unwrap();

        let mut taken = thread(0x6200);
        taken.gpr[1] = 42;
        taken.gpr[0] = 0x55;
        taken.gpr[4] = 0x7FF8;
        let mut taken_memory = stack_memory();
        taken_memory.write_u64(0x7FF8, 0x7200).unwrap();
        let taken_stop = program.run_translated_function_arm64(
            &mut taken, &mut taken_memory, 11, 8, 100_000,
        ).unwrap();
        assert_eq!(taken_stop, DispatchStop::ExternalTarget {
            target: 0x7200, steps: 3,
        });
        assert_eq!(taken.gpr[0], 0x55);
        assert_eq!(taken.gpr[4], 0x8000);
        assert_eq!(taken.rip, 0x7200);

        let mut not_taken = thread(0x6200);
        not_taken.gpr[1] = 41;
        not_taken.gpr[0] = 0x55;
        not_taken.gpr[4] = 0x7FF8;
        let mut not_taken_memory = stack_memory();
        not_taken_memory.write_u64(0x7FF8, 0x7300).unwrap();
        let not_taken_stop = program.run_translated_function_arm64(
            &mut not_taken, &mut not_taken_memory, 11, 8, 100_000,
        ).unwrap();
        assert_eq!(not_taken_stop, DispatchStop::ExternalTarget {
            target: 0x7300, steps: 4,
        });
        assert_eq!(not_taken.gpr[0], 0);
        assert_eq!(not_taken.gpr[4], 0x8000);
        assert_eq!(not_taken.rip, 0x7300);
        // The same validated source bytes reuse one cached translation while
        // the guest comparison still selects paths from each call's registers.
        assert_eq!(program.translated_function_cache.borrow().len(), 1);
    }

    #[cfg(feature = "unicorn-backend")]
    #[test]
    fn dispatcher_executes_test_immediate_and_zero_flag_paths() {
        let mut program = GuestProgram::new();
        // test ecx, 1; je ret; mov eax, 0; ret
        program.add_region(
            0x6300,
            vec![0xF7, 0xC1, 0x01, 0, 0, 0, 0x74, 0x05, 0xB8, 0, 0, 0, 0, 0xC3],
        ).unwrap();

        let mut zero = thread(0x6300);
        zero.gpr[1] = 2;
        zero.gpr[0] = 0x66;
        zero.gpr[4] = 0x7FF8;
        let mut zero_memory = stack_memory();
        zero_memory.write_u64(0x7FF8, 0x7400).unwrap();
        let zero_stop = program.run_translated_function_arm64(
            &mut zero, &mut zero_memory, 14, 8, 100_000,
        ).unwrap();
        assert_eq!(zero_stop, DispatchStop::ExternalTarget {
            target: 0x7400, steps: 3,
        });
        assert_eq!(zero.gpr[0], 0x66);
        assert_eq!(zero.gpr[1], 2);

        let mut nonzero = thread(0x6300);
        nonzero.gpr[1] = 3;
        nonzero.gpr[0] = 0x66;
        nonzero.gpr[4] = 0x7FF8;
        let mut nonzero_memory = stack_memory();
        nonzero_memory.write_u64(0x7FF8, 0x7500).unwrap();
        let nonzero_stop = program.run_translated_function_arm64(
            &mut nonzero, &mut nonzero_memory, 14, 8, 100_000,
        ).unwrap();
        assert_eq!(nonzero_stop, DispatchStop::ExternalTarget {
            target: 0x7500, steps: 4,
        });
        assert_eq!(nonzero.gpr[0], 0);
        assert_eq!(nonzero.gpr[1], 3);
    }

    #[cfg(feature = "unicorn-backend")]
    #[test]
    fn dispatcher_reuses_cached_arm64_translation_for_same_function_bytes() {
        let mut program = GuestProgram::new();
        program.add_region(0x6000, vec![0xB8, 0x2A, 0, 0, 0, 0xC3]).unwrap();

        let mut first = thread(0x6000);
        first.gpr[4] = 0x7FF8;
        let mut first_memory = stack_memory();
        first_memory.write_u64(0x7FF8, 0x7000).unwrap();
        program.run_translated_function_arm64(&mut first, &mut first_memory, 6, 8, 100_000).unwrap();
        assert_eq!(program.translated_function_cache.borrow().len(), 1);

        let mut second = thread(0x6000);
        second.gpr[4] = 0x7FF8;
        let mut second_memory = stack_memory();
        second_memory.write_u64(0x7FF8, 0x7100).unwrap();
        program.run_translated_function_arm64(&mut second, &mut second_memory, 6, 8, 100_000).unwrap();
        assert_eq!(program.translated_function_cache.borrow().len(), 1);
        assert_eq!(second.gpr[0], 42);
        assert_eq!(second.rip, 0x7100);
    }

    #[cfg(feature = "unicorn-backend")]
    #[test]
    fn dispatcher_executes_translated_internal_branch_and_tail_jump() {
        let mut program = GuestProgram::new();
        // JE -> internal JMP -> RET. All control-flow destinations stay in this function.
        program.add_region(0x4000, vec![0x74, 0x02, 0xC3, 0x90, 0xEB, 0xFC]).unwrap();
        let mut cpu = thread(0x4000);
        cpu.gpr[4] = 0x7FF8;
        cpu.rflags |= 1 << 6;
        let mut memory = stack_memory();
        memory.write_u64(0x7FF8, 0x5000).unwrap();

        let stop = program.run_translated_function_arm64(&mut cpu, &mut memory, 6, 16, 100_000).unwrap();
        assert_eq!(stop, DispatchStop::ExternalTarget { target: 0x5000, steps: 4 });
        assert_eq!(cpu.gpr[4], 0x8000);
        assert_eq!(cpu.rip, 0x5000);
    }

    #[test]
    fn builds_code_map_only_from_read_execute_image_regions() {
        let mut memory = GuestMemory::new();
        memory.map(0x1400_0000, 0x1000, GuestMemoryAccess::READ_ONLY, &[0x4D; 0x1000]).unwrap();
        memory.map(0x1400_1000, 0x1000, GuestMemoryAccess::READ_EXECUTE, &[0x90, 0xC3]).unwrap();
        memory.map(0x1400_2000, 0x1000, GuestMemoryAccess::READ_WRITE, &[0x44; 0x1000]).unwrap();
        let image = GuestLoadedPeImage {
            guest_base: 0x1400_0000,
            image_size: 0x3000,
            entry_point: 0x1400_1000,
            imports_bound: true,
            normal_import_count: 0,
            delay_import_count: 0,
            mapped_regions: vec![0x1400_0000, 0x1400_1000, 0x1400_2000],
        };
        let program = GuestProgram::from_loaded_images(&memory, &[image]).unwrap();
        assert_eq!(program.len(), 1);
        assert!(program.region_for(0x1400_1000).is_some());
        assert!(program.region_for(0x1400_0000).is_none());
        assert!(program.region_for(0x1400_2000).is_none());
    }

    #[test]
    fn code_map_rejects_entry_points_outside_executable_regions() {
        let mut memory = GuestMemory::new();
        memory.map(0x1500_0000, 0x1000, GuestMemoryAccess::READ_ONLY, &[0; 0x1000]).unwrap();
        memory.map(0x1500_1000, 0x1000, GuestMemoryAccess::READ_EXECUTE, &[0x90; 0x1000]).unwrap();
        let image = GuestLoadedPeImage {
            guest_base: 0x1500_0000,
            image_size: 0x2000,
            entry_point: 0x1500_0008,
            imports_bound: true,
            normal_import_count: 0,
            delay_import_count: 0,
            mapped_regions: vec![0x1500_0000, 0x1500_1000],
        };
        assert!(matches!(
            GuestProgram::from_loaded_images(&memory, &[image]),
            Err(ProgramBuildError::MissingExecutableEntryPoint(0x1500_0008)),
        ));
    }

    #[test]
    fn code_map_rejects_image_range_escape_and_executable_budget_overrun() {
        let mut memory = GuestMemory::new();
        memory.map(0x1600_0000, 0x1000, GuestMemoryAccess::READ_EXECUTE, &[0x90; 0x1000]).unwrap();
        let escaped = GuestLoadedPeImage {
            guest_base: 0x1600_1000, image_size: 0x1000, entry_point: 0x1600_1000,
            imports_bound: true, normal_import_count: 0, delay_import_count: 0,
            mapped_regions: vec![0x1600_0000],
        };
        assert!(matches!(GuestProgram::from_loaded_images(&memory, &[escaped]), Err(ProgramBuildError::InvalidImageRange)));

        let mut huge = GuestMemory::new();
        huge.map(0x1700_0000, MAX_GUEST_EXECUTABLE_BYTES + 1, GuestMemoryAccess::READ_EXECUTE, &[]).unwrap();
        let oversized = GuestLoadedPeImage {
            guest_base: 0x1700_0000, image_size: MAX_GUEST_EXECUTABLE_BYTES + 1,
            entry_point: 0x1700_0000, imports_bound: true, normal_import_count: 0,
            delay_import_count: 0, mapped_regions: vec![0x1700_0000],
        };
        assert!(matches!(GuestProgram::from_loaded_images(&huge, &[oversized]), Err(ProgramBuildError::ExecutableByteBudgetExceeded)));
    }

    #[test]
    fn dispatches_direct_jump_across_registered_code_regions() {
        let mut program = GuestProgram::new();
        program.add_region(0x1000, vec![0xE9, 0, 0, 0, 0]).unwrap(); // jmp 0x1005
        program.add_region(0x1005, vec![0x90]).unwrap();
        let mut cpu = thread(0x1000);
        let mut memory = stack_memory();
        assert_eq!(
            program.run(&mut cpu, &mut memory, 8),
            Ok(DispatchStop::CodeEnd { rip: 0x1006, steps: 2 })
        );
    }

    #[test]
    fn dispatches_call_and_return_between_code_regions() {
        let mut program = GuestProgram::new();
        program.add_region(0x2000, vec![0xE8, 0xFB, 0x0F, 0, 0, 0x90]).unwrap();
        program.add_region(0x3000, vec![0xC3]).unwrap();
        let mut cpu = thread(0x2000);
        let mut memory = stack_memory();
        assert_eq!(
            program.run(&mut cpu, &mut memory, 8),
            Ok(DispatchStop::CodeEnd { rip: 0x2006, steps: 3 })
        );
        assert_eq!(cpu.gpr[4], 0x8000);
    }

    #[test]
    fn dispatches_indirect_import_call_to_registered_checked_memory_service() {
        let mut program = GuestProgram::new();
        // call qword ptr [rip+0xA]; nop. IAT slot is at 0x1010.
        program.add_region(0x1000, vec![0xFF, 0x15, 0x0A, 0, 0, 0, 0x90]).unwrap();
        let mut memory = stack_memory();
        const BRIDGE: u64 = 0xFFFF_0000_0000_0100;
        memory.map(0x1010, 8, GuestMemoryAccess::READ_ONLY, &BRIDGE.to_le_bytes()).unwrap();
        memory.map(0x9000, 8, GuestMemoryAccess::READ_WRITE, &[0; 8]).unwrap();
        let mut services = Win32MemoryServices::new();
        services.register(BRIDGE, crate::win32_services::Win32MemoryService::Memset).unwrap();
        let mut cpu = thread(0x1000);
        cpu.gpr[1] = 0x9000; // RCX destination
        cpu.gpr[2] = 0xA5; // RDX fill byte
        cpu.gpr[8] = 4; // R8 length
        assert_eq!(
            program.run_with_services(&mut cpu, &mut memory, 8, &services),
            Ok(DispatchStop::CodeEnd { rip: 0x1007, steps: 2 })
        );
        assert_eq!(memory.read(0x9000, 4), Ok(vec![0xA5; 4]));
        assert_eq!(cpu.gpr[0], 0x9000);
        assert_eq!(cpu.gpr[4], 0x8000);
    }
    #[test]
    fn dispatches_indirect_virtual_alloc_import_through_guest_vm_manager() {
        let mut program = GuestProgram::new();
        program.add_region(0x5000, vec![0xFF, 0x15, 0x0A, 0, 0, 0, 0x90]).unwrap();
        let mut memory = stack_memory();
        const BRIDGE: u64 = 0xFFFF_0000_0000_0200;
        memory.map(0x5010, 8, GuestMemoryAccess::READ_ONLY, &BRIDGE.to_le_bytes()).unwrap();
        let mut services = Win32MemoryServices::new();
        services.register(BRIDGE, crate::win32_services::Win32MemoryService::VirtualAlloc).unwrap();
        let mut vm = GuestVirtualMemory::default();
        let mut cpu = thread(0x5000);
        cpu.gpr[1] = 0;
        cpu.gpr[2] = 0x1800;
        cpu.gpr[8] = 0x3000;
        cpu.gpr[9] = 0x04;
        assert_eq!(
            program.run_with_services_and_vm(&mut cpu, &mut memory, 8, &services, &mut vm),
            Ok(DispatchStop::CodeEnd { rip: 0x5007, steps: 2 })
        );
        let allocation = cpu.gpr[0];
        assert_eq!(vm.allocation_count(), 1);
        memory.write_u32(allocation, 0x1234_5678).unwrap();
        assert_eq!(memory.read_u32(allocation), Ok(0x1234_5678));
    }
    #[test]
    fn dispatches_process_heap_and_heap_alloc_import_calls() {
        let mut program = GuestProgram::new();
        // call [rip+0xA]; mov rcx,rax; call [rip+0xA]; nop
        program.add_region(0x1000, vec![
            0xFF, 0x15, 0x0A, 0, 0, 0,
            0x48, 0x89, 0xC1,
            0xFF, 0x15, 0x0A, 0, 0, 0,
            0x90,
        ]).unwrap();
        let mut memory = stack_memory();
        const GET_PROCESS_HEAP: u64 = 0xFFFF_0000_0000_0300;
        const HEAP_ALLOC: u64 = 0xFFFF_0000_0000_0301;
        memory.map(0x1010, 8, GuestMemoryAccess::READ_ONLY, &GET_PROCESS_HEAP.to_le_bytes()).unwrap();
        memory.map(0x1019, 8, GuestMemoryAccess::READ_ONLY, &HEAP_ALLOC.to_le_bytes()).unwrap();
        let mut services = Win32MemoryServices::new();
        services.register(GET_PROCESS_HEAP, crate::win32_services::Win32MemoryService::GetProcessHeap).unwrap();
        services.register(HEAP_ALLOC, crate::win32_services::Win32MemoryService::HeapAlloc).unwrap();
        let mut vm = GuestVirtualMemory::default();
        let mut heaps = GuestHeapManager::new();
        let mut cpu = thread(0x1000);
        cpu.gpr[2] = 0; // HeapAlloc flags
        cpu.gpr[8] = 64; // allocation size
        assert_eq!(
            program.run_with_services_and_runtime(&mut cpu, &mut memory, 8, &services, &mut vm, &mut heaps),
            Ok(DispatchStop::CodeEnd { rip: 0x1010, steps: 4 })
        );
        assert_eq!(heaps.heap_count(), 1);
        assert_eq!(vm.allocation_count(), 1);
        assert_ne!(cpu.gpr[0], 0);
        memory.write_u64(cpu.gpr[0], 0x1122_3344_5566_7788).unwrap();
        assert_eq!(memory.read_u64(cpu.gpr[0]), Ok(0x1122_3344_5566_7788));
    }
    #[test]
    fn starts_executable_entry_with_windows_x64_frame_and_detects_return() {
        let mut program = GuestProgram::new();
        program.add_region(0x6800, vec![0xB8, 0x2A, 0, 0, 0, 0xC3]).unwrap(); // mov eax,42; ret
        let mut cpu = thread(0x2000);
        let mut memory = stack_memory();
        let stop = program.run_executable_entry_point(&mut cpu, &mut memory, 0x6800, 8, 0x9000).unwrap();
        assert_eq!(stop, DispatchStop::ExternalTarget { target: 0xFFFF_FFFF_FFFF_FFF0, steps: 2 });
        assert_eq!(cpu.rip, 0xFFFF_FFFF_FFFF_FFF0);
        // RET consumes the private return address, so RSP advances by eight.
        assert_eq!(cpu.gpr[4], 0x7FE0);
        assert_eq!(cpu.gpr[0], 42);
        assert_eq!(cpu.gpr[1], 0);
        assert_eq!(memory.read_u64(0x7FD8), Ok(0xFFFF_FFFF_FFFF_FFF0));
    }

    #[test]
    fn loaded_executable_startup_accepts_process_unwind_registry() {
        use crate::guest_unwind::GuestUnwindRegistry;
        let mut program = GuestProgram::new();
        program.add_region(0x6A00, vec![0xC3]).unwrap();
        let mut cpu = thread(0x2000);
        let mut memory = stack_memory();
        let services = Win32MemoryServices::new();
        let mut vm = GuestVirtualMemory::default();
        let mut heaps = GuestHeapManager::new();
        let dlls = crate::guest_dll_registry::GuestDllRegistry::new(8);
        let unwind = GuestUnwindRegistry::new();
        let stop = program.run_executable_entry_point_with_loaded_runtime(
            &mut cpu, &mut memory, 0x6A00, 4, &services, &mut vm, &mut heaps,
            &dlls, &unwind, 0x9000,
        ).unwrap();
        assert_eq!(stop, DispatchStop::ExternalTarget {
            target: 0xFFFF_FFFF_FFFF_FFF0, steps: 1,
        });
        assert_eq!(cpu.gpr[4], 0x7FE0);
    }

    #[test]
    fn executable_entry_yields_at_unresolved_import_without_faking_success() {
        let mut program = GuestProgram::new();
        // call qword ptr [rip+0x0]; ret. The IAT target is deliberately external.
        program.add_region(0x6900, vec![0xFF, 0x15, 0, 0, 0, 0, 0xC3]).unwrap();
        let mut memory = stack_memory();
        const IMPORT: u64 = 0xFFFF_0000_0000_0100;
        memory.map(0x6906, 8, GuestMemoryAccess::READ_ONLY, &IMPORT.to_le_bytes()).unwrap();
        let mut cpu = thread(0x2000);
        let stop = program.run_executable_entry_point(&mut cpu, &mut memory, 0x6900, 8, 0x9000).unwrap();
        assert_eq!(stop, DispatchStop::ExternalTarget { target: IMPORT, steps: 1 });
        assert_eq!(cpu.rip, IMPORT);
        assert_eq!(cpu.gpr[4], 0x7FD0);
    }

    #[test]
    fn reports_external_targets_without_calling_them() {
        let mut program = GuestProgram::new();
        program.add_region(0x4000, vec![0xE9, 0xFB, 0x0F, 0, 0]).unwrap();
        let mut cpu = thread(0x4000);
        let mut memory = stack_memory();
        assert_eq!(
            program.run(&mut cpu, &mut memory, 8),
            Ok(DispatchStop::ExternalTarget { target: 0x5000, steps: 1 })
        );
    }

    #[test]
    fn stops_infinite_guest_loops_at_the_instruction_budget() {
        let mut program = GuestProgram::new();
        program.add_region(0x6000, vec![0xEB, 0xFE]).unwrap(); // jmp $ 
        let mut cpu = thread(0x6000);
        let mut memory = stack_memory();
        assert_eq!(
            program.run(&mut cpu, &mut memory, 5),
            Ok(DispatchStop::InstructionBudgetExhausted { rip: 0x6000, steps: 5 })
        );
    }

    #[test]
    fn rejects_empty_duplicate_overlapping_and_overflowing_regions() {
        let mut program = GuestProgram::new();
        assert_eq!(program.add_region(0x1000, vec![]), Err(ProgramError::EmptyRegion));
        program.add_region(0x1000, vec![0x90, 0x90]).unwrap();
        assert_eq!(program.add_region(0x1000, vec![0x90]), Err(ProgramError::DuplicateRegion));
        assert_eq!(program.add_region(0x1001, vec![0x90]), Err(ProgramError::OverlappingRegions));
        assert_eq!(program.add_region(u64::MAX, vec![0x90]), Err(ProgramError::AddressOverflow));
    }
    #[test]
    fn invokes_guest_tls_callback_with_windows_x64_arguments_and_returns() {
        let mut program = GuestProgram::new();
        program.add_region(0x4000, vec![0xC3]).unwrap(); // ret
        let mut cpu = thread(0x2000);
        let mut memory = stack_memory();
        let result = program.run_tls_callback(&mut cpu, &mut memory, 0x4000, 0x1400_0000, 1, 0, 8).unwrap();
        assert_eq!(result, DispatchStop::ExternalTarget { target: 0xFFFF_FFFF_FFFF_FFF0, steps: 1 });
        assert_eq!(cpu.rip, 0x2000);
        assert_eq!(cpu.gpr[4], 0x8000);
        assert_eq!(memory.read_u64(0x7FD8), Ok(0xFFFF_FFFF_FFFF_FFF0));
    }

    #[test]
    fn rejects_tls_callback_that_does_not_return_to_sentinel() {
        let mut program = GuestProgram::new();
        program.add_region(0x5000, vec![0x90]).unwrap();
        let mut cpu = thread(0x2000);
        let mut memory = stack_memory();
        assert!(matches!(
            program.run_tls_callback(&mut cpu, &mut memory, 0x5000, 0x1400_0000, 1, 0, 1),
            Err(DispatchError::TlsCallbackDidNotReturn { target: 0x5000 })
        ));
        assert_eq!(cpu.rip, 0x2000);
        assert_eq!(cpu.gpr[4], 0x8000);
    }

    #[test]
    fn restores_caller_context_when_tls_callback_hits_unsupported_instruction() {
        let mut program = GuestProgram::new();
        program.add_region(0x6000, vec![0x0F, 0x0B]).unwrap(); // ud2
        let mut cpu = thread(0x2000);
        let original = cpu.clone();
        let mut memory = stack_memory();
        assert!(matches!(
            program.run_tls_callback(&mut cpu, &mut memory, 0x6000, 0x1400_0000, 1, 0, 4),
            Err(DispatchError::Step(_))
        ));
        assert_eq!(cpu, original);
    }

    #[test]
    fn invokes_dll_main_and_returns_guest_bool_result() {
        let mut program = GuestProgram::new();
        program.add_region(0x7000, vec![0xB8, 1, 0, 0, 0, 0xC3]).unwrap(); // mov eax,1; ret
        let mut cpu = thread(0x2000);
        let mut memory = stack_memory();
        let (stop, succeeded) = program.run_dll_main(
            &mut cpu, &mut memory, 0x7000, 0x1400_0000, 1, 0, 8,
        ).unwrap();
        assert!(succeeded);
        assert_eq!(stop, DispatchStop::ExternalTarget { target: 0xFFFF_FFFF_FFFF_FFF0, steps: 2 });
        assert_eq!(cpu.rip, 0x2000);
        assert_eq!(cpu.gpr[4], 0x8000);
    }

    #[test]
    fn dispatcher_passes_guest_teb_base_to_gs_relative_instructions() {
        let mut program = GuestProgram::new();
        program.add_region(0x8000, vec![0x65, 0x48, 0x8B, 0x04, 0x25, 0x68, 0, 0, 0, 0x90]).unwrap();
        let mut memory = stack_memory();
        memory.map(0x9068, 8, GuestMemoryAccess::READ_WRITE, &0xAABB_CCDD_EEFF_0011u64.to_le_bytes()).unwrap();
        let mut cpu = thread(0x8000);
        assert_eq!(
            program.run_with_gs_base(&mut cpu, &mut memory, 4, 0x9000),
            Ok(DispatchStop::CodeEnd { rip: 0x800A, steps: 2 })
        );
        assert_eq!(cpu.gpr[0], 0xAABB_CCDD_EEFF_0011);
    }

    #[test]
    fn tls_callback_can_read_teb_fields_through_gs_base() {
        let mut program = GuestProgram::new();
        program.add_region(0x9000, vec![0x65, 0x48, 0x8B, 0x04, 0x25, 0x68, 0, 0, 0, 0xC3]).unwrap();
        let mut memory = stack_memory();
        memory.map(0x9068, 8, GuestMemoryAccess::READ_WRITE, &0x1234u64.to_le_bytes()).unwrap();
        let mut cpu = thread(0x2000);
        let result = program.run_tls_callback_with_gs_base(
            &mut cpu, &mut memory, 0x9000, 0x1400_0000, 2, 0, 8, 0x9000,
        ).unwrap();
        assert_eq!(result, DispatchStop::ExternalTarget { target: 0xFFFF_FFFF_FFFF_FFF0, steps: 2 });
        assert_eq!(cpu.rip, 0x2000);
    }

}
