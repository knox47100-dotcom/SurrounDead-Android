//! Coordinated, fail-closed guest process and initial-thread bootstrap.
//!
//! This composes the existing PEB, TEB, stack and thread-context primitives.
//! It creates guest address-space structures only: it does not start host
//! threads, run loader notifications, call TLS callbacks, or claim Windows
//! process compatibility.

use std::collections::BTreeMap;

use crate::guest_memory::{GuestMemory, GuestMemoryAccess, GuestMemoryError};
use crate::guest_peb::{GuestPeb, GuestPebError, GuestPebManager};
use crate::guest_stack::{GuestStack, GuestStackError};
use crate::guest_teb::{GuestTeb, GuestTebError, GuestTebManager};
use crate::guest_thread::GuestThreadContext;
use crate::guest_tls::{GuestTlsAttachment, GuestTlsError, GuestTlsManager};

pub const DEFAULT_GUEST_STACK_SIZE: u64 = 1024 * 1024;
pub const DEFAULT_GUEST_TLS_SLOTS: usize = 1088;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuestProcessError {
    Memory(GuestMemoryError),
    Peb(GuestPebError),
    Teb(GuestTebError),
    Stack(GuestStackError),
    Tls(GuestTlsError),
    UnknownProcess(u32),
    DuplicateProcess(u32),
    UnknownThread(u32),
    DuplicateThread(u32),
    InvalidStackSize,
    AddressOverflow,
    ProcessHasThreads(u32),
}

impl From<GuestMemoryError> for GuestProcessError {
    fn from(value: GuestMemoryError) -> Self { Self::Memory(value) }
}
impl From<GuestPebError> for GuestProcessError {
    fn from(value: GuestPebError) -> Self { Self::Peb(value) }
}
impl From<GuestTebError> for GuestProcessError {
    fn from(value: GuestTebError) -> Self { Self::Teb(value) }
}
impl From<GuestStackError> for GuestProcessError {
    fn from(value: GuestStackError) -> Self { Self::Stack(value) }
}
impl From<GuestTlsError> for GuestProcessError {
    fn from(value: GuestTlsError) -> Self { Self::Tls(value) }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuestProcessRecord {
    pub process_id: u32,
    pub peb_base: u64,
    pub api_set_base: u64,
}

#[derive(Debug)]
pub struct GuestProcessThread {
    pub context: GuestThreadContext,
    pub teb: GuestTeb,
    pub stack_base: u64,
    pub stack_size: u64,
}

#[derive(Debug, Default)]
pub struct GuestProcessRuntime {
    pebs: GuestPebManager,
    tebs: GuestTebManager,
    tls: GuestTlsManager,
    processes: BTreeMap<u32, GuestProcessRecord>,
    threads: BTreeMap<u32, GuestProcessThread>,
}

impl GuestProcessRuntime {
    pub fn new(teb_base: u64, tls_slots: usize, tls_base: u64) -> Self {
        Self {
            pebs: GuestPebManager::new(),
            tebs: GuestTebManager::new(teb_base, tls_slots),
            tls: GuestTlsManager::new(tls_base, 4096, 16384),
            processes: BTreeMap::new(),
            threads: BTreeMap::new(),
        }
    }

    pub fn process(&self, process_id: u32) -> Option<&GuestProcessRecord> {
        self.processes.get(&process_id)
    }

    pub fn thread(&self, thread_id: u32) -> Option<&GuestProcessThread> {
        self.threads.get(&thread_id)
    }

    pub fn thread_mut(&mut self, thread_id: u32) -> Option<&mut GuestProcessThread> {
        self.threads.get_mut(&thread_id)
    }

    pub fn process_count(&self) -> usize { self.processes.len() }
    pub fn thread_count(&self) -> usize { self.threads.len() }

    /// Map a validated API-set namespace and process PEB as one process record.
    pub fn create_process(
        &mut self,
        process_id: u32,
        peb_base: u64,
        api_set_base: u64,
        api_set_namespace: &[u8],
        memory: &mut GuestMemory,
    ) -> Result<GuestProcessRecord, GuestProcessError> {
        if self.processes.contains_key(&process_id) {
            return Err(GuestProcessError::DuplicateProcess(process_id));
        }
        let peb: GuestPeb = self.pebs.create_process(
            process_id, peb_base, api_set_base, api_set_namespace, memory,
        )?;
        let record = GuestProcessRecord {
            process_id,
            peb_base: peb.peb_base,
            api_set_base: peb.api_set_map,
        };
        self.processes.insert(process_id, record);
        Ok(record)
    }

