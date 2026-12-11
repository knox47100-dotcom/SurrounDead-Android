//! Ordered DLL/TLS lifecycle coordinator.
//!
//! Windows loader notifications are not safe to leave as unrelated manual
//! calls. This coordinator applies dependency-first attach and reverse-order
//! detach, keeping the TLS vector, TLS callbacks and DllMain in one path.
//! It intentionally supports only the GS-aware interpreter path and does not
//! claim complete Windows loader-lock or re-entrancy semantics.

use std::collections::BTreeSet;

use crate::dispatcher::{DispatchStop, GuestProgram};
use crate::guest_dll_registry::{GuestDllError, GuestDllRegistry};
use crate::guest_memory::{GuestMemory, GuestMemoryError};
use crate::guest_teb::{GuestTebError, GuestTebManager};
use crate::guest_thread::GuestThreadContext;
use crate::guest_tls::{GuestTlsCallbackError, GuestTlsCallbackReason, GuestTlsError, GuestTlsManager};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuestDllLifecycleError {
    Dll(GuestDllError),
    Teb(GuestTebError),
    Tls(GuestTlsError),
    TlsCallback(GuestTlsCallbackError),
    Memory(GuestMemoryError),
    DuplicateProcessAttach(String),
    DuplicateModuleInBatch(String),
    MissingProcessAttach(String),
    DuplicateThreadAttach { module: String, thread_id: u32 },
    MissingThreadAttach { module: String, thread_id: u32 },
    DllMainRejected { module: String, reason: u32 },
    UnexpectedDispatchStop { module: String, stop: DispatchStop },
}

impl From<GuestDllError> for GuestDllLifecycleError { fn from(v: GuestDllError) -> Self { Self::Dll(v) } }
impl From<GuestTebError> for GuestDllLifecycleError { fn from(v: GuestTebError) -> Self { Self::Teb(v) } }
impl From<GuestTlsError> for GuestDllLifecycleError { fn from(v: GuestTlsError) -> Self { Self::Tls(v) } }
impl From<GuestTlsCallbackError> for GuestDllLifecycleError { fn from(v: GuestTlsCallbackError) -> Self { Self::TlsCallback(v) } }
impl From<GuestMemoryError> for GuestDllLifecycleError { fn from(v: GuestMemoryError) -> Self { Self::Memory(v) } }

const GUEST_RETURN_SENTINEL: u64 = 0xFFFF_FFFF_FFFF_FFF0;

fn validate_tls_callback_stops(
    module: &str,
    stops: Vec<DispatchStop>,
) -> Result<(), GuestDllLifecycleError> {
    for stop in stops {
        match stop {
            DispatchStop::ExternalTarget { target, .. } if target == GUEST_RETURN_SENTINEL => {}
            other => return Err(GuestDllLifecycleError::UnexpectedDispatchStop {
                module: module.to_owned(),
                stop: other,
            }),
        }
    }
    Ok(())
}

#[derive(Debug, Default)]
pub struct GuestDllLifecycle {
    process_attached: BTreeSet<String>,
    thread_attached: BTreeSet<(String, u32)>,
}

impl GuestDllLifecycle {
    pub fn new() -> Self { Self::default() }
    pub fn process_is_attached(&self, module: &str) -> bool {
        self.process_attached.contains(&normalize(module))
    }
    pub fn thread_is_attached(&self, module: &str, thread_id: u32) -> bool {
        self.thread_attached.contains(&(normalize(module), thread_id))
    }

    /// Attach DLLs in dependency-first order. If one module rejects attach,
    /// already-attached modules are detached in reverse order before returning.
    pub fn process_attach(
        &mut self, modules: &[String], registry: &GuestDllRegistry,
        tls: &mut GuestTlsManager, tebs: &GuestTebManager,
        thread: &mut GuestThreadContext, memory: &mut GuestMemory,
        program: &GuestProgram, instruction_budget: u64,
    ) -> Result<(), GuestDllLifecycleError> {
        let keys = validate_unique_modules(modules)?;
        // Validate the entire batch before invoking guest code. A late duplicate
        // must never leave an earlier DLL attached as a side effect.
        for key in &keys {
            if self.process_attached.contains(key) {
                return Err(GuestDllLifecycleError::DuplicateProcessAttach(key.clone()));
            }
        }
        let mut committed: Vec<String> = Vec::with_capacity(keys.len());
        for key in keys {
            if let Err(error) = self.attach_one(&key, registry, tls, tebs, thread, memory, program,
                GuestTlsCallbackReason::ProcessAttach, 1, instruction_budget) {
                for loaded in committed.iter().rev() {
                    if self.detach_one(loaded, registry, tls, tebs, thread, memory, program,
                        GuestTlsCallbackReason::ProcessDetach, 0, instruction_budget).is_ok() {
                        self.process_attached.remove(loaded);
                    }
                }
                return Err(error);
            }
            self.process_attached.insert(key.clone());
            committed.push(key);
        }
        Ok(())
    }

