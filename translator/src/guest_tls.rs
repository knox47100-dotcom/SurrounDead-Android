//! Guest static-TLS block lifecycle for loaded PE modules.
//!
//! Allocates one independent guest TLS block per (module, thread), writes the
//! module TLS index into the image's validated index slot, and returns callback
//! addresses for the execution layer to invoke. It deliberately does not call
//! callbacks itself or pretend that a Windows TEB/TLS vector already exists.

use std::collections::BTreeMap;

use crate::guest_memory::{GuestMemory, GuestMemoryAccess, GuestMemoryError};
use crate::tls_runtime::{build_tls_thread_template, TlsRuntimeError, TlsThreadTemplate};
use crate::pe_image::{map_pe64_image, read_pe_data_directory, PeImageError};
use crate::dispatcher::{DispatchError, DispatchStop, GuestProgram};
use crate::guest_thread::GuestThreadContext;

pub const GUEST_TLS_PAGE_SIZE: usize = 4096;
pub const MAX_GUEST_TLS_BLOCK_BYTES: usize = 1024 * 1024;
pub const DEFAULT_GUEST_TLS_BASE: u64 = 0x0000_6000_0000_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum GuestTlsCallbackReason { ProcessDetach = 0, ProcessAttach = 1, ThreadAttach = 2, ThreadDetach = 3 }

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuestTlsCallbackError { Tls(GuestTlsError), Dispatch(DispatchError), UnknownModule(u64), NotAttached { module_id: u64, thread_id: u32 } }


#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuestTlsError {
    Memory(GuestMemoryError),
    Template(TlsRuntimeError),
    PeImage(PeImageError),
    DuplicateModule(u64),
    UnknownModule(u64),
    AlreadyAttached { module_id: u64, thread_id: u32 },
    NotAttached { module_id: u64, thread_id: u32 },
    BlockTooLarge,
    AddressOverflow,
}

impl From<GuestMemoryError> for GuestTlsError {
    fn from(value: GuestMemoryError) -> Self { Self::Memory(value) }
}
impl From<TlsRuntimeError> for GuestTlsError {
    fn from(value: TlsRuntimeError) -> Self { Self::Template(value) }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestTlsAttachment {
    pub module_id: u64,
    pub thread_id: u32,
    pub block_base: u64,
    pub block_size: usize,
    /// DLL_THREAD_ATTACH / process-attach work is scheduled by the caller.
    pub callback_addresses: Vec<u64>,
}

#[derive(Debug, Clone)]
struct GuestTlsModule {
    image_base: u64,
    template: TlsThreadTemplate,
}

#[derive(Debug)]
pub struct GuestTlsManager {
    modules: BTreeMap<u64, GuestTlsModule>,
    attachments: BTreeMap<(u64, u32), GuestTlsAttachment>,
    next_base: u64,
    max_modules: usize,
    max_attachments: usize,
}

impl Default for GuestTlsManager {
    fn default() -> Self {
        Self::new(DEFAULT_GUEST_TLS_BASE, 4096, 16384)
    }
}

impl GuestTlsManager {
    pub fn new(first_guest_base: u64, max_modules: usize, max_attachments: usize) -> Self {
        Self {
            modules: BTreeMap::new(),
            attachments: BTreeMap::new(),
            next_base: first_guest_base,
            max_modules,
            max_attachments,
        }
    }

    pub fn module_count(&self) -> usize { self.modules.len() }
    pub fn attachment_count(&self) -> usize { self.attachments.len() }
    pub fn attached_modules_for_thread(&self, thread_id: u32) -> Vec<(u64, u32)> {
        self.attachments.keys().filter(|(_, tid)| *tid == thread_id).filter_map(|(module_id, _)| self.modules.get(module_id).map(|module| (*module_id, module.template.tls_index))).collect()
    }
    pub fn module_tls_index(&self, module_id: u64) -> Option<u32> { self.modules.get(&module_id).map(|module| module.template.tls_index) }

