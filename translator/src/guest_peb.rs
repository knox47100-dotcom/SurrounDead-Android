//! Minimal Windows x64 PEB process structure and API-set namespace mapping.
//!
//! This is a deliberately bounded process-environment subset, not a complete
//! Windows PEB/loader implementation. API-set bytes are supplied by the host
//! process setup path and mapped read-only into guest memory.
use crate::api_set_v6::{ApiSetError, ApiSetNamespaceV6};
use crate::guest_memory::{GuestMemory, GuestMemoryAccess, GuestMemoryError};
use crate::guest_teb::{GuestTebError, GuestTebManager};
use std::collections::BTreeMap;

pub const WINDOWS_X64_PEB_MIN_SIZE: usize = 0x1000;
pub const WINDOWS_X64_PEB_API_SET_MAP_OFFSET: u64 = 0x68;
pub const WINDOWS_X64_TEB_PEB_OFFSET: u64 = 0x60;
pub const API_SET_MAX_NAMESPACE_BYTES: usize = 16 * 1024 * 1024;
pub const API_SET_V6_HEADER_BYTES: usize = 28;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuestPebError {
    Memory(GuestMemoryError),
    ApiSet(ApiSetError),
    InvalidBase,
    InvalidNamespaceSize,
    AddressOverflow,
    DuplicateProcess(u32),
    UnknownProcess(u32),
    NullPebPointer,
    Teb(GuestTebError),
}

impl From<GuestMemoryError> for GuestPebError {
    fn from(value: GuestMemoryError) -> Self { Self::Memory(value) }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuestPeb {
    pub process_id: u32,
    pub peb_base: u64,
    pub api_set_map: u64,
    pub api_set_size: usize,
}

#[derive(Debug, Default)]
pub struct GuestPebManager {
    processes: BTreeMap<u32, GuestPeb>,
}

impl GuestPebManager {
    pub fn new() -> Self { Self::default() }

    pub fn process(&self, process_id: u32) -> Option<&GuestPeb> {
        self.processes.get(&process_id)
    }

    /// Map a validated API-set v6 namespace and a minimal PEB. Both mappings
    /// are rolled back if either mapping or PEB initialization fails.
    pub fn create_process(
        &mut self,
        process_id: u32,
        peb_base: u64,
        api_set_base: u64,
        api_set_bytes: &[u8],
        memory: &mut GuestMemory,
    ) -> Result<GuestPeb, GuestPebError> {
        if self.processes.contains_key(&process_id) {
            return Err(GuestPebError::DuplicateProcess(process_id));
        }
        if peb_base == 0 || api_set_base == 0 || peb_base % 0x1000 != 0 || api_set_base % 0x1000 != 0 {
            return Err(GuestPebError::InvalidBase);
        }
        if api_set_bytes.len() < API_SET_V6_HEADER_BYTES
            || api_set_bytes.len() > API_SET_MAX_NAMESPACE_BYTES
            || api_set_bytes.len() % 2 != 0 {
            return Err(GuestPebError::InvalidNamespaceSize);
        }
        let namespace = ApiSetNamespaceV6::parse(api_set_bytes).map_err(GuestPebError::ApiSet)?;
        let _ = namespace;
        let mapped_size = api_set_bytes.len().checked_add(0xfff)
            .ok_or(GuestPebError::AddressOverflow)? & !0xfff;

        memory.map(api_set_base, mapped_size, GuestMemoryAccess::READ_ONLY, api_set_bytes)?;
        if let Err(error) = memory.map(peb_base, WINDOWS_X64_PEB_MIN_SIZE, GuestMemoryAccess::READ_WRITE, &[]) {
            let _ = memory.unmap(api_set_base);
            return Err(GuestPebError::Memory(error));
        }
        if let Err(error) = memory.write_u64(peb_base + WINDOWS_X64_PEB_API_SET_MAP_OFFSET, api_set_base) {
            let _ = memory.unmap(peb_base);
            let _ = memory.unmap(api_set_base);
            return Err(GuestPebError::Memory(error));
        }

        let record = GuestPeb { process_id, peb_base, api_set_map: api_set_base, api_set_size: api_set_bytes.len() };
        self.processes.insert(process_id, record);
        Ok(record)
    }

    /// Publish this process's PEB pointer into a newly created guest thread TEB.
    pub fn attach_thread(
        &self,
        process_id: u32,
        thread_id: u32,
        tebs: &GuestTebManager,
        memory: &mut GuestMemory,
    ) -> Result<(), GuestPebError> {
        let process = self.processes.get(&process_id)
            .ok_or(GuestPebError::UnknownProcess(process_id))?;
        tebs.set_process_environment_block(thread_id, process.peb_base, memory)
            .map_err(GuestPebError::Teb)
    }