    /// Process attach variant that routes TLS callbacks and DllMain through
    /// the same process-wide Win32 dispatcher used by the EXE entry point.
    pub fn process_attach_with_runtime(
        &mut self,
        modules: &[String],
        registry: &GuestDllRegistry,
        tls: &mut GuestTlsManager,
        tebs: &GuestTebManager,
        thread: &mut GuestThreadContext,
        memory: &mut GuestMemory,
        program: &GuestProgram,
        instruction_budget: u64,
        services: &crate::win32_services::Win32MemoryServices,
        virtual_memory: &mut crate::guest_virtual_memory::GuestVirtualMemory,
        heaps: &mut crate::guest_heap::GuestHeapManager,
    ) -> Result<(), GuestDllLifecycleError> {
        let keys = validate_unique_modules(modules)?;
        for key in &keys {
            if self.process_attached.contains(key) {
                return Err(GuestDllLifecycleError::DuplicateProcessAttach(key.clone()));
            }
        }
        let mut committed: Vec<String> = Vec::with_capacity(keys.len());
        for key in keys {
            if let Err(error) = self.attach_one_with_runtime(
                &key, registry, tls, tebs, thread, memory, program,
                GuestTlsCallbackReason::ProcessAttach, 1, instruction_budget,
                services, virtual_memory, heaps,
            ) {
                for loaded in committed.iter().rev() {
                    if self.detach_one_with_runtime(
                        loaded, registry, tls, tebs, thread, memory, program,
                        GuestTlsCallbackReason::ProcessDetach, 0, instruction_budget,
                        services, virtual_memory, heaps,
                    ).is_ok() {
                        self.process_attached.remove(loaded);
                    }
                }
                return Err(error);
            }
            self.process_attached.insert(key.clone());
            committed.push(key);
        }
        Ok(())
    }

    fn attach_one_with_runtime(
        &self, name: &str, registry: &GuestDllRegistry, tls: &mut GuestTlsManager,
        tebs: &GuestTebManager, thread: &mut GuestThreadContext, memory: &mut GuestMemory,
        program: &GuestProgram, reason: GuestTlsCallbackReason, reserved: u64,
        budget: u64, services: &crate::win32_services::Win32MemoryServices,
        virtual_memory: &mut crate::guest_virtual_memory::GuestVirtualMemory,
        heaps: &mut crate::guest_heap::GuestHeapManager,
    ) -> Result<(), GuestDllLifecycleError> {
        let base = registry.module_handle(name)?;
        let gs = tebs.gs_base(thread.thread_id)?;
        let has_tls = tls.module_tls_index(base).is_some();
        if has_tls {
            tebs.attach_module_tls(base, thread.thread_id, tls, memory)?;
            let callback_stops = match tls.invoke_callbacks_with_full_runtime_and_gs_base(
                base, thread, memory, program, reason, reserved, budget,
                services, virtual_memory, heaps, registry, gs,
            ) {
                Ok(stops) => stops,
                Err(error) => {
                    let _ = tebs.detach_module_tls(base, thread.thread_id, tls, memory);
                    return Err(error.into());
                }
            };
            if let Err(error) = validate_tls_callback_stops(name, callback_stops) {
                let _ = tebs.detach_module_tls(base, thread.thread_id, tls, memory);
                return Err(error);
            }
        }
        let entry_result = if name.to_ascii_lowercase().ends_with(".exe") {
            Ok(None)
        } else {
            registry.invoke_entry_point_with_full_runtime_and_gs_base(
                name, program, thread, memory, reason as u32, reserved, budget,
                services, virtual_memory, heaps, registry, gs,
            )
        };
        let entry_result = match entry_result {
            Ok(value) => value,
            Err(error) => {
                if has_tls { let _ = tebs.detach_module_tls(base, thread.thread_id, tls, memory); }
                return Err(error.into());
            }
        };
        match entry_result {
            Some((_stop, false)) => {
                if has_tls { let _ = tebs.detach_module_tls(base, thread.thread_id, tls, memory); }
                return Err(GuestDllLifecycleError::DllMainRejected {
                    module: name.to_owned(), reason: reason as u32,
                });
            }
            Some((DispatchStop::ExternalTarget { target, .. }, true)) if target == GUEST_RETURN_SENTINEL => {}
            None => {}
            Some((stop, true)) => {
                if has_tls { let _ = tebs.detach_module_tls(base, thread.thread_id, tls, memory); }
                return Err(GuestDllLifecycleError::UnexpectedDispatchStop {
                    module: name.to_owned(), stop,
                });
            }
        }
        Ok(())
    }