    /// Execute the callbacks belonging to an attached module/thread pair.
    /// Callback code must already be registered in GuestProgram; unsupported
    /// guest instructions or imports stop the sequence without pretending success.
    pub fn invoke_callbacks(
        &self,
        module_id: u64,
        thread: &mut GuestThreadContext,
        memory: &mut GuestMemory,
        program: &GuestProgram,
        reason: GuestTlsCallbackReason,
        reserved: u64,
        instruction_budget_per_callback: u64,
    ) -> Result<Vec<DispatchStop>, GuestTlsCallbackError> {
        let attachment = self.attachments.get(&(module_id, thread.thread_id))
            .ok_or(GuestTlsCallbackError::NotAttached { module_id, thread_id: thread.thread_id })?;
        let module_base = self.modules.get(&module_id)
            .ok_or(GuestTlsCallbackError::UnknownModule(module_id))?.image_base;
        let callbacks = attachment.callback_addresses.clone();
        let mut outcomes = Vec::with_capacity(callbacks.len());
        for callback in callbacks {
            outcomes.push(program.run_tls_callback(
                thread, memory, callback, module_base, reason as u32, reserved,
                instruction_budget_per_callback,
            ).map_err(GuestTlsCallbackError::Dispatch)?);
        }
        Ok(outcomes)
    }


    /// Invoke callbacks with the attached thread's TEB base supplied as guest GS.
    pub fn invoke_callbacks_with_gs_base(
        &self,
        module_id: u64,
        thread: &mut GuestThreadContext,
        memory: &mut GuestMemory,
        program: &GuestProgram,
        reason: GuestTlsCallbackReason,
        reserved: u64,
        instruction_budget_per_callback: u64,
        gs_base: u64,
    ) -> Result<Vec<DispatchStop>, GuestTlsCallbackError> {
        let attachment = self.attachments.get(&(module_id, thread.thread_id))
            .ok_or(GuestTlsCallbackError::NotAttached { module_id, thread_id: thread.thread_id })?;
        let module_base = self.modules.get(&module_id)
            .ok_or(GuestTlsCallbackError::UnknownModule(module_id))?.image_base;
        let callbacks = attachment.callback_addresses.clone();
        let mut outcomes = Vec::with_capacity(callbacks.len());
        for callback in callbacks {
            outcomes.push(program.run_tls_callback_with_gs_base(
                thread, memory, callback, module_base, reason as u32, reserved,
                instruction_budget_per_callback, gs_base,
            ).map_err(GuestTlsCallbackError::Dispatch)?);
        }
        Ok(outcomes)
    }

    /// Invoke attached TLS callbacks with bridged Win32 services and the TEB GS base.
    pub fn invoke_callbacks_with_runtime_and_gs_base(
        &self, module_id: u64, thread: &mut GuestThreadContext, memory: &mut GuestMemory,
        program: &GuestProgram, reason: GuestTlsCallbackReason, reserved: u64,
        instruction_budget_per_callback: u64, services: &crate::win32_services::Win32MemoryServices,
        virtual_memory: &mut crate::guest_virtual_memory::GuestVirtualMemory,
        heaps: &mut crate::guest_heap::GuestHeapManager, gs_base: u64,
    ) -> Result<Vec<DispatchStop>, GuestTlsCallbackError> {
        let attachment = self.attachments.get(&(module_id, thread.thread_id))
            .ok_or(GuestTlsCallbackError::NotAttached { module_id, thread_id: thread.thread_id })?;
        let module_base = self.modules.get(&module_id)
            .ok_or(GuestTlsCallbackError::UnknownModule(module_id))?.image_base;
        let callbacks = attachment.callback_addresses.clone();
        let mut outcomes = Vec::with_capacity(callbacks.len());
        for callback in callbacks {
            outcomes.push(program.run_tls_callback_with_runtime_and_gs_base(
                thread, memory, callback, module_base, reason as u32, reserved,
                instruction_budget_per_callback, services, virtual_memory, heaps, gs_base,
            ).map_err(GuestTlsCallbackError::Dispatch)?);
        }
        Ok(outcomes)
    }

