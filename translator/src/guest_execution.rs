//! Per-thread guest execution entry points.
//!
//! This layer makes TEB/GS selection an execution invariant: callers identify
//! the guest thread, while the runtime obtains that thread's GS base and
//! synchronizes LastErrorValue back into its TEB after every dispatch attempt.
//! It does not install the host CPU's GS register or provide a scheduler.

use crate::dispatcher::{DispatchError, DispatchStop, GuestProgram};
use crate::guest_heap::GuestHeapManager;
use crate::guest_dll_registry::GuestDllRegistry;
use crate::guest_memory::GuestMemory;
use crate::guest_teb::{GuestTebError, GuestTebManager};
use crate::guest_thread::GuestThreadContext;
use crate::guest_virtual_memory::GuestVirtualMemory;
use crate::guest_unwind::{GuestUnwindError, GuestUnwindRegistry, GuestVirtualUnwindResult};
use crate::win32_services::Win32MemoryServices;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuestExecutionError {
    Teb(GuestTebError),
    Dispatch(DispatchError),
    Unwind(GuestUnwindError),
}

impl From<GuestUnwindError> for GuestExecutionError {
    fn from(value: GuestUnwindError) -> Self { Self::Unwind(value) }
}

impl From<GuestTebError> for GuestExecutionError {
    fn from(value: GuestTebError) -> Self { Self::Teb(value) }
}

/// Runs guest code with the GS base selected from the active guest thread's
/// TEB. LastErrorValue is synchronized even when dispatch returns an error,
/// because a bridged service may have updated it before a later instruction
/// faults.
/// Perform one supervisor-managed Windows x64 virtual unwind for the active
/// guest thread using the registry retained by LoadedGuestModuleSet.
pub fn unwind_guest_thread_with_registry(
    thread: &mut GuestThreadContext,
    memory: &GuestMemory,
    unwind: &GuestUnwindRegistry,
) -> Result<GuestVirtualUnwindResult, GuestExecutionError> {
    Ok(unwind.rtl_virtual_unwind(thread, memory)?)
}

pub fn run_guest_thread(
    program: &GuestProgram,
    thread: &mut GuestThreadContext,
    memory: &mut GuestMemory,
    tebs: &GuestTebManager,
    instruction_budget: u64,
) -> Result<DispatchStop, GuestExecutionError> {
    let gs_base = tebs.gs_base(thread.thread_id)?;
    let result = program.run_with_gs_base(thread, memory, instruction_budget, gs_base)
        .map_err(GuestExecutionError::Dispatch);
    tebs.sync_last_error_from_context(thread, memory)?;
    result
}

/// Full memory-runtime variant. The caller no longer supplies or guesses GS:
/// it is derived from the thread ID and the TEB manager for every invocation.
pub fn run_guest_thread_with_runtime(
    program: &GuestProgram,
    thread: &mut GuestThreadContext,
    memory: &mut GuestMemory,
    tebs: &GuestTebManager,
    instruction_budget: u64,
    services: &Win32MemoryServices,
    virtual_memory: &mut GuestVirtualMemory,
    heaps: &mut GuestHeapManager,
) -> Result<DispatchStop, GuestExecutionError> {
    let gs_base = tebs.gs_base(thread.thread_id)?;
    let result = program.run_with_services_and_runtime_and_gs_base(
        thread, memory, instruction_budget, services, virtual_memory, heaps, gs_base,
    ).map_err(GuestExecutionError::Dispatch);
    tebs.sync_last_error_from_context(thread, memory)?;
    result
}