    fn detach_one_with_runtime(
        &self, name: &str, registry: &GuestDllRegistry, tls: &mut GuestTlsManager,
        tebs: &GuestTebManager, thread: &mut GuestThreadContext, memory: &mut GuestMemory,
        program: &GuestProgram, reason: GuestTlsCallbackReason, reserved: u64,
        budget: u64, services: &crate::win32_services::Win32MemoryServices,
        virtual_memory: &mut crate::guest_virtual_memory::GuestVirtualMemory,
        heaps: &mut crate::guest_heap::GuestHeapManager,
    ) -> Result<(), GuestDllLifecycleError> {
        let base = registry.module_handle(name)?;
        let gs = tebs.gs_base(thread.thread_id)?;
        let has_tls = tls.module_tls_index(base).is_some();
        if !name.to_ascii_lowercase().ends_with(".exe") {
            match registry.invoke_entry_point_with_full_runtime_and_gs_base(
                name, program, thread, memory, reason as u32, reserved, budget,
                services, virtual_memory, heaps, registry, gs,
            )? {
                Some((_stop, false)) => return Err(GuestDllLifecycleError::DllMainRejected {
                    module: name.to_owned(), reason: reason as u32,
                }),
                Some((DispatchStop::ExternalTarget { target, .. }, true)) if target == GUEST_RETURN_SENTINEL => {}
                None => {}
                Some((stop, true)) => return Err(GuestDllLifecycleError::UnexpectedDispatchStop {
                    module: name.to_owned(), stop,
                }),
            }
        }
        if has_tls {
            let callback_stops = tls.invoke_callbacks_with_full_runtime_and_gs_base(
                base, thread, memory, program, reason, reserved, budget,
                services, virtual_memory, heaps, registry, gs,
            )?;
            validate_tls_callback_stops(name, callback_stops)?;
            tebs.detach_module_tls(base, thread.thread_id, tls, memory)?;
        }
        Ok(())
    }

    /// Detach in reverse dependency order: DllMain first, then TLS callbacks,
    /// then release the per-thread TLS block and clear the TEB vector slot.
    pub fn process_detach(
        &mut self, modules: &[String], registry: &GuestDllRegistry,
        tls: &mut GuestTlsManager, tebs: &GuestTebManager,
        thread: &mut GuestThreadContext, memory: &mut GuestMemory,
        program: &GuestProgram, instruction_budget: u64,
    ) -> Result<(), GuestDllLifecycleError> {
        let keys = validate_unique_modules(modules)?;
        for key in &keys {
            if !self.process_attached.contains(key.as_str()) {
                return Err(GuestDllLifecycleError::MissingProcessAttach(key.clone()));
            }
        }
        for key in keys.iter().rev() {
            self.detach_one(key, registry, tls, tebs, thread, memory, program,
                GuestTlsCallbackReason::ProcessDetach, 0, instruction_budget)?;
            self.process_attached.remove(key.as_str());
        }
        Ok(())
    }