    /// Invoke callbacks with the full process Win32 service and DLL export context.
    pub fn invoke_callbacks_with_full_runtime_and_gs_base(
        &self, module_id: u64, thread: &mut GuestThreadContext, memory: &mut GuestMemory,
        program: &GuestProgram, reason: GuestTlsCallbackReason, reserved: u64,
        budget: u64, services: &crate::win32_services::Win32MemoryServices,
        virtual_memory: &mut crate::guest_virtual_memory::GuestVirtualMemory,
        heaps: &mut crate::guest_heap::GuestHeapManager,
        registry: &crate::guest_dll_registry::GuestDllRegistry, gs_base: u64,
    ) -> Result<Vec<DispatchStop>, GuestTlsCallbackError> {
        let attachment = self.attachments.get(&(module_id, thread.thread_id))
            .ok_or(GuestTlsCallbackError::NotAttached { module_id, thread_id: thread.thread_id })?;
        let module_base = self.modules.get(&module_id)
            .ok_or(GuestTlsCallbackError::UnknownModule(module_id))?.image_base;
        let callbacks = attachment.callback_addresses.clone();
        let mut outcomes = Vec::with_capacity(callbacks.len());
        for callback in callbacks {
            outcomes.push(program.run_tls_callback_with_full_runtime_and_gs_base(
                thread, memory, callback, module_base, reason as u32, reserved, budget,
                services, virtual_memory, heaps, registry, gs_base,
            ).map_err(GuestTlsCallbackError::Dispatch)?);
        }
        Ok(outcomes)
    }

    /// Parse the PE TLS data directory from a DLL/EXE file and register its
    /// initialized static-TLS template against an image already mapped in GuestMemory.
    pub fn register_pe_file_module(
        &mut self,
        module_id: u64,
        file: &[u8],
        guest_base: u64,
        tls_index: u32,
        max_callbacks: usize,
        max_block_bytes: usize,
        memory: &mut GuestMemory,
    ) -> Result<bool, GuestTlsError> {
        let image = map_pe64_image(file, guest_base).map_err(GuestTlsError::PeImage)?;
        let (tls_directory_rva, _) = read_pe_data_directory(file, 9).map_err(GuestTlsError::PeImage)?;
        let Some(template) = build_tls_thread_template(
            &image.image, guest_base, tls_directory_rva, tls_index,
            max_callbacks, max_block_bytes,
        ).map_err(GuestTlsError::Template)? else { return Ok(false); };
        self.register_module(module_id, guest_base, template, memory)?;
        Ok(true)
    }

    /// Register a complete module-set TLS batch atomically.
    ///
    /// Every module ID, template size and image index slot is validated before
    /// the first guest-memory write. Previous index values are retained so an
    /// unexpected write failure can restore the already touched slots.
    pub fn register_modules_batch(
        &mut self,
        modules: &[(u64, u64, TlsThreadTemplate)],
        memory: &mut GuestMemory,
    ) -> Result<(), GuestTlsError> {
        if self.modules.len().saturating_add(modules.len()) > self.max_modules {
            return Err(GuestTlsError::BlockTooLarge);
        }
        let mut ids = std::collections::BTreeSet::new();
        let mut slots = Vec::with_capacity(modules.len());
        for (module_id, image_base, template) in modules {
            if self.modules.contains_key(module_id) || !ids.insert(*module_id) {
                return Err(GuestTlsError::DuplicateModule(*module_id));
            }
            if template.initial_data.len() > MAX_GUEST_TLS_BLOCK_BYTES {
                return Err(GuestTlsError::BlockTooLarge);
            }
            if let Some(slot_rva) = template.index_slot_rva {
                let slot = image_base.checked_add(u64::from(slot_rva))
                    .ok_or(GuestTlsError::AddressOverflow)?;
                memory.check_read(slot, 4)?;
                memory.check_write(slot, 4)?;
                slots.push(Some((slot, memory.read_u32(slot)?)));
            } else {
                slots.push(None);
            }
        }

        let mut written = 0usize;
        for ((_, _, template), slot) in modules.iter().zip(slots.iter()) {
            if let Some((address, _)) = slot {
                if let Err(error) = memory.write_u32(*address, template.tls_index) {
                    for prior in (0..written).rev() {
                        if let Some((restore_address, old_value)) = slots[prior] {
                            let _ = memory.write_u32(restore_address, old_value);
                        }
                    }
                    return Err(GuestTlsError::Memory(error));
                }
            }
            written += 1;
        }

        for (module_id, image_base, template) in modules {
            self.modules.insert(*module_id, GuestTlsModule {
                image_base: *image_base,
                template: template.clone(),
            });
        }
        Ok(())
    }