/// Full runtime path for guest code that uses GetModuleHandle/GetProcAddress.
/// GS is selected from the active guest TEB and LastError is synchronized on exit.
pub fn run_guest_thread_with_runtime_and_dll_registry(
    program: &GuestProgram,
    thread: &mut GuestThreadContext,
    memory: &mut GuestMemory,
    tebs: &GuestTebManager,
    instruction_budget: u64,
    services: &Win32MemoryServices,
    virtual_memory: &mut GuestVirtualMemory,
    heaps: &mut GuestHeapManager,
    dll_registry: &GuestDllRegistry,
) -> Result<DispatchStop, GuestExecutionError> {
    let gs_base = tebs.gs_base(thread.thread_id)?;
    let result = program.run_with_services_and_runtime_and_dll_registry_and_gs_base(
        thread, memory, instruction_budget, services, virtual_memory, heaps, dll_registry, gs_base,
    ).map_err(GuestExecutionError::Dispatch);
    tebs.sync_last_error_from_context(thread, memory)?;
    result
}

/// Launch the EXE entry point using the exact process runtime returned by
/// dependency-closure loading, including its process-owned unwind registry.
pub fn run_loaded_executable_entry_point(
    program: &GuestProgram,
    thread: &mut GuestThreadContext,
    memory: &mut GuestMemory,
    tebs: &GuestTebManager,
    entry_point: u64,
    instruction_budget: u64,
    services: &Win32MemoryServices,
    virtual_memory: &mut GuestVirtualMemory,
    heaps: &mut GuestHeapManager,
    dll_registry: &GuestDllRegistry,
    unwind_registry: &GuestUnwindRegistry,
) -> Result<DispatchStop, GuestExecutionError> {
    let gs_base = tebs.gs_base(thread.thread_id)?;
    let result = program.run_executable_entry_point_with_loaded_runtime(
        thread, memory, entry_point, instruction_budget, services,
        virtual_memory, heaps, dll_registry, unwind_registry, gs_base,
    ).map_err(GuestExecutionError::Dispatch);
    tebs.sync_last_error_from_context(thread, memory)?;
    result
}