    pub fn destroy_process(
        &mut self,
        process_id: u32,
        memory: &mut GuestMemory,
    ) -> Result<GuestPeb, GuestPebError> {
        let record = *self.processes.get(&process_id)
            .ok_or(GuestPebError::UnknownProcess(process_id))?;
        // Validate both mappings before removing either one.
        memory.read_u64(record.peb_base + WINDOWS_X64_PEB_API_SET_MAP_OFFSET)?;
        memory.read( record.api_set_map, record.api_set_size)?;
        memory.unmap(record.peb_base)?;
        memory.unmap(record.api_set_map)?;
        self.processes.remove(&process_id);
        Ok(record)
    }
}

/// Read and parse the API-set v6 namespace through the guest PEB pointer,
/// rather than trusting a host-side cached address.
pub fn read_api_set_namespace_from_peb(
    peb_base: u64,
    memory: &GuestMemory,
) -> Result<ApiSetNamespaceV6, GuestPebError> {
    if peb_base == 0 { return Err(GuestPebError::NullPebPointer); }
    let map = memory.read_u64(peb_base.checked_add(WINDOWS_X64_PEB_API_SET_MAP_OFFSET)
        .ok_or(GuestPebError::AddressOverflow)?)?;
    if map == 0 { return Err(GuestPebError::NullPebPointer); }
    let header = memory.read(map, API_SET_V6_HEADER_BYTES)?;
    let size = u32::from_le_bytes(header[4..8].try_into().map_err(|_| GuestPebError::InvalidNamespaceSize)?) as usize;
    if !(API_SET_V6_HEADER_BYTES..=API_SET_MAX_NAMESPACE_BYTES).contains(&size) {
        return Err(GuestPebError::InvalidNamespaceSize);
    }
    let bytes = memory.read(map, size)?;
    ApiSetNamespaceV6::parse(&bytes).map_err(GuestPebError::ApiSet)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put32(bytes: &mut [u8], at: usize, value: u32) {
        bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    fn append_utf16(bytes: &mut Vec<u8>, value: &str) -> (u32, u32) {
        let offset = bytes.len() as u32;
        for unit in value.encode_utf16() { bytes.extend_from_slice(&unit.to_le_bytes()); }
        (offset, bytes.len() as u32 - offset)
    }
    fn namespace_fixture() -> Vec<u8> {
        let mut bytes = vec![0u8; 72];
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
    fn maps_namespace_into_peb_and_reads_it_back_through_peb_pointer() {
        let mut memory = GuestMemory::new();
        let mut manager = GuestPebManager::new();
        let bytes = namespace_fixture();
        let peb = manager.create_process(1, 0x10000, 0x20000, &bytes, &mut memory).unwrap();
        assert_eq!(memory.read_u64(0x10000 + WINDOWS_X64_PEB_API_SET_MAP_OFFSET).unwrap(), 0x20000);
        let parsed = read_api_set_namespace_from_peb(peb.peb_base, &memory).unwrap();
        assert_eq!(parsed.resolve("api-ms-win-core-file-l1-1-0", None), Ok("kernelbase.dll"));
        assert_eq!(manager.destroy_process(1, &mut memory), Ok(peb));
    }

    #[test]
    fn attaches_process_peb_to_each_guest_thread_teb() {
        use crate::guest_teb::GuestTebManager;
        let mut memory = GuestMemory::new();
        let mut pebs = GuestPebManager::new();
        let bytes = namespace_fixture();
        pebs.create_process(7, 0x10000, 0x20000, &bytes, &mut memory).unwrap();
        let mut tebs = GuestTebManager::new(0x30000, 8);
        let teb = tebs.create_thread(11, 7, 0x9000, 0x8000, &mut memory).unwrap();
        pebs.attach_thread(7, 11, &tebs, &mut memory).unwrap();
        assert_eq!(memory.read_u64(teb.teb_base + WINDOWS_X64_TEB_PEB_OFFSET), Ok(0x10000));
    }

    #[test]
    fn rejects_bad_namespace_and_duplicate_process_without_partial_mapping() {
        let mut memory = GuestMemory::new();
        let mut manager = GuestPebManager::new();
        assert!(matches!(manager.create_process(1, 0x10000, 0x20000, &[0; 32], &mut memory), Err(GuestPebError::ApiSet(_))));
        assert_eq!(memory.region_count(), 0);
        let bytes = namespace_fixture();
        manager.create_process(1, 0x10000, 0x20000, &bytes, &mut memory).unwrap();
        assert_eq!(manager.create_process(1, 0x30000, 0x40000, &bytes, &mut memory), Err(GuestPebError::DuplicateProcess(1)));
        assert_eq!(memory.region_count(), 2);
    }
}