    /// Create a mapped guest stack, TEB and architectural thread context.
    /// If TEB creation or PEB publication fails, all mappings from this call
    /// are rolled back before the error is returned.
    pub fn create_thread(
        &mut self,
        process_id: u32,
        thread_id: u32,
        entry_rip: u64,
        stack_base: u64,
        stack_size: u64,
        memory: &mut GuestMemory,
    ) -> Result<&GuestProcessThread, GuestProcessError> {
        if !self.processes.contains_key(&process_id) {
            return Err(GuestProcessError::UnknownProcess(process_id));
        }
        if self.threads.contains_key(&thread_id) || self.tebs.thread(thread_id).is_some() {
            return Err(GuestProcessError::DuplicateThread(thread_id));
        }
        if stack_size == 0 || stack_size % 0x1000 != 0 || stack_base % 0x1000 != 0 {
            return Err(GuestProcessError::InvalidStackSize);
        }
        let stack_end = stack_base.checked_add(stack_size)
            .ok_or(GuestProcessError::AddressOverflow)?;
        // Keep the initial architectural RSP 16-byte aligned and inside the
        // mapped stack. The entry point is not invoked by this bootstrap.
        let stack = GuestStack::new(stack_base, stack_size, stack_end & !0xf)?;
        let mapped_stack_size = usize::try_from(stack_size)
            .map_err(|_| GuestProcessError::InvalidStackSize)?;
        memory.map(stack_base, mapped_stack_size, GuestMemoryAccess::READ_WRITE, &[])?;

        let teb = match self.tebs.create_thread(
            thread_id, process_id, stack_end, stack_base, memory,
        ) {
            Ok(teb) => teb,
            Err(error) => {
                let _ = memory.unmap(stack_base);
                return Err(GuestProcessError::Teb(error));
            }
        };

        if let Err(error) = self.pebs.attach_thread(process_id, thread_id, &self.tebs, memory) {
            let _ = self.tebs.destroy_thread(thread_id, memory);
            let _ = memory.unmap(stack_base);
            return Err(GuestProcessError::Peb(error));
        }

        let context = GuestThreadContext::new(entry_rip, stack, process_id, thread_id);
        self.threads.insert(thread_id, GuestProcessThread {
            context,
            teb,
            stack_base,
            stack_size,
        });
        Ok(self.threads.get(&thread_id).expect("thread inserted above"))
    }

    /// Register the already parsed static-TLS template for one mapped PE image.
    /// The image index slot is committed by GuestTlsManager only after its bounds
    /// and duplicate-module checks pass.
    pub fn register_module_tls_template(
        &mut self,
        module_id: u64,
        image_base: u64,
        template: crate::tls_runtime::TlsThreadTemplate,
        memory: &mut GuestMemory,
    ) -> Result<(), GuestProcessError> {
        self.tls.register_module(module_id, image_base, template, memory)
            .map_err(GuestProcessError::Tls)
    }

    /// Register TLS metadata retained by the transactional PE module-set loader.
    /// Returns false for a module without a PE TLS directory.
    pub fn register_loaded_module_tls(
        &mut self,
        module: &crate::guest_module_set_loader::LoadedGuestModule,
        memory: &mut GuestMemory,
    ) -> Result<bool, GuestProcessError> {
        let Some(template) = module.tls_template.clone() else {
            return Ok(false);
        };
        self.register_module_tls_template(
            module.module_id,
            module.loaded.image.guest_base,
            template,
            memory,
        )?;
        Ok(true)
    }

    /// Register every retained TLS template from a loaded module set as one
    /// prevalidated transaction. Modules without a TLS directory are skipped.
    /// The returned count is the number of modules with static TLS.
    pub fn register_loaded_module_set_tls(
        &mut self,
        module_set: &crate::guest_module_set_loader::LoadedGuestModuleSet,
        memory: &mut GuestMemory,
    ) -> Result<usize, GuestProcessError> {
        let batch: Vec<(u64, u64, crate::tls_runtime::TlsThreadTemplate)> =
            module_set.modules.iter().filter_map(|module| {
                module.tls_template.clone().map(|template| (
                    module.module_id,
                    module.loaded.image.guest_base,
                    template,
                ))
            }).collect();
        let count = batch.len();
        self.tls.register_modules_batch(&batch, memory)
            .map_err(GuestProcessError::Tls)?;
        Ok(count)
    }