/// Complete loaded-module execution path: guest TEB/GS, CRT/Win32 services,
/// guest DLL exports, virtual memory, heaps, and the same .pdata registry
/// produced by the transactional module-set loader.
pub fn run_guest_thread_with_loaded_module_runtime(
    program: &GuestProgram,
    thread: &mut GuestThreadContext,
    memory: &mut GuestMemory,
    tebs: &GuestTebManager,
    instruction_budget: u64,
    services: &Win32MemoryServices,
    virtual_memory: &mut GuestVirtualMemory,
    heaps: &mut GuestHeapManager,
    dll_registry: &GuestDllRegistry,
    unwind_registry: &GuestUnwindRegistry,
) -> Result<DispatchStop, GuestExecutionError> {
    let gs_base = tebs.gs_base(thread.thread_id)?;
    let result = program.run_with_services_and_runtime_and_dll_registry_and_unwind_registry_and_gs_base(
        thread, memory, instruction_budget, services, virtual_memory, heaps,
        dll_registry, unwind_registry, gs_base,
    ).map_err(GuestExecutionError::Dispatch);
    tebs.sync_last_error_from_context(thread, memory)?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guest_stack::GuestStack;
    use crate::guest_thread::ThreadState;

    fn thread(id: u32) -> GuestThreadContext {
        let mut gpr = [0; 16];
        gpr[4] = 0x8ff8;
        GuestThreadContext {
            gpr, rip: 0x2000, rflags: 2, ymm: [[0; 32]; 16], mxcsr: 0x1F80, fs_base: 0, gs_base: 0, last_error: 0x1234,
            process_id: 7, thread_id: id,
            stack: GuestStack::new(0x8000, 0x1000, 0x8ff8).unwrap(),
            state: ThreadState::Running, exit_code: None,
        }
    }

    #[test]
    fn execution_layer_consumes_loaded_unwind_registry() {
        use crate::guest_memory::GuestMemoryAccess;
        use crate::guest_unwind::GuestUnwindRegistry;
        let mut image = vec![0u8; 0x200];
        image[0x80..0x84].copy_from_slice(&[1, 0, 0, 0]);
        let mut pdata = vec![0u8; 12];
        pdata[0..4].copy_from_slice(&0x20u32.to_le_bytes());
        pdata[4..8].copy_from_slice(&0x60u32.to_le_bytes());
        pdata[8..12].copy_from_slice(&0x80u32.to_le_bytes());
        let mut unwind = GuestUnwindRegistry::new();
        unwind.register_module(77, 0x1400_0000, &image, &pdata, 8, 16).unwrap();
        let mut memory = GuestMemory::new();
        memory.map(0x1400_0000, image.len(), GuestMemoryAccess::READ_EXECUTE, &image).unwrap();
        memory.map(0x7000, 0x2000, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        memory.write_u64(0x8000, 0x1500_0000).unwrap();
        let mut cpu = thread(77);
        cpu.rip = 0x1400_0030;
        cpu.gpr[4] = 0x8000;
        cpu.stack.set_rsp(0x8000).unwrap();
        let result = unwind_guest_thread_with_registry(&mut cpu, &memory, &unwind).unwrap();
        assert_eq!(result.return_address, 0x1500_0000);
        assert_eq!(cpu.rip, 0x1500_0000);
        assert_eq!(cpu.gpr[4], 0x8008);
    }

    #[test]
    fn loaded_executable_entry_uses_thread_teb_and_process_unwind_registry() {
        let mut memory = GuestMemory::new();
        let mut tebs = GuestTebManager::new(0x7000_0000, 16);
        tebs.create_thread(11, 7, 0x9000, 0x8000, &mut memory).unwrap();
        memory.map(0x7000, 0x2000, crate::guest_memory::GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        let mut program = GuestProgram::new();
        program.add_region(0xA000, vec![0xC3]).unwrap();
        let mut cpu = thread(11);
        cpu.gpr[4] = 0x8FF0;
        cpu.stack.set_rsp(0x8FF0).unwrap();
        let services = Win32MemoryServices::new();
        let mut vm = GuestVirtualMemory::default();
        let mut heaps = GuestHeapManager::new();
        let dlls = GuestDllRegistry::new(8);
        let unwind = GuestUnwindRegistry::new();
        let stop = run_loaded_executable_entry_point(
            &program, &mut cpu, &mut memory, &tebs, 0xA000, 4,
            &services, &mut vm, &mut heaps, &dlls, &unwind,
        ).unwrap();
        assert_eq!(stop, DispatchStop::ExternalTarget {
            target: 0xFFFF_FFFF_FFFF_FFF0, steps: 1,
        });
        assert_eq!(cpu.gpr[4], 0x8FD8);
        assert_eq!(tebs.last_error(11, &memory), Ok(0x1234));
    }

    #[test]
    fn execution_requires_a_teb_for_the_active_thread() {
        let program = GuestProgram::new();
        let mut memory = GuestMemory::new();
        let tebs = GuestTebManager::default();
        let result = run_guest_thread(&program, &mut thread(9), &mut memory, &tebs, 1);
        assert!(matches!(result, Err(GuestExecutionError::Teb(GuestTebError::UnknownThread(9)))));
    }

    #[test]
    fn execution_selects_thread_teb_and_syncs_last_error_even_on_dispatch_error() {
        let mut memory = GuestMemory::new();
        let mut tebs = GuestTebManager::new(0x7000_0000, 16);
        tebs.create_thread(3, 7, 0x9000, 0x8000, &mut memory).unwrap();
        let mut program = GuestProgram::new();
        // A GS-relative read is deliberately attempted from an unmapped guest
        // address; the wrapper still writes the thread's LastErrorValue to TEB.
        program.add_region(0x2000, vec![0x65, 0x48, 0x8B, 0x04, 0x25, 0x00, 0x00, 0x00, 0x00]).unwrap();
        let mut cpu = thread(3);
        let _ = run_guest_thread(&program, &mut cpu, &mut memory, &tebs, 1);
        assert_eq!(tebs.last_error(3, &memory), Ok(0x1234));
        assert_ne!(tebs.gs_base(3).unwrap(), 0);
        assert_eq!(memory.read_u32(tebs.gs_base(3).unwrap() + 0x68), Ok(0x1234));
    }
}