    pub fn thread_attach(
        &mut self, modules: &[String], registry: &GuestDllRegistry,
        tls: &mut GuestTlsManager, tebs: &GuestTebManager,
        thread: &mut GuestThreadContext, memory: &mut GuestMemory,
        program: &GuestProgram, instruction_budget: u64,
    ) -> Result<(), GuestDllLifecycleError> {
        let keys = validate_unique_modules(modules)?;
        // Preflight all state checks so invalid batches are side-effect free.
        for key in &keys {
            if !self.process_attached.contains(key) {
                return Err(GuestDllLifecycleError::MissingProcessAttach(key.clone()));
            }
            if self.thread_attached.contains(&(key.clone(), thread.thread_id)) {
                return Err(GuestDllLifecycleError::DuplicateThreadAttach { module: key.clone(), thread_id: thread.thread_id });
            }
        }
        let mut committed: Vec<String> = Vec::with_capacity(keys.len());
        for key in keys {
            if let Err(error) = self.attach_one(&key, registry, tls, tebs, thread, memory, program,
                GuestTlsCallbackReason::ThreadAttach, 2, instruction_budget) {
                for loaded in committed.iter().rev() {
                    if self.detach_one(loaded, registry, tls, tebs, thread, memory, program,
                        GuestTlsCallbackReason::ThreadDetach, 0, instruction_budget).is_ok() {
                        self.thread_attached.remove(&(loaded.clone(), thread.thread_id));
                    }
                }
                return Err(error);
            }
            self.thread_attached.insert((key.clone(), thread.thread_id));
            committed.push(key);
        }
        Ok(())
    }

    pub fn thread_detach(
        &mut self, modules: &[String], registry: &GuestDllRegistry,
        tls: &mut GuestTlsManager, tebs: &GuestTebManager,
        thread: &mut GuestThreadContext, memory: &mut GuestMemory,
        program: &GuestProgram, instruction_budget: u64,
    ) -> Result<(), GuestDllLifecycleError> {
        let keys = validate_unique_modules(modules)?;
        for key in &keys {
            if !self.thread_attached.contains(&(key.clone(), thread.thread_id)) {
                return Err(GuestDllLifecycleError::MissingThreadAttach { module: key.clone(), thread_id: thread.thread_id });
            }
        }
        for key in keys.iter().rev() {
            self.detach_one(key, registry, tls, tebs, thread, memory, program,
                GuestTlsCallbackReason::ThreadDetach, 0, instruction_budget)?;
            self.thread_attached.remove(&(key.clone(), thread.thread_id));
        }
        Ok(())
    }

    fn attach_one(
        &self, name: &str, registry: &GuestDllRegistry, tls: &mut GuestTlsManager,
        tebs: &GuestTebManager, thread: &mut GuestThreadContext, memory: &mut GuestMemory,
        program: &GuestProgram, reason: GuestTlsCallbackReason, reserved: u64,
        budget: u64,
    ) -> Result<(), GuestDllLifecycleError> {
        let base = registry.module_handle(name)?;
        let gs = tebs.gs_base(thread.thread_id)?;
        let has_tls = tls.module_tls_index(base).is_some();
        if has_tls {
            tebs.attach_module_tls(base, thread.thread_id, tls, memory)?;
            if let Err(error) = tls.invoke_callbacks_with_gs_base(base, thread, memory, program,
                reason, reserved, budget, gs) {
                let _ = tebs.detach_module_tls(base, thread.thread_id, tls, memory);
                return Err(error.into());
            }
        }
        // The executable's AddressOfEntryPoint is process startup code, not DllMain.
        // TLS callbacks still run for the EXE, but DLL notifications are DLL-only.
        let entry_result = if name.to_ascii_lowercase().ends_with(".exe") {
            Ok(None)
        } else {
            registry.invoke_entry_point_with_gs_base(name, program, thread, memory,
                reason as u32, reserved, budget, gs)
        };
        let entry_result = match entry_result {
            Ok(value) => value,
            Err(error) => {
                if has_tls { let _ = tebs.detach_module_tls(base, thread.thread_id, tls, memory); }
                return Err(error.into());
            }
        };
        match entry_result {
            Some((_stop, false)) => {
                if has_tls {
                    let _ = tebs.detach_module_tls(base, thread.thread_id, tls, memory);
                }
                return Err(GuestDllLifecycleError::DllMainRejected { module: name.to_owned(), reason: reason as u32 });
            }
            Some((DispatchStop::ExternalTarget { .. }, true)) | None => {}
            Some((stop, true)) => {
                if has_tls { let _ = tebs.detach_module_tls(base, thread.thread_id, tls, memory); }
                return Err(GuestDllLifecycleError::UnexpectedDispatchStop { module: name.to_owned(), stop });
            }
        }
        Ok(())
    }