    /// Attach one module's static TLS block and publish it in the thread TEB.
    pub fn attach_module_tls(
        &mut self,
        module_id: u64,
        thread_id: u32,
        memory: &mut GuestMemory,
    ) -> Result<GuestTlsAttachment, GuestProcessError> {
        if !self.threads.contains_key(&thread_id) {
            return Err(GuestProcessError::UnknownThread(thread_id));
        }
        self.tebs.attach_module_tls(module_id, thread_id, &mut self.tls, memory)
            .map_err(GuestProcessError::Teb)
    }

    /// Tear down the selected guest thread, its TLS blocks, TEB/vector and stack.
    pub fn destroy_thread(
        &mut self,
        thread_id: u32,
        memory: &mut GuestMemory,
    ) -> Result<GuestProcessThread, GuestProcessError> {
        let thread = self.threads.get(&thread_id)
            .ok_or(GuestProcessError::UnknownThread(thread_id))?;
        memory.access(thread.stack_base)?;
        let (teb, _) = self.tebs.destroy_thread_with_tls(thread_id, &mut self.tls, memory)?;
        memory.unmap(thread.stack_base)?;
        let mut removed = self.threads.remove(&thread_id)
            .ok_or(GuestProcessError::UnknownThread(thread_id))?;
        removed.teb = teb;
        Ok(removed)
    }

    /// Run ordered TLS callbacks and DLL_PROCESS_ATTACH notifications for a fully loaded module set.
    /// The module-set loader already provides dependency-first order; the lifecycle coordinator
    /// performs reverse-order rollback if any callback or DllMain rejects initialization.
    pub fn attach_loaded_module_set(
        &mut self,
        module_set: &crate::guest_module_set_loader::LoadedGuestModuleSet,
        lifecycle: &mut crate::guest_dll_lifecycle::GuestDllLifecycle,
        thread_id: u32,
        memory: &mut GuestMemory,
        program: &crate::dispatcher::GuestProgram,
        instruction_budget: u64,
        virtual_memory: &mut crate::guest_virtual_memory::GuestVirtualMemory,
        heaps: &mut crate::guest_heap::GuestHeapManager,
    ) -> Result<(), crate::guest_dll_lifecycle::GuestDllLifecycleError> {
        let names = module_set.load_order.clone();
        let thread = self.threads.get_mut(&thread_id)
            .ok_or(crate::guest_dll_lifecycle::GuestDllLifecycleError::MissingProcessAttach(
                format!("initial-thread:{thread_id}"),
            ))?;
        lifecycle.process_attach_with_runtime(
            &names, &module_set.dll_registry, &mut self.tls, &self.tebs,
            &mut thread.context, memory, program, instruction_budget,
            &module_set.win32_services, virtual_memory, heaps,
        )
    }