    /// Register a parsed TLS template and commit its module index to the loaded
    /// image. The image slot must already be mapped writable in GuestMemory.
    pub fn register_module(
        &mut self,
        module_id: u64,
        image_base: u64,
        template: TlsThreadTemplate,
        memory: &mut GuestMemory,
    ) -> Result<(), GuestTlsError> {
        if self.modules.contains_key(&module_id) {
            return Err(GuestTlsError::DuplicateModule(module_id));
        }
        if self.modules.len() >= self.max_modules {
            return Err(GuestTlsError::BlockTooLarge);
        }
        if template.initial_data.len() > MAX_GUEST_TLS_BLOCK_BYTES {
            return Err(GuestTlsError::BlockTooLarge);
        }
        if let Some(slot_rva) = template.index_slot_rva {
            let slot = image_base.checked_add(u64::from(slot_rva))
                .ok_or(GuestTlsError::AddressOverflow)?;
            memory.write_u32(slot, template.tls_index)?;
        }
        self.modules.insert(module_id, GuestTlsModule { image_base, template });
        Ok(())
    }

    /// Allocate a private TLS block for this module/thread pair. The returned
    /// callback list is a work item for the guest execution engine, not proof
    /// that TLS callbacks have already run.
    pub fn attach_thread(
        &mut self,
        module_id: u64,
        thread_id: u32,
        memory: &mut GuestMemory,
    ) -> Result<GuestTlsAttachment, GuestTlsError> {
        let key = (module_id, thread_id);
        // Resolve module identity before checking global capacity so callers
        // receive a stable UnknownModule result for invalid module IDs.
        let module = self.modules.get(&module_id)
            .ok_or(GuestTlsError::UnknownModule(module_id))?;
        if self.attachments.contains_key(&key) {
            return Err(GuestTlsError::AlreadyAttached { module_id, thread_id });
        }
        if self.attachments.len() >= self.max_attachments {
            return Err(GuestTlsError::BlockTooLarge);
        }
        let _validated_image_base = module.image_base;
        let data = &module.template.initial_data;
        if data.len() > MAX_GUEST_TLS_BLOCK_BYTES {
            return Err(GuestTlsError::BlockTooLarge);
        }
        let block_size = data.len().max(1)
            .checked_add(GUEST_TLS_PAGE_SIZE - 1)
            .ok_or(GuestTlsError::AddressOverflow)?
            / GUEST_TLS_PAGE_SIZE * GUEST_TLS_PAGE_SIZE;
        let block_base = self.next_base;
        let next_base = block_base.checked_add(block_size as u64)
            .ok_or(GuestTlsError::AddressOverflow)?;
        let callbacks = module.template.callback_addresses.clone();

        memory.map(block_base, block_size, GuestMemoryAccess::READ_WRITE, data)?;
        self.next_base = next_base;
        let attachment = GuestTlsAttachment {
            module_id,
            thread_id,
            block_base,
            block_size,
            callback_addresses: callbacks,
        };
        self.attachments.insert(key, attachment.clone());
        Ok(attachment)
    }

    pub fn attachment(&self, module_id: u64, thread_id: u32) -> Option<&GuestTlsAttachment> {
        self.attachments.get(&(module_id, thread_id))
    }