    fn detach_one(
        &self, name: &str, registry: &GuestDllRegistry, tls: &mut GuestTlsManager,
        tebs: &GuestTebManager, thread: &mut GuestThreadContext, memory: &mut GuestMemory,
        program: &GuestProgram, reason: GuestTlsCallbackReason, reserved: u64,
        budget: u64,
    ) -> Result<(), GuestDllLifecycleError> {
        let base = registry.module_handle(name)?;
        let gs = tebs.gs_base(thread.thread_id)?;
        let has_tls = tls.module_tls_index(base).is_some();
        // EXE entry point is dispatched separately after DLL_PROCESS_ATTACH.
        // It must never be called with the DllMain signature.
        if !name.to_ascii_lowercase().ends_with(".exe") {
            match registry.invoke_entry_point_with_gs_base(name, program, thread, memory,
                reason as u32, reserved, budget, gs)? {
                Some((_stop, false)) => return Err(GuestDllLifecycleError::DllMainRejected { module: name.to_owned(), reason: reason as u32 }),
                Some((DispatchStop::ExternalTarget { .. }, true)) | None => {}
                Some((stop, true)) => return Err(GuestDllLifecycleError::UnexpectedDispatchStop { module: name.to_owned(), stop }),
            }
        }
        if has_tls {
            tls.invoke_callbacks_with_gs_base(base, thread, memory, program, reason, reserved, budget, gs)?;
            tebs.detach_module_tls(base, thread.thread_id, tls, memory)?;
        }
        Ok(())
    }
}

fn validate_unique_modules(modules: &[String]) -> Result<Vec<String>, GuestDllLifecycleError> {
    let mut seen = BTreeSet::new();
    let mut keys = Vec::with_capacity(modules.len());
    for name in modules {
        let key = normalize(name);
        if !seen.insert(key.clone()) {
            return Err(GuestDllLifecycleError::DuplicateModuleInBatch(key));
        }
        keys.push(key);
    }
    Ok(keys)
}

