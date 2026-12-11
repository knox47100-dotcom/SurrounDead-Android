//! Sparse, permission-checked guest virtual address space for Windows runtime services.
//!
//! Guest addresses are integers, never host pointers. Zero-filled pages are
//! allocated lazily, so large VirtualAlloc reservations do not eagerly consume
//! host memory. This backing store still does not execute machine code.

use std::collections::BTreeMap;
#[cfg(feature = "unicorn-backend")]
use surroundead_unicorn_backend::{GuestAccessKind, GuestMemoryProvider, GuestPage};

pub const GUEST_MEMORY_PAGE_SIZE: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuestMemoryAccess {
    pub read: bool,
    pub write: bool,
    pub execute: bool,
}

impl GuestMemoryAccess {
    pub const READ_ONLY: Self = Self { read: true, write: false, execute: false };
    pub const READ_WRITE: Self = Self { read: true, write: true, execute: false };
    pub const READ_EXECUTE: Self = Self { read: true, write: false, execute: true };
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuestMemoryError {
    EmptyRegion,
    AddressOverflow,
    InitialDataTooLarge,
    WritableExecutableRegion,
    OverlappingRegion,
    UnmappedAddress,
    AccessDenied,
    ReadLimitExceeded,
    InvalidUtf16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Region {
    end: u64,
    access: GuestMemoryAccess,
    pages: BTreeMap<usize, Box<[u8; GUEST_MEMORY_PAGE_SIZE]>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestMemoryCpuPage {
    pub bytes: [u8; GUEST_MEMORY_PAGE_SIZE],
    pub access: GuestMemoryAccess,
}

/// Permission-checked sparse guest address space. Missing pages read as zero.
#[derive(Debug, Default)]
pub struct GuestMemory {
    regions: BTreeMap<u64, Region>,
}

impl GuestMemory {
    /// Snapshot one complete, page-aligned committed guest page for the CPU.
    /// The page must fit inside a single mapped region; partial pages fail closed.
    pub fn cpu_page_snapshot(&self, page_base: u64) -> Result<GuestMemoryCpuPage, GuestMemoryError> {
        if page_base % GUEST_MEMORY_PAGE_SIZE as u64 != 0 {
            return Err(GuestMemoryError::UnmappedAddress);
        }
        let access = self.access(page_base)?;
        let bytes = self.read(page_base, GUEST_MEMORY_PAGE_SIZE)?;
        let bytes: [u8; GUEST_MEMORY_PAGE_SIZE] = bytes
            .try_into()
            .map_err(|_| GuestMemoryError::UnmappedAddress)?;
        Ok(GuestMemoryCpuPage { bytes, access })
    }

    /// Commit a full CPU-written page back to the authoritative sparse guest memory.
    pub fn cpu_page_write(
        &mut self,
        page_base: u64,
        bytes: &[u8; GUEST_MEMORY_PAGE_SIZE],
    ) -> Result<(), GuestMemoryError> {
        if page_base % GUEST_MEMORY_PAGE_SIZE as u64 != 0 {
            return Err(GuestMemoryError::UnmappedAddress);
        }
        self.write(page_base, bytes)
    }
    pub fn new() -> Self {
        Self::default()
    }

    pub fn region_count(&self) -> usize {
        self.regions.len()
    }

    pub fn resident_page_count(&self) -> usize {
        self.regions.values().map(|region| region.pages.len()).sum()
    }

    pub fn map(
        &mut self,
        base: u64,
        size: usize,
        access: GuestMemoryAccess,
        initial: &[u8],
    ) -> Result<(), GuestMemoryError> {
        if size == 0 {
            return Err(GuestMemoryError::EmptyRegion);
        }
        if access.write && access.execute {
            return Err(GuestMemoryError::WritableExecutableRegion);
        }
        if initial.len() > size {
            return Err(GuestMemoryError::InitialDataTooLarge);
        }
        let end = base
            .checked_add(u64::try_from(size).map_err(|_| GuestMemoryError::AddressOverflow)?)
            .ok_or(GuestMemoryError::AddressOverflow)?;
        if let Some((_, previous)) = self.regions.range(..=base).next_back() {
            if previous.end > base {
                return Err(GuestMemoryError::OverlappingRegion);
            }
        }
        if let Some((next, _)) = self.regions.range(base..).next() {
            if *next < end {
                return Err(GuestMemoryError::OverlappingRegion);
            }
        }

        let mut region = Region { end, access, pages: BTreeMap::new() };
        write_region(&mut region, 0, initial);
        self.regions.insert(base, region);
        Ok(())
    }

    pub fn unmap(&mut self, base: u64) -> Result<(), GuestMemoryError> {
        self.regions
            .remove(&base)
            .map(|_| ())
            .ok_or(GuestMemoryError::UnmappedAddress)
    }

    pub fn access(&self, base: u64) -> Result<GuestMemoryAccess, GuestMemoryError> {
        self.regions.get(&base).map(|region| region.access).ok_or(GuestMemoryError::UnmappedAddress)
    }

    /// Return the exact mapped region length for a region base. Interior addresses are rejected.
    pub fn region_size(&self, base: u64) -> Result<usize, GuestMemoryError> {
        let region = self.regions.get(&base).ok_or(GuestMemoryError::UnmappedAddress)?;
        usize::try_from(region.end - base).map_err(|_| GuestMemoryError::AddressOverflow)
    }

    /// Write the old protection output before changing the target region. All
    /// fallible checks happen before either mutation, including when the output
    /// pointer resides inside the region being protected.
    pub fn protect_with_u32_output(
        &mut self,
        base: u64,
        access: GuestMemoryAccess,
        output_address: u64,
        old_protection: u32,
    ) -> Result<GuestMemoryAccess, GuestMemoryError> {
        if access.write && access.execute {
            return Err(GuestMemoryError::WritableExecutableRegion);
        }
        let old_access = self.access(base)?;
        self.check_write(output_address, 4)?;
        self.write_u32(output_address, old_protection)?;
        self.regions.get_mut(&base).ok_or(GuestMemoryError::UnmappedAddress)?.access = access;
        Ok(old_access)
    }

    pub fn protect(
        &mut self,
        base: u64,
        access: GuestMemoryAccess,
    ) -> Result<(), GuestMemoryError> {
        if access.write && access.execute {
            return Err(GuestMemoryError::WritableExecutableRegion);
        }
        self.regions
            .get_mut(&base)
            .ok_or(GuestMemoryError::UnmappedAddress)?
            .access = access;
        Ok(())
    }

    fn locate(&self, address: u64, length: usize) -> Result<(&Region, usize), GuestMemoryError> {
        let (&base, region) = self
            .regions
            .range(..=address)
            .next_back()
            .ok_or(GuestMemoryError::UnmappedAddress)?;
        let end = address
            .checked_add(u64::try_from(length).map_err(|_| GuestMemoryError::AddressOverflow)?)
            .ok_or(GuestMemoryError::AddressOverflow)?;
        if address < base || end > region.end {
            return Err(GuestMemoryError::UnmappedAddress);
        }
        let offset = usize::try_from(address - base).map_err(|_| GuestMemoryError::AddressOverflow)?;
        Ok((region, offset))
    }

    pub fn check_read(&self, address: u64, length: usize) -> Result<(), GuestMemoryError> {
        let (region, _) = self.locate(address, length)?;
        if !region.access.read {
            return Err(GuestMemoryError::AccessDenied);
        }
        Ok(())
    }

    pub fn check_write(&self, address: u64, length: usize) -> Result<(), GuestMemoryError> {
        let (region, _) = self.locate(address, length)?;
        if !region.access.write {
            return Err(GuestMemoryError::AccessDenied);
        }
        Ok(())
    }

    pub fn read(&self, address: u64, length: usize) -> Result<Vec<u8>, GuestMemoryError> {
        let (region, offset) = self.locate(address, length)?;
        if !region.access.read {
            return Err(GuestMemoryError::AccessDenied);
        }
        let mut output = vec![0; length];
        let mut copied = 0usize;
        while copied < length {
            let position = offset + copied;
            let page_index = position / GUEST_MEMORY_PAGE_SIZE;
            let page_offset = position % GUEST_MEMORY_PAGE_SIZE;
            let count = (length - copied).min(GUEST_MEMORY_PAGE_SIZE - page_offset);
            if let Some(page) = region.pages.get(&page_index) {
                output[copied..copied + count]
                    .copy_from_slice(&page[page_offset..page_offset + count]);
            }
            copied += count;
        }
        Ok(output)
    }

    pub fn write(&mut self, address: u64, data: &[u8]) -> Result<(), GuestMemoryError> {
        let (&base, region) = self
            .regions
            .range_mut(..=address)
            .next_back()
            .ok_or(GuestMemoryError::UnmappedAddress)?;
        let end = address
            .checked_add(u64::try_from(data.len()).map_err(|_| GuestMemoryError::AddressOverflow)?)
            .ok_or(GuestMemoryError::AddressOverflow)?;
        if address < base || end > region.end {
            return Err(GuestMemoryError::UnmappedAddress);
        }
        if !region.access.write {
            return Err(GuestMemoryError::AccessDenied);
        }
        let offset = usize::try_from(address - base).map_err(|_| GuestMemoryError::AddressOverflow)?;
        write_region(region, offset, data);
        Ok(())
    }

    pub fn read_u8(&self, address: u64) -> Result<u8, GuestMemoryError> {
        Ok(self.read(address, 1)?[0])
    }

    pub fn read_u32(&self, address: u64) -> Result<u32, GuestMemoryError> {
        Ok(u32::from_le_bytes(
            self.read(address, 4)?.try_into().map_err(|_| GuestMemoryError::UnmappedAddress)?,
        ))
    }

    pub fn read_u64(&self, address: u64) -> Result<u64, GuestMemoryError> {
        Ok(u64::from_le_bytes(
            self.read(address, 8)?.try_into().map_err(|_| GuestMemoryError::UnmappedAddress)?,
        ))
    }

    pub fn write_u32(&mut self, address: u64, value: u32) -> Result<(), GuestMemoryError> {
        self.write(address, &value.to_le_bytes())
    }

    pub fn write_u64(&mut self, address: u64, value: u64) -> Result<(), GuestMemoryError> {
        self.write(address, &value.to_le_bytes())
    }

    /// Read a bounded NUL-terminated UTF-16LE string from one mapped region.
    pub fn read_utf16_string(
        &self,
        address: u64,
        max_units: usize,
    ) -> Result<String, GuestMemoryError> {
        if max_units == 0 {
            return Err(GuestMemoryError::ReadLimitExceeded);
        }
        let mut units = Vec::new();
        for index in 0..max_units {
            let at = address
                .checked_add(
                    u64::try_from(index)
                        .map_err(|_| GuestMemoryError::AddressOverflow)?
                        .checked_mul(2)
                        .ok_or(GuestMemoryError::AddressOverflow)?,
                )
                .ok_or(GuestMemoryError::AddressOverflow)?;
            let pair: [u8; 2] = self
                .read(at, 2)?
                .try_into()
                .map_err(|_| GuestMemoryError::UnmappedAddress)?;
            let unit = u16::from_le_bytes(pair);
            if unit == 0 {
                return String::from_utf16(&units).map_err(|_| GuestMemoryError::InvalidUtf16);
            }
            units.push(unit);
        }
        Err(GuestMemoryError::ReadLimitExceeded)
    }
}

fn write_region(region: &mut Region, offset: usize, data: &[u8]) {
    let mut copied = 0usize;
    while copied < data.len() {
        let position = offset + copied;
        let page_index = position / GUEST_MEMORY_PAGE_SIZE;
        let page_offset = position % GUEST_MEMORY_PAGE_SIZE;
        let count = (data.len() - copied).min(GUEST_MEMORY_PAGE_SIZE - page_offset);
        let page = region
            .pages
            .entry(page_index)
            .or_insert_with(|| Box::new([0; GUEST_MEMORY_PAGE_SIZE]));
        page[page_offset..page_offset + count]
            .copy_from_slice(&data[copied..copied + count]);
        copied += count;
    }
}

#[cfg(feature = "unicorn-backend")]
impl GuestMemoryProvider for GuestMemory {
    fn map_page(
        &mut self,
        page_base: u64,
        access: GuestAccessKind,
    ) -> Result<Option<GuestPage>, ()> {
        let page = match self.cpu_page_snapshot(page_base) {
            Ok(page) => page,
            Err(_) => return Ok(None),
        };
        let allowed = match access {
            GuestAccessKind::Read => page.access.read,
            GuestAccessKind::Write => page.access.write,
            GuestAccessKind::Execute => page.access.execute,
        };
        if !allowed { return Ok(None); }
        Ok(Some(GuestPage {
            bytes: page.bytes,
            readable: page.access.read,
            writable: page.access.write,
            executable: page.access.execute,
        }))
    }

    fn write_page(
        &mut self,
        page_base: u64,
        bytes: &[u8; GUEST_MEMORY_PAGE_SIZE],
    ) -> Result<(), ()> {
        self.cpu_page_write(page_base, bytes).map_err(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "unicorn-backend")]
    #[test]
    fn cpu_page_bridge_preserves_permissions_and_commits_writes() {
        let mut memory = GuestMemory::new();
        memory.map(0x1000, GUEST_MEMORY_PAGE_SIZE, GuestMemoryAccess::READ_WRITE, &[1, 2]).unwrap();
        let page = memory.map_page(0x1000, GuestAccessKind::Read).unwrap().unwrap();
        assert_eq!(&page.bytes[..2], &[1, 2]);
        assert!(page.readable && page.writable && !page.executable);
        let mut changed = page.bytes;
        changed[..4].copy_from_slice(&[9, 8, 7, 6]);
        memory.write_page(0x1000, &changed).unwrap();
        assert_eq!(memory.read(0x1000, 4).unwrap(), vec![9, 8, 7, 6]);
    }

    #[test]
    fn maps_reads_writes_and_unmaps_regions() {
        let mut memory = GuestMemory::new();
        memory.map(0x1000, 16, GuestMemoryAccess::READ_WRITE, &[1, 2, 3]).unwrap();
        assert_eq!(memory.read(0x1000, 4).unwrap(), vec![1, 2, 3, 0]);
        memory.write_u32(0x1004, 0xAABBCCDD).unwrap();
        assert_eq!(memory.read_u32(0x1004), Ok(0xAABBCCDD));
        memory.write_u64(0x1008, 0x1122334455667788).unwrap();
        assert_eq!(memory.read_u64(0x1008), Ok(0x1122334455667788));
        assert_eq!(memory.unmap(0x1000), Ok(()));
        assert_eq!(memory.read(0x1000, 1), Err(GuestMemoryError::UnmappedAddress));
    }

    #[test]
    fn rejects_overlaps_overflow_and_writable_executable_pages() {
        let mut memory = GuestMemory::new();
        memory.map(0x1000, 0x100, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        assert_eq!(
            memory.map(0x1080, 0x100, GuestMemoryAccess::READ_WRITE, &[]),
            Err(GuestMemoryError::OverlappingRegion)
        );
        assert_eq!(
            memory.map(u64::MAX - 3, 8, GuestMemoryAccess::READ_WRITE, &[]),
            Err(GuestMemoryError::AddressOverflow)
        );
        assert_eq!(
            memory.map(
                0x2000,
                16,
                GuestMemoryAccess { read: true, write: true, execute: true },
                &[]
            ),
            Err(GuestMemoryError::WritableExecutableRegion)
        );
    }

    #[test]
    fn enforces_permissions_and_bounds() {
        let mut memory = GuestMemory::new();
        memory.map(0x3000, 8, GuestMemoryAccess::READ_ONLY, &[1; 8]).unwrap();
        assert_eq!(memory.write(0x3000, &[2]), Err(GuestMemoryError::AccessDenied));
        assert_eq!(memory.read(0x3007, 2), Err(GuestMemoryError::UnmappedAddress));
        memory.protect(0x3000, GuestMemoryAccess::READ_WRITE).unwrap();
        memory.write(0x3000, &[2]).unwrap();
        assert_eq!(memory.read(0x3000, 1), Ok(vec![2]));
    }

    #[test]
    fn preflights_read_and_write_permissions_without_mutating_memory() {
        let mut memory = GuestMemory::new();
        memory.map(0x5000, 8, GuestMemoryAccess::READ_ONLY, &[1; 8]).unwrap();
        assert_eq!(memory.check_read(0x5000, 8), Ok(()));
        assert_eq!(memory.check_write(0x5000, 4), Err(GuestMemoryError::AccessDenied));
        assert_eq!(memory.read(0x5000, 8), Ok(vec![1; 8]));
        assert_eq!(memory.check_read(0x5007, 2), Err(GuestMemoryError::UnmappedAddress));
    }

    #[test]
    fn protect_can_write_old_protection_output_inside_target_region() {
        let mut memory = GuestMemory::new();
        memory.map(0x6000, 0x1000, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        assert_eq!(
            memory.protect_with_u32_output(0x6000, GuestMemoryAccess::READ_ONLY, 0x6000, 0x04),
            Ok(GuestMemoryAccess::READ_WRITE)
        );
        assert_eq!(memory.read_u32(0x6000), Ok(0x04));
        assert_eq!(memory.write_u32(0x6000, 0), Err(GuestMemoryError::AccessDenied));
    }

    #[test]
    fn sparse_large_reservations_allocate_pages_only_when_written() {
        let mut memory = GuestMemory::new();
        memory.map(0x1_0000_0000, 1024 * 1024 * 1024usize, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        assert_eq!(memory.resident_page_count(), 0);
        assert_eq!(memory.read_u64(0x1_0000_0000 + 0x3FFF_FFF0), Ok(0));
        assert_eq!(memory.resident_page_count(), 0);
        memory.write_u64(0x1_0000_0000 + 0x3FFF_FFF0, 0xAABBCCDDEEFF0011).unwrap();
        assert_eq!(memory.read_u64(0x1_0000_0000 + 0x3FFF_FFF0), Ok(0xAABBCCDDEEFF0011));
        assert_eq!(memory.resident_page_count(), 1);
    }

    #[test]
    fn reads_and_writes_across_sparse_page_boundaries() {
        let mut memory = GuestMemory::new();
        memory.map(0x2000, 0x2000, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        memory.write(0x2FFE, &[1, 2, 3, 4]).unwrap();
        assert_eq!(memory.read(0x2FFE, 4), Ok(vec![1, 2, 3, 4]));
        assert_eq!(memory.resident_page_count(), 2);
    }

    #[test]
    fn reads_bounded_utf16le_strings() {
        let mut memory = GuestMemory::new();
        let bytes = [b'H', 0, b'i', 0, 0, 0];
        memory.map(0x4000, bytes.len(), GuestMemoryAccess::READ_ONLY, &bytes).unwrap();
        assert_eq!(memory.read_utf16_string(0x4000, 8), Ok("Hi".to_owned()));
        assert_eq!(memory.read_utf16_string(0x4000, 1), Err(GuestMemoryError::ReadLimitExceeded));
    }
}
