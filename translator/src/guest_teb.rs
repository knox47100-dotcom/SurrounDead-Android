//! Bounded Windows x64 TEB and static-TLS vector memory layout.
//!
//! This creates guest-memory structures only. It does not install a host GS
//! base, implement arbitrary GS-relative addressing, or emulate the full TEB.
use crate::guest_memory::{GuestMemory, GuestMemoryAccess, GuestMemoryError};
use crate::guest_tls::{GuestTlsAttachment, GuestTlsError, GuestTlsManager};
use crate::guest_thread::GuestThreadContext;

pub const WINDOWS_X64_TEB_MIN_SIZE: usize = 0x1000;
pub const WINDOWS_X64_TEB_SELF_OFFSET: u64 = 0x30;
pub const WINDOWS_X64_TEB_CLIENT_ID_PROCESS_OFFSET: u64 = 0x40;
pub const WINDOWS_X64_TEB_CLIENT_ID_THREAD_OFFSET: u64 = 0x48;
pub const WINDOWS_X64_TEB_TLS_VECTOR_OFFSET: u64 = 0x58;
pub const WINDOWS_X64_TEB_LAST_ERROR_OFFSET: u64 = 0x68;
pub const WINDOWS_X64_TEB_PEB_OFFSET: u64 = 0x60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuestTebError {
    Memory(GuestMemoryError),
    InvalidBase,
    TooManyTlsSlots,
    UnknownThread(u32),
    ThreadAlreadyExists(u32),
    Tls(GuestTlsError),
    TlsIndexOutOfRange(u32),
    AddressOverflow,
}

impl From<GuestMemoryError> for GuestTebError {
    fn from(value: GuestMemoryError) -> Self { Self::Memory(value) }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuestTeb {
    pub thread_id: u32,
    pub teb_base: u64,
    pub tls_vector_base: u64,
    pub tls_slot_count: usize,
}

#[derive(Debug)]
pub struct GuestTebManager {
    next_base: u64,
    max_tls_slots: usize,
    threads: std::collections::BTreeMap<u32, GuestTeb>,
}

impl Default for GuestTebManager {
    fn default() -> Self { Self::new(0x0000_7000_0000_0000, 1088) }
}

impl GuestTebManager {
    pub fn new(base: u64, max_tls_slots: usize) -> Self {
        Self { next_base: base, max_tls_slots, threads: std::collections::BTreeMap::new() }
    }

    pub fn thread(&self, thread_id: u32) -> Option<&GuestTeb> { self.threads.get(&thread_id) }

    /// Guest GS base for this thread. Pass it to the interpreter's explicit
    /// GS-relative memory entry point; this is not a host CPU GS installation.
    pub fn gs_base(&self, thread_id: u32) -> Result<u64, GuestTebError> {
        self.threads.get(&thread_id).map(|teb| teb.teb_base)
            .ok_or(GuestTebError::UnknownThread(thread_id))
    }

