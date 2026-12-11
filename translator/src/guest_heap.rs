//! Bounded Windows heap arenas backed by GuestVirtualMemory.

use crate::guest_memory::{GuestMemory, GuestMemoryAccess, GuestMemoryError};
use crate::guest_virtual_memory::{GuestVirtualMemory, GuestVirtualMemoryError};
use std::collections::BTreeMap;

pub const HEAP_NO_SERIALIZE: u32 = 0x0000_0001;
pub const HEAP_ZERO_MEMORY: u32 = 0x0000_0008;
pub const GUEST_HEAP_ALIGNMENT: usize = 16;
pub const DEFAULT_HEAP_ARENA_SIZE: usize = 1024 * 1024;
pub const MIN_HEAP_ARENA_SIZE: usize = 64 * 1024;
pub const MAX_GUEST_HEAP_SIZE: usize = 256 * 1024 * 1024;
const HEAP_GROWTH_SIZE: usize = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuestHeapError {
    InvalidHeap,
    InvalidPointer,
    InvalidFlags,
    SizeOverflow,
    OutOfMemory,
    GuestMemory(GuestMemoryError),
    GuestVirtualMemory(GuestVirtualMemoryError),
}

impl From<GuestMemoryError> for GuestHeapError {
    fn from(value: GuestMemoryError) -> Self {
        Self::GuestMemory(value)
    }
}

