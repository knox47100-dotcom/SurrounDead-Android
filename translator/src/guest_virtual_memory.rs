//! Bounded Windows-style guest virtual allocation bookkeeping.
//!
//! Regions are backed by GuestMemory and remain guest virtual addresses.
//! This is not a host mmap wrapper and never returns host pointers.

use crate::guest_memory::{GuestMemory, GuestMemoryAccess, GuestMemoryError};
use std::collections::BTreeMap;

pub const GUEST_PAGE_SIZE: u64 = 0x1000;
pub const GUEST_ALLOCATION_GRANULARITY: u64 = 0x1_0000;
pub const DEFAULT_GUEST_HEAP_BASE: u64 = 0x0000_5000_0000_0000;
const MAX_AUTO_ALLOCATION_ATTEMPTS: usize = 4096;
const GUEST_USER_ADDRESS_LIMIT: u64 = 0x0000_7FFF_FFFF_FFFF;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuestVirtualMemoryError {
    ZeroSize,
    AddressOverflow,
    UnalignedRequestedBase,
    NoAddressSpace,
    UnknownAllocation,
    SizeMismatch,
    GuestMemory(GuestMemoryError),
}

impl From<GuestMemoryError> for GuestVirtualMemoryError {
    fn from(value: GuestMemoryError) -> Self {
        Self::GuestMemory(value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuestAllocation {
    pub base: u64,
    pub requested_size: usize,
    pub mapped_size: usize,
    pub access: GuestMemoryAccess,
    pub allocation_access: GuestMemoryAccess,
}

#[derive(Debug)]
pub struct GuestVirtualMemory {
    next_base: u64,
    allocations: BTreeMap<u64, GuestAllocation>,
}

impl Default for GuestVirtualMemory {
    fn default() -> Self {
        Self::new(DEFAULT_GUEST_HEAP_BASE)
    }
}

impl GuestVirtualMemory {
    pub fn new(start_base: u64) -> Self {
        Self {
            next_base: start_base,
            allocations: BTreeMap::new(),
        }
    }

    pub fn allocation_count(&self) -> usize {
        self.allocations.len()
    }

    pub fn allocation(&self, base: u64) -> Option<GuestAllocation> {
        self.allocations.get(&base).copied()
    }

    /// Find the committed allocation containing an arbitrary guest address.
    pub fn allocation_containing(&self, address: u64) -> Option<GuestAllocation> {
        let (_, allocation) = self.allocations.range(..=address).next_back()?;
        let end = allocation.base.checked_add(allocation.mapped_size as u64)?;
        (address < end).then_some(*allocation)
    }

    pub fn allocate(
        &mut self,
        memory: &mut GuestMemory,
        requested_base: Option<u64>,
        size: usize,
        access: GuestMemoryAccess,
    ) -> Result<u64, GuestVirtualMemoryError> {
        if size == 0 {
            return Err(GuestVirtualMemoryError::ZeroSize);
        }
        let mapped_size = align_up(
            u64::try_from(size).map_err(|_| GuestVirtualMemoryError::AddressOverflow)?,
            GUEST_PAGE_SIZE,
        )?;
        let mapped_size_usize =
            usize::try_from(mapped_size).map_err(|_| GuestVirtualMemoryError::AddressOverflow)?;

        let base = if let Some(base) = requested_base {
            if base % GUEST_ALLOCATION_GRANULARITY != 0 {
                return Err(GuestVirtualMemoryError::UnalignedRequestedBase);
            }
            let end = base.checked_add(mapped_size).ok_or(GuestVirtualMemoryError::AddressOverflow)?;
            if end > GUEST_USER_ADDRESS_LIMIT {
                return Err(GuestVirtualMemoryError::NoAddressSpace);
            }
            memory.map(base, mapped_size_usize, access, &[])?;
            base
        } else {
            let mut candidate = align_up(self.next_base, GUEST_ALLOCATION_GRANULARITY)?;
            let mut found = None;
            for _ in 0..MAX_AUTO_ALLOCATION_ATTEMPTS {
                let end = candidate
                    .checked_add(mapped_size)
                    .ok_or(GuestVirtualMemoryError::AddressOverflow)?;
                if end > GUEST_USER_ADDRESS_LIMIT {
                    return Err(GuestVirtualMemoryError::NoAddressSpace);
                }
                match memory.map(candidate, mapped_size_usize, access, &[]) {
                    Ok(()) => {
                        found = Some(candidate);
                        self.next_base = align_up(end, GUEST_ALLOCATION_GRANULARITY)?;
                        break;
                    }
                    Err(GuestMemoryError::OverlappingRegion) => {
                        candidate = candidate
                            .checked_add(GUEST_ALLOCATION_GRANULARITY)
                            .ok_or(GuestVirtualMemoryError::AddressOverflow)?;
                    }
                    Err(error) => return Err(GuestVirtualMemoryError::GuestMemory(error)),
                }
            }
            found.ok_or(GuestVirtualMemoryError::NoAddressSpace)?
        };

        self.allocations.insert(
            base,
            GuestAllocation {
                base,
                requested_size: size,
                mapped_size: mapped_size_usize,
                access,
                allocation_access: access,
            },
        );
        Ok(base)
    }

    /// Release only an exact allocation base; partial decommit is not modelled.
    pub fn free(
        &mut self,
        memory: &mut GuestMemory,
        base: u64,
    ) -> Result<(), GuestVirtualMemoryError> {
        if !self.allocations.contains_key(&base) {
            return Err(GuestVirtualMemoryError::UnknownAllocation);
        }
        memory.unmap(base)?;
        self.allocations.remove(&base);
        Ok(())
    }

    /// Change protection and write the old Windows protection value as one
    /// checked operation. The output pointer may alias the target allocation.
    pub fn protect_with_output(
        &mut self,
        memory: &mut GuestMemory,
        base: u64,
        size: usize,
        access: GuestMemoryAccess,
        output_address: u64,
        old_protection: u32,
    ) -> Result<GuestMemoryAccess, GuestVirtualMemoryError> {
        let allocation = self
            .allocations
            .get(&base)
            .copied()
            .ok_or(GuestVirtualMemoryError::UnknownAllocation)?;
        if size != allocation.requested_size {
            return Err(GuestVirtualMemoryError::SizeMismatch);
        }
        let old_access =
            memory.protect_with_u32_output(base, access, output_address, old_protection)?;
        self.allocations.get_mut(&base).expect("allocation checked above").access = access;
        Ok(old_access)
    }

    /// Change protection for one complete allocation. Partial-page protection
    /// is deliberately rejected until GuestMemory supports page subranges.
    pub fn protect(
        &mut self,
        memory: &mut GuestMemory,
        base: u64,
        size: usize,
        access: GuestMemoryAccess,
    ) -> Result<GuestMemoryAccess, GuestVirtualMemoryError> {
        let allocation = self
            .allocations
            .get(&base)
            .copied()
            .ok_or(GuestVirtualMemoryError::UnknownAllocation)?;
        if size != allocation.requested_size {
            return Err(GuestVirtualMemoryError::SizeMismatch);
        }
        memory.protect(base, access)?;
        self.allocations.get_mut(&base).expect("allocation checked above").access = access;
        Ok(allocation.access)
    }
}

fn align_up(value: u64, alignment: u64) -> Result<u64, GuestVirtualMemoryError> {
    value
        .checked_add(alignment - 1)
        .map(|rounded| rounded & !(alignment - 1))
        .ok_or(GuestVirtualMemoryError::AddressOverflow)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_allocation_for_interior_addresses_but_not_gaps() {
        let mut memory = GuestMemory::new();
        let mut vm = GuestVirtualMemory::new(0x10000);
        let base = vm.allocate(&mut memory, None, 0x1800, GuestMemoryAccess::READ_WRITE).unwrap();
        assert_eq!(vm.allocation_containing(base + 0x1000).unwrap().base, base);
        assert_eq!(vm.allocation_containing(base + 0x1FFF).unwrap().base, base);
        assert_eq!(vm.allocation_containing(base + 0x2000), None);
        assert_eq!(vm.allocation_containing(base - 1), None);
    }

    #[test]
    fn allocates_page_rounded_regions_and_releases_exact_base() {
        let mut memory = GuestMemory::new();
        let mut allocator = GuestVirtualMemory::default();
        let base = allocator
            .allocate(&mut memory, None, 0x1801, GuestMemoryAccess::READ_WRITE)
            .unwrap();
        let allocation = allocator.allocation(base).unwrap();
        assert_eq!(base % GUEST_ALLOCATION_GRANULARITY, 0);
        assert_eq!(allocation.requested_size, 0x1801);
        assert_eq!(allocation.mapped_size, 0x2000);
        memory.write_u64(base, 0x1122_3344_5566_7788).unwrap();
        assert_eq!(memory.read_u64(base), Ok(0x1122_3344_5566_7788));
        allocator.free(&mut memory, base).unwrap();
        assert_eq!(allocator.allocation_count(), 0);
        assert_eq!(memory.read(base, 1), Err(GuestMemoryError::UnmappedAddress));
    }

    #[test]
    fn skips_guest_regions_that_are_already_mapped() {
        let start = DEFAULT_GUEST_HEAP_BASE;
        let mut memory = GuestMemory::new();
        memory.map(start, 0x1000, GuestMemoryAccess::READ_ONLY, &[]).unwrap();
        let mut allocator = GuestVirtualMemory::new(start);
        let base = allocator
            .allocate(&mut memory, None, 0x1000, GuestMemoryAccess::READ_WRITE)
            .unwrap();
        assert_eq!(base, start + GUEST_ALLOCATION_GRANULARITY);
    }

    #[test]
    fn protect_with_output_supports_output_inside_the_protected_allocation() {
        let mut memory = GuestMemory::new();
        let mut allocator = GuestVirtualMemory::default();
        let base = allocator
            .allocate(&mut memory, None, 0x1000, GuestMemoryAccess::READ_WRITE)
            .unwrap();
        assert_eq!(
            allocator.protect_with_output(
                &mut memory,
                base,
                0x1000,
                GuestMemoryAccess::READ_ONLY,
                base,
                0x04,
            ),
            Ok(GuestMemoryAccess::READ_WRITE)
        );
        assert_eq!(memory.read_u32(base), Ok(0x04));
        assert_eq!(memory.write_u32(base, 0), Err(GuestMemoryError::AccessDenied));
    }

    #[test]
    fn requested_addresses_require_windows_allocation_granularity() {
        let mut memory = GuestMemory::new();
        let mut allocator = GuestVirtualMemory::default();
        assert_eq!(
            allocator.allocate(&mut memory, Some(0x1234), 0x1000, GuestMemoryAccess::READ_WRITE),
            Err(GuestVirtualMemoryError::UnalignedRequestedBase)
        );
        assert_eq!(
            allocator.allocate(&mut memory, None, 0, GuestMemoryAccess::READ_WRITE),
            Err(GuestVirtualMemoryError::ZeroSize)
        );
    }

    #[test]
    fn protection_changes_are_bounded_and_never_writable_executable() {
        let mut memory = GuestMemory::new();
        let mut allocator = GuestVirtualMemory::default();
        let base = allocator
            .allocate(&mut memory, None, 0x1000, GuestMemoryAccess::READ_WRITE)
            .unwrap();
        assert_eq!(
            allocator.protect(&mut memory, base, 0x800, GuestMemoryAccess::READ_ONLY),
            Err(GuestVirtualMemoryError::SizeMismatch)
        );
        assert_eq!(
            allocator.protect(
                &mut memory,
                base,
                0x1000,
                GuestMemoryAccess { read: true, write: true, execute: true }
            ),
            Err(GuestVirtualMemoryError::GuestMemory(GuestMemoryError::WritableExecutableRegion))
        );
        assert_eq!(
            allocator.protect(&mut memory, base, 0x1000, GuestMemoryAccess::READ_ONLY),
            Ok(GuestMemoryAccess::READ_WRITE)
        );
        assert_eq!(memory.write(base, &[1]), Err(GuestMemoryError::AccessDenied));
    }
}