    pub fn create_thread(
        &mut self,
        thread_id: u32,
        process_id: u32,
        stack_base: u64,
        stack_limit: u64,
        memory: &mut GuestMemory,
    ) -> Result<GuestTeb, GuestTebError> {
        if self.threads.contains_key(&thread_id) {
            return Err(GuestTebError::ThreadAlreadyExists(thread_id));
        }
        if self.max_tls_slots == 0 || self.max_tls_slots > 65_536 {
            return Err(GuestTebError::TooManyTlsSlots);
        }
        if self.next_base % 0x1000 != 0 { return Err(GuestTebError::InvalidBase); }
        let teb_base = self.next_base;
        let vector_bytes = self.max_tls_slots.checked_mul(8).ok_or(GuestTebError::AddressOverflow)?;
        let vector_size = vector_bytes.checked_add(0xfff).ok_or(GuestTebError::AddressOverflow)? & !0xfff;
        let vector_base = teb_base.checked_add(WINDOWS_X64_TEB_MIN_SIZE as u64)
            .ok_or(GuestTebError::AddressOverflow)?;
        let total_size = (WINDOWS_X64_TEB_MIN_SIZE as u64)
            .checked_add(vector_size as u64).ok_or(GuestTebError::AddressOverflow)?;
        let next = teb_base.checked_add(total_size).ok_or(GuestTebError::AddressOverflow)?;

        // Map both regions transactionally. Roll back the TEB if vector mapping fails.
        memory.map(teb_base, WINDOWS_X64_TEB_MIN_SIZE, GuestMemoryAccess::READ_WRITE, &[])?;
        if let Err(error) = memory.map(vector_base, vector_size, GuestMemoryAccess::READ_WRITE, &[]) {
            let _ = memory.unmap(teb_base);
            return Err(GuestTebError::Memory(error));
        }

        let mut teb = vec![0u8; WINDOWS_X64_TEB_MIN_SIZE];
        write_u64(&mut teb, WINDOWS_X64_TEB_SELF_OFFSET as usize, teb_base)?;
        write_u64(&mut teb, 0x08, stack_base)?;
        write_u64(&mut teb, 0x10, stack_limit)?;
        write_u64(&mut teb, WINDOWS_X64_TEB_CLIENT_ID_PROCESS_OFFSET as usize, u64::from(process_id))?;
        write_u64(&mut teb, WINDOWS_X64_TEB_CLIENT_ID_THREAD_OFFSET as usize, u64::from(thread_id))?;
        write_u64(&mut teb, WINDOWS_X64_TEB_TLS_VECTOR_OFFSET as usize, vector_base)?;
        memory.write(teb_base, &teb)?;
        let record = GuestTeb { thread_id, teb_base, tls_vector_base: vector_base, tls_slot_count: self.max_tls_slots };
        self.threads.insert(thread_id, record);
        self.next_base = next;
        Ok(record)
    }

    /// Link this thread's TEB to its process-wide Windows x64 PEB.
    /// The PEB must already be mapped by GuestPebManager.
    pub fn set_process_environment_block(
        &self,
        thread_id: u32,
        peb_base: u64,
        memory: &mut GuestMemory,
    ) -> Result<(), GuestTebError> {
        if peb_base == 0 { return Err(GuestTebError::InvalidBase); }
        let teb = self.threads.get(&thread_id).ok_or(GuestTebError::UnknownThread(thread_id))?;
        memory.write_u64(teb.teb_base + WINDOWS_X64_TEB_PEB_OFFSET, peb_base)?;
        Ok(())
    }

    pub fn set_tls_slot(
        &self,
        thread_id: u32,
        index: u32,
        block_base: u64,
        memory: &mut GuestMemory,
    ) -> Result<(), GuestTebError> {
        let teb = self.threads.get(&thread_id).ok_or(GuestTebError::UnknownThread(thread_id))?;
        if index as usize >= teb.tls_slot_count { return Err(GuestTebError::TlsIndexOutOfRange(index)); }
        let slot = teb.tls_vector_base.checked_add(u64::from(index) * 8)
            .ok_or(GuestTebError::AddressOverflow)?;
        memory.write_u64(slot, block_base)?;
        Ok(())
    }

    pub fn tls_slot(
        &self,
        thread_id: u32,
        index: u32,
        memory: &GuestMemory,
    ) -> Result<u64, GuestTebError> {
        let teb = self.threads.get(&thread_id).ok_or(GuestTebError::UnknownThread(thread_id))?;
        if index as usize >= teb.tls_slot_count { return Err(GuestTebError::TlsIndexOutOfRange(index)); }
        let slot = teb.tls_vector_base.checked_add(u64::from(index) * 8)
            .ok_or(GuestTebError::AddressOverflow)?;
        Ok(memory.read_u64(slot)?)
    }