impl From<GuestVirtualMemoryError> for GuestHeapError {
    fn from(value: GuestVirtualMemoryError) -> Self {
        Self::GuestVirtualMemory(value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct HeapBlock {
    requested_size: usize,
    block_size: usize,
}

#[derive(Debug)]
struct HeapArena {
    base: u64,
    size: usize,
    free: BTreeMap<usize, usize>,
    allocated: BTreeMap<u64, HeapBlock>,
}

impl HeapArena {
    fn new(base: u64, size: usize) -> Self {
        let mut free = BTreeMap::new();
        free.insert(0, size);
        Self { base, size, free, allocated: BTreeMap::new() }
    }

    fn allocate(&mut self, requested_size: usize) -> Option<u64> {
        let block_size = align_up(requested_size.max(1), GUEST_HEAP_ALIGNMENT)?;
        let candidate = self.free.iter().find_map(|(offset, available)| {
            (*available >= block_size).then_some((*offset, *available))
        })?;
        let (offset, available) = candidate;
        self.free.remove(&offset);
        if available > block_size {
            self.free.insert(offset + block_size, available - block_size);
        }
        let address = self.base.checked_add(offset as u64)?;
        self.allocated.insert(address, HeapBlock { requested_size, block_size });
        Some(address)
    }

    fn block(&self, address: u64) -> Option<HeapBlock> {
        self.allocated.get(&address).copied()
    }

    fn free_block(&mut self, address: u64) -> Result<HeapBlock, GuestHeapError> {
        let block = self.allocated.remove(&address).ok_or(GuestHeapError::InvalidPointer)?;
        let offset = usize::try_from(address - self.base).map_err(|_| GuestHeapError::SizeOverflow)?;
        self.insert_free(offset, block.block_size);
        Ok(block)
    }

    fn resize_in_place(&mut self, address: u64, requested_size: usize) -> Option<usize> {
        let old = self.allocated.get(&address).copied()?;
        let new_block_size = align_up(requested_size.max(1), GUEST_HEAP_ALIGNMENT)?;
        if new_block_size > old.block_size {
            return None;
        }
        let offset = usize::try_from(address - self.base).ok()?;
        self.allocated.insert(address, HeapBlock {
            requested_size,
            block_size: new_block_size,
        });
        if old.block_size > new_block_size {
            self.insert_free(offset + new_block_size, old.block_size - new_block_size);
        }
        Some(old.requested_size)
    }

    fn insert_free(&mut self, mut offset: usize, mut size: usize) {
        if let Some((&previous_offset, &previous_size)) = self.free.range(..offset).next_back() {
            if previous_offset + previous_size == offset {
                self.free.remove(&previous_offset);
                offset = previous_offset;
                size += previous_size;
            }
        }
        if let Some((&next_offset, &next_size)) = self.free.range(offset..).next() {
            if offset + size == next_offset {
                self.free.remove(&next_offset);
                size += next_size;
            }
        }
        self.free.insert(offset, size);
    }

    fn contains(&self, address: u64) -> bool {
        address >= self.base && address < self.base.saturating_add(self.size as u64)
    }
}

#[derive(Debug)]
struct GuestHeap {
    maximum_size: usize,
    reserved_size: usize,
    arenas: Vec<HeapArena>,
}

#[derive(Debug, Default)]
pub struct GuestHeapManager {
    heaps: BTreeMap<u64, GuestHeap>,
    process_heap: Option<u64>,
}

impl GuestHeapManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn heap_count(&self) -> usize {
        self.heaps.len()
    }

    pub fn create(
        &mut self,
        memory: &mut GuestMemory,
        virtual_memory: &mut GuestVirtualMemory,
        initial_size: usize,
        maximum_size: usize,
    ) -> Result<u64, GuestHeapError> {
        let initial = if initial_size == 0 { MIN_HEAP_ARENA_SIZE } else { initial_size };
        let arena_size = align_up(initial.max(MIN_HEAP_ARENA_SIZE), 4096)
            .ok_or(GuestHeapError::SizeOverflow)?;
        let maximum = if maximum_size == 0 { MAX_GUEST_HEAP_SIZE } else { maximum_size };
        if arena_size > maximum || maximum > MAX_GUEST_HEAP_SIZE {
            return Err(GuestHeapError::OutOfMemory);
        }
        let base = virtual_memory.allocate(memory, None, arena_size, GuestMemoryAccess::READ_WRITE)?;
        let mapped_size = virtual_memory
            .allocation(base)
            .ok_or(GuestHeapError::OutOfMemory)?
            .mapped_size;
        let heap = GuestHeap {
            maximum_size: maximum,
            reserved_size: mapped_size,
            arenas: vec![HeapArena::new(base, mapped_size)],
        };
        self.heaps.insert(base, heap);
        Ok(base)
    }

    pub fn process_heap(
        &mut self,
        memory: &mut GuestMemory,
        virtual_memory: &mut GuestVirtualMemory,
    ) -> Result<u64, GuestHeapError> {
        if let Some(handle) = self.process_heap {
            return Ok(handle);
        }
        let handle = self.create(memory, virtual_memory, DEFAULT_HEAP_ARENA_SIZE, 0)?;
        self.process_heap = Some(handle);
        Ok(handle)
    }

    pub fn allocate(
        &mut self,
        memory: &mut GuestMemory,
        virtual_memory: &mut GuestVirtualMemory,
        handle: u64,
        requested_size: usize,
        flags: u32,
    ) -> Result<u64, GuestHeapError> {
        validate_flags(flags, HEAP_ZERO_MEMORY | HEAP_NO_SERIALIZE)?;
        let heap = self.heaps.get_mut(&handle).ok_or(GuestHeapError::InvalidHeap)?;
        let block_size = align_up(requested_size.max(1), GUEST_HEAP_ALIGNMENT)
            .ok_or(GuestHeapError::SizeOverflow)?;

        let mut address = heap.arenas.iter_mut().find_map(|arena| arena.allocate(requested_size));
        if address.is_none() {
            let growth = align_up(block_size.max(HEAP_GROWTH_SIZE), 4096)
                .ok_or(GuestHeapError::SizeOverflow)?;
            if heap.reserved_size.checked_add(growth).ok_or(GuestHeapError::SizeOverflow)? > heap.maximum_size {
                return Err(GuestHeapError::OutOfMemory);
            }
            let base = virtual_memory.allocate(memory, None, growth, GuestMemoryAccess::READ_WRITE)?;
            let mapped_size = virtual_memory
                .allocation(base)
                .ok_or(GuestHeapError::OutOfMemory)?
                .mapped_size;
            heap.reserved_size += mapped_size;
            heap.arenas.push(HeapArena::new(base, mapped_size));
            address = heap.arenas.last_mut().and_then(|arena| arena.allocate(requested_size));
        }
        let address = address.ok_or(GuestHeapError::OutOfMemory)?;
        if flags & HEAP_ZERO_MEMORY != 0 {
            memory.write(address, &vec![0; requested_size.max(1)])?;
        }
        Ok(address)
    }

    pub fn free(&mut self, handle: u64, address: u64, flags: u32) -> Result<bool, GuestHeapError> {
        validate_flags(flags, HEAP_NO_SERIALIZE)?;
        let heap = self.heaps.get_mut(&handle).ok_or(GuestHeapError::InvalidHeap)?;
        let arena = heap.arenas.iter_mut().find(|arena| arena.contains(address))
            .ok_or(GuestHeapError::InvalidPointer)?;
        arena.free_block(address)?;
        Ok(true)
    }

    pub fn size(&self, handle: u64, address: u64, flags: u32) -> Result<usize, GuestHeapError> {
        validate_flags(flags, HEAP_NO_SERIALIZE)?;
        let heap = self.heaps.get(&handle).ok_or(GuestHeapError::InvalidHeap)?;
        heap.arenas.iter().find_map(|arena| arena.block(address).map(|block| block.requested_size))
            .ok_or(GuestHeapError::InvalidPointer)
    }

    pub fn reallocate(
        &mut self,
        memory: &mut GuestMemory,
        virtual_memory: &mut GuestVirtualMemory,
        handle: u64,
        address: u64,
        new_size: usize,
        flags: u32,
    ) -> Result<u64, GuestHeapError> {
        validate_flags(flags, HEAP_ZERO_MEMORY | HEAP_NO_SERIALIZE)?;
        let old_size = self.size(handle, address, flags & HEAP_NO_SERIALIZE)?;
        if flags & HEAP_ZERO_MEMORY != 0 && new_size > old_size {
            let extension = new_size - old_size;
            let output = address.checked_add(old_size as u64).ok_or(GuestHeapError::SizeOverflow)?;
            memory.check_write(output, extension)?;
        }
        let in_place = {
            let heap = self.heaps.get_mut(&handle).ok_or(GuestHeapError::InvalidHeap)?;
            let arena = heap.arenas.iter_mut().find(|arena| arena.contains(address))
                .ok_or(GuestHeapError::InvalidPointer)?;
            arena.resize_in_place(address, new_size).is_some()
        };
        if in_place {
            if flags & HEAP_ZERO_MEMORY != 0 && new_size > old_size {
                let output = address.checked_add(old_size as u64).ok_or(GuestHeapError::SizeOverflow)?;
                memory.write(output, &vec![0; new_size - old_size])?;
            }
            return Ok(address);
        }
        let new_address = self.allocate(memory, virtual_memory, handle, new_size, flags)?;
        let copy_size = old_size.min(new_size);
        if copy_size != 0 {
            let bytes = match memory.read(address, copy_size) {
                Ok(bytes) => bytes,
                Err(error) => {
                    let _ = self.free(handle, new_address, 0);
                    return Err(GuestHeapError::GuestMemory(error));
                }
            };
            if let Err(error) = memory.write(new_address, &bytes) {
                let _ = self.free(handle, new_address, 0);
                return Err(GuestHeapError::GuestMemory(error));
            }
        }
        self.free(handle, address, 0)?;
        Ok(new_address)
    }

    pub fn destroy(
        &mut self,
        memory: &mut GuestMemory,
        virtual_memory: &mut GuestVirtualMemory,
        handle: u64,
    ) -> Result<(), GuestHeapError> {
        if self.process_heap == Some(handle) {
            return Err(GuestHeapError::InvalidHeap);
        }
        let heap = self.heaps.get(&handle).ok_or(GuestHeapError::InvalidHeap)?;
        for arena in &heap.arenas {
            if virtual_memory.allocation(arena.base).is_none() {
                return Err(GuestHeapError::OutOfMemory);
            }
        }
        let heap = self.heaps.remove(&handle).ok_or(GuestHeapError::InvalidHeap)?;
        for arena in heap.arenas {
            virtual_memory.free(memory, arena.base)?;
        }
        if self.process_heap == Some(handle) {
            self.process_heap = None;
        }
        Ok(())
    }
}

fn validate_flags(flags: u32, allowed: u32) -> Result<(), GuestHeapError> {
    if flags & !allowed != 0 {
        return Err(GuestHeapError::InvalidFlags);
    }
    Ok(())
}

fn align_up(value: usize, alignment: usize) -> Option<usize> {
    value.checked_add(alignment - 1).map(|value| value & !(alignment - 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn managers() -> (GuestMemory, GuestVirtualMemory, GuestHeapManager) {
        (GuestMemory::new(), GuestVirtualMemory::default(), GuestHeapManager::new())
    }

    #[test]
    fn creates_heap_allocates_frees_and_reuses_coalesced_blocks() {
        let (mut memory, mut vm, mut heaps) = managers();
        let heap = heaps.create(&mut memory, &mut vm, 0x10000, 0x40000).unwrap();
        let first = heaps.allocate(&mut memory, &mut vm, heap, 100, 0).unwrap();
        let second = heaps.allocate(&mut memory, &mut vm, heap, 200, 0).unwrap();
        assert_eq!(first % GUEST_HEAP_ALIGNMENT as u64, 0);
        assert_eq!(heaps.size(heap, first, 0), Ok(100));
        assert_eq!(heaps.size(heap, second, 0), Ok(200));
        assert_eq!(heaps.free(heap, first, 0), Ok(true));
        let reused = heaps.allocate(&mut memory, &mut vm, heap, 80, 0).unwrap();
        assert_eq!(reused, first);
    }

    #[test]
    fn zero_memory_flag_clears_reused_heap_blocks() {
        let (mut memory, mut vm, mut heaps) = managers();
        let heap = heaps.create(&mut memory, &mut vm, 0x10000, 0x40000).unwrap();
        let block = heaps.allocate(&mut memory, &mut vm, heap, 32, 0).unwrap();
        memory.write(block, &[0xAA; 32]).unwrap();
        heaps.free(heap, block, 0).unwrap();
        let cleared = heaps.allocate(&mut memory, &mut vm, heap, 32, HEAP_ZERO_MEMORY).unwrap();
        assert_eq!(cleared, block);
        assert_eq!(memory.read(cleared, 32), Ok(vec![0; 32]));
    }

    #[test]
    fn realloc_grows_and_preserves_old_bytes() {
        let (mut memory, mut vm, mut heaps) = managers();
        let heap = heaps.create(&mut memory, &mut vm, 0x10000, 0x40000).unwrap();
        let block = heaps.allocate(&mut memory, &mut vm, heap, 24, 0).unwrap();
        memory.write(block, &[1, 2, 3, 4]).unwrap();
        let grown = heaps.reallocate(&mut memory, &mut vm, heap, block, 256, 0).unwrap();
        assert_eq!(heaps.size(heap, grown, 0), Ok(256));
        assert_eq!(memory.read(grown, 4), Ok(vec![1, 2, 3, 4]));
    }

    #[test]
    fn in_place_realloc_zeroes_only_the_newly_exposed_bytes() {
        let (mut memory, mut vm, mut heaps) = managers();
        let heap = heaps.create(&mut memory, &mut vm, 0x10000, 0x40000).unwrap();
        let block = heaps.allocate(&mut memory, &mut vm, heap, 24, 0).unwrap();
        memory.write(block, &[0xAA; 32]).unwrap();
        let same = heaps.reallocate(&mut memory, &mut vm, heap, block, 28, HEAP_ZERO_MEMORY).unwrap();
        assert_eq!(same, block);
        assert_eq!(memory.read(block, 28), Ok([vec![0xAA; 24], vec![0; 4]].concat()));
        assert_eq!(heaps.size(heap, block, 0), Ok(28));
    }
    #[test]
    fn rejects_invalid_flags_and_bounds_heap_growth() {
        let (mut memory, mut vm, mut heaps) = managers();
        let heap = heaps.create(&mut memory, &mut vm, 0x10000, 0x10000).unwrap();
        assert_eq!(
            heaps.allocate(&mut memory, &mut vm, heap, 8, 0x20),
            Err(GuestHeapError::InvalidFlags)
        );
        assert_eq!(
            heaps.allocate(&mut memory, &mut vm, heap, 0x20000, 0),
            Err(GuestHeapError::OutOfMemory)
        );
        assert_eq!(heaps.free(heap, 0xDEAD, 0), Err(GuestHeapError::InvalidPointer));
    }

    #[test]
    fn process_heap_is_stable_and_cannot_be_destroyed() {
        let (mut memory, mut vm, mut heaps) = managers();
        let first = heaps.process_heap(&mut memory, &mut vm).unwrap();
        let second = heaps.process_heap(&mut memory, &mut vm).unwrap();
        assert_eq!(first, second);
        assert_eq!(heaps.heap_count(), 1);
        assert_eq!(heaps.destroy(&mut memory, &mut vm, first), Err(GuestHeapError::InvalidHeap));
        assert_eq!(heaps.heap_count(), 1);
    }
}