    pub fn detach_thread(
        &mut self,
        module_id: u64,
        thread_id: u32,
        memory: &mut GuestMemory,
    ) -> Result<GuestTlsAttachment, GuestTlsError> {
        let key = (module_id, thread_id);
        let attachment = self.attachments.get(&key)
            .ok_or(GuestTlsError::NotAttached { module_id, thread_id })?;
        // Unmap first; preserve bookkeeping if GuestMemory reports a failure.
        memory.unmap(attachment.block_base)?;
        Ok(self.attachments.remove(&key).expect("attachment checked above"))
    }

    /// Detach every module's TLS block for a guest thread. If one unmap fails,
    /// earlier successful detachments remain committed and the error is returned.
    pub fn detach_all_for_thread(
        &mut self,
        thread_id: u32,
        memory: &mut GuestMemory,
    ) -> Result<Vec<GuestTlsAttachment>, GuestTlsError> {
        let keys: Vec<(u64, u32)> = self.attachments.keys()
            .filter(|(_, tid)| *tid == thread_id).copied().collect();
        let mut removed = Vec::with_capacity(keys.len());
        for (module_id, tid) in keys {
            removed.push(self.detach_thread(module_id, tid, memory)?);
        }
        Ok(removed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn template(index: u32, bytes: &[u8], callbacks: &[u64]) -> TlsThreadTemplate {
        TlsThreadTemplate {
            index_slot_rva: Some(0x20),
            tls_index: index,
            initial_data: bytes.to_vec(),
            callback_addresses: callbacks.to_vec(),
        }
    }

    fn mapped_image(memory: &mut GuestMemory, base: u64) {
        memory.map(base, 0x1000, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
    }

    #[test]
    fn allocates_independent_initialized_tls_blocks_per_thread() {
        let mut memory = GuestMemory::new();
        let image_base = 0x1400_0000;
        mapped_image(&mut memory, image_base);
        let mut tls = GuestTlsManager::default();
        tls.register_module(1, image_base, template(3, &[1, 2, 3, 4], &[0x1400_1234]), &mut memory).unwrap();
        assert_eq!(memory.read_u32(image_base + 0x20), Ok(3));

        let a = tls.attach_thread(1, 10, &mut memory).unwrap();
        let b = tls.attach_thread(1, 11, &mut memory).unwrap();
        assert_ne!(a.block_base, b.block_base);
        assert_eq!(memory.read(a.block_base, 4), Ok(vec![1, 2, 3, 4]));
        assert_eq!(memory.read(b.block_base, 4), Ok(vec![1, 2, 3, 4]));
        memory.write(a.block_base, &[9]).unwrap();
        assert_eq!(memory.read(a.block_base, 1), Ok(vec![9]));
        assert_eq!(memory.read(b.block_base, 1), Ok(vec![1]));
        assert_eq!(a.callback_addresses, vec![0x1400_1234]);
    }

    #[test]
    fn rejects_duplicate_module_and_duplicate_thread_attachment() {
        let mut memory = GuestMemory::new();
        let image_base = 0x1400_0000;
        mapped_image(&mut memory, image_base);
        let mut tls = GuestTlsManager::default();
        tls.register_module(1, image_base, template(2, &[7], &[]), &mut memory).unwrap();
        assert_eq!(tls.register_module(1, image_base, template(2, &[7], &[]), &mut memory),
            Err(GuestTlsError::DuplicateModule(1)));
        tls.attach_thread(1, 5, &mut memory).unwrap();
        assert_eq!(tls.attach_thread(1, 5, &mut memory),
            Err(GuestTlsError::AlreadyAttached { module_id: 1, thread_id: 5 }));
    }

    #[test]
    fn detach_releases_only_the_requested_thread_block() {
        let mut memory = GuestMemory::new();
        let image_base = 0x1400_0000;
        mapped_image(&mut memory, image_base);
        let mut tls = GuestTlsManager::default();
        tls.register_module(1, image_base, template(4, &[8, 9], &[]), &mut memory).unwrap();
        let a = tls.attach_thread(1, 20, &mut memory).unwrap();
        let b = tls.attach_thread(1, 21, &mut memory).unwrap();
        let removed = tls.detach_thread(1, 20, &mut memory).unwrap();
        assert_eq!(removed, a);
        assert_eq!(memory.read(a.block_base, 1), Err(GuestMemoryError::UnmappedAddress));
        assert_eq!(memory.read(b.block_base, 2), Ok(vec![8, 9]));
        assert_eq!(tls.attachment_count(), 1);
    }

    #[test]
    fn rolls_back_registration_if_image_index_slot_is_not_writable() {
        let mut memory = GuestMemory::new();
        let image_base = 0x1400_0000;
        memory.map(image_base, 0x1000, GuestMemoryAccess::READ_ONLY, &[]).unwrap();
        let mut tls = GuestTlsManager::default();
        assert_eq!(tls.register_module(1, image_base, template(9, &[1], &[]), &mut memory),
            Err(GuestTlsError::Memory(GuestMemoryError::AccessDenied)));
        assert_eq!(tls.module_count(), 0);
    }

    #[test]
    fn batch_registration_validates_all_slots_before_mutating_any_module() {
        let mut memory = GuestMemory::new();
        let first = 0x1400_0000;
        let second = 0x1500_0000;
        mapped_image(&mut memory, first);
        memory.map(second, 0x1000, GuestMemoryAccess::READ_ONLY, &[]).unwrap();
        let mut tls = GuestTlsManager::default();
        let batch = vec![
            (1, first, template(4, &[1], &[])),
            (2, second, template(5, &[2], &[])),
        ];
        assert_eq!(
            tls.register_modules_batch(&batch, &mut memory),
            Err(GuestTlsError::Memory(GuestMemoryError::AccessDenied))
        );
        assert_eq!(tls.module_count(), 0);
        assert_eq!(memory.read_u32(first + 0x20), Ok(0));
        assert_eq!(memory.read_u32(second + 0x20), Ok(0));
    }

    #[test]
    fn batch_registration_commits_all_modules_and_index_slots() {
        let mut memory = GuestMemory::new();
        let first = 0x1400_0000;
        let second = 0x1500_0000;
        mapped_image(&mut memory, first);
        mapped_image(&mut memory, second);
        let mut tls = GuestTlsManager::default();
        let batch = vec![
            (1, first, template(4, &[1], &[])),
            (2, second, template(5, &[2], &[])),
        ];
        tls.register_modules_batch(&batch, &mut memory).unwrap();
        assert_eq!(tls.module_count(), 2);
        assert_eq!(memory.read_u32(first + 0x20), Ok(4));
        assert_eq!(memory.read_u32(second + 0x20), Ok(5));
    }

    #[test]
    fn bounds_tls_block_and_attachment_counts() {
        let mut memory = GuestMemory::new();
        let image_base = 0x1400_0000;
        mapped_image(&mut memory, image_base);
        let mut tls = GuestTlsManager::new(0x6000_0000, 1, 1);
        tls.register_module(1, image_base, template(1, &[1], &[]), &mut memory).unwrap();
        tls.attach_thread(1, 1, &mut memory).unwrap();
        assert_eq!(tls.attach_thread(1, 2, &mut memory),
            Err(GuestTlsError::BlockTooLarge));
        assert_eq!(tls.attach_thread(2, 1, &mut memory),
            Err(GuestTlsError::UnknownModule(2)));
    }
    #[test]
    fn invokes_registered_module_tls_callbacks_through_guest_program() {
        use crate::dispatcher::{DispatchStop, GuestProgram};
        use crate::guest_stack::GuestStack;
        use crate::guest_thread::GuestThreadContext;
        let mut memory = GuestMemory::new();
        let image_base = 0x1400_0000;
        mapped_image(&mut memory, image_base);
        let mut tls = GuestTlsManager::default();
        tls.register_module(44, image_base, template(4, &[1, 2], &[0x1400_1000]), &mut memory).unwrap();
        tls.attach_thread(44, 7, &mut memory).unwrap();
        let mut program = GuestProgram::new();
        program.add_region(0x1400_1000, vec![0xC3]).unwrap();
        let mut thread = GuestThreadContext::new(
            0x1400_2000, GuestStack::new(0x7000, 0x1000, 0x8000).unwrap(), 1, 7,
        );
        memory.map(0x7000, 0x1000, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        let outcomes = tls.invoke_callbacks(
            44, &mut thread, &mut memory, &program,
            GuestTlsCallbackReason::ThreadAttach, 0, 8,
        ).unwrap();
        assert_eq!(outcomes, vec![DispatchStop::ExternalTarget {
            target: 0xFFFF_FFFF_FFFF_FFF0, steps: 1,
        }]);
        assert_eq!(thread.rip, 0x1400_2000);
        assert_eq!(thread.gpr[4], 0x8000);
    }

    #[test]
    fn registers_static_tls_directly_from_a_mapped_pe_file() {
        use crate::guest_memory::GuestMemoryAccess;
        fn put16(bytes: &mut [u8], at: usize, value: u16) { bytes[at..at+2].copy_from_slice(&value.to_le_bytes()); }
        fn put32(bytes: &mut [u8], at: usize, value: u32) { bytes[at..at+4].copy_from_slice(&value.to_le_bytes()); }
        fn put64(bytes: &mut [u8], at: usize, value: u64) { bytes[at..at+8].copy_from_slice(&value.to_le_bytes()); }
        let mut file = vec![0u8; 0x1200];
        file[0..2].copy_from_slice(b"MZ");
        put32(&mut file, 0x3C, 0x80);
        file[0x80..0x84].copy_from_slice(b"PE\0\0");
        put16(&mut file, 0x84, 0x8664);
        put16(&mut file, 0x86, 1);
        put16(&mut file, 0x94, 240);
        let opt = 0x98;
        put16(&mut file, opt, 0x20B);
        put64(&mut file, opt + 24, 0x1400_0000_0);
        put32(&mut file, opt + 32, 0x1000);
        put32(&mut file, opt + 36, 0x200);
        put32(&mut file, opt + 56, 0x2000);
        put32(&mut file, opt + 60, 0x200);
        put32(&mut file, opt + 108, 16);
        put32(&mut file, opt + 112 + 9 * 8, 0x1100);
        put32(&mut file, opt + 116 + 9 * 8, 40);
        let section = opt + 240;
        file[section..section+5].copy_from_slice(b".data");
        put32(&mut file, section + 8, 0x1000);
        put32(&mut file, section + 12, 0x1000);
        put32(&mut file, section + 16, 0x1000);
        put32(&mut file, section + 20, 0x200);
        put32(&mut file, section + 36, 0xC000_0040);
        // IMAGE_TLS_DIRECTORY64 at RVA 0x1100.
        put64(&mut file, 0x300, 0x1400_0000_0 + 0x1200);
        put64(&mut file, 0x308, 0x1400_0000_0 + 0x1204);
        put64(&mut file, 0x310, 0x1400_0000_0 + 0x1210);
        put64(&mut file, 0x318, 0x1400_0000_0 + 0x1220);
        put32(&mut file, 0x320, 2);
        file[0x400..0x404].copy_from_slice(&[1, 2, 3, 4]);
        put64(&mut file, 0x420, 0x1400_0000_0 + 0x1300);
        put64(&mut file, 0x428, 0);
        let base = 0x1400_0000_0;
        let mut memory = GuestMemory::new();
        memory.map(base, 0x2000, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        let mut tls = GuestTlsManager::default();
        assert_eq!(tls.register_pe_file_module(90, &file, base, 7, 8, 64, &mut memory), Ok(true));
        assert_eq!(memory.read_u32(base + 0x1210), Ok(7));
        let attached = tls.attach_thread(90, 3, &mut memory).unwrap();
        assert_eq!(memory.read(attached.block_base, 6), Ok(vec![1, 2, 3, 4, 0, 0]));
        assert_eq!(attached.callback_addresses, vec![base + 0x1300]);
    }

}