    /// Attach a module's initialized static-TLS block and publish its address
    /// in this thread's Windows TLS vector. Rolls back the block if the vector
    /// slot cannot be written.
    pub fn attach_module_tls(
        &self,
        module_id: u64,
        thread_id: u32,
        tls: &mut GuestTlsManager,
        memory: &mut GuestMemory,
    ) -> Result<GuestTlsAttachment, GuestTebError> {
        let teb = self.threads.get(&thread_id).ok_or(GuestTebError::UnknownThread(thread_id))?;
        let index = tls.module_tls_index(module_id).ok_or(GuestTebError::Tls(GuestTlsError::UnknownModule(module_id)))?;
        if index as usize >= teb.tls_slot_count {
            return Err(GuestTebError::TlsIndexOutOfRange(index));
        }
        let attachment = tls.attach_thread(module_id, thread_id, memory).map_err(GuestTebError::Tls)?;
        if let Err(error) = self.set_tls_slot(thread_id, index, attachment.block_base, memory) {
            let _ = tls.detach_thread(module_id, thread_id, memory);
            return Err(error);
        }
        Ok(attachment)
    }

    /// Clear the TEB vector slot and release this module/thread TLS block.
    pub fn detach_module_tls(
        &self,
        module_id: u64,
        thread_id: u32,
        tls: &mut GuestTlsManager,
        memory: &mut GuestMemory,
    ) -> Result<GuestTlsAttachment, GuestTebError> {
        let index = tls.module_tls_index(module_id).ok_or(GuestTebError::Tls(GuestTlsError::UnknownModule(module_id)))?;
        self.set_tls_slot(thread_id, index, 0, memory)?;
        tls.detach_thread(module_id, thread_id, memory).map_err(GuestTebError::Tls)
    }

    pub fn set_last_error(
        &self,
        thread_id: u32,
        value: u32,
        memory: &mut GuestMemory,
    ) -> Result<(), GuestTebError> {
        let teb = self.threads.get(&thread_id).ok_or(GuestTebError::UnknownThread(thread_id))?;
        memory.write_u32(teb.teb_base + WINDOWS_X64_TEB_LAST_ERROR_OFFSET, value)?;
        Ok(())
    }

    pub fn last_error(&self, thread_id: u32, memory: &GuestMemory) -> Result<u32, GuestTebError> {
        let teb = self.threads.get(&thread_id).ok_or(GuestTebError::UnknownThread(thread_id))?;
        Ok(memory.read_u32(teb.teb_base + WINDOWS_X64_TEB_LAST_ERROR_OFFSET)?)
    }

    /// Copy LastErrorValue from the CPU context into the guest TEB after a
    /// dispatched Win32 service updates the thread context.
    pub fn sync_last_error_from_context(
        &self,
        thread: &GuestThreadContext,
        memory: &mut GuestMemory,
    ) -> Result<(), GuestTebError> {
        self.set_last_error(thread.thread_id, thread.last_error, memory)
    }

    /// Load the guest TEB LastErrorValue into the interpreter thread context
    /// before returning from a guest call boundary.
    pub fn sync_last_error_to_context(
        &self,
        thread: &mut GuestThreadContext,
        memory: &GuestMemory,
    ) -> Result<(), GuestTebError> {
        thread.last_error = self.last_error(thread.thread_id, memory)?;
        Ok(())
    }

    /// Detach all module TLS blocks, clear their TEB vector entries, and then
    /// release the thread's TEB/vector mappings. All mappings are prevalidated
    /// before any teardown mutation.
    pub fn destroy_thread_with_tls(
        &mut self,
        thread_id: u32,
        tls: &mut GuestTlsManager,
        memory: &mut GuestMemory,
    ) -> Result<(GuestTeb, Vec<GuestTlsAttachment>), GuestTebError> {
        let teb = *self.threads.get(&thread_id).ok_or(GuestTebError::UnknownThread(thread_id))?;
        memory.access(teb.tls_vector_base)?;
        memory.access(teb.teb_base)?;
        let attached = tls.attached_modules_for_thread(thread_id);
        for (module_id, index) in &attached {
            let attachment = tls.attachment(*module_id, thread_id)
                .ok_or(GuestTebError::Tls(GuestTlsError::NotAttached { module_id: *module_id, thread_id }))?;
            memory.access(attachment.block_base)?;
            if *index as usize >= teb.tls_slot_count {
                return Err(GuestTebError::TlsIndexOutOfRange(*index));
            }
        }
        for (_, index) in &attached {
            self.set_tls_slot(thread_id, *index, 0, memory)?;
        }
        let removed = tls.detach_all_for_thread(thread_id, memory).map_err(GuestTebError::Tls)?;
        let record = self.destroy_thread(thread_id, memory)?;
        Ok((record, removed))
    }