    /// A process PEB cannot be removed while any of its guest threads remain.
    pub fn destroy_process(
        &mut self,
        process_id: u32,
        memory: &mut GuestMemory,
    ) -> Result<GuestProcessRecord, GuestProcessError> {
        let record = *self.processes.get(&process_id)
            .ok_or(GuestProcessError::UnknownProcess(process_id))?;
        if self.threads.values().any(|thread| thread.context.process_id == process_id) {
            return Err(GuestProcessError::ProcessHasThreads(process_id));
        }
        self.pebs.destroy_process(process_id, memory)?;
        self.processes.remove(&process_id);
        Ok(record)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guest_peb::read_api_set_namespace_from_peb;

    fn api_set_fixture() -> Vec<u8> {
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
    fn creates_process_and_initial_thread_as_one_coordinated_guest_layout() {
        let mut memory = GuestMemory::new();
        let mut runtime = GuestProcessRuntime::new(0x30000, 16, 0x50000);
        let namespace = api_set_fixture();
        let process = runtime.create_process(7, 0x10000, 0x20000, &namespace, &mut memory).unwrap();
        let thread = runtime.create_thread(7, 11, 0x140001000, 0x100000, 0x10000, &mut memory).unwrap();
        assert_eq!(thread.context.gpr[4] & 0xf, 0);
        assert_eq!(thread.context.rip, 0x140001000);
        assert_eq!(memory.read_u64(thread.teb.teb_base + 0x60).unwrap(), process.peb_base);
        assert_eq!(read_api_set_namespace_from_peb(process.peb_base, &memory)
            .unwrap().resolve("api-ms-win-core-file-l1-1-0", None), Ok("kernelbase.dll"));
        assert_eq!(runtime.process_count(), 1);
        assert_eq!(runtime.thread_count(), 1);
    }

    #[test]
    fn rolls_back_stack_and_teb_when_peb_publication_fails() {
        let mut memory = GuestMemory::new();
        let mut runtime = GuestProcessRuntime::new(0x100000, 16, 0x500000);
        let namespace = api_set_fixture();
        runtime.create_process(1, 0x10000, 0x20000, &namespace, &mut memory).unwrap();
        // Occupy the TEB base so create_thread must fail after mapping its stack.
        memory.map(0x100000, 0x1000, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        let result = runtime.create_thread(1, 2, 0x140001000, 0x300000, 0x10000, &mut memory);
        assert!(matches!(result, Err(GuestProcessError::Teb(_))));
        assert!(memory.access(0x300000).is_err());
        assert_eq!(runtime.thread_count(), 0);
        assert_eq!(runtime.tebs.thread(2), None);
    }

    #[test]
    fn registers_module_tls_attaches_it_to_teb_and_releases_it_on_thread_exit() {
        let mut memory = GuestMemory::new();
        let mut runtime = GuestProcessRuntime::new(0x30000, 16, 0x50000);
        let namespace = api_set_fixture();
        runtime.create_process(7, 0x10000, 0x20000, &namespace, &mut memory).unwrap();
        let thread = runtime.create_thread(7, 11, 0x140001000, 0x100000, 0x10000, &mut memory).unwrap();
        let teb = thread.teb;
        memory.map(0x80000, 0x1000, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        runtime.register_module_tls_template(
            42,
            0x80000,
            crate::tls_runtime::TlsThreadTemplate {
                index_slot_rva: Some(0x20),
                tls_index: 3,
                initial_data: vec![0x41, 0x42, 0x43],
                callback_addresses: Vec::new(),
            },
            &mut memory,
        ).unwrap();
        let attachment = runtime.attach_module_tls(42, 11, &mut memory).unwrap();
        assert_eq!(memory.read_u32(0x80020).unwrap(), 3);
        assert_eq!(memory.read_u64(teb.tls_vector_base + 3 * 8).unwrap(), attachment.block_base);
        assert_eq!(memory.read(attachment.block_base, 3).unwrap(), vec![0x41, 0x42, 0x43]);

        runtime.destroy_thread(11, &mut memory).unwrap();
        assert_eq!(memory.access(attachment.block_base).is_err(), true);
        assert_eq!(memory.access(teb.tls_vector_base).is_err(), true);
        assert_eq!(memory.access(0x100000).is_err(), true);
        runtime.destroy_process(7, &mut memory).unwrap();
    }

    #[test]
    fn refuses_process_teardown_until_all_threads_are_removed() {
        let mut memory = GuestMemory::new();
        let mut runtime = GuestProcessRuntime::new(0x30000, 16, 0x50000);
        let namespace = api_set_fixture();
        runtime.create_process(7, 0x10000, 0x20000, &namespace, &mut memory).unwrap();
        runtime.create_thread(7, 11, 0x140001000, 0x100000, 0x10000, &mut memory).unwrap();
        assert_eq!(runtime.destroy_process(7, &mut memory), Err(GuestProcessError::ProcessHasThreads(7)));
        runtime.destroy_thread(11, &mut memory).unwrap();
        runtime.destroy_process(7, &mut memory).unwrap();
        assert_eq!(runtime.process_count(), 0);
        assert_eq!(runtime.thread_count(), 0);
        assert_eq!(memory.region_count(), 0);
    }

    #[test]
    fn rejects_invalid_stack_without_mapping_anything() {
        let mut memory = GuestMemory::new();
        let mut runtime = GuestProcessRuntime::new(0x30000, 16, 0x50000);
        let namespace = api_set_fixture();
        runtime.create_process(7, 0x10000, 0x20000, &namespace, &mut memory).unwrap();
        let before = memory.region_count();
        assert!(matches!(
            runtime.create_thread(7, 11, 0x140001000, 0x100001, 0x10000, &mut memory),
            Err(GuestProcessError::InvalidStackSize)
        ));
        assert_eq!(memory.region_count(), before);
    }
}
