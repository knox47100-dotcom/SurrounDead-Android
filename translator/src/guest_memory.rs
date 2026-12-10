//! Checked guest virtual address space for Windows x64 runtime services.
//!
//! Guest addresses are integers, never host pointers. This is backing storage
//! for future ABI/TLS/Win32 bridges; translated ARM64 code cannot dereference
//! these addresses until a real dispatcher and address-translation layer exist.
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuestMemoryAccess { pub read: bool, pub write: bool, pub execute: bool }

impl GuestMemoryAccess {
    pub const READ_ONLY: Self = Self { read: true, write: false, execute: false };
    pub const READ_WRITE: Self = Self { read: true, write: true, execute: false };
    pub const READ_EXECUTE: Self = Self { read: true, write: false, execute: true };
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuestMemoryError {
    EmptyRegion, AddressOverflow, InitialDataTooLarge, WritableExecutableRegion,
    OverlappingRegion, UnmappedAddress, AccessDenied, ReadLimitExceeded, InvalidUtf16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Region { end: u64, access: GuestMemoryAccess, bytes: Vec<u8> }

/// A permission-checked guest address space. It never aliases guest addresses
/// to host pointers and does not execute machine code.
#[derive(Debug, Default)]
pub struct GuestMemory { regions: BTreeMap<u64, Region> }

impl GuestMemory {
    pub fn new() -> Self { Self::default() }
    pub fn region_count(&self) -> usize { self.regions.len() }

    pub fn map(&mut self, base: u64, size: usize, access: GuestMemoryAccess, initial: &[u8]) -> Result<(), GuestMemoryError> {
        if size == 0 { return Err(GuestMemoryError::EmptyRegion); }
        if access.write && access.execute { return Err(GuestMemoryError::WritableExecutableRegion); }
        if initial.len() > size { return Err(GuestMemoryError::InitialDataTooLarge); }
        let end = base.checked_add(u64::try_from(size).map_err(|_| GuestMemoryError::AddressOverflow)?)
            .ok_or(GuestMemoryError::AddressOverflow)?;
        if let Some((_, prev)) = self.regions.range(..=base).next_back() {
            if prev.end > base { return Err(GuestMemoryError::OverlappingRegion); }
        }
        if let Some((next, _)) = self.regions.range(base..).next() {
            if *next < end { return Err(GuestMemoryError::OverlappingRegion); }
        }
        let mut bytes = vec![0; size];
        bytes[..initial.len()].copy_from_slice(initial);
        self.regions.insert(base, Region { end, access, bytes });
        Ok(())
    }

    pub fn unmap(&mut self, base: u64) -> Result<(), GuestMemoryError> {
        self.regions.remove(&base).map(|_| ()).ok_or(GuestMemoryError::UnmappedAddress)
    }

    pub fn protect(&mut self, base: u64, access: GuestMemoryAccess) -> Result<(), GuestMemoryError> {
        if access.write && access.execute { return Err(GuestMemoryError::WritableExecutableRegion); }
        self.regions.get_mut(&base).ok_or(GuestMemoryError::UnmappedAddress)?.access = access;
        Ok(())
    }

    fn locate(&self, address: u64, length: usize) -> Result<(&Region, usize), GuestMemoryError> {
        let (&base, region) = self.regions.range(..=address).next_back().ok_or(GuestMemoryError::UnmappedAddress)?;
        let end = address.checked_add(u64::try_from(length).map_err(|_| GuestMemoryError::AddressOverflow)?)
            .ok_or(GuestMemoryError::AddressOverflow)?;
        if address < base || end > region.end { return Err(GuestMemoryError::UnmappedAddress); }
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
        if !region.access.read { return Err(GuestMemoryError::AccessDenied); }
        Ok(region.bytes[offset..offset + length].to_vec())
    }

    pub fn write(&mut self, address: u64, data: &[u8]) -> Result<(), GuestMemoryError> {
        let (&base, region) = self.regions.range_mut(..=address).next_back().ok_or(GuestMemoryError::UnmappedAddress)?;
        let end = address.checked_add(u64::try_from(data.len()).map_err(|_| GuestMemoryError::AddressOverflow)?)
            .ok_or(GuestMemoryError::AddressOverflow)?;
        if address < base || end > region.end { return Err(GuestMemoryError::UnmappedAddress); }
        if !region.access.write { return Err(GuestMemoryError::AccessDenied); }
        let offset = usize::try_from(address - base).map_err(|_| GuestMemoryError::AddressOverflow)?;
        region.bytes[offset..offset + data.len()].copy_from_slice(data);
        Ok(())
    }

    pub fn read_u32(&self, address: u64) -> Result<u32, GuestMemoryError> {
        Ok(u32::from_le_bytes(self.read(address, 4)?.try_into().map_err(|_| GuestMemoryError::UnmappedAddress)?))
    }
    pub fn read_u64(&self, address: u64) -> Result<u64, GuestMemoryError> {
        Ok(u64::from_le_bytes(self.read(address, 8)?.try_into().map_err(|_| GuestMemoryError::UnmappedAddress)?))
    }
    pub fn write_u32(&mut self, address: u64, value: u32) -> Result<(), GuestMemoryError> {
        self.write(address, &value.to_le_bytes())
    }
    pub fn write_u64(&mut self, address: u64, value: u64) -> Result<(), GuestMemoryError> {
        self.write(address, &value.to_le_bytes())
    }

    /// Read a bounded NUL-terminated UTF-16LE string from one mapped region.
    pub fn read_utf16_string(&self, address: u64, max_units: usize) -> Result<String, GuestMemoryError> {
        if max_units == 0 { return Err(GuestMemoryError::ReadLimitExceeded); }
        let mut units = Vec::new();
        for i in 0..max_units {
            let at = address.checked_add(u64::try_from(i).map_err(|_| GuestMemoryError::AddressOverflow)?
                .checked_mul(2).ok_or(GuestMemoryError::AddressOverflow)?)
                .ok_or(GuestMemoryError::AddressOverflow)?;
            let pair: [u8; 2] = self.read(at, 2)?.try_into().map_err(|_| GuestMemoryError::UnmappedAddress)?;
            let unit = u16::from_le_bytes(pair);
            if unit == 0 { return String::from_utf16(&units).map_err(|_| GuestMemoryError::InvalidUtf16); }
            units.push(unit);
        }
        Err(GuestMemoryError::ReadLimitExceeded)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_reads_writes_and_unmaps_regions() {
        let mut m = GuestMemory::new();
        m.map(0x1000, 16, GuestMemoryAccess::READ_WRITE, &[1,2,3]).unwrap();
        assert_eq!(m.read(0x1000, 4).unwrap(), vec![1,2,3,0]);
        m.write_u32(0x1004, 0xAABBCCDD).unwrap();
        assert_eq!(m.read_u32(0x1004), Ok(0xAABBCCDD));
        m.write_u64(0x1008, 0x1122334455667788).unwrap();
        assert_eq!(m.read_u64(0x1008), Ok(0x1122334455667788));
        assert_eq!(m.unmap(0x1000), Ok(()));
        assert_eq!(m.read(0x1000, 1), Err(GuestMemoryError::UnmappedAddress));
    }

    #[test]
    fn rejects_overlaps_overflow_and_writable_executable_pages() {
        let mut m = GuestMemory::new();
        m.map(0x1000, 0x100, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        assert_eq!(m.map(0x1080, 0x100, GuestMemoryAccess::READ_WRITE, &[]), Err(GuestMemoryError::OverlappingRegion));
        assert_eq!(m.map(u64::MAX - 3, 8, GuestMemoryAccess::READ_WRITE, &[]), Err(GuestMemoryError::AddressOverflow));
        assert_eq!(m.map(0x2000, 16, GuestMemoryAccess {read:true,write:true,execute:true}, &[]), Err(GuestMemoryError::WritableExecutableRegion));
    }

    #[test]
    fn enforces_permissions_and_bounds() {
        let mut m = GuestMemory::new();
        m.map(0x3000, 8, GuestMemoryAccess::READ_ONLY, &[1;8]).unwrap();
        assert_eq!(m.write(0x3000, &[2]), Err(GuestMemoryError::AccessDenied));
        assert_eq!(m.read(0x3007, 2), Err(GuestMemoryError::UnmappedAddress));
        m.protect(0x3000, GuestMemoryAccess::READ_WRITE).unwrap();
        m.write(0x3000, &[2]).unwrap();
        assert_eq!(m.read(0x3000, 1), Ok(vec![2]));
    }

    #[test]
    fn preflights_read_and_write_permissions_without_mutating_memory() {
        let mut m = GuestMemory::new();
        m.map(0x5000, 8, GuestMemoryAccess::READ_ONLY, &[1; 8]).unwrap();
        assert_eq!(m.check_read(0x5000, 8), Ok(()));
        assert_eq!(m.check_write(0x5000, 4), Err(GuestMemoryError::AccessDenied));
        assert_eq!(m.read(0x5000, 8), Ok(vec![1; 8]));
        assert_eq!(m.check_read(0x5007, 2), Err(GuestMemoryError::UnmappedAddress));
    }

    #[test]
    fn reads_bounded_utf16le_strings() {
        let mut m = GuestMemory::new();
        let bytes = [b'H',0,b'i',0,0,0];
        m.map(0x4000, bytes.len(), GuestMemoryAccess::READ_ONLY, &bytes).unwrap();
        assert_eq!(m.read_utf16_string(0x4000, 8), Ok("Hi".to_owned()));
        assert_eq!(m.read_utf16_string(0x4000, 1), Err(GuestMemoryError::ReadLimitExceeded));
    }
}