    pub fn destroy_thread(&mut self, thread_id: u32, memory: &mut GuestMemory) -> Result<GuestTeb, GuestTebError> {
        let teb = *self.threads.get(&thread_id).ok_or(GuestTebError::UnknownThread(thread_id))?;
        // Validate both mappings before mutating either manager state or memory.
        memory.access(teb.tls_vector_base)?;
        memory.access(teb.teb_base)?;
        memory.unmap(teb.tls_vector_base)?;
        memory.unmap(teb.teb_base)?;
        self.threads.remove(&thread_id);
        Ok(teb)
    }
}

fn write_u64(bytes: &mut [u8], offset: usize, value: u64) -> Result<(), GuestTebError> {
    let end = offset.checked_add(8).ok_or(GuestTebError::AddressOverflow)?;
    let target = bytes.get_mut(offset..end).ok_or(GuestTebError::AddressOverflow)?;
    target.copy_from_slice(&value.to_le_bytes());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_guest_teb_with_self_client_ids_and_tls_vector_pointer() {
        let mut memory = GuestMemory::new();
        let mut manager = GuestTebManager::new(0x7000_0000, 16);
        let teb = manager.create_thread(22, 11, 0x8000, 0x7000, &mut memory).unwrap();
        assert_eq!(memory.read_u64(teb.teb_base + WINDOWS_X64_TEB_SELF_OFFSET), Ok(teb.teb_base));
        assert_eq!(memory.read_u64(teb.teb_base + WINDOWS_X64_TEB_CLIENT_ID_PROCESS_OFFSET), Ok(11));
        assert_eq!(memory.read_u64(teb.teb_base + WINDOWS_X64_TEB_CLIENT_ID_THREAD_OFFSET), Ok(22));
        assert_eq!(memory.read_u64(teb.teb_base + WINDOWS_X64_TEB_TLS_VECTOR_OFFSET), Ok(teb.tls_vector_base));
    }

    #[test]
    fn stores_tls_slots_and_last_error_per_guest_thread() {
        let mut memory = GuestMemory::new();
        let mut manager = GuestTebManager::new(0x7100_0000, 8);
        let a = manager.create_thread(1, 9, 0x9000, 0x8000, &mut memory).unwrap();
        let b = manager.create_thread(2, 9, 0xa000, 0x9000, &mut memory).unwrap();
        manager.set_tls_slot(1, 3, 0x1234_0000, &mut memory).unwrap();
        manager.set_tls_slot(2, 3, 0x5678_0000, &mut memory).unwrap();
        assert_eq!(manager.tls_slot(1, 3, &memory), Ok(0x1234_0000));
        assert_eq!(manager.tls_slot(2, 3, &memory), Ok(0x5678_0000));
        manager.set_last_error(1, 5, &mut memory).unwrap();
        manager.set_last_error(2, 87, &mut memory).unwrap();
        assert_eq!(manager.last_error(1, &memory), Ok(5));
        assert_eq!(manager.last_error(2, &memory), Ok(87));
        assert_ne!(a.teb_base, b.teb_base);
    }

    #[test]
    fn synchronizes_last_error_between_teb_and_interpreter_thread_context() {
        use crate::guest_stack::GuestStack;
        use crate::guest_thread::GuestThreadContext;
        use crate::guest_thread::ThreadState;
        let mut memory = GuestMemory::new();
        let mut manager = GuestTebManager::new(0x7150_0000, 4);
        manager.create_thread(6, 2, 0x9000, 0x8000, &mut memory).unwrap();
        let mut thread = GuestThreadContext {
            gpr: [0; 16], rip: 0x1000, rflags: 2, ymm: [[0; 32]; 16], mxcsr: 0x1F80, fs_base: 0, gs_base: 0, last_error: 123,
            process_id: 2, thread_id: 6,
            stack: GuestStack::new(0x8000, 0x1000, 0x9000).unwrap(),
            state: ThreadState::Running, exit_code: None,
        };
        manager.sync_last_error_from_context(&thread, &mut memory).unwrap();
        assert_eq!(manager.last_error(6, &memory), Ok(123));
        manager.set_last_error(6, 87, &mut memory).unwrap();
        manager.sync_last_error_to_context(&mut thread, &memory).unwrap();
        assert_eq!(thread.last_error, 87);
    }

    #[test]
    fn rolls_back_teb_if_tls_vector_mapping_collides() {
        let mut memory = GuestMemory::new();
        memory.map(0x7200_1000, 0x1000, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        let mut manager = GuestTebManager::new(0x7200_0000, 8);
        assert!(matches!(manager.create_thread(3, 9, 0x9000, 0x8000, &mut memory), Err(GuestTebError::Memory(GuestMemoryError::OverlappingRegion))));
        assert_eq!(memory.read(0x7200_0000, 1), Err(GuestMemoryError::UnmappedAddress));
        assert_eq!(manager.thread(3), None);
    }

    #[test]
    fn rejects_tls_indices_outside_configured_vector() {
        let mut memory = GuestMemory::new();
        let mut manager = GuestTebManager::new(0x7300_0000, 2);
        manager.create_thread(4, 9, 0x9000, 0x8000, &mut memory).unwrap();
        assert_eq!(manager.set_tls_slot(4, 2, 0x1000, &mut memory), Err(GuestTebError::TlsIndexOutOfRange(2)));
    }

    #[test]
    fn connects_module_static_tls_block_to_teb_tls_vector_and_detaches_cleanly() {
        use crate::guest_tls::GuestTlsManager;
        use crate::tls_runtime::TlsThreadTemplate;
        let mut memory = GuestMemory::new();
        let image_base = 0x1400_0000;
        memory.map(image_base, 0x1000, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        let mut tls = GuestTlsManager::default();
        tls.register_module(55, image_base, TlsThreadTemplate {
            index_slot_rva: Some(0x20),
            tls_index: 3,
            initial_data: vec![1, 2, 3],
            callback_addresses: vec![image_base + 0x300],
        }, &mut memory).unwrap();
        let mut tebs = GuestTebManager::new(0x7500_0000, 8);
        let teb = tebs.create_thread(7, 2, 0x9000, 0x8000, &mut memory).unwrap();
        let attachment = tebs.attach_module_tls(55, 7, &mut tls, &mut memory).unwrap();
        assert_eq!(tebs.tls_slot(7, 3, &memory), Ok(attachment.block_base));
        assert_eq!(memory.read(attachment.block_base, 3), Ok(vec![1, 2, 3]));
        let detached = tebs.detach_module_tls(55, 7, &mut tls, &mut memory).unwrap();
        assert_eq!(detached, attachment);
        assert_eq!(tebs.tls_slot(7, 3, &memory), Ok(0));
        assert_eq!(memory.read(attachment.block_base, 1), Err(GuestMemoryError::UnmappedAddress));
        assert_eq!(teb.thread_id, 7);
    }

    #[test]
    fn rolls_back_tls_attachment_when_module_index_exceeds_teb_vector() {
        use crate::guest_tls::GuestTlsManager;
        use crate::tls_runtime::TlsThreadTemplate;
        let mut memory = GuestMemory::new();
        let image_base = 0x1410_0000;
        memory.map(image_base, 0x1000, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        let mut tls = GuestTlsManager::default();
        tls.register_module(56, image_base, TlsThreadTemplate {
            index_slot_rva: None,
            tls_index: 9,
            initial_data: vec![4],
            callback_addresses: vec![],
        }, &mut memory).unwrap();
        let mut tebs = GuestTebManager::new(0x7600_0000, 4);
        tebs.create_thread(8, 2, 0xa000, 0x9000, &mut memory).unwrap();
        assert_eq!(tebs.attach_module_tls(56, 8, &mut tls, &mut memory), Err(GuestTebError::TlsIndexOutOfRange(9)));
        assert_eq!(tls.attachment_count(), 0);
    }

    #[test]
    fn coordinated_thread_teardown_clears_tls_vector_and_releases_all_blocks() {
        use crate::guest_tls::GuestTlsManager;
        use crate::tls_runtime::TlsThreadTemplate;
        let mut memory = GuestMemory::new();
        let image_base = 0x1420_0000;
        memory.map(image_base, 0x1000, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        let mut tls = GuestTlsManager::default();
        tls.register_module(77, image_base, TlsThreadTemplate {
            index_slot_rva: None, tls_index: 2, initial_data: vec![9, 8], callback_addresses: vec![],
        }, &mut memory).unwrap();
        let mut tebs = GuestTebManager::new(0x7700_0000, 8);
        let teb = tebs.create_thread(17, 3, 0xb000, 0xa000, &mut memory).unwrap();
        let attachment = tebs.attach_module_tls(77, 17, &mut tls, &mut memory).unwrap();
        let (removed_teb, removed_tls) = tebs.destroy_thread_with_tls(17, &mut tls, &mut memory).unwrap();
        assert_eq!(removed_teb, teb);
        assert_eq!(removed_tls, vec![attachment.clone()]);
        assert_eq!(tls.attachment_count(), 0);
        assert_eq!(memory.read(attachment.block_base, 1), Err(GuestMemoryError::UnmappedAddress));
        assert_eq!(memory.read(teb.tls_vector_base, 1), Err(GuestMemoryError::UnmappedAddress));
        assert_eq!(memory.read(teb.teb_base, 1), Err(GuestMemoryError::UnmappedAddress));
    }

    #[test]
    fn destroys_only_the_selected_thread_teb_and_vector() {
        let mut memory = GuestMemory::new();
        let mut manager = GuestTebManager::new(0x7400_0000, 4);
        let a = manager.create_thread(1, 9, 0x9000, 0x8000, &mut memory).unwrap();
        let b = manager.create_thread(2, 9, 0xa000, 0x9000, &mut memory).unwrap();
        manager.destroy_thread(1, &mut memory).unwrap();
        assert_eq!(memory.read(a.teb_base, 1), Err(GuestMemoryError::UnmappedAddress));
        assert_eq!(memory.read(b.teb_base, 1), Ok(vec![0]));
    }
    #[test]
    fn links_teb_to_process_peb_at_windows_x64_offset() {
        let mut memory = GuestMemory::new();
        let mut manager = GuestTebManager::new(0x7000_0000, 8);
        let teb = manager.create_thread(4, 2, 0x9000, 0x8000, &mut memory).unwrap();
        memory.map(0x6000_0000, 0x1000, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        manager.set_process_environment_block(4, 0x6000_0000, &mut memory).unwrap();
        assert_eq!(memory.read_u64(teb.teb_base + WINDOWS_X64_TEB_PEB_OFFSET), Ok(0x6000_0000));
    }

    #[test]
    fn exposes_guest_teb_as_gs_base_for_current_thread() {
        let mut memory = GuestMemory::new();
        let mut manager = GuestTebManager::new(0x7000_0000, 32);
        manager.create_thread(17, 5, 0x9000, 0x8000, &mut memory).unwrap();
        assert_eq!(manager.gs_base(17), Ok(0x7000_0000));
        assert_eq!(manager.gs_base(18), Err(GuestTebError::UnknownThread(18)));
    }

}
