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
        let mut committed: Vec<String> = Vec::new();
        for name in modules {
            let key = normalize(name);
            if self.process_attached.contains(&key) {
                return Err(GuestDllLifecycleError::DuplicateProcessAttach(key));
            }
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

    /// Detach in reverse dependency order: DllMain first, then TLS callbacks,
    /// then release the per-thread TLS block and clear the TEB vector slot.
    pub fn process_detach(
        &mut self, modules: &[String], registry: &GuestDllRegistry,
        tls: &mut GuestTlsManager, tebs: &GuestTebManager,
        thread: &mut GuestThreadContext, memory: &mut GuestMemory,
        program: &GuestProgram, instruction_budget: u64,
    ) -> Result<(), GuestDllLifecycleError> {
        for name in modules.iter().rev() {
            let key = normalize(name);
            if !self.process_attached.contains(&key) {
                return Err(GuestDllLifecycleError::MissingProcessAttach(key));
            }
            self.detach_one(&key, registry, tls, tebs, thread, memory, program,
                GuestTlsCallbackReason::ProcessDetach, 0, instruction_budget)?;
            self.process_attached.remove(&key);
        }
        Ok(())
    }

    pub fn thread_attach(
        &mut self, modules: &[String], registry: &GuestDllRegistry,
        tls: &mut GuestTlsManager, tebs: &GuestTebManager,
        thread: &mut GuestThreadContext, memory: &mut GuestMemory,
        program: &GuestProgram, instruction_budget: u64,
    ) -> Result<(), GuestDllLifecycleError> {
        let mut committed = Vec::new();
        for name in modules {
            let key = normalize(name);
            if !self.process_attached.contains(&key) {
                return Err(GuestDllLifecycleError::MissingProcessAttach(key));
            }
            if self.thread_attached.contains(&(key.clone(), thread.thread_id)) {
                return Err(GuestDllLifecycleError::DuplicateThreadAttach { module: key, thread_id: thread.thread_id });
            }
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
        for name in modules.iter().rev() {
            let key = normalize(name);
            if !self.thread_attached.contains(&(key.clone(), thread.thread_id)) {
                return Err(GuestDllLifecycleError::MissingThreadAttach { module: key, thread_id: thread.thread_id });
            }
            self.detach_one(&key, registry, tls, tebs, thread, memory, program,
                GuestTlsCallbackReason::ThreadDetach, 0, instruction_budget)?;
            self.thread_attached.remove(&(key, thread.thread_id));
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
        match registry.invoke_entry_point_with_gs_base(name, program, thread, memory,
            reason as u32, reserved, budget, gs)? {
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
        match registry.invoke_entry_point_with_gs_base(name, program, thread, memory,
            reason as u32, reserved, budget, gs)? {
            Some((_stop, false)) => return Err(GuestDllLifecycleError::DllMainRejected { module: name.to_owned(), reason: reason as u32 }),
            Some((DispatchStop::ExternalTarget { .. }, true)) | None => {}
            Some((stop, true)) => return Err(GuestDllLifecycleError::UnexpectedDispatchStop { module: name.to_owned(), stop }),
        }
        if has_tls {
            tls.invoke_callbacks_with_gs_base(base, thread, memory, program, reason, reserved, budget, gs)?;
            tebs.detach_module_tls(base, thread.thread_id, tls, memory)?;
        }
        Ok(())
    }
}

fn normalize(name: &str) -> String {
    let mut value = name.trim().to_ascii_lowercase();
    if !value.ends_with(".dll") && !value.ends_with(".exe") { value.push_str(".dll"); }
    value
}