fn normalize(name: &str) -> String {
    let mut value = name.trim().to_ascii_lowercase();
    if !value.ends_with(".dll") && !value.ends_with(".exe") { value.push_str(".dll"); }
    value
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::guest_memory::GuestMemoryAccess;
    use crate::guest_stack::GuestStack;
    use crate::guest_thread::ThreadState;
    use crate::pe_exports::PeExportTable;

    fn thread(id: u32) -> GuestThreadContext {
        let mut gpr = [0; 16];
        gpr[4] = 0x8ff8;
        GuestThreadContext {
            gpr, rip: 0x2000, rflags: 2, ymm: [[0; 32]; 16], mxcsr: 0x1F80, fs_base: 0, gs_base: 0, last_error: 0,
            process_id: 7, thread_id: id,
            stack: GuestStack::new(0x8000, 0x1000, 0x8ff8).unwrap(),
            state: ThreadState::Running, exit_code: None,
        }
    }

    fn setup() -> (GuestDllRegistry, GuestTebManager, GuestMemory, GuestThreadContext) {
        let mut memory = GuestMemory::new();
        memory.map(0x8000, 0x1000, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        let mut registry = GuestDllRegistry::new(16);
        let exports = PeExportTable { ordinal_base: 1, by_name: Default::default(), by_ordinal: Default::default() };
        registry.register_module("core.dll", 0x1000_0000, 0x1000, exports.clone()).unwrap();
        registry.register_module("game.dll", 0x1001_0000, 0x1000, exports).unwrap();
        let mut tebs = GuestTebManager::new(0x7000_0000, 32);
        tebs.create_thread(3, 7, 0x9000, 0x8000, &mut memory).unwrap();
        (registry, tebs, memory, thread(3))
    }

    #[test]
    fn process_attach_never_calls_the_executable_entry_point_as_dllmain() {
        let (mut registry, tebs, mut memory, mut cpu) = setup();
        let exports = PeExportTable { ordinal_base: 1, by_name: Default::default(), by_ordinal: Default::default() };
        registry.register_module("root.exe", 0x1002_0000, 0x1000, exports).unwrap();
        registry.set_entry_point("root.exe", Some(0x1002_0100)).unwrap();

        // An empty program cannot execute this address. Successful process attach
        // proves the EXE entry point is not dispatched with the DllMain ABI.
        let mut tls = GuestTlsManager::default();
        let mut lifecycle = GuestDllLifecycle::new();
        let program = GuestProgram::new();
        let modules = vec!["root.exe".to_owned()];
        lifecycle.process_attach(&modules, &registry, &mut tls, &tebs, &mut cpu,
            &mut memory, &program, 16).unwrap();
        assert!(lifecycle.process_is_attached("root.exe"));
        lifecycle.process_detach(&modules, &registry, &mut tls, &tebs, &mut cpu,
            &mut memory, &program, 16).unwrap();
        assert!(!lifecycle.process_is_attached("root.exe"));
    }

    #[test]
    fn duplicate_module_batch_is_rejected_before_any_attach_side_effect() {
        let (registry, tebs, mut memory, mut cpu) = setup();
        let mut tls = GuestTlsManager::default();
        let mut lifecycle = GuestDllLifecycle::new();
        let program = GuestProgram::new();
        let modules = vec!["core.dll".to_owned(), "CORE".to_owned()];
        assert!(matches!(
            lifecycle.process_attach(&modules, &registry, &mut tls, &tebs, &mut cpu,
                &mut memory, &program, 16),
            Err(GuestDllLifecycleError::DuplicateModuleInBatch(name)) if name == "core.dll"
        ));
        assert!(!lifecycle.process_is_attached("core.dll"));
    }

    #[test]
    fn process_attach_and_detach_track_dependency_order_without_tls_modules() {
        let (registry, tebs, mut memory, mut cpu) = setup();
        let mut tls = GuestTlsManager::default();
        let mut lifecycle = GuestDllLifecycle::new();
        let program = GuestProgram::new();
        let modules = vec!["core.dll".to_owned(), "game.dll".to_owned()];
        lifecycle.process_attach(&modules, &registry, &mut tls, &tebs, &mut cpu,
            &mut memory, &program, 16).unwrap();
        assert!(lifecycle.process_is_attached("CORE"));
        assert!(lifecycle.process_is_attached("game.dll"));
        lifecycle.process_detach(&modules, &registry, &mut tls, &tebs, &mut cpu,
            &mut memory, &program, 16).unwrap();
        assert!(!lifecycle.process_is_attached("core.dll"));
        assert!(!lifecycle.process_is_attached("game.dll"));
    }

    #[test]
    fn thread_attach_requires_process_attach_and_is_reversible() {
        let (registry, tebs, mut memory, mut cpu) = setup();
        let mut tls = GuestTlsManager::default();
        let mut lifecycle = GuestDllLifecycle::new();
        let program = GuestProgram::new();
        let modules = vec!["core.dll".to_owned(), "game.dll".to_owned()];
        assert!(matches!(
            lifecycle.thread_attach(&modules, &registry, &mut tls, &tebs, &mut cpu,
                &mut memory, &program, 16),
            Err(GuestDllLifecycleError::MissingProcessAttach(_))
        ));
        lifecycle.process_attach(&modules, &registry, &mut tls, &tebs, &mut cpu,
            &mut memory, &program, 16).unwrap();
        lifecycle.thread_attach(&modules, &registry, &mut tls, &tebs, &mut cpu,
            &mut memory, &program, 16).unwrap();
        assert!(lifecycle.thread_is_attached("game", 3));
        lifecycle.thread_detach(&modules, &registry, &mut tls, &tebs, &mut cpu,
            &mut memory, &program, 16).unwrap();
        assert!(!lifecycle.thread_is_attached("game.dll", 3));
    }
    #[test]
    fn tls_callback_validation_accepts_only_private_return_sentinel() {
        assert_eq!(
            validate_tls_callback_stops(
                "game.dll",
                vec![DispatchStop::ExternalTarget {
                    target: GUEST_RETURN_SENTINEL,
                    steps: 3,
                }],
            ),
            Ok(()),
        );
        assert!(matches!(
            validate_tls_callback_stops(
                "game.dll",
                vec![DispatchStop::ExternalTarget {
                    target: 0x7000_1234,
                    steps: 2,
                }],
            ),
            Err(GuestDllLifecycleError::UnexpectedDispatchStop {
                module,
                stop: DispatchStop::ExternalTarget { target: 0x7000_1234, .. },
            }) if module == "game.dll"
        ));
    }

}
