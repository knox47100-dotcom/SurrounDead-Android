//! Small, checked Win32 memory-service bridge for interpreter CALL targets.
//!
//! The registry maps explicit guest-visible bridge addresses to known service
//! implementations. It never casts an address to a host function pointer.

use crate::guest_memory::{GuestMemory, GuestMemoryAccess, GuestMemoryError};
use crate::guest_heap::{GuestHeapError, GuestHeapManager, HEAP_NO_SERIALIZE};
use crate::guest_stack::GuestStackError;
use crate::guest_thread::GuestThreadContext;
use crate::guest_virtual_memory::{GuestVirtualMemory, GuestVirtualMemoryError};
use crate::guest_dll_registry::{GuestDllError, GuestDllRegistry};
use crate::guest_unwind::{GuestLanguageHandlerKind, GuestUnwindError, GuestUnwindRegistry};
use std::collections::BTreeMap;

pub const MAX_MEMORY_SERVICE_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_VIRTUAL_ALLOCATION_BYTES: usize = 1024 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Win32MemoryService {
    Memcpy,
    Memmove,
    Memset,
    Memcmp,
    Memchr,
    Strlen,
    Strnlen,
    Strcmp,
    Strncmp,
    Wcslen,
    Wcsnlen,
    Wcscmp,
    Wcsncmp,
    RtlCompareMemory,
    RtlCopyMemory,
    RtlMoveMemory,
    RtlZeroMemory,
    RtlFillMemory,
    VirtualAlloc,
    VirtualFree,
    VirtualProtect,
    VirtualQuery,
    GetSystemInfo,
    GetNativeSystemInfo,
    GetLastError,
    SetLastError,
    GetCurrentProcessId,
    GetCurrentThreadId,
    GetCurrentProcess,
    GetCurrentThread,
    GetProcessHeap,
    HeapCreate,
    HeapDestroy,
    HeapAlloc,
    HeapFree,
    HeapReAlloc,
    HeapSize,
    /// Universal CRT allocation APIs backed by the process guest heap.
    CrtMalloc,
    CrtCalloc,
    CrtRealloc,
    CrtFree,
    CrtStrdup,
    CrtWcsdup,
    CrtStrcpyS,
    CrtWcscpyS,
    CrtStrcatS,
    CrtWcscatS,
    CrtStrncpy,
    CrtWcsncpy,
    CrtStrncpyS,
    CrtStrncat,
    CrtStrcspn,
    CrtStrspn,
    CrtStrpbrk,
    CrtWcsnicmp,
    CrtStrstr,
    CrtStrchr,
    CrtStrrchr,
    CrtWcsstr,
    CrtWcschr,
    CrtWcsrchr,
    CrtIsspace,
    CrtIsupper,
    CrtIsxdigit,
    CrtIscntrl,
    CrtIsalnum,
    CrtIsdigit,
    CrtIsalpha,
    CrtIsprint,
    CrtIswupper,
    CrtIswlower,
    CrtIswalnum,
    CrtIswalpha,
    CrtIswspace,
    CrtIswxdigit,
    CrtIswdigit,
    CrtToupper,
    CrtStricmp,
    CrtWcsicmp,
    CrtStrnicmp,
    CrtSin,
    CrtSinf,
    CrtCos,
    CrtCosf,
    CrtSqrt,
    CrtSqrtf,
    CrtFabs,
    CrtFabsf,
    CrtLog,
    CrtLogf,
    CrtExp,
    CrtExpf,
    CrtPow,
    CrtPowf,
    CrtFinite,
    CrtAcos,
    CrtAcosf,
    CrtAsin,
    CrtAsinf,
    CrtTan,
    CrtTanf,
    CrtAtan,
    CrtAtanf,
    CrtLogb,
    CrtLogbf,
    CrtModff,
    CrtCeil,
    CrtCeilf,
    CrtFloor,
    CrtFloorf,
    CrtTrunc,
    CrtTruncf,
    CrtRound,
    CrtRoundf,
    CrtLog2,
    CrtLog2f,
    CrtLog10,
    CrtLog10f,
    CrtSinhf,
    CrtTanhf,
    CrtAtan2,
    CrtAtan2f,
    CrtFmod,
    CrtFmodf,
    CrtCopysignf,
    CrtHypot,
    CrtLdexp,
    CrtLroundf,
    GetModuleHandleA,
    GetModuleHandleW,
    GetProcAddress,
    /// ntdll!RtlLookupFunctionEntry using the process registered guest .pdata tables.
    RtlLookupFunctionEntry,
    /// ntdll!RtlVirtualUnwind over guest CONTEXT and registered x64 .pdata.
    RtlVirtualUnwind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServiceError {
    NullBridgeAddress,
    DuplicateBridgeAddress,
    UnknownBridgeAddress,
    LengthLimitExceeded,
    StackPointerMismatch,
    GuestMemory(GuestMemoryError),
    GuestStack(GuestStackError),
    GuestVirtualMemory(GuestVirtualMemoryError),
    VirtualMemoryManagerRequired,
    UnsupportedAllocationType,
    UnsupportedFreeType,
    UnsupportedProtection,
    GuestHeap(GuestHeapError),
    HeapManagerRequired,
    DllRegistryRequired,
    UnwindRegistryRequired,
    GuestUnwind(GuestUnwindError),
    InvalidUnwindHandlerType,
    UnwindFunctionEntryMismatch,
    UnsupportedContextPointers,
}

impl From<GuestMemoryError> for ServiceError {
    fn from(value: GuestMemoryError) -> Self {
        Self::GuestMemory(value)
    }
}

impl From<GuestStackError> for ServiceError {
    fn from(value: GuestStackError) -> Self {
        Self::GuestStack(value)
    }
}

impl From<GuestVirtualMemoryError> for ServiceError {
    fn from(value: GuestVirtualMemoryError) -> Self {
        Self::GuestVirtualMemory(value)
    }
}

impl From<GuestHeapError> for ServiceError {
    fn from(value: GuestHeapError) -> Self {
        Self::GuestHeap(value)
    }
}

impl From<GuestUnwindError> for ServiceError {
    fn from(value: GuestUnwindError) -> Self { Self::GuestUnwind(value) }
}

#[derive(Debug, Default)]
pub struct Win32MemoryServices {
    bridges: BTreeMap<u64, Win32MemoryService>,
}

impl Win32MemoryServices {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(
        &mut self,
        bridge_address: u64,
        service: Win32MemoryService,
    ) -> Result<(), ServiceError> {
        if bridge_address == 0 {
            return Err(ServiceError::NullBridgeAddress);
        }
        if self.bridges.contains_key(&bridge_address) {
            return Err(ServiceError::DuplicateBridgeAddress);
        }
        self.bridges.insert(bridge_address, service);
        Ok(())
    }

    pub fn contains(&self, bridge_address: u64) -> bool {
        self.bridges.contains_key(&bridge_address)
    }

    /// Merge a second module's thunk table into this process-wide dispatcher.
    /// A collision is rejected rather than silently routing an import to the
    /// wrong Windows service.
    pub fn merge_from(&mut self, other: &Win32MemoryServices) -> Result<(), ServiceError> {
        if other.bridges.keys().any(|address| self.bridges.contains_key(address)) {
            return Err(ServiceError::DuplicateBridgeAddress);
        }
        self.bridges.extend(other.bridges.iter().map(|(address, service)| (*address, *service)));
        Ok(())
    }

    pub fn dispatch_call(
        &self,
        bridge_address: u64,
        thread: &mut GuestThreadContext,
        memory: &mut GuestMemory,
    ) -> Result<(), ServiceError> {
        self.dispatch_call_inner(bridge_address, thread, memory, None, None, None, None)
    }

    pub fn dispatch_call_with_virtual_memory(
        &self,
        bridge_address: u64,
        thread: &mut GuestThreadContext,
        memory: &mut GuestMemory,
        virtual_memory: &mut GuestVirtualMemory,
    ) -> Result<(), ServiceError> {
        self.dispatch_call_inner(bridge_address, thread, memory, Some(virtual_memory), None, None, None)
    }

    pub fn dispatch_call_with_runtime(
        &self,
        bridge_address: u64,
        thread: &mut GuestThreadContext,
        memory: &mut GuestMemory,
        virtual_memory: &mut GuestVirtualMemory,
        heaps: &mut GuestHeapManager,
    ) -> Result<(), ServiceError> {
        self.dispatch_call_inner(bridge_address, thread, memory, Some(virtual_memory), Some(heaps), None, None)
    }

    pub fn dispatch_call_with_dll_registry(&self, bridge_address: u64, thread: &mut GuestThreadContext, memory: &mut GuestMemory, registry: &GuestDllRegistry) -> Result<(), ServiceError> {
        self.dispatch_call_inner(bridge_address, thread, memory, None, None, Some(registry), None)
    }

    pub fn dispatch_call_with_runtime_and_dll_registry(&self, bridge_address: u64, thread: &mut GuestThreadContext, memory: &mut GuestMemory, virtual_memory: &mut GuestVirtualMemory, heaps: &mut GuestHeapManager, registry: &GuestDllRegistry) -> Result<(), ServiceError> {
        self.dispatch_call_inner(bridge_address, thread, memory, Some(virtual_memory), Some(heaps), Some(registry), None)
    }

    /// Dispatch ntdll!RtlLookupFunctionEntry against the same unwind registry
    /// populated transactionally by the PE module-set loader.
    pub fn dispatch_call_with_unwind_registry(
        &self,
        bridge_address: u64,
        thread: &mut GuestThreadContext,
        memory: &mut GuestMemory,
        unwind: &GuestUnwindRegistry,
    ) -> Result<(), ServiceError> {
        self.dispatch_call_inner(bridge_address, thread, memory, None, None, None, Some(unwind))
    }

    /// Full runtime dispatch path with DLL exports and the loaded process unwind tables.
    pub fn dispatch_call_with_runtime_and_dll_registry_and_unwind_registry(
        &self,
        bridge_address: u64,
        thread: &mut GuestThreadContext,
        memory: &mut GuestMemory,
        virtual_memory: &mut GuestVirtualMemory,
        heaps: &mut GuestHeapManager,
        dll_registry: &GuestDllRegistry,
        unwind_registry: &GuestUnwindRegistry,
    ) -> Result<(), ServiceError> {
        self.dispatch_call_inner(bridge_address, thread, memory, Some(virtual_memory),
            Some(heaps), Some(dll_registry), Some(unwind_registry))
    }

    fn dispatch_call_inner(
        &self,
        bridge_address: u64,
        thread: &mut GuestThreadContext,
        memory: &mut GuestMemory,
        mut virtual_memory: Option<&mut GuestVirtualMemory>,
        mut heaps: Option<&mut GuestHeapManager>,
        dll_registry: Option<&GuestDllRegistry>,
        unwind_registry: Option<&GuestUnwindRegistry>,
    ) -> Result<(), ServiceError> {
        let service = *self
            .bridges
            .get(&bridge_address)
            .ok_or(ServiceError::UnknownBridgeAddress)?;
        if thread.gpr[4] != thread.stack.rsp {
            return Err(ServiceError::StackPointerMismatch);
        }

        // Validate the guest return edge before doing any service side effects.
        let return_address = memory.read_u64(thread.stack.rsp)?;
        let mut next_stack = thread.stack;
        next_stack.release(8)?;

        let destination = thread.gpr[1]; // RCX
        let second = thread.gpr[2]; // RDX
        let third = thread.gpr[8]; // R8
        let return_value = match service {
            Win32MemoryService::RtlLookupFunctionEntry => {
                let registry = unwind_registry.ok_or(ServiceError::UnwindRegistryRequired)?;
                match registry.rtl_lookup_function_entry_address(destination) {
                    Some((function_entry, image_base)) => {
                        if second != 0 {
                            memory.write_u64(second, image_base)?;
                        }
                        Some(function_entry)
                    }
                    None => Some(0),
                }
            }
            Win32MemoryService::RtlVirtualUnwind => {
                let registry = unwind_registry.ok_or(ServiceError::UnwindRegistryRequired)?;
                Some(dispatch_rtl_virtual_unwind(thread, memory, registry)?)
            }
            Win32MemoryService::Memset => {
                let length = checked_length(third)?;
                if length != 0 {
                    let fill = second as u8;
                    let bytes = vec![fill; length];
                    memory.write(destination, &bytes)?;
                }
                Some(destination)
            }
            Win32MemoryService::Memcpy | Win32MemoryService::Memmove => {
                let length = checked_length(third)?;
                if length != 0 {
                    let bytes = memory.read(second, length)?;
                    memory.write(destination, &bytes)?;
                }
                Some(destination)
            }
            Win32MemoryService::Memchr => {
                let length = checked_length(third)?;
                let needle = second as u8;
                let mut found = 0;
                for offset in 0..length {
                    let address = destination.checked_add(offset as u64)
                        .ok_or(ServiceError::LengthLimitExceeded)?;
                    if memory.read(address, 1)?[0] == needle {
                        found = address;
                        break;
                    }
                }
                Some(found)
            }
            Win32MemoryService::Memcmp => {
                let length = checked_length(third)?;
                let left = memory.read(destination, length)?;
                let right = memory.read(second, length)?;
                let difference = left.iter().zip(right.iter())
                    .find_map(|(a, b)| (a != b).then_some(i32::from(*a) - i32::from(*b)))
                    .unwrap_or(0);
                Some((difference as i64) as u64)
            }
            Win32MemoryService::Strlen => {
                Some(read_guest_c_string(memory, destination)?.len() as u64)
            }
            Win32MemoryService::Strnlen => {
                let limit = checked_length(second)?;
                Some(read_guest_c_string_prefix(memory, destination, limit)?.len() as u64)
            }
            Win32MemoryService::Strcmp | Win32MemoryService::Strncmp => {
                let limit = if service == Win32MemoryService::Strncmp {
                    checked_length(third)?
                } else { MAX_MEMORY_SERVICE_BYTES };
                let (left, right) = if service == Win32MemoryService::Strncmp {
                    (read_guest_c_string_prefix(memory, destination, limit)?,
                     read_guest_c_string_prefix(memory, second, limit)?)
                } else {
                    (read_guest_c_string_bounded(memory, destination, limit)?,
                     read_guest_c_string_bounded(memory, second, limit)?)
                };
                let mut result = 0i32;
                for index in 0..limit {
                    let a = *left.get(index).unwrap_or(&0);
                    let b = *right.get(index).unwrap_or(&0);
                    if a != b { result = i32::from(a) - i32::from(b); break; }
                    if a == 0 { break; }
                }
                Some((result as i64) as u64)
            }
            Win32MemoryService::Wcslen => {
                Some(read_guest_wide_string(memory, destination)?.len() as u64)
            }
            Win32MemoryService::Wcsnlen => {
                let limit = checked_length(second)?;
                Some(read_guest_wide_string_prefix(memory, destination, limit)?.len() as u64)
            }
            Win32MemoryService::Wcscmp | Win32MemoryService::Wcsncmp => {
                let (left, right, limit) = if service == Win32MemoryService::Wcsncmp {
                    let limit = checked_length(third)?;
                    (read_guest_wide_string_prefix(memory, destination, limit)?,
                     read_guest_wide_string_prefix(memory, second, limit)?, limit)
                } else {
                    let left = read_guest_wide_string(memory, destination)?;
                    let right = read_guest_wide_string(memory, second)?;
                    let limit = left.len().max(right.len());
                    (left, right, limit)
                };
                let mut result = 0i32;
                for index in 0..limit {
                    let a = *left.get(index).unwrap_or(&0);
                    let b = *right.get(index).unwrap_or(&0);
                    if a != b { result = i32::from(a) - i32::from(b); break; }
                    if a == 0 { break; }
                }
                Some((result as i64) as u64)
            }
            Win32MemoryService::RtlCompareMemory => {
                let length = checked_length(third)?;
                let mut matched = 0usize;
                while matched < length {
                    let left_address = destination.checked_add(matched as u64).ok_or(ServiceError::LengthLimitExceeded)?;
                    let right_address = second.checked_add(matched as u64).ok_or(ServiceError::LengthLimitExceeded)?;
                    let left = memory.read(left_address, 1)?[0];
                    let right = memory.read(right_address, 1)?[0];
                    if left != right { break; }
                    matched += 1;
                }
                Some(matched as u64)
            }
            Win32MemoryService::RtlCopyMemory | Win32MemoryService::RtlMoveMemory => {
                let length = checked_length(third)?;
                if length != 0 {
                    let bytes = memory.read(second, length)?;
                    memory.write(destination, &bytes)?;
                }
                None
            }
            Win32MemoryService::RtlZeroMemory => {
                let length = checked_length(second)?;
                if length != 0 {
                    memory.write(destination, &vec![0; length])?;
                }
                None
            }
            Win32MemoryService::RtlFillMemory => {
                let length = checked_length(second)?;
                if length != 0 {
                    let fill = third as u8;
                    memory.write(destination, &vec![fill; length])?;
                }
                None
            }
            Win32MemoryService::VirtualAlloc => {
                if third as u32 != 0x3000 {
                    return Err(ServiceError::UnsupportedAllocationType);
                }
                let access = windows_page_access(thread.gpr[9] as u32)?;
                let vm = virtual_memory.as_deref_mut().ok_or(ServiceError::VirtualMemoryManagerRequired)?;
                let requested_base = if destination == 0 { None } else { Some(destination) };
                let base = vm.allocate(memory, requested_base, checked_virtual_size(second)?, access)?;
                Some(base)
            }
            Win32MemoryService::VirtualFree => {
                if second != 0 || third as u32 != 0x8000 {
                    return Err(ServiceError::UnsupportedFreeType);
                }
                let vm = virtual_memory.as_deref_mut().ok_or(ServiceError::VirtualMemoryManagerRequired)?;
                vm.free(memory, destination)?;
                Some(1)
            }
            Win32MemoryService::VirtualProtect => {
                let new_access = windows_page_access(third as u32)?;
                let old_protection_address = thread.gpr[9];
                let vm = virtual_memory.as_deref_mut().ok_or(ServiceError::VirtualMemoryManagerRequired)?;
                let old_access = vm
                    .allocation(destination)
                    .ok_or(ServiceError::GuestVirtualMemory(GuestVirtualMemoryError::UnknownAllocation))?
                    .access;
                let old_protection = windows_page_protection(old_access)?;
                vm.protect_with_output(
                    memory,
                    destination,
                    checked_virtual_size(second)?,
                    new_access,
                    old_protection_address,
                    old_protection,
                )?;
                Some(1)
            }
            Win32MemoryService::VirtualQuery => {
                const MEMORY_BASIC_INFORMATION_SIZE: usize = 48;
                if third < MEMORY_BASIC_INFORMATION_SIZE as u64 {
                    Some(0)
                } else {
                    let vm = virtual_memory.as_deref_mut().ok_or(ServiceError::VirtualMemoryManagerRequired)?;
                    if let Some(allocation) = vm.allocation_containing(destination) {
                        let mut info = [0u8; MEMORY_BASIC_INFORMATION_SIZE];
                        info[0..8].copy_from_slice(&allocation.base.to_le_bytes());
                        info[8..16].copy_from_slice(&allocation.base.to_le_bytes());
                        info[16..20].copy_from_slice(&windows_page_protection(allocation.allocation_access)?.to_le_bytes());
                        info[24..32].copy_from_slice(&(allocation.mapped_size as u64).to_le_bytes());
                        info[32..36].copy_from_slice(&0x1000u32.to_le_bytes()); // MEM_COMMIT
                        info[36..40].copy_from_slice(&windows_page_protection(allocation.access)?.to_le_bytes());
                        info[40..44].copy_from_slice(&0x20000u32.to_le_bytes()); // MEM_PRIVATE
                        memory.write(second, &info)?;
                        Some(MEMORY_BASIC_INFORMATION_SIZE as u64)
                    } else {
                        Some(0)
                    }
                }
            }
            Win32MemoryService::GetSystemInfo | Win32MemoryService::GetNativeSystemInfo => {
                // Windows x64 SYSTEM_INFO is 48 bytes. Report the guest architecture,
                // not the ARM64 host running this compatibility layer.
                let mut info = [0u8; 48];
                info[0..2].copy_from_slice(&9u16.to_le_bytes()); // PROCESSOR_ARCHITECTURE_AMD64
                info[2..4].copy_from_slice(&0u16.to_le_bytes());
                info[4..8].copy_from_slice(&4096u32.to_le_bytes()); // dwPageSize
                info[8..16].copy_from_slice(&0x0000_0000_0001_0000u64.to_le_bytes());
                info[16..24].copy_from_slice(&0x0000_7FFF_FFFE_FFFFu64.to_le_bytes());
                info[24..32].copy_from_slice(&1u64.to_le_bytes()); // one virtual processor
                info[32..36].copy_from_slice(&1u32.to_le_bytes());
                info[36..40].copy_from_slice(&8664u32.to_le_bytes()); // PROCESSOR_INTEL_386-compatible AMD64 id
                info[40..44].copy_from_slice(&65536u32.to_le_bytes()); // allocation granularity
                info[44..46].copy_from_slice(&6u16.to_le_bytes());
                info[46..48].copy_from_slice(&0u16.to_le_bytes());
                memory.write(destination, &info)?;
                None
            }
            Win32MemoryService::GetLastError => Some(u64::from(thread.last_error)),
            Win32MemoryService::SetLastError => {
                thread.last_error = destination as u32;
                None
            }
            Win32MemoryService::GetCurrentProcessId => Some(u64::from(thread.process_id)),
            Win32MemoryService::GetCurrentThreadId => Some(u64::from(thread.thread_id)),
            Win32MemoryService::GetCurrentProcess => Some(u64::MAX),
            Win32MemoryService::GetCurrentThread => Some(u64::MAX - 1),
            Win32MemoryService::GetProcessHeap => {
                let vm = virtual_memory.as_deref_mut().ok_or(ServiceError::VirtualMemoryManagerRequired)?;
                let heaps = heaps.as_deref_mut().ok_or(ServiceError::HeapManagerRequired)?;
                Some(heaps.process_heap(memory, vm)?)
            }
            Win32MemoryService::HeapCreate => {
                if destination as u32 & !HEAP_NO_SERIALIZE != 0 {
                    return Err(ServiceError::GuestHeap(GuestHeapError::InvalidFlags));
                }
                let vm = virtual_memory.as_deref_mut().ok_or(ServiceError::VirtualMemoryManagerRequired)?;
                let heaps = heaps.as_deref_mut().ok_or(ServiceError::HeapManagerRequired)?;
                Some(heaps.create(memory, vm, checked_virtual_size(second)?, checked_virtual_size(third)?)?)
            }
            Win32MemoryService::HeapDestroy => {
                let vm = virtual_memory.as_deref_mut().ok_or(ServiceError::VirtualMemoryManagerRequired)?;
                let heaps = heaps.as_deref_mut().ok_or(ServiceError::HeapManagerRequired)?;
                heaps.destroy(memory, vm, destination)?;
                Some(1)
            }
            Win32MemoryService::HeapAlloc => {
                let vm = virtual_memory.as_deref_mut().ok_or(ServiceError::VirtualMemoryManagerRequired)?;
                let heaps = heaps.as_deref_mut().ok_or(ServiceError::HeapManagerRequired)?;
                Some(heaps.allocate(memory, vm, destination, checked_virtual_size(third)?, second as u32)?)
            }
            Win32MemoryService::HeapFree => {
                let heaps = heaps.as_deref_mut().ok_or(ServiceError::HeapManagerRequired)?;
                match heaps.free(destination, third, second as u32) {
                    Ok(value) => Some(u64::from(value)),
                    Err(GuestHeapError::InvalidPointer) => Some(0),
                    Err(error) => return Err(ServiceError::GuestHeap(error)),
                }
            }
            Win32MemoryService::HeapReAlloc => {
                let vm = virtual_memory.as_deref_mut().ok_or(ServiceError::VirtualMemoryManagerRequired)?;
                let heaps = heaps.as_deref_mut().ok_or(ServiceError::HeapManagerRequired)?;
                match heaps.reallocate(memory, vm, destination, third, checked_virtual_size(thread.gpr[9])?, second as u32) {
                    Ok(pointer) => Some(pointer),
                    Err(GuestHeapError::InvalidPointer | GuestHeapError::OutOfMemory) => Some(0),
                    Err(error) => return Err(ServiceError::GuestHeap(error)),
                }
            }
            Win32MemoryService::HeapSize => {
                let heaps = heaps.as_deref_mut().ok_or(ServiceError::HeapManagerRequired)?;
                match heaps.size(destination, third, second as u32) {
                    Ok(size) => Some(size as u64),
                    Err(GuestHeapError::InvalidPointer | GuestHeapError::InvalidHeap) => Some(u64::MAX),
                    Err(error) => return Err(ServiceError::GuestHeap(error)),
                }
            }
            Win32MemoryService::CrtMalloc => {
                let vm = virtual_memory.as_deref_mut().ok_or(ServiceError::VirtualMemoryManagerRequired)?;
                let heaps = heaps.as_deref_mut().ok_or(ServiceError::HeapManagerRequired)?;
                let heap = heaps.process_heap(memory, vm)?;
                match heaps.allocate(memory, vm, heap, checked_virtual_size(destination)?, 0) {
                    Ok(pointer) => Some(pointer),
                    Err(GuestHeapError::OutOfMemory) => Some(0),
                    Err(error) => return Err(ServiceError::GuestHeap(error)),
                }
            }
            Win32MemoryService::CrtCalloc => {
                let vm = virtual_memory.as_deref_mut().ok_or(ServiceError::VirtualMemoryManagerRequired)?;
                let heaps = heaps.as_deref_mut().ok_or(ServiceError::HeapManagerRequired)?;
                let count = checked_virtual_size(destination)?;
                let element_size = checked_virtual_size(second)?;
                let size = count.checked_mul(element_size).ok_or(ServiceError::LengthLimitExceeded)?;
                if size > MAX_VIRTUAL_ALLOCATION_BYTES {
                    return Err(ServiceError::LengthLimitExceeded);
                }
                let heap = heaps.process_heap(memory, vm)?;
                match heaps.allocate(memory, vm, heap, size, crate::guest_heap::HEAP_ZERO_MEMORY) {
                    Ok(pointer) => Some(pointer),
                    Err(GuestHeapError::OutOfMemory) => Some(0),
                    Err(error) => return Err(ServiceError::GuestHeap(error)),
                }
            }
            Win32MemoryService::CrtRealloc => {
                let vm = virtual_memory.as_deref_mut().ok_or(ServiceError::VirtualMemoryManagerRequired)?;
                let heaps = heaps.as_deref_mut().ok_or(ServiceError::HeapManagerRequired)?;
                let new_size = checked_virtual_size(second)?;
                let heap = heaps.process_heap(memory, vm)?;
                if destination == 0 {
                    match heaps.allocate(memory, vm, heap, new_size, 0) {
                        Ok(pointer) => Some(pointer),
                        Err(GuestHeapError::OutOfMemory) => Some(0),
                        Err(error) => return Err(ServiceError::GuestHeap(error)),
                    }
                } else if new_size == 0 {
                    heaps.free(heap, destination, 0)?;
                    Some(0)
                } else {
                    match heaps.reallocate(memory, vm, heap, destination, new_size, 0) {
                        Ok(pointer) => Some(pointer),
                        Err(GuestHeapError::InvalidPointer | GuestHeapError::OutOfMemory) => Some(0),
                        Err(error) => return Err(ServiceError::GuestHeap(error)),
                    }
                }
            }
            Win32MemoryService::CrtFree => {
                if destination != 0 {
                    let vm = virtual_memory.as_deref_mut().ok_or(ServiceError::VirtualMemoryManagerRequired)?;
                    let heaps = heaps.as_deref_mut().ok_or(ServiceError::HeapManagerRequired)?;
                    let heap = heaps.process_heap(memory, vm)?;
                    heaps.free(heap, destination, 0)?;
                }
                None
            }
            Win32MemoryService::CrtSin | Win32MemoryService::CrtCos
            | Win32MemoryService::CrtSqrt | Win32MemoryService::CrtFabs
            | Win32MemoryService::CrtLog | Win32MemoryService::CrtExp
            | Win32MemoryService::CrtAcos | Win32MemoryService::CrtAsin
            | Win32MemoryService::CrtTan | Win32MemoryService::CrtAtan
            | Win32MemoryService::CrtCeil | Win32MemoryService::CrtFloor
            | Win32MemoryService::CrtTrunc | Win32MemoryService::CrtRound
            | Win32MemoryService::CrtLog2 | Win32MemoryService::CrtLog10 => {
                let value = f64::from_bits(u64::from_le_bytes(thread.ymm[0][..8].try_into().unwrap()));
                let result = match service {
                    Win32MemoryService::CrtSin => value.sin(),
                    Win32MemoryService::CrtCos => value.cos(),
                    Win32MemoryService::CrtSqrt => value.sqrt(),
                    Win32MemoryService::CrtFabs => value.abs(),
                    Win32MemoryService::CrtLog => value.ln(),
                    Win32MemoryService::CrtExp => value.exp(),
                    Win32MemoryService::CrtAcos => value.acos(),
                    Win32MemoryService::CrtAsin => value.asin(),
                    Win32MemoryService::CrtTan => value.tan(),
                    Win32MemoryService::CrtAtan => value.atan(),
                    Win32MemoryService::CrtCeil => value.ceil(),
                    Win32MemoryService::CrtFloor => value.floor(),
                    Win32MemoryService::CrtTrunc => value.trunc(),
                    Win32MemoryService::CrtRound => value.round(),
                    Win32MemoryService::CrtLog2 => value.log2(),
                    Win32MemoryService::CrtLog10 => value.log10(),
                    _ => unreachable!(),
                };
                thread.ymm[0][..8].copy_from_slice(&result.to_bits().to_le_bytes());
                None
            }
            Win32MemoryService::CrtSinf | Win32MemoryService::CrtCosf
            | Win32MemoryService::CrtSqrtf | Win32MemoryService::CrtFabsf
            | Win32MemoryService::CrtLogf | Win32MemoryService::CrtExpf
            | Win32MemoryService::CrtAcosf | Win32MemoryService::CrtAsinf
            | Win32MemoryService::CrtTanf | Win32MemoryService::CrtAtanf
            | Win32MemoryService::CrtCeilf | Win32MemoryService::CrtFloorf
            | Win32MemoryService::CrtTruncf | Win32MemoryService::CrtRoundf
            | Win32MemoryService::CrtLog2f | Win32MemoryService::CrtLog10f
            | Win32MemoryService::CrtSinhf | Win32MemoryService::CrtTanhf => {
                let value = f32::from_bits(u32::from_le_bytes(thread.ymm[0][..4].try_into().unwrap()));
                let result = match service {
                    Win32MemoryService::CrtSinf => value.sin(),
                    Win32MemoryService::CrtCosf => value.cos(),
                    Win32MemoryService::CrtSqrtf => value.sqrt(),
                    Win32MemoryService::CrtFabsf => value.abs(),
                    Win32MemoryService::CrtLogf => value.ln(),
                    Win32MemoryService::CrtExpf => value.exp(),
                    Win32MemoryService::CrtAcosf => value.acos(),
                    Win32MemoryService::CrtAsinf => value.asin(),
                    Win32MemoryService::CrtTanf => value.tan(),
                    Win32MemoryService::CrtAtanf => value.atan(),
                    Win32MemoryService::CrtCeilf => value.ceil(),
                    Win32MemoryService::CrtFloorf => value.floor(),
                    Win32MemoryService::CrtTruncf => value.trunc(),
                    Win32MemoryService::CrtRoundf => value.round(),
                    Win32MemoryService::CrtLog2f => value.log2(),
                    Win32MemoryService::CrtLog10f => value.log10(),
                    Win32MemoryService::CrtSinhf => value.sinh(),
                    Win32MemoryService::CrtTanhf => value.tanh(),
                    _ => unreachable!(),
                };
                thread.ymm[0][..4].copy_from_slice(&result.to_bits().to_le_bytes());
                None
            }
            Win32MemoryService::CrtPow | Win32MemoryService::CrtPowf => {
                if service == Win32MemoryService::CrtPow {
                    let base = f64::from_bits(u64::from_le_bytes(thread.ymm[0][..8].try_into().unwrap()));
                    let exponent = f64::from_bits(u64::from_le_bytes(thread.ymm[1][..8].try_into().unwrap()));
                    thread.ymm[0][..8].copy_from_slice(&base.powf(exponent).to_bits().to_le_bytes());
                } else {
                    let base = f32::from_bits(u32::from_le_bytes(thread.ymm[0][..4].try_into().unwrap()));
                    let exponent = f32::from_bits(u32::from_le_bytes(thread.ymm[1][..4].try_into().unwrap()));
                    thread.ymm[0][..4].copy_from_slice(&base.powf(exponent).to_bits().to_le_bytes());
                }
                None
            }
            Win32MemoryService::CrtFinite => {
                let value = f64::from_bits(u64::from_le_bytes(thread.ymm[0][..8].try_into().unwrap()));
                Some(if value.is_finite() { 1 } else { 0 })
            }
            Win32MemoryService::CrtLogb => {
                let value = f64::from_bits(u64::from_le_bytes(thread.ymm[0][..8].try_into().unwrap()));
                let result = logb_f64(value);
                thread.ymm[0][..8].copy_from_slice(&result.to_bits().to_le_bytes());
                None
            }
            Win32MemoryService::CrtLogbf => {
                let value = f32::from_bits(u32::from_le_bytes(thread.ymm[0][..4].try_into().unwrap()));
                let result = logb_f32(value);
                thread.ymm[0][..4].copy_from_slice(&result.to_bits().to_le_bytes());
                None
            }
            Win32MemoryService::CrtAtan2 | Win32MemoryService::CrtHypot
            | Win32MemoryService::CrtFmod | Win32MemoryService::CrtLdexp => {
                let left = f64::from_bits(u64::from_le_bytes(thread.ymm[0][..8].try_into().unwrap()));
                let right = f64::from_bits(u64::from_le_bytes(thread.ymm[1][..8].try_into().unwrap()));
                let result = match service {
                    Win32MemoryService::CrtAtan2 => left.atan2(right),
                    Win32MemoryService::CrtHypot => left.hypot(right),
                    Win32MemoryService::CrtFmod => left % right,
                    Win32MemoryService::CrtLdexp => left * 2.0f64.powi(thread.gpr[2] as i32),
                    _ => unreachable!(),
                };
                thread.ymm[0][..8].copy_from_slice(&result.to_bits().to_le_bytes());
                None
            }
            Win32MemoryService::CrtAtan2f | Win32MemoryService::CrtFmodf
            | Win32MemoryService::CrtCopysignf => {
                let left = f32::from_bits(u32::from_le_bytes(thread.ymm[0][..4].try_into().unwrap()));
                let right = f32::from_bits(u32::from_le_bytes(thread.ymm[1][..4].try_into().unwrap()));
                let result = match service {
                    Win32MemoryService::CrtAtan2f => left.atan2(right),
                    Win32MemoryService::CrtFmodf => left % right,
                    Win32MemoryService::CrtCopysignf => left.copysign(right),
                    _ => unreachable!(),
                };
                thread.ymm[0][..4].copy_from_slice(&result.to_bits().to_le_bytes());
                None
            }
            Win32MemoryService::CrtLroundf => {
                let value = f32::from_bits(u32::from_le_bytes(thread.ymm[0][..4].try_into().unwrap()));
                Some(value.round() as i64 as u64)
            }
            Win32MemoryService::CrtModff => {
                let value = f32::from_bits(u32::from_le_bytes(thread.ymm[0][..4].try_into().unwrap()));
                let integral = value.trunc();
                let fractional = if value.is_infinite() {
                    0.0f32.copysign(value)
                } else if value.is_nan() {
                    f32::NAN
                } else {
                    value - integral
                };
                memory.write(second, &integral.to_bits().to_le_bytes())?;
                thread.ymm[0][..4].copy_from_slice(&fractional.to_bits().to_le_bytes());
                None
            }
            Win32MemoryService::CrtStrdup | Win32MemoryService::CrtWcsdup => {
                let vm = virtual_memory.as_deref_mut().ok_or(ServiceError::VirtualMemoryManagerRequired)?;
                let heaps = heaps.as_deref_mut().ok_or(ServiceError::HeapManagerRequired)?;
                let heap = heaps.process_heap(memory, vm)?;
                if service == Win32MemoryService::CrtStrdup {
                    let source = read_guest_c_string(memory, destination)?;
                    let size = source.len().checked_add(1).ok_or(ServiceError::LengthLimitExceeded)?;
                    match heaps.allocate(memory, vm, heap, size, 0) {
                        Ok(pointer) => {
                            let mut bytes = source;
                            bytes.push(0);
                            if let Err(error) = memory.write(pointer, &bytes) {
                                let _ = heaps.free(heap, pointer, 0);
                                return Err(ServiceError::GuestMemory(error));
                            }
                            Some(pointer)
                        }
                        Err(GuestHeapError::OutOfMemory) => Some(0),
                        Err(error) => return Err(ServiceError::GuestHeap(error)),
                    }
                } else {
                    let source = read_guest_wide_string(memory, destination)?;
                    let size = source.len().checked_add(1).and_then(|n| n.checked_mul(2))
                        .ok_or(ServiceError::LengthLimitExceeded)?;
                    match heaps.allocate(memory, vm, heap, size, 0) {
                        Ok(pointer) => {
                            let mut bytes = Vec::with_capacity(size);
                            for unit in source { bytes.extend_from_slice(&unit.to_le_bytes()); }
                            bytes.extend_from_slice(&[0, 0]);
                            if let Err(error) = memory.write(pointer, &bytes) {
                                let _ = heaps.free(heap, pointer, 0);
                                return Err(ServiceError::GuestMemory(error));
                            }
                            Some(pointer)
                        }
                        Err(GuestHeapError::OutOfMemory) => Some(0),
                        Err(error) => return Err(ServiceError::GuestHeap(error)),
                    }
                }
            }
            Win32MemoryService::CrtStrcpyS | Win32MemoryService::CrtStrcatS => {
                let capacity = checked_length(second)?;
                let result = if destination == 0 || capacity == 0 {
                    22 // EINVAL
                } else {
                    let prefix = if service == Win32MemoryService::CrtStrcatS {
                        read_guest_c_string_prefix(memory, destination, capacity)?
                    } else { Vec::new() };
                    if service == Win32MemoryService::CrtStrcatS && prefix.len() >= capacity {
                        memory.write(destination, &[0])?;
                        34 // ERANGE: destination had no terminator within capacity
                    } else {
                        let source = read_guest_c_string(memory, third)?;
                        let required = prefix.len().checked_add(source.len()).and_then(|n| n.checked_add(1))
                            .ok_or(ServiceError::LengthLimitExceeded)?;
                        if required > capacity {
                            memory.write(destination, &[0])?;
                            34 // ERANGE
                        } else {
                            let mut output = prefix;
                            output.extend_from_slice(&source);
                            output.push(0);
                            memory.write(destination, &output)?;
                            0
                        }
                    }
                };
                Some(result)
            }
            Win32MemoryService::CrtWcscatS => {
                let capacity = checked_length(second)?;
                if capacity > MAX_MEMORY_SERVICE_BYTES / 2 { return Err(ServiceError::LengthLimitExceeded); }
                let source = read_guest_wide_string(memory, third)?;
                if destination == 0 || capacity == 0 {
                    Some(22)
                } else {
                    let prefix = read_guest_wide_string_prefix(memory, destination, capacity)?;
                    if prefix.len() >= capacity {
                        memory.write(destination, &[0, 0])?;
                        Some(34)
                    } else if prefix.len().checked_add(source.len()).and_then(|n| n.checked_add(1)).filter(|n| *n <= capacity).is_none() {
                        memory.write(destination, &[0, 0])?;
                        Some(34)
                    } else {
                        let mut output = Vec::with_capacity((prefix.len()+source.len()+1)*2);
                        for unit in prefix.into_iter().chain(source) { output.extend_from_slice(&unit.to_le_bytes()); }
                        output.extend_from_slice(&[0, 0]);
                        memory.write(destination, &output)?;
                        Some(0)
                    }
                }
            }
            Win32MemoryService::CrtStrncpy | Win32MemoryService::CrtWcsncpy => {
                let count = checked_length(third)?;
                if service == Win32MemoryService::CrtStrncpy {
                    let source = read_guest_c_string_prefix(memory, second, count)?;
                    let mut output = source;
                    output.resize(count, 0);
                    if count != 0 { memory.write(destination, &output)?; }
                } else {
                    if count > MAX_MEMORY_SERVICE_BYTES / 2 { return Err(ServiceError::LengthLimitExceeded); }
                    let source = read_guest_wide_string_prefix(memory, second, count)?;
                    let mut output = Vec::with_capacity(count.saturating_mul(2));
                    for unit in source.into_iter().chain(std::iter::repeat(0)).take(count) {
                        output.extend_from_slice(&unit.to_le_bytes());
                    }
                    if count != 0 { memory.write(destination, &output)?; }
                }
                Some(destination)
            }
            Win32MemoryService::CrtStrncpyS => {
                let capacity = checked_length(second)?;
                let count = thread.gpr[9];
                let source = read_guest_c_string(memory, third)?;
                if destination == 0 || capacity == 0 {
                    Some(22)
                } else {
                    let max_copy = if count == u64::MAX { capacity.saturating_sub(1) } else { checked_length(count)? };
                    let copy_len = source.len().min(max_copy);
                    if source.len() > max_copy && count != u64::MAX {
                        memory.write(destination, &[0])?;
                        Some(34)
                    } else if copy_len >= capacity {
                        memory.write(destination, &[0])?;
                        Some(34)
                    } else {
                        let mut output = source[..copy_len].to_vec();
                        output.push(0);
                        memory.write(destination, &output)?;
                        Some(0)
                    }
                }
            }
            Win32MemoryService::CrtWcscpyS => {
                let capacity = checked_length(second)?;
                if capacity > MAX_MEMORY_SERVICE_BYTES / 2 {
                    return Err(ServiceError::LengthLimitExceeded);
                }
                let source = read_guest_wide_string(memory, third)?;
                if destination == 0 || capacity == 0 {
                    Some(22)
                } else if source.len().checked_add(1).filter(|n| *n <= capacity).is_none() {
                    memory.write(destination, &[0, 0])?;
                    Some(34)
                } else {
                    let mut output = Vec::with_capacity((source.len()+1)*2);
                    for unit in source { output.extend_from_slice(&unit.to_le_bytes()); }
                    output.extend_from_slice(&[0, 0]);
                    memory.write(destination, &output)?;
                    Some(0)
                }
            }
            Win32MemoryService::CrtIsspace | Win32MemoryService::CrtIsupper
            | Win32MemoryService::CrtIsxdigit | Win32MemoryService::CrtIscntrl
            | Win32MemoryService::CrtIsalnum | Win32MemoryService::CrtIsdigit
            | Win32MemoryService::CrtIsalpha | Win32MemoryService::CrtIsprint
            | Win32MemoryService::CrtToupper => {
                let value = destination as u8;
                let result = match service {
                    Win32MemoryService::CrtIsspace => u8::from(matches!(value, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')),
                    Win32MemoryService::CrtIsupper => u8::from(value.is_ascii_uppercase()),
                    Win32MemoryService::CrtIsxdigit => u8::from(value.is_ascii_hexdigit()),
                    Win32MemoryService::CrtIscntrl => u8::from(value.is_ascii_control()),
                    Win32MemoryService::CrtIsalnum => u8::from(value.is_ascii_alphanumeric()),
                    Win32MemoryService::CrtIsdigit => u8::from(value.is_ascii_digit()),
                    Win32MemoryService::CrtIsalpha => u8::from(value.is_ascii_alphabetic()),
                    Win32MemoryService::CrtIsprint => u8::from((0x20..=0x7e).contains(&value)),
                    Win32MemoryService::CrtToupper => if value.is_ascii_lowercase() { value - 32 } else { value },
                    _ => unreachable!(),
                };
                Some(u64::from(result))
            }
            Win32MemoryService::CrtIswupper | Win32MemoryService::CrtIswlower
            | Win32MemoryService::CrtIswalnum | Win32MemoryService::CrtIswalpha
            | Win32MemoryService::CrtIswspace | Win32MemoryService::CrtIswxdigit
            | Win32MemoryService::CrtIswdigit => {
                let value = u32::try_from(destination).ok().and_then(char::from_u32);
                let result = value.map(|ch| match service {
                    Win32MemoryService::CrtIswupper => ch.is_uppercase(),
                    Win32MemoryService::CrtIswlower => ch.is_lowercase(),
                    Win32MemoryService::CrtIswalnum => ch.is_alphanumeric(),
                    Win32MemoryService::CrtIswalpha => ch.is_alphabetic(),
                    Win32MemoryService::CrtIswspace => ch.is_whitespace(),
                    Win32MemoryService::CrtIswxdigit => ch.is_ascii_hexdigit(),
                    Win32MemoryService::CrtIswdigit => ch.is_ascii_digit(),
                    _ => false,
                }).unwrap_or(false);
                Some(u64::from(result))
            }
            Win32MemoryService::CrtStrstr | Win32MemoryService::CrtStrchr | Win32MemoryService::CrtStrrchr => {
                let source = read_guest_c_string(memory, destination)?;
                let found = match service {
                    Win32MemoryService::CrtStrstr => {
                        let needle = read_guest_c_string(memory, second)?;
                        if needle.is_empty() { Some(0) } else {
                            source.windows(needle.len()).position(|window| window == needle.as_slice())
                        }
                    }
                    Win32MemoryService::CrtStrchr => source.iter().position(|byte| *byte == second as u8)
                        .or_else(|| ((second as u8) == 0).then_some(source.len())),
                    Win32MemoryService::CrtStrrchr => source.iter().rposition(|byte| *byte == second as u8)
                        .or_else(|| ((second as u8) == 0).then_some(source.len())),
                    _ => unreachable!(),
                };
                Some(found.and_then(|offset| destination.checked_add(offset as u64)).unwrap_or(0))
            }
            Win32MemoryService::CrtWcsstr | Win32MemoryService::CrtWcschr | Win32MemoryService::CrtWcsrchr => {
                let source = read_guest_wide_string(memory, destination)?;
                let found = match service {
                    Win32MemoryService::CrtWcsstr => {
                        let needle = read_guest_wide_string(memory, second)?;
                        if needle.is_empty() { Some(0) } else {
                            source.windows(needle.len()).position(|window| window == needle.as_slice())
                        }
                    }
                    Win32MemoryService::CrtWcschr => source.iter().position(|unit| *unit == second as u16)
                        .or_else(|| ((second as u16) == 0).then_some(source.len())),
                    Win32MemoryService::CrtWcsrchr => source.iter().rposition(|unit| *unit == second as u16)
                        .or_else(|| ((second as u16) == 0).then_some(source.len())),
                    _ => unreachable!(),
                };
                Some(found.and_then(|offset| destination.checked_add((offset as u64).saturating_mul(2))).unwrap_or(0))
            }
            Win32MemoryService::CrtStrncat => {
                let count = checked_length(third)?;
                let mut output = read_guest_c_string(memory, destination)?;
                let source = read_guest_c_string_prefix(memory, second, count)?;
                let required = output.len().checked_add(source.len()).and_then(|n| n.checked_add(1))
                    .ok_or(ServiceError::LengthLimitExceeded)?;
                if required > MAX_MEMORY_SERVICE_BYTES { return Err(ServiceError::LengthLimitExceeded); }
                output.extend_from_slice(&source);
                output.push(0);
                memory.write(destination, &output)?;
                Some(destination)
            }
            Win32MemoryService::CrtStrcspn | Win32MemoryService::CrtStrspn | Win32MemoryService::CrtStrpbrk => {
                let source = read_guest_c_string(memory, destination)?;
                let set = read_guest_c_string(memory, second)?;
                let found = source.iter().position(|byte| set.contains(byte));
                match service {
                    Win32MemoryService::CrtStrcspn => Some(found.unwrap_or(source.len()) as u64),
                    Win32MemoryService::CrtStrspn => Some(source.iter().take_while(|byte| set.contains(byte)).count() as u64),
                    Win32MemoryService::CrtStrpbrk => Some(found.and_then(|index| destination.checked_add(index as u64)).unwrap_or(0)),
                    _ => unreachable!(),
                }
            }
            Win32MemoryService::CrtWcsnicmp => {
                let limit = checked_length(third)?;
                if limit > MAX_MEMORY_SERVICE_BYTES / 2 { return Err(ServiceError::LengthLimitExceeded); }
                let left = read_guest_wide_string_prefix(memory, destination, limit)?;
                let right = read_guest_wide_string_prefix(memory, second, limit)?;
                Some(compare_ascii_case_insensitive(&left, &right, limit) as i64 as u64)
            }
            Win32MemoryService::CrtStricmp | Win32MemoryService::CrtWcsicmp | Win32MemoryService::CrtStrnicmp => {
                let limit = if service == Win32MemoryService::CrtStrnicmp {
                    checked_length(third)?
                } else { MAX_MEMORY_SERVICE_BYTES };
                let result = if service == Win32MemoryService::CrtWcsicmp {
                    let left = read_guest_wide_string(memory, destination)?;
                    let right = read_guest_wide_string(memory, second)?;
                    compare_ascii_case_insensitive(&left, &right, limit)
                } else {
                    let left = read_guest_c_string_prefix(memory, destination, limit)?;
                    let right = read_guest_c_string_prefix(memory, second, limit)?;
                    compare_ascii_case_insensitive(&left, &right, limit)
                };
                Some(result as i64 as u64)
            }
            Win32MemoryService::GetModuleHandleA | Win32MemoryService::GetModuleHandleW => {
                let registry = dll_registry.ok_or(ServiceError::DllRegistryRequired)?;
                let result = if service == Win32MemoryService::GetModuleHandleA { registry.get_module_handle_a_from_guest(destination, memory) } else { registry.get_module_handle_w_from_guest(destination, memory) };
                match result {
                    Ok(handle) => Some(handle),
                    Err(GuestDllError::UnknownModule(_)) => { thread.last_error = 126; Some(0) }
                    Err(GuestDllError::GuestMemory(_) | GuestDllError::InvalidGuestModuleString | GuestDllError::InvalidModuleName) => { thread.last_error = 87; Some(0) }
                    Err(_) => { thread.last_error = 126; Some(0) }
                }
            }
            Win32MemoryService::GetProcAddress => {
                let registry = dll_registry.ok_or(ServiceError::DllRegistryRequired)?;
                match registry.get_proc_address_from_guest(destination, second, memory) {
                    Ok(address) => Some(address),
                    Err(GuestDllError::MissingExport { .. }) => { thread.last_error = 127; Some(0) }
                    Err(GuestDllError::GuestMemory(_) | GuestDllError::InvalidGuestSymbolString) => { thread.last_error = 87; Some(0) }
                    Err(_) => { thread.last_error = 127; Some(0) }
                }
            }
        };

        thread.stack = next_stack;
        thread.gpr[4] = next_stack.rsp;
        thread.rip = return_address;
        if let Some(value) = return_value {
            thread.gpr[0] = value;
        }
        Ok(())
    }
}


// Windows SDK x64 CONTEXT layout (winnt.h): sizeof(CONTEXT)=0x4d0.
// Register offsets are fixed by the SDK structure, not Rust host layout.
const X64_CONTEXT_SIZE: usize = 0x4d0;
const X64_CONTEXT_RSP: usize = 0x98;
const X64_CONTEXT_RIP: usize = 0xf8;
const X64_CONTEXT_EFLAGS: usize = 0x44;
const X64_CONTEXT_MXCSR: usize = 0x34;
const X64_CONTEXT_XMM0: usize = 0x1a0;

fn context_u64(bytes: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(bytes[offset..offset + 8].try_into().expect("validated CONTEXT range"))
}
fn put_context_u64(bytes: &mut [u8], offset: usize, value: u64) {
    bytes[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}

fn dispatch_rtl_virtual_unwind(
    caller: &GuestThreadContext,
    memory: &mut GuestMemory,
    registry: &GuestUnwindRegistry,
) -> Result<u64, ServiceError> {
    let handler_type = caller.gpr[1] as u32; // RCX
    if !matches!(handler_type, 0 | 1 | 2 | 4) { return Err(ServiceError::InvalidUnwindHandlerType); }
    let image_base = caller.gpr[2]; // RDX
    let control_pc = caller.gpr[8]; // R8
    let function_entry = caller.gpr[9]; // R9
    // On x64 HandlerData is not an argument. ContextRecord and EstablisherFrame
    // are the fifth and sixth arguments after the 32-byte home area.
    let context_pointer_slot = caller.stack.rsp.checked_add(0x28)
        .ok_or(ServiceError::LengthLimitExceeded)?;
    let establisher_pointer_slot = caller.stack.rsp.checked_add(0x30)
        .ok_or(ServiceError::LengthLimitExceeded)?;
    let context_pointers_slot = caller.stack.rsp.checked_add(0x38)
        .ok_or(ServiceError::LengthLimitExceeded)?;
    let context_pointer = memory.read_u64(context_pointer_slot)?;
    let establisher_pointer = memory.read_u64(establisher_pointer_slot)?;
    let context_pointers = memory.read_u64(context_pointers_slot)?;
    if context_pointers != 0 {
        return Err(ServiceError::UnsupportedContextPointers);
    }
    if context_pointer == 0 || establisher_pointer == 0 {
        return Err(ServiceError::LengthLimitExceeded);
    }

    memory.check_write(context_pointer, X64_CONTEXT_SIZE)?;
    memory.check_write(establisher_pointer, 8)?;
    let mut bytes = memory.read(context_pointer, X64_CONTEXT_SIZE)?;
    let mut guest = caller.clone();
    for index in 0..16 {
        guest.gpr[index] = context_u64(&bytes, 0x78 + index * 8);
    }
    guest.rip = context_u64(&bytes, X64_CONTEXT_RIP);
    guest.rflags = u64::from(u32::from_le_bytes(
        bytes[X64_CONTEXT_EFLAGS..X64_CONTEXT_EFLAGS + 4].try_into().unwrap()
    ));
    guest.mxcsr = u32::from_le_bytes(
        bytes[X64_CONTEXT_MXCSR..X64_CONTEXT_MXCSR + 4].try_into().unwrap()
    );
    for index in 0..16 {
        let offset = X64_CONTEXT_XMM0 + index * 16;
        guest.ymm[index][..16].copy_from_slice(&bytes[offset..offset + 16]);
    }
    // ControlPc is authoritative for the unwind operation; ContextRecord.Rip
    // is retained as input data only and overwritten with the caller RIP.
    guest.rip = control_pc;
    guest.stack.set_rsp(guest.gpr[4])?;

    let expected = registry.rtl_lookup_function_entry_address(control_pc)
        .ok_or(GuestUnwindError::NoFunctionForIp(control_pc))?;
    if expected.0 != function_entry || expected.1 != image_base {
        return Err(ServiceError::UnwindFunctionEntryMismatch);
    }
    let result = registry.rtl_virtual_unwind(&mut guest, memory)?;

    for index in 0..16 {
        put_context_u64(&mut bytes, 0x78 + index * 8, guest.gpr[index]);
    }
    put_context_u64(&mut bytes, X64_CONTEXT_RIP, guest.rip);
    bytes[X64_CONTEXT_EFLAGS..X64_CONTEXT_EFLAGS + 4]
        .copy_from_slice(&(guest.rflags as u32).to_le_bytes());
    bytes[X64_CONTEXT_MXCSR..X64_CONTEXT_MXCSR + 4]
        .copy_from_slice(&guest.mxcsr.to_le_bytes());
    for index in 0..16 {
        let offset = X64_CONTEXT_XMM0 + index * 16;
        bytes[offset..offset + 16].copy_from_slice(&guest.ymm[index][..16]);
    }
    memory.write(context_pointer, &bytes)?;
    if let Some(establisher) = result.establisher_frame {
        memory.write_u64(establisher_pointer, establisher)?;
    }

    let handler = result.language_handler.filter(|handler| match handler_type {
        0 => false,
        1 => matches!(handler.kind, GuestLanguageHandlerKind::Exception | GuestLanguageHandlerKind::ExceptionAndUnwind),
        2 => matches!(handler.kind, GuestLanguageHandlerKind::Unwind | GuestLanguageHandlerKind::ExceptionAndUnwind),
        _ => false,
    });
    Ok(handler.map(|handler| handler.handler_address).unwrap_or(0))
}

fn read_guest_c_string(memory: &GuestMemory, address: u64) -> Result<Vec<u8>, ServiceError> {
    read_guest_c_string_bounded(memory, address, MAX_MEMORY_SERVICE_BYTES)
}

fn read_guest_c_string_bounded(memory: &GuestMemory, address: u64, limit: usize) -> Result<Vec<u8>, ServiceError> {
    if limit > MAX_MEMORY_SERVICE_BYTES { return Err(ServiceError::LengthLimitExceeded); }
    let mut bytes = Vec::new();
    for offset in 0..limit {
        let current = address.checked_add(offset as u64).ok_or(ServiceError::LengthLimitExceeded)?;
        let byte = memory.read(current, 1)?[0];
        if byte == 0 { return Ok(bytes); }
        bytes.push(byte);
    }
    Err(ServiceError::LengthLimitExceeded)
}

fn read_guest_c_string_prefix(memory: &GuestMemory, address: u64, limit: usize) -> Result<Vec<u8>, ServiceError> {
    if limit > MAX_MEMORY_SERVICE_BYTES { return Err(ServiceError::LengthLimitExceeded); }
    let mut bytes = Vec::new();
    for offset in 0..limit {
        let current = address.checked_add(offset as u64).ok_or(ServiceError::LengthLimitExceeded)?;
        let byte = memory.read(current, 1)?[0];
        if byte == 0 { break; }
        bytes.push(byte);
    }
    Ok(bytes)
}

fn read_guest_wide_string(memory: &GuestMemory, address: u64) -> Result<Vec<u16>, ServiceError> {
    read_guest_wide_string_prefix(memory, address, MAX_MEMORY_SERVICE_BYTES / 2)
        .and_then(|units| {
            if units.len() >= MAX_MEMORY_SERVICE_BYTES / 2 { Err(ServiceError::LengthLimitExceeded) } else { Ok(units) }
        })
}

fn read_guest_wide_string_prefix(memory: &GuestMemory, address: u64, limit: usize) -> Result<Vec<u16>, ServiceError> {
    if limit > MAX_MEMORY_SERVICE_BYTES / 2 { return Err(ServiceError::LengthLimitExceeded); }
    let mut units = Vec::new();
    for index in 0..limit {
        let current = address.checked_add((index as u64).checked_mul(2).ok_or(ServiceError::LengthLimitExceeded)?)
            .ok_or(ServiceError::LengthLimitExceeded)?;
        let bytes = memory.read(current, 2)?;
        let unit = u16::from_le_bytes([bytes[0], bytes[1]]);
        if unit == 0 { return Ok(units); }
        units.push(unit);
    }
    // A bounded wide-string read may legitimately end at its caller-supplied
    // limit without encountering NUL (wcsnlen/wcsncmp semantics).
    Ok(units)
}

fn logb_f64(value: f64) -> f64 {
    let bits = value.to_bits();
    let exponent = ((bits >> 52) & 0x7ff) as i32;
    let fraction = bits & ((1u64 << 52) - 1);
    if exponent == 0x7ff {
        if fraction == 0 { f64::INFINITY } else { f64::NAN }
    } else if exponent != 0 {
        (exponent - 1023) as f64
    } else if fraction == 0 {
        f64::NEG_INFINITY
    } else {
        (63 - fraction.leading_zeros() as i32 - 1074) as f64
    }
}

fn logb_f32(value: f32) -> f32 {
    let bits = value.to_bits();
    let exponent = ((bits >> 23) & 0xff) as i32;
    let fraction = bits & ((1u32 << 23) - 1);
    if exponent == 0xff {
        if fraction == 0 { f32::INFINITY } else { f32::NAN }
    } else if exponent != 0 {
        (exponent - 127) as f32
    } else if fraction == 0 {
        f32::NEG_INFINITY
    } else {
        (31 - fraction.leading_zeros() as i32 - 149) as f32
    }
}

fn compare_ascii_case_insensitive<T: Copy + Into<u32>>(left: &[T], right: &[T], limit: usize) -> i32 {
    for index in 0..limit {
        let a = left.get(index).copied().map(Into::into).unwrap_or(0);
        let b = right.get(index).copied().map(Into::into).unwrap_or(0);
        let fold = |value: u32| if (b'A' as u32..=b'Z' as u32).contains(&value) { value + 32 } else { value };
        let (a, b) = (fold(a), fold(b));
        if a != b { return (a as i64 - b as i64) as i32; }
        if a == 0 { break; }
    }
    0
}

fn windows_page_access(protection: u32) -> Result<GuestMemoryAccess, ServiceError> {
    match protection {
        0x01 => Ok(GuestMemoryAccess { read: false, write: false, execute: false }), // PAGE_NOACCESS
        0x02 => Ok(GuestMemoryAccess::READ_ONLY), // PAGE_READONLY
        0x04 => Ok(GuestMemoryAccess::READ_WRITE), // PAGE_READWRITE
        0x10 => Ok(GuestMemoryAccess { read: false, write: false, execute: true }), // PAGE_EXECUTE
        0x20 => Ok(GuestMemoryAccess::READ_EXECUTE), // PAGE_EXECUTE_READ
        _ => Err(ServiceError::UnsupportedProtection),
    }
}

fn windows_page_protection(access: GuestMemoryAccess) -> Result<u32, ServiceError> {
    match (access.read, access.write, access.execute) {
        (false, false, false) => Ok(0x01),
        (true, false, false) => Ok(0x02),
        (true, true, false) => Ok(0x04),
        (false, false, true) => Ok(0x10),
        (true, false, true) => Ok(0x20),
        _ => Err(ServiceError::UnsupportedProtection),
    }
}

fn checked_virtual_size(value: u64) -> Result<usize, ServiceError> {
    let size = usize::try_from(value).map_err(|_| ServiceError::LengthLimitExceeded)?;
    if size > MAX_VIRTUAL_ALLOCATION_BYTES {
        return Err(ServiceError::LengthLimitExceeded);
    }
    Ok(size)
}

fn checked_length(value: u64) -> Result<usize, ServiceError> {
    let length = usize::try_from(value).map_err(|_| ServiceError::LengthLimitExceeded)?;
    if length > MAX_MEMORY_SERVICE_BYTES {
        return Err(ServiceError::LengthLimitExceeded);
    }
    Ok(length)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guest_memory::GuestMemoryAccess;
    use crate::guest_stack::GuestStack;
    use crate::guest_thread::ThreadState;

    const BRIDGE: u64 = 0xFFFF_0000_0000_0100;

    fn thread() -> GuestThreadContext {
        let mut gpr = [0; 16];
        gpr[4] = 0x7ff8;
        gpr[1] = 0x9000;
        GuestThreadContext {
            gpr,
            rip: 0x2000,
            rflags: 2, ymm: [[0; 32]; 16], mxcsr: 0x1F80, fs_base: 0, gs_base: 0, last_error: 0,
            process_id: 1,
            thread_id: 1,
            stack: GuestStack::new(0x7000, 0x1000, 0x7ff8).unwrap(),
            state: ThreadState::Running,
            exit_code: None,
        }
    }

    fn stack_memory() -> GuestMemory {
        let mut memory = GuestMemory::new();
        let mut stack = vec![0u8; 0x1000];
        stack[0xff8..0x1000].copy_from_slice(&0x1234u64.to_le_bytes());
        memory.map(0x7000, 0x1000, GuestMemoryAccess::READ_WRITE, &stack).unwrap();
        memory
    }

    #[test]
    fn universal_crt_allocators_use_checked_process_heap() {
        let mut services = Win32MemoryServices::new();
        services.register(BRIDGE, Win32MemoryService::CrtCalloc).unwrap();
        services.register(BRIDGE + 16, Win32MemoryService::CrtRealloc).unwrap();
        services.register(BRIDGE + 32, Win32MemoryService::CrtFree).unwrap();
        let mut memory = stack_memory();
        let mut cpu = thread();
        let mut vm = GuestVirtualMemory::default();
        let mut heaps = GuestHeapManager::new();

        // calloc(4, 8): 32 zero-initialized guest bytes.
        cpu.gpr[1] = 4;
        cpu.gpr[2] = 8;
        cpu.rip = BRIDGE;
        services.dispatch_call_with_runtime(BRIDGE, &mut cpu, &mut memory, &mut vm, &mut heaps).unwrap();
        let pointer = cpu.gpr[0];
        assert_ne!(pointer, 0);
        assert_eq!(memory.read(pointer, 32), Ok(vec![0; 32]));

        // Each intercepted call gets a fresh return slot on the guest stack.
        cpu.stack.set_rsp(0x7ff8).unwrap();
        cpu.gpr[4] = 0x7ff8;
        memory.write_u64(0x7ff8, 0x2345).unwrap();

        // realloc(pointer, 64) preserves the original block contents.
        memory.write(pointer, &[0x5a; 8]).unwrap();
        cpu.gpr[1] = pointer;
        cpu.gpr[2] = 64;
        cpu.rip = BRIDGE + 16;
        services.dispatch_call_with_runtime(BRIDGE + 16, &mut cpu, &mut memory, &mut vm, &mut heaps).unwrap();
        let grown = cpu.gpr[0];
        assert_ne!(grown, 0);
        assert_eq!(memory.read(grown, 8), Ok(vec![0x5a; 8]));

        // free(pointer) is void and accepts NULL.
        cpu.stack.set_rsp(0x7ff8).unwrap();
        cpu.gpr[4] = 0x7ff8;
        memory.write_u64(0x7ff8, 0x3456).unwrap();
        cpu.gpr[1] = grown;
        cpu.rip = BRIDGE + 32;
        services.dispatch_call_with_runtime(BRIDGE + 32, &mut cpu, &mut memory, &mut vm, &mut heaps).unwrap();
        assert_eq!(heaps.heap_count(), 1);
        cpu.stack.set_rsp(0x7ff8).unwrap();
        cpu.gpr[4] = 0x7ff8;
        memory.write_u64(0x7ff8, 0x4567).unwrap();
        cpu.gpr[1] = 0;
        cpu.rip = BRIDGE + 32;
        services.dispatch_call_with_runtime(BRIDGE + 32, &mut cpu, &mut memory, &mut vm, &mut heaps).unwrap();
    }

    #[test]
    fn ucrt_math_services_use_windows_x64_xmm_argument_and_return_registers() {
        let mut services = Win32MemoryServices::new();
        services.register(BRIDGE, Win32MemoryService::CrtSin).unwrap();
        services.register(BRIDGE + 16, Win32MemoryService::CrtPowf).unwrap();
        services.register(BRIDGE + 32, Win32MemoryService::CrtFinite).unwrap();
        services.register(BRIDGE + 48, Win32MemoryService::CrtAcosf).unwrap();
        let mut memory = stack_memory();
        let mut cpu = thread();

        cpu.ymm[0][..8].copy_from_slice(&0.5f64.to_bits().to_le_bytes());
        services.dispatch_call(BRIDGE, &mut cpu, &mut memory).unwrap();
        let sine = f64::from_bits(u64::from_le_bytes(cpu.ymm[0][..8].try_into().unwrap()));
        assert!((sine - 0.5f64.sin()).abs() < 1e-12);

        cpu.stack.set_rsp(0x7ff8).unwrap();
        cpu.gpr[4] = 0x7ff8;
        memory.write_u64(0x7ff8, 0x2345).unwrap();
        cpu.ymm[0][..4].copy_from_slice(&2.0f32.to_bits().to_le_bytes());
        cpu.ymm[1][..4].copy_from_slice(&3.0f32.to_bits().to_le_bytes());
        services.dispatch_call(BRIDGE + 16, &mut cpu, &mut memory).unwrap();
        let power = f32::from_bits(u32::from_le_bytes(cpu.ymm[0][..4].try_into().unwrap()));
        assert_eq!(power, 8.0);

        cpu.stack.set_rsp(0x7ff8).unwrap();
        cpu.gpr[4] = 0x7ff8;
        memory.write_u64(0x7ff8, 0x3456).unwrap();
        cpu.ymm[0][..8].copy_from_slice(&f64::INFINITY.to_bits().to_le_bytes());
        services.dispatch_call(BRIDGE + 32, &mut cpu, &mut memory).unwrap();
        assert_eq!(cpu.gpr[0], 0);

        cpu.stack.set_rsp(0x7ff8).unwrap();
        cpu.gpr[4] = 0x7ff8;
        memory.write_u64(0x7ff8, 0x4567).unwrap();
        cpu.ymm[0][..4].copy_from_slice(&0.5f32.to_bits().to_le_bytes());
        services.dispatch_call(BRIDGE + 48, &mut cpu, &mut memory).unwrap();
        let angle = f32::from_bits(u32::from_le_bytes(cpu.ymm[0][..4].try_into().unwrap()));
        assert!((angle - 0.5f32.acos()).abs() < 1e-6);
    }

    #[test]
    fn ucrt_logb_and_modff_obey_xmm_and_pointer_abi() {
        let mut services = Win32MemoryServices::new();
        services.register(BRIDGE, Win32MemoryService::CrtLogbf).unwrap();
        services.register(BRIDGE + 16, Win32MemoryService::CrtModff).unwrap();
        let mut memory = stack_memory();
        memory.map(0x9000, 4, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        let mut cpu = thread();

        cpu.ymm[0][..4].copy_from_slice(&8.0f32.to_bits().to_le_bytes());
        services.dispatch_call(BRIDGE, &mut cpu, &mut memory).unwrap();
        assert_eq!(f32::from_bits(u32::from_le_bytes(cpu.ymm[0][..4].try_into().unwrap())), 3.0);

        cpu.stack.set_rsp(0x7ff8).unwrap();
        cpu.gpr[4] = 0x7ff8;
        memory.write_u64(0x7ff8, 0x2345).unwrap();
        cpu.gpr[2] = 0x9000;
        cpu.ymm[0][..4].copy_from_slice(&3.25f32.to_bits().to_le_bytes());
        services.dispatch_call(BRIDGE + 16, &mut cpu, &mut memory).unwrap();
        assert_eq!(f32::from_bits(u32::from_le_bytes(cpu.ymm[0][..4].try_into().unwrap())), 0.25);
        assert_eq!(memory.read_u32(0x9000), Ok(3.0f32.to_bits()));
    }

    #[test]
    fn crt_strdup_allocates_independent_guest_string_on_process_heap() {
        let mut services = Win32MemoryServices::new();
        services.register(BRIDGE, Win32MemoryService::CrtStrdup).unwrap();
        let mut memory = stack_memory();
        memory.map(0x9000, 16, GuestMemoryAccess::READ_WRITE, b"SurrounDead\0").unwrap();
        let mut cpu = thread();
        let mut vm = GuestVirtualMemory::default();
        let mut heaps = GuestHeapManager::new();
        cpu.gpr[1] = 0x9000;
        services.dispatch_call_with_runtime(BRIDGE, &mut cpu, &mut memory, &mut vm, &mut heaps).unwrap();
        let copy = cpu.gpr[0];
        assert_ne!(copy, 0);
        assert_eq!(memory.read(copy, 12), Ok(b"SurrounDead\0".to_vec()));
        cpu.stack.set_rsp(0x7ff8).unwrap();
        cpu.gpr[4] = 0x7ff8;
        memory.write_u64(0x7ff8, 0x2345).unwrap();
        cpu.gpr[1] = copy;
        services.register(BRIDGE + 16, Win32MemoryService::CrtFree).unwrap();
        cpu.rip = BRIDGE + 16;
        services.dispatch_call_with_runtime(BRIDGE + 16, &mut cpu, &mut memory, &mut vm, &mut heaps).unwrap();
    }

    #[test]
    fn additional_ucrt_copy_services_write_bounded_guest_buffers() {
        let mut services = Win32MemoryServices::new();
        services.register(BRIDGE, Win32MemoryService::CrtStrncpy).unwrap();
        services.register(BRIDGE + 16, Win32MemoryService::CrtWcsncpy).unwrap();
        services.register(BRIDGE + 32, Win32MemoryService::CrtWcscatS).unwrap();
        let mut memory = stack_memory();
        memory.map(0x9000, 16, GuestMemoryAccess::READ_WRITE, &[0; 16]).unwrap();
        memory.map(0x9100, 16, GuestMemoryAccess::READ_WRITE, b"xy\0").unwrap();
        memory.map(0xA000, 16, GuestMemoryAccess::READ_WRITE, &[0; 16]).unwrap();
        memory.map(0xA100, 8, GuestMemoryAccess::READ_WRITE, &[b'a',0,b'b',0,0,0,0,0]).unwrap();
        memory.map(0xB000, 16, GuestMemoryAccess::READ_WRITE, &[b'H',0,b'i',0,0,0,0,0,0,0,0,0,0,0,0,0]).unwrap();
        memory.map(0xB100, 8, GuestMemoryAccess::READ_WRITE, &[b'!',0,0,0,0,0,0,0]).unwrap();

        let mut cpu = thread();
        cpu.gpr[1] = 0x9000; cpu.gpr[2] = 0x9100; cpu.gpr[8] = 5;
        services.dispatch_call(BRIDGE, &mut cpu, &mut memory).unwrap();
        assert_eq!(memory.read(0x9000, 5), Ok(b"xy\0\0\0".to_vec()));
        assert_eq!(cpu.gpr[0], 0x9000);

        cpu.stack.set_rsp(0x7ff8).unwrap(); cpu.gpr[4] = 0x7ff8;
        memory.write_u64(0x7ff8, 0x2345).unwrap();
        cpu.gpr[1] = 0xA000; cpu.gpr[2] = 0xA100; cpu.gpr[8] = 4;
        services.dispatch_call(BRIDGE + 16, &mut cpu, &mut memory).unwrap();
        assert_eq!(memory.read(0xA000, 8), Ok(vec![b'a',0,b'b',0,0,0,0,0]));

        cpu.stack.set_rsp(0x7ff8).unwrap(); cpu.gpr[4] = 0x7ff8;
        memory.write_u64(0x7ff8, 0x3456).unwrap();
        cpu.gpr[1] = 0xB000; cpu.gpr[2] = 8; cpu.gpr[8] = 0xB100;
        services.dispatch_call(BRIDGE + 32, &mut cpu, &mut memory).unwrap();
        assert_eq!(cpu.gpr[0], 0);
        assert_eq!(memory.read(0xB000, 8), Ok(vec![b'H',0,b'i',0,b'!',0,0,0]));
    }

    #[test]
    fn crt_ascii_character_classification_and_case_conversion_work() {
        let mut services = Win32MemoryServices::new();
        for (offset, service) in [
            (0, Win32MemoryService::CrtIsspace),
            (16, Win32MemoryService::CrtIsupper),
            (32, Win32MemoryService::CrtIsxdigit),
            (48, Win32MemoryService::CrtIscntrl),
            (64, Win32MemoryService::CrtIsalnum),
            (80, Win32MemoryService::CrtIsdigit),
            (96, Win32MemoryService::CrtIsalpha),
            (112, Win32MemoryService::CrtIsprint),
            (128, Win32MemoryService::CrtToupper),
            (144, Win32MemoryService::CrtIswalpha),
            (160, Win32MemoryService::CrtIswspace),
        ] { services.register(BRIDGE + offset, service).unwrap(); }
        let mut memory = stack_memory();
        let mut cpu = thread();
        for (offset, value, expected) in [
            (0, b' ' as u64, 1),
            (16, b'Q' as u64, 1),
            (32, b'F' as u64, 1),
            (48, 0x7f, 1),
            (64, b'7' as u64, 1),
            (80, b'8' as u64, 1),
            (96, b'z' as u64, 1),
            (112, b'~' as u64, 1),
            (128, b'q' as u64, b'Q' as u64),
            (144, b'Z' as u64, 1),
            (160, 0x20, 1),
        ] {
            cpu.stack.set_rsp(0x7ff8).unwrap(); cpu.gpr[4] = 0x7ff8;
            memory.write_u64(0x7ff8, 0x2345 + offset).unwrap();
            cpu.gpr[1] = value;
            services.dispatch_call(BRIDGE + offset, &mut cpu, &mut memory).unwrap();
            assert_eq!(cpu.gpr[0], expected, "service offset {offset}");
        }
    }

    #[test]
    fn vcruntime_narrow_and_wide_search_services_return_guest_addresses() {
        let mut services = Win32MemoryServices::new();
        for (offset, service) in [
            (0, Win32MemoryService::CrtStrstr),
            (16, Win32MemoryService::CrtStrchr),
            (32, Win32MemoryService::CrtStrrchr),
            (48, Win32MemoryService::CrtWcsstr),
            (64, Win32MemoryService::CrtWcschr),
            (80, Win32MemoryService::CrtWcsrchr),
        ] { services.register(BRIDGE + offset, service).unwrap(); }
        let mut memory = stack_memory();
        memory.map(0x9000, 32, GuestMemoryAccess::READ_WRITE, b"banana\0").unwrap();
        memory.map(0x9100, 16, GuestMemoryAccess::READ_WRITE, b"na\0").unwrap();
        memory.map(0x9200, 32, GuestMemoryAccess::READ_WRITE, &[b'b',0,b'a',0,b'n',0,b'a',0,b'n',0,b'a',0,0,0,0,0]).unwrap();
        memory.map(0x9300, 16, GuestMemoryAccess::READ_WRITE, &[b'n',0,b'a',0,0,0,0,0]).unwrap();
        let mut cpu = thread();

        cpu.gpr[1] = 0x9000; cpu.gpr[2] = 0x9100;
        services.dispatch_call(BRIDGE, &mut cpu, &mut memory).unwrap();
        assert_eq!(cpu.gpr[0], 0x9002);

        cpu.stack.set_rsp(0x7ff8).unwrap(); cpu.gpr[4] = 0x7ff8; memory.write_u64(0x7ff8, 0x2345).unwrap();
        cpu.gpr[1] = 0x9000; cpu.gpr[2] = b'a' as u64;
        services.dispatch_call(BRIDGE + 16, &mut cpu, &mut memory).unwrap();
        assert_eq!(cpu.gpr[0], 0x9001);

        cpu.stack.set_rsp(0x7ff8).unwrap(); cpu.gpr[4] = 0x7ff8; memory.write_u64(0x7ff8, 0x3456).unwrap();
        cpu.gpr[1] = 0x9000; cpu.gpr[2] = b'a' as u64;
        services.dispatch_call(BRIDGE + 32, &mut cpu, &mut memory).unwrap();
        assert_eq!(cpu.gpr[0], 0x9005);

        cpu.stack.set_rsp(0x7ff8).unwrap(); cpu.gpr[4] = 0x7ff8; memory.write_u64(0x7ff8, 0x4567).unwrap();
        cpu.gpr[1] = 0x9200; cpu.gpr[2] = 0x9300;
        services.dispatch_call(BRIDGE + 48, &mut cpu, &mut memory).unwrap();
        assert_eq!(cpu.gpr[0], 0x9204);

        cpu.stack.set_rsp(0x7ff8).unwrap(); cpu.gpr[4] = 0x7ff8; memory.write_u64(0x7ff8, 0x5678).unwrap();
        cpu.gpr[1] = 0x9200; cpu.gpr[2] = b'a' as u64;
        services.dispatch_call(BRIDGE + 64, &mut cpu, &mut memory).unwrap();
        assert_eq!(cpu.gpr[0], 0x9202);

        cpu.stack.set_rsp(0x7ff8).unwrap(); cpu.gpr[4] = 0x7ff8; memory.write_u64(0x7ff8, 0x6789).unwrap();
        cpu.gpr[1] = 0x9200; cpu.gpr[2] = b'a' as u64;
        services.dispatch_call(BRIDGE + 80, &mut cpu, &mut memory).unwrap();
        assert_eq!(cpu.gpr[0], 0x920a);
    }

    #[test]
    fn bounded_crt_string_search_append_and_wide_compare_services_work() {
        let mut services = Win32MemoryServices::new();
        for (offset, service) in [
            (0, Win32MemoryService::CrtStrncat),
            (16, Win32MemoryService::CrtStrcspn),
            (32, Win32MemoryService::CrtStrspn),
            (48, Win32MemoryService::CrtStrpbrk),
            (64, Win32MemoryService::CrtWcsnicmp),
        ] { services.register(BRIDGE + offset, service).unwrap(); }
        let mut memory = stack_memory();
        memory.map(0x9000, 16, GuestMemoryAccess::READ_WRITE, b"abc\0").unwrap();
        memory.map(0x9100, 16, GuestMemoryAccess::READ_WRITE, b"def\0").unwrap();
        memory.map(0x9200, 16, GuestMemoryAccess::READ_WRITE, b"bde\0").unwrap();
        memory.map(0xA000, 16, GuestMemoryAccess::READ_WRITE, &[b'H',0,b'e',0,b'l',0,b'l',0,b'o',0,0,0,0,0,0,0]).unwrap();
        memory.map(0xA100, 16, GuestMemoryAccess::READ_WRITE, &[b'h',0,b'E',0,b'L',0,b'L',0,b'O',0,0,0,0,0,0,0]).unwrap();
        let mut cpu = thread();

        cpu.gpr[1] = 0x9000; cpu.gpr[2] = 0x9100; cpu.gpr[8] = 2;
        services.dispatch_call(BRIDGE, &mut cpu, &mut memory).unwrap();
        assert_eq!(memory.read(0x9000, 6), Ok(b"abcde\0".to_vec()));

        cpu.stack.set_rsp(0x7ff8).unwrap(); cpu.gpr[4] = 0x7ff8; memory.write_u64(0x7ff8, 0x2345).unwrap();
        cpu.gpr[1] = 0x9000; cpu.gpr[2] = 0x9200;
        services.dispatch_call(BRIDGE + 16, &mut cpu, &mut memory).unwrap();
        assert_eq!(cpu.gpr[0], 1);

        cpu.stack.set_rsp(0x7ff8).unwrap(); cpu.gpr[4] = 0x7ff8; memory.write_u64(0x7ff8, 0x3456).unwrap();
        cpu.gpr[1] = 0x9200; cpu.gpr[2] = 0x9200;
        services.dispatch_call(BRIDGE + 32, &mut cpu, &mut memory).unwrap();
        assert_eq!(cpu.gpr[0], 3);

        cpu.stack.set_rsp(0x7ff8).unwrap(); cpu.gpr[4] = 0x7ff8; memory.write_u64(0x7ff8, 0x4567).unwrap();
        cpu.gpr[1] = 0x9000; cpu.gpr[2] = 0x9200;
        services.dispatch_call(BRIDGE + 48, &mut cpu, &mut memory).unwrap();
        assert_eq!(cpu.gpr[0], 0x9001);

        cpu.stack.set_rsp(0x7ff8).unwrap(); cpu.gpr[4] = 0x7ff8; memory.write_u64(0x7ff8, 0x5678).unwrap();
        cpu.gpr[1] = 0xA000; cpu.gpr[2] = 0xA100; cpu.gpr[8] = 5;
        services.dispatch_call(BRIDGE + 64, &mut cpu, &mut memory).unwrap();
        assert_eq!(cpu.gpr[0], 0);
    }

    #[test]
    fn secure_crt_copy_append_and_casefold_services_are_bounded() {
        let mut services = Win32MemoryServices::new();
        services.register(BRIDGE, Win32MemoryService::CrtStrcatS).unwrap();
        services.register(BRIDGE + 16, Win32MemoryService::CrtStrcpyS).unwrap();
        services.register(BRIDGE + 32, Win32MemoryService::CrtStricmp).unwrap();
        let mut memory = stack_memory();
        memory.map(0x9000, 64, GuestMemoryAccess::READ_WRITE, b"Hi\0").unwrap();
        memory.map(0x9100, 64, GuestMemoryAccess::READ_WRITE, b" there\0").unwrap();
        let mut cpu = thread();

        cpu.gpr[1] = 0x9000;
        cpu.gpr[2] = 64;
        cpu.gpr[8] = 0x9100;
        cpu.rip = BRIDGE;
        services.dispatch_call(BRIDGE, &mut cpu, &mut memory).unwrap();
        assert_eq!(cpu.gpr[0], 0);
        assert_eq!(memory.read(0x9000, 9), Ok(b"Hi there\0".to_vec()));

        // Insufficient capacity returns ERANGE and clears the destination.
        cpu.stack.set_rsp(0x7ff8).unwrap();
        cpu.gpr[4] = 0x7ff8;
        memory.write_u64(0x7ff8, 0x2345).unwrap();
        cpu.gpr[1] = 0x9000;
        cpu.gpr[2] = 4;
        cpu.gpr[8] = 0x9100;
        cpu.rip = BRIDGE + 16;
        services.dispatch_call(BRIDGE + 16, &mut cpu, &mut memory).unwrap();
        assert_eq!(cpu.gpr[0], 34);
        assert_eq!(memory.read(0x9000, 1), Ok(vec![0]));

        cpu.stack.set_rsp(0x7ff8).unwrap();
        cpu.gpr[4] = 0x7ff8;
        memory.write_u64(0x7ff8, 0x3456).unwrap();
        memory.write(0x9000, b"AbC\0").unwrap();
        memory.write(0x9100, b"aBc\0").unwrap();
        cpu.gpr[1] = 0x9000;
        cpu.gpr[2] = 0x9100;
        cpu.rip = BRIDGE + 32;
        services.dispatch_call(BRIDGE + 32, &mut cpu, &mut memory).unwrap();
        assert_eq!(cpu.gpr[0], 0);
    }

    #[test]
    fn rtl_lookup_function_entry_uses_registered_guest_pdata_and_writes_image_base() {
        let mut services = Win32MemoryServices::new();
        services.register(BRIDGE, Win32MemoryService::RtlLookupFunctionEntry).unwrap();
        let mut image = vec![0u8; 0x100];
        image[0x30..0x34].copy_from_slice(&[1, 0, 0, 0]); // minimal leaf UNWIND_INFO
        let pdata = [
            0x10, 0, 0, 0, // BeginAddress
            0x20, 0, 0, 0, // EndAddress
            0x30, 0, 0, 0, // UnwindInfoAddress
        ];
        let mut unwind = GuestUnwindRegistry::new();
        unwind.register_module_at(1, 0x100000, &image, 0x80, &pdata, 8, 8).unwrap();

        let mut memory = stack_memory();
        memory.map(0x9000, 8, GuestMemoryAccess::READ_WRITE, &[0; 8]).unwrap();
        let mut cpu = thread();
        cpu.gpr[1] = 0x100012; // ControlPc in the function
        cpu.gpr[2] = 0x9000;   // ImageBase output pointer
        services.dispatch_call_with_unwind_registry(BRIDGE, &mut cpu, &mut memory, &unwind).unwrap();

        assert_eq!(cpu.gpr[0], 0x100080); // guest RUNTIME_FUNCTION pointer
        assert_eq!(memory.read_u64(0x9000), Ok(0x100000));
        assert_eq!(cpu.rip, 0x1234);
    }

    #[test]
    fn rtl_virtual_unwind_uses_windows_x64_context_and_stack_arguments() {
        let mut services = Win32MemoryServices::new();
        services.register(BRIDGE, Win32MemoryService::RtlVirtualUnwind).unwrap();

        let mut image = vec![0u8; 0x100];
        image[0x30..0x38].copy_from_slice(&[9, 0, 0, 0, 0x50, 0, 0, 0]); // EHANDLER UNWIND_INFO
        let pdata = [
            0x10, 0, 0, 0, 0x20, 0, 0, 0, 0x30, 0, 0, 0,
        ];
        let mut unwind = GuestUnwindRegistry::new();
        unwind.register_module_at(2, 0x100000, &image, 0x80, &pdata, 8, 8).unwrap();

        let mut memory = stack_memory();
        memory.map(0x100000, image.len(), GuestMemoryAccess::READ_EXECUTE, &image).unwrap();
        memory.map(0x8000, 0x100, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        memory.map(0x9800, 8, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        memory.map(0xA000, 0x4d0, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        memory.write_u64(0x7800, 0xFEED_BEEF).unwrap();

        let mut context = vec![0u8; X64_CONTEXT_SIZE];
        put_context_u64(&mut context, 0x78, 0x1111); // RAX
        put_context_u64(&mut context, 0x80, 0x2222); // RCX
        put_context_u64(&mut context, X64_CONTEXT_RSP, 0x7800);
        put_context_u64(&mut context, X64_CONTEXT_RIP, 0x100012);
        context[X64_CONTEXT_EFLAGS..X64_CONTEXT_EFLAGS + 4].copy_from_slice(&2u32.to_le_bytes());
        context[X64_CONTEXT_MXCSR..X64_CONTEXT_MXCSR + 4].copy_from_slice(&0x1F80u32.to_le_bytes());
        memory.write(0xA000, &context).unwrap();
        memory.write_u64(0x8020, 0xA000).unwrap(); // fifth argument: ContextRecord
        memory.write_u64(0x8028, 0x9800).unwrap(); // sixth argument: EstablisherFrame*
        memory.write_u64(0x8030, 0x9900).unwrap(); // seventh argument: unsupported ContextPointers

        let mut cpu = thread();
        cpu.gpr[1] = 1; // UNW_FLAG_EHANDLER
        cpu.gpr[2] = 0x100000;
        cpu.gpr[8] = 0x100012;
        cpu.gpr[9] = 0x100080;
        assert_eq!(
            services.dispatch_call_with_unwind_registry(BRIDGE, &mut cpu, &mut memory, &unwind),
            Err(ServiceError::UnsupportedContextPointers),
        );
        assert_eq!(cpu.rip, 0x2000); // failed preflight leaves the guest call intact
        memory.write_u64(0x8030, 0).unwrap();
        services.dispatch_call_with_unwind_registry(BRIDGE, &mut cpu, &mut memory, &unwind).unwrap();

        let updated = memory.read(0xA000, X64_CONTEXT_SIZE).unwrap();
        assert_eq!(context_u64(&updated, X64_CONTEXT_RIP), 0xFEED_BEEF);
        assert_eq!(context_u64(&updated, X64_CONTEXT_RSP), 0x7808);
        assert_eq!(context_u64(&updated, 0x78), 0x1111);
        assert_eq!(context_u64(&updated, 0x80), 0x2222);
        assert_eq!(memory.read_u64(0x9800), Ok(0x7800));
        assert_eq!(cpu.gpr[0], 0x100050); // guest language-handler address
        assert_eq!(cpu.rip, 0x1234); // bridge returns to the guest caller
    }

    #[test]
    fn memset_writes_guest_memory_and_completes_guest_call() {
        let mut services = Win32MemoryServices::new();
        services.register(BRIDGE, Win32MemoryService::Memset).unwrap();
        let mut memory = stack_memory();
        memory.map(0x9000, 8, GuestMemoryAccess::READ_WRITE, &[0; 8]).unwrap();
        let mut cpu = thread();
        cpu.gpr[2] = 0xAB;
        cpu.gpr[8] = 4;
        cpu.rip = 0xFFFF_0000_0000_0100;
        services.dispatch_call(BRIDGE, &mut cpu, &mut memory).unwrap();
        assert_eq!(memory.read(0x9000, 4), Ok(vec![0xAB; 4]));
        assert_eq!(cpu.gpr[0], 0x9000);
        assert_eq!(cpu.rip, 0x1234);
        assert_eq!(cpu.gpr[4], 0x8000);
        assert_eq!(cpu.stack.rsp, 0x8000);
    }

    #[test]
    fn bounded_crt_string_and_memory_comparisons_use_guest_addresses() {
        let mut services = Win32MemoryServices::new();
        services.register(BRIDGE + 30, Win32MemoryService::Strlen).unwrap();
        services.register(BRIDGE + 31, Win32MemoryService::Strcmp).unwrap();
        services.register(BRIDGE + 32, Win32MemoryService::Strncmp).unwrap();
        services.register(BRIDGE + 33, Win32MemoryService::Memcmp).unwrap();
        services.register(BRIDGE + 34, Win32MemoryService::Wcslen).unwrap();
        services.register(BRIDGE + 35, Win32MemoryService::Wcscmp).unwrap();
        let mut memory = stack_memory();
        memory.map(0x9000, 16, GuestMemoryAccess::READ_WRITE, b"hello\0help\0\0\0\0\0\0").unwrap();
        memory.map(0xA000, 16, GuestMemoryAccess::READ_WRITE, b"h\0e\0l\0l\0o\0\0\0").unwrap();
        memory.map(0xB000, 16, GuestMemoryAccess::READ_WRITE, b"h\0e\0l\0p\0\0\0").unwrap();
        let mut cpu = thread();

        cpu.gpr[1] = 0x9000;
        services.dispatch_call(BRIDGE + 30, &mut cpu, &mut memory).unwrap();
        assert_eq!(cpu.gpr[0], 5);

        cpu.stack.set_rsp(0x7ff8).unwrap(); cpu.gpr[4] = 0x7ff8; memory.write_u64(0x7ff8, 0x1234).unwrap();
        cpu.gpr[1] = 0x9000; cpu.gpr[2] = 0x9006;
        services.dispatch_call(BRIDGE + 31, &mut cpu, &mut memory).unwrap();
        assert!(cpu.gpr[0] > 0); // 'o' > 'h'

        cpu.stack.set_rsp(0x7ff8).unwrap(); cpu.gpr[4] = 0x7ff8; memory.write_u64(0x7ff8, 0x1234).unwrap();
        cpu.gpr[1] = 0x9000; cpu.gpr[2] = 0x9006; cpu.gpr[8] = 3;
        services.dispatch_call(BRIDGE + 32, &mut cpu, &mut memory).unwrap();
        assert_eq!(cpu.gpr[0], 0); // first three bytes match

        cpu.stack.set_rsp(0x7ff8).unwrap(); cpu.gpr[4] = 0x7ff8; memory.write_u64(0x7ff8, 0x1234).unwrap();
        cpu.gpr[1] = 0x9000; cpu.gpr[2] = 0x9006; cpu.gpr[8] = 5;
        services.dispatch_call(BRIDGE + 33, &mut cpu, &mut memory).unwrap();
        assert!(cpu.gpr[0] > 0);

        cpu.stack.set_rsp(0x7ff8).unwrap(); cpu.gpr[4] = 0x7ff8; memory.write_u64(0x7ff8, 0x1234).unwrap();
        cpu.gpr[1] = 0xA000;
        services.dispatch_call(BRIDGE + 34, &mut cpu, &mut memory).unwrap();
        assert_eq!(cpu.gpr[0], 5);

        cpu.stack.set_rsp(0x7ff8).unwrap(); cpu.gpr[4] = 0x7ff8; memory.write_u64(0x7ff8, 0x1234).unwrap();
        cpu.gpr[1] = 0xA000; cpu.gpr[2] = 0xB000;
        services.dispatch_call(BRIDGE + 35, &mut cpu, &mut memory).unwrap();
        assert_ne!(cpu.gpr[0], 0);
    }

    #[test]
    fn rtl_copy_move_zero_and_fill_services_obey_guest_memory_contracts() {
        let mut services = Win32MemoryServices::new();
        services.register(BRIDGE + 60, Win32MemoryService::RtlCopyMemory).unwrap();
        services.register(BRIDGE + 61, Win32MemoryService::RtlMoveMemory).unwrap();
        services.register(BRIDGE + 62, Win32MemoryService::RtlZeroMemory).unwrap();
        services.register(BRIDGE + 63, Win32MemoryService::RtlFillMemory).unwrap();
        let mut memory = stack_memory();
        memory.map(0x9000, 32, GuestMemoryAccess::READ_WRITE, b"abcdefgh0123456789abcdefghijklmn").unwrap();
        let mut cpu = thread();

        // RtlMoveMemory must preserve overlapping source bytes.
        cpu.gpr[1] = 0x9001; cpu.gpr[2] = 0x9000; cpu.gpr[8] = 5;
        services.dispatch_call(BRIDGE + 61, &mut cpu, &mut memory).unwrap();
        assert_eq!(memory.read(0x9000, 6).unwrap(), b"aabcde");

        // RtlCopyMemory uses (destination, source, length).
        cpu.stack.set_rsp(0x7ff8).unwrap(); cpu.gpr[4] = 0x7ff8; memory.write_u64(0x7ff8, 0x1234).unwrap();
        cpu.gpr[1] = 0x9010; cpu.gpr[2] = 0x9000; cpu.gpr[8] = 6;
        services.dispatch_call(BRIDGE + 60, &mut cpu, &mut memory).unwrap();
        assert_eq!(memory.read(0x9010, 6).unwrap(), b"aabcde");

        // RtlFillMemory uses (destination, length, fill byte).
        cpu.stack.set_rsp(0x7ff8).unwrap(); cpu.gpr[4] = 0x7ff8; memory.write_u64(0x7ff8, 0x1234).unwrap();
        cpu.gpr[1] = 0x9010; cpu.gpr[2] = 3; cpu.gpr[8] = 0x5a;
        services.dispatch_call(BRIDGE + 63, &mut cpu, &mut memory).unwrap();
        assert_eq!(memory.read(0x9010, 3).unwrap(), vec![0x5a; 3]);

        // RtlZeroMemory uses (destination, length).
        cpu.stack.set_rsp(0x7ff8).unwrap(); cpu.gpr[4] = 0x7ff8; memory.write_u64(0x7ff8, 0x1234).unwrap();
        cpu.gpr[1] = 0x9010; cpu.gpr[2] = 3;
        services.dispatch_call(BRIDGE + 62, &mut cpu, &mut memory).unwrap();
        assert_eq!(memory.read(0x9010, 3).unwrap(), vec![0; 3]);
    }

    #[test]
    fn wide_bounded_crt_and_rtl_compare_services_use_guest_memory() {
        let mut services = Win32MemoryServices::new();
        services.register(BRIDGE + 50, Win32MemoryService::Wcsnlen).unwrap();
        services.register(BRIDGE + 51, Win32MemoryService::Wcsncmp).unwrap();
        services.register(BRIDGE + 52, Win32MemoryService::RtlCompareMemory).unwrap();
        let mut memory = stack_memory();
        memory.map(0x9000, 8, GuestMemoryAccess::READ_WRITE, &[b'a',0,b'b',0,b'c',0,0,0]).unwrap();
        memory.map(0xA000, 8, GuestMemoryAccess::READ_WRITE, &[b'a',0,b'b',0,b'd',0,0,0]).unwrap();
        let mut cpu = thread();
        cpu.gpr[1] = 0x9000; cpu.gpr[2] = 2;
        services.dispatch_call(BRIDGE + 50, &mut cpu, &mut memory).unwrap();
        assert_eq!(cpu.gpr[0], 2);

        cpu.stack.set_rsp(0x7ff8).unwrap(); cpu.gpr[4] = 0x7ff8; memory.write_u64(0x7ff8, 0x1234).unwrap();
        cpu.gpr[1] = 0x9000; cpu.gpr[2] = 0xA000; cpu.gpr[8] = 2;
        services.dispatch_call(BRIDGE + 51, &mut cpu, &mut memory).unwrap();
        assert_eq!(cpu.gpr[0], 0); // first two UTF-16 units match

        cpu.stack.set_rsp(0x7ff8).unwrap(); cpu.gpr[4] = 0x7ff8; memory.write_u64(0x7ff8, 0x1234).unwrap();
        cpu.gpr[1] = 0x9000; cpu.gpr[2] = 0xA000; cpu.gpr[8] = 6;
        services.dispatch_call(BRIDGE + 52, &mut cpu, &mut memory).unwrap();
        assert_eq!(cpu.gpr[0], 4); // RtlCompareMemory counts matching bytes
    }

    #[test]
    fn memchr_and_strnlen_are_bounded_to_guest_memory_ranges() {
        let mut services = Win32MemoryServices::new();
        services.register(BRIDGE + 40, Win32MemoryService::Memchr).unwrap();
        services.register(BRIDGE + 41, Win32MemoryService::Strnlen).unwrap();
        let mut memory = stack_memory();
        memory.map(0x9000, 3, GuestMemoryAccess::READ_WRITE, b"ab\0").unwrap();
        let mut cpu = thread();

        cpu.gpr[1] = 0x9000;
        cpu.gpr[2] = 0;
        cpu.gpr[8] = 8; // Match occurs before the unmapped tail.
        services.dispatch_call(BRIDGE + 40, &mut cpu, &mut memory).unwrap();
        assert_eq!(cpu.gpr[0], 0x9002);

        cpu.stack.set_rsp(0x7ff8).unwrap();
        cpu.gpr[4] = 0x7ff8;
        memory.write_u64(0x7ff8, 0x1234).unwrap();
        cpu.gpr[1] = 0x9000;
        cpu.gpr[2] = 2;
        services.dispatch_call(BRIDGE + 41, &mut cpu, &mut memory).unwrap();
        assert_eq!(cpu.gpr[0], 2);

        cpu.stack.set_rsp(0x7ff8).unwrap();
        cpu.gpr[4] = 0x7ff8;
        memory.write_u64(0x7ff8, 0x1234).unwrap();
        cpu.gpr[1] = 0x9000;
        cpu.gpr[2] = 3;
        services.dispatch_call(BRIDGE + 41, &mut cpu, &mut memory).unwrap();
        assert_eq!(cpu.gpr[0], 2);
    }

    #[test]
    fn memmove_handles_overlapping_guest_ranges() {
        let mut services = Win32MemoryServices::new();
        services.register(BRIDGE, Win32MemoryService::Memmove).unwrap();
        let mut memory = stack_memory();
        memory.map(0x9000, 8, GuestMemoryAccess::READ_WRITE, &[1, 2, 3, 4, 5, 6, 7, 8]).unwrap();
        let mut cpu = thread();
        cpu.gpr[1] = 0x9002; // destination RCX
        cpu.gpr[2] = 0x9000; // source RDX
        cpu.gpr[8] = 4;
        services.dispatch_call(BRIDGE, &mut cpu, &mut memory).unwrap();
        assert_eq!(memory.read(0x9000, 8), Ok(vec![1, 2, 1, 2, 3, 4, 7, 8]));
        assert_eq!(cpu.gpr[0], 0x9002);
    }

    #[test]
    fn rtl_zero_memory_uses_two_argument_signature_and_preserves_rax() {
        let mut services = Win32MemoryServices::new();
        services.register(BRIDGE, Win32MemoryService::RtlZeroMemory).unwrap();
        let mut memory = stack_memory();
        memory.map(0x9000, 8, GuestMemoryAccess::READ_WRITE, &[0xAA; 8]).unwrap();
        let mut cpu = thread();
        cpu.gpr[0] = 0x55;
        cpu.gpr[2] = 4;
        services.dispatch_call(BRIDGE, &mut cpu, &mut memory).unwrap();
        assert_eq!(memory.read(0x9000, 8), Ok(vec![0, 0, 0, 0, 0xAA, 0xAA, 0xAA, 0xAA]));
        assert_eq!(cpu.gpr[0], 0x55);
    }

    #[test]
    fn service_faults_leave_thread_state_unchanged() {
        let mut services = Win32MemoryServices::new();
        services.register(BRIDGE, Win32MemoryService::Memset).unwrap();
        let mut memory = stack_memory();
        memory.map(0x9000, 8, GuestMemoryAccess::READ_ONLY, &[0; 8]).unwrap();
        let mut cpu = thread();
        cpu.gpr[2] = 0xCC;
        cpu.gpr[8] = 4;
        let before = cpu.clone();
        assert_eq!(
            services.dispatch_call(BRIDGE, &mut cpu, &mut memory),
            Err(ServiceError::GuestMemory(GuestMemoryError::AccessDenied))
        );
        assert_eq!(cpu, before);
    }

    #[test]
    fn last_error_and_current_identity_services_use_guest_thread_state() {
        let mut memory = stack_memory();
        let mut services = Win32MemoryServices::new();
        services.register(BRIDGE + 10, Win32MemoryService::SetLastError).unwrap();
        services.register(BRIDGE + 11, Win32MemoryService::GetLastError).unwrap();
        services.register(BRIDGE + 12, Win32MemoryService::GetCurrentProcessId).unwrap();
        services.register(BRIDGE + 13, Win32MemoryService::GetCurrentThreadId).unwrap();
        services.register(BRIDGE + 14, Win32MemoryService::GetCurrentProcess).unwrap();
        services.register(BRIDGE + 15, Win32MemoryService::GetCurrentThread).unwrap();
        let mut cpu = thread();
        cpu.gpr[1] = 0x1234;
        services.dispatch_call(BRIDGE + 10, &mut cpu, &mut memory).unwrap();
        assert_eq!(cpu.last_error, 0x1234);
        assert_eq!(cpu.gpr[0], 0); // SetLastError has no defined return value.

        cpu.stack.set_rsp(0x7ff8).unwrap();
        cpu.gpr[4] = 0x7ff8;
        memory.write_u64(0x7ff8, 0x2345).unwrap();
        services.dispatch_call(BRIDGE + 11, &mut cpu, &mut memory).unwrap();
        assert_eq!(cpu.gpr[0], 0x1234);
        assert_eq!(cpu.rip, 0x2345);

        let cases = [
            (BRIDGE + 12, 1u64),
            (BRIDGE + 13, 1u64),
            (BRIDGE + 14, u64::MAX),
            (BRIDGE + 15, u64::MAX - 1),
        ];
        for (bridge, expected) in cases {
            cpu.stack.set_rsp(0x7ff8).unwrap();
            cpu.gpr[4] = 0x7ff8;
            memory.write_u64(0x7ff8, 0x3000 + (bridge - (BRIDGE + 12))).unwrap();
            services.dispatch_call(bridge, &mut cpu, &mut memory).unwrap();
            assert_eq!(cpu.gpr[0], expected);
        }
    }
    #[test]
    fn get_system_info_reports_windows_x64_guest_not_arm64_host() {
        let mut memory = stack_memory();
        memory.map(0xA000, 48, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        let mut services = Win32MemoryServices::new();
        services.register(BRIDGE + 27, Win32MemoryService::GetSystemInfo).unwrap();
        services.register(BRIDGE + 28, Win32MemoryService::GetNativeSystemInfo).unwrap();
        let mut cpu = thread();
        cpu.gpr[1] = 0xA000; // LP_SYSTEM_INFO in RCX
        services.dispatch_call(BRIDGE + 27, &mut cpu, &mut memory).unwrap();
        let expected = memory.read(0xA000, 48).unwrap();
        assert_eq!(memory.read(0xA000, 2), Ok(9u16.to_le_bytes().to_vec())); // AMD64 guest
        assert_eq!(memory.read_u32(0xA004), Ok(4096));
        assert_eq!(memory.read_u32(0xA020), Ok(1)); // processor count
        assert_eq!(memory.read_u32(0xA024), Ok(8664));
        assert_eq!(memory.read_u32(0xA028), Ok(65536));
        assert_eq!(cpu.rip, 0x1234);

        // GetNativeSystemInfo is the WOW64-aware counterpart; our guest is already AMD64.
        cpu.stack.set_rsp(0x7ff8).unwrap();
        cpu.gpr[4] = 0x7ff8;
        memory.write_u64(0x7ff8, 0x2345).unwrap();
        services.dispatch_call(BRIDGE + 28, &mut cpu, &mut memory).unwrap();
        assert_eq!(memory.read(0xA000, 48), Ok(expected));
        assert_eq!(cpu.rip, 0x2345);
    }

    #[test]
    fn virtual_alloc_free_and_protect_use_guest_virtual_allocator() {
        let mut memory = stack_memory();
        let mut vm = GuestVirtualMemory::default();
        let mut services = Win32MemoryServices::new();
        services.register(BRIDGE, Win32MemoryService::VirtualAlloc).unwrap();
        let mut cpu = thread();
        cpu.gpr[1] = 0;
        cpu.gpr[2] = 0x1800;
        cpu.gpr[8] = 0x3000; // MEM_RESERVE | MEM_COMMIT
        cpu.gpr[9] = 0x04; // PAGE_READWRITE
        services.dispatch_call_with_virtual_memory(BRIDGE, &mut cpu, &mut memory, &mut vm).unwrap();
        let base = cpu.gpr[0];
        assert_eq!(base % crate::guest_virtual_memory::GUEST_ALLOCATION_GRANULARITY, 0);
        assert_eq!(vm.allocation(base).unwrap().mapped_size, 0x2000);
        memory.write_u32(base, 0xAABBCCDD).unwrap();

        services.register(BRIDGE + 1, Win32MemoryService::VirtualProtect).unwrap();
        memory.map(0x9000, 4, GuestMemoryAccess::READ_WRITE, &[0; 4]).unwrap();
        cpu.stack.set_rsp(0x7ff8).unwrap();
        cpu.gpr[4] = 0x7ff8;
        memory.write_u64(0x7ff8, 0x2345).unwrap();
        cpu.rip = 0x2000;
        cpu.gpr[1] = base;
        cpu.gpr[2] = 0x1800;
        cpu.gpr[8] = 0x02; // PAGE_READONLY
        cpu.gpr[9] = 0x9000;
        services.dispatch_call_with_virtual_memory(BRIDGE + 1, &mut cpu, &mut memory, &mut vm).unwrap();
        assert_eq!(memory.read_u32(0x9000), Ok(0x04));
        assert_eq!(memory.read_u32(base), Ok(0xAABBCCDD));
        assert_eq!(memory.write_u32(base, 1), Err(GuestMemoryError::AccessDenied));

        services.register(BRIDGE + 2, Win32MemoryService::VirtualFree).unwrap();
        cpu.stack.set_rsp(0x7ff8).unwrap();
        cpu.gpr[4] = 0x7ff8;
        memory.write_u64(0x7ff8, 0x3456).unwrap();
        cpu.rip = 0x3000;
        cpu.gpr[1] = base;
        cpu.gpr[2] = 0;
        cpu.gpr[8] = 0x8000; // MEM_RELEASE
        services.dispatch_call_with_virtual_memory(BRIDGE + 2, &mut cpu, &mut memory, &mut vm).unwrap();
        assert_eq!(vm.allocation_count(), 0);
        assert_eq!(memory.read(base, 1), Err(GuestMemoryError::UnmappedAddress));
    }

    #[test]
    fn heap_services_allocate_size_reallocate_free_and_destroy() {
        let mut memory = stack_memory();
        let mut vm = GuestVirtualMemory::default();
        let mut heaps = GuestHeapManager::new();
        let heap = heaps.create(&mut memory, &mut vm, 0x10000, 0x20000).unwrap();
        let mut services = Win32MemoryServices::new();
        services.register(BRIDGE + 20, Win32MemoryService::HeapAlloc).unwrap();
        services.register(BRIDGE + 21, Win32MemoryService::HeapSize).unwrap();
        services.register(BRIDGE + 22, Win32MemoryService::HeapReAlloc).unwrap();
        services.register(BRIDGE + 23, Win32MemoryService::HeapFree).unwrap();
        services.register(BRIDGE + 24, Win32MemoryService::HeapDestroy).unwrap();
        let mut cpu = thread();

        cpu.gpr[1] = heap; cpu.gpr[2] = 0; cpu.gpr[8] = 64;
        services.dispatch_call_with_runtime(BRIDGE + 20, &mut cpu, &mut memory, &mut vm, &mut heaps).unwrap();
        let block = cpu.gpr[0];
        memory.write(block, &[0x5A; 16]).unwrap();

        cpu.stack.set_rsp(0x7ff8).unwrap(); cpu.gpr[4] = 0x7ff8; memory.write_u64(0x7ff8, 0x2000).unwrap();
        cpu.gpr[1] = heap; cpu.gpr[2] = 0; cpu.gpr[8] = block;
        services.dispatch_call_with_runtime(BRIDGE + 21, &mut cpu, &mut memory, &mut vm, &mut heaps).unwrap();
        assert_eq!(cpu.gpr[0], 64);

        cpu.stack.set_rsp(0x7ff8).unwrap(); cpu.gpr[4] = 0x7ff8; memory.write_u64(0x7ff8, 0x3000).unwrap();
        cpu.gpr[1] = heap; cpu.gpr[2] = 0; cpu.gpr[8] = block; cpu.gpr[9] = 128;
        services.dispatch_call_with_runtime(BRIDGE + 22, &mut cpu, &mut memory, &mut vm, &mut heaps).unwrap();
        let grown = cpu.gpr[0];
        assert_eq!(memory.read(grown, 16), Ok(vec![0x5A; 16]));

        cpu.stack.set_rsp(0x7ff8).unwrap(); cpu.gpr[4] = 0x7ff8; memory.write_u64(0x7ff8, 0x4000).unwrap();
        cpu.gpr[1] = heap; cpu.gpr[2] = 0; cpu.gpr[8] = grown;
        services.dispatch_call_with_runtime(BRIDGE + 23, &mut cpu, &mut memory, &mut vm, &mut heaps).unwrap();
        assert_eq!(cpu.gpr[0], 1);

        cpu.stack.set_rsp(0x7ff8).unwrap(); cpu.gpr[4] = 0x7ff8; memory.write_u64(0x7ff8, 0x5000).unwrap();
        cpu.gpr[1] = heap;
        services.dispatch_call_with_runtime(BRIDGE + 24, &mut cpu, &mut memory, &mut vm, &mut heaps).unwrap();
        assert_eq!(cpu.gpr[0], 1);
        assert_eq!(heaps.heap_count(), 0);
        assert_eq!(vm.allocation_count(), 0);
    }
    #[test]
    fn virtual_query_reports_interior_address_and_current_protection() {
        let mut services = Win32MemoryServices::new();
        services.register(BRIDGE + 25, Win32MemoryService::VirtualQuery).unwrap();
        let mut memory = stack_memory();
        let mut vm = GuestVirtualMemory::new(0x10000);
        let base = vm.allocate(&mut memory, None, 0x1800, GuestMemoryAccess::READ_WRITE).unwrap();
        vm.protect(&mut memory, base, 0x1800, GuestMemoryAccess::READ_ONLY).unwrap();
        memory.map(0xA000, 0x100, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        let mut cpu = thread();
        cpu.gpr[1] = base + 0x1000;
        cpu.gpr[2] = 0xA000;
        cpu.gpr[8] = 48;
        services.dispatch_call_with_virtual_memory(BRIDGE + 25, &mut cpu, &mut memory, &mut vm).unwrap();
        assert_eq!(cpu.gpr[0], 48);
        assert_eq!(memory.read_u64(0xA000), Ok(base));
        assert_eq!(memory.read_u64(0xA008), Ok(base));
        assert_eq!(memory.read_u32(0xA010), Ok(0x04)); // original PAGE_READWRITE
        assert_eq!(memory.read_u64(0xA018), Ok(0x2000));
        assert_eq!(memory.read_u32(0xA020), Ok(0x1000)); // MEM_COMMIT
        assert_eq!(memory.read_u32(0xA024), Ok(0x02)); // current PAGE_READONLY
        assert_eq!(memory.read_u32(0xA028), Ok(0x20000)); // MEM_PRIVATE
    }

    #[test]
    fn virtual_query_returns_zero_for_unknown_region_or_short_buffer() {
        let mut services = Win32MemoryServices::new();
        services.register(BRIDGE + 26, Win32MemoryService::VirtualQuery).unwrap();
        let mut memory = stack_memory();
        memory.map(0xA000, 0x100, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        let mut vm = GuestVirtualMemory::default();
        let mut cpu = thread();
        cpu.gpr[1] = 0xDEAD;
        cpu.gpr[2] = 0xA000;
        cpu.gpr[8] = 48;
        services.dispatch_call_with_virtual_memory(BRIDGE + 26, &mut cpu, &mut memory, &mut vm).unwrap();
        assert_eq!(cpu.gpr[0], 0);
        cpu.stack.set_rsp(0x7ff8).unwrap();
        cpu.gpr[4] = 0x7ff8;
        memory.write_u64(0x7ff8, 0x1234).unwrap();
        cpu.gpr[8] = 47;
        services.dispatch_call_with_virtual_memory(BRIDGE + 26, &mut cpu, &mut memory, &mut vm).unwrap();
        assert_eq!(cpu.gpr[0], 0);
    }

    #[test]
    fn virtual_alloc_reserves_large_sparse_regions_without_eager_backing() {
        let mut memory = stack_memory();
        let mut vm = GuestVirtualMemory::default();
        let mut services = Win32MemoryServices::new();
        services.register(BRIDGE, Win32MemoryService::VirtualAlloc).unwrap();
        let mut cpu = thread();
        cpu.gpr[1] = 0;
        cpu.gpr[2] = 64 * 1024 * 1024;
        cpu.gpr[8] = 0x3000;
        cpu.gpr[9] = 0x04;
        services.dispatch_call_with_virtual_memory(BRIDGE, &mut cpu, &mut memory, &mut vm).unwrap();
        assert_eq!(vm.allocation(cpu.gpr[0]).unwrap().mapped_size, 64 * 1024 * 1024);
        assert_eq!(memory.resident_page_count(), 1); // only the pre-existing stack return page is resident.
    }
    #[test]
    fn virtual_memory_services_reject_wx_and_unsupported_flags() {
        let mut memory = stack_memory();
        let mut vm = GuestVirtualMemory::default();
        let mut services = Win32MemoryServices::new();
        services.register(BRIDGE, Win32MemoryService::VirtualAlloc).unwrap();
        let mut cpu = thread();
        cpu.gpr[2] = 0x1000;
        cpu.gpr[8] = 0x3000;
        cpu.gpr[9] = 0x40; // PAGE_EXECUTE_READWRITE is rejected by W^X policy.
        let before = cpu.clone();
        assert_eq!(services.dispatch_call_with_virtual_memory(BRIDGE, &mut cpu, &mut memory, &mut vm), Err(ServiceError::UnsupportedProtection));
        assert_eq!(cpu, before);
        assert_eq!(vm.allocation_count(), 0);
        cpu.gpr[8] = 0x2000; // reserve-only is not implemented by this committed-region model.
        assert_eq!(services.dispatch_call_with_virtual_memory(BRIDGE, &mut cpu, &mut memory, &mut vm), Err(ServiceError::UnsupportedAllocationType));
        assert_eq!(vm.allocation_count(), 0);
    }
    #[test]
    fn service_length_and_bridge_registry_are_bounded() {
        let mut services = Win32MemoryServices::new();
        assert_eq!(
            services.register(0, Win32MemoryService::Memset),
            Err(ServiceError::NullBridgeAddress)
        );
        services.register(BRIDGE, Win32MemoryService::Memset).unwrap();
        assert_eq!(
            services.register(BRIDGE, Win32MemoryService::Memcpy),
            Err(ServiceError::DuplicateBridgeAddress)
        );
        assert_eq!(checked_length(MAX_MEMORY_SERVICE_BYTES as u64 + 1), Err(ServiceError::LengthLimitExceeded));
        assert_eq!(services.dispatch_call(0xDEAD, &mut thread(), &mut stack_memory()), Err(ServiceError::UnknownBridgeAddress));
    }

    #[test]
    fn get_module_handle_a_resolves_only_registered_guest_module() {
        use crate::pe_exports::PeExportTable;
        let mut memory = stack_memory();
        memory.map(0x9000, 11, GuestMemoryAccess::READ_WRITE, b"engine.dll\0").unwrap();
        let mut registry = GuestDllRegistry::new(8);
        registry.register_module("engine.dll", 0x1_4000_0000, 0x2000, PeExportTable {
            ordinal_base: 1,
            by_name: BTreeMap::new(),
            by_ordinal: BTreeMap::new(),
        }).unwrap();
        let mut services = Win32MemoryServices::new();
        services.register(BRIDGE, Win32MemoryService::GetModuleHandleA).unwrap();
        let mut cpu = thread();
        cpu.gpr[1] = 0x9000;
        services.dispatch_call_with_dll_registry(BRIDGE, &mut cpu, &mut memory, &registry).unwrap();
        assert_eq!(cpu.gpr[0], 0x1_4000_0000);
        assert_eq!(cpu.last_error, 0);
    }

    #[test]
    fn get_proc_address_missing_export_returns_null_and_sets_last_error() {
        use crate::pe_exports::PeExportTable;
        let mut memory = stack_memory();
        memory.map(0x9000, 12, GuestMemoryAccess::READ_WRITE, b"NotThere\0").unwrap();
        let mut registry = GuestDllRegistry::new(8);
        registry.register_module("engine.dll", 0x1_4000_0000, 0x2000, PeExportTable {
            ordinal_base: 1,
            by_name: BTreeMap::new(),
            by_ordinal: BTreeMap::new(),
        }).unwrap();
        let mut services = Win32MemoryServices::new();
        services.register(BRIDGE, Win32MemoryService::GetProcAddress).unwrap();
        let mut cpu = thread();
        cpu.gpr[1] = 0x1_4000_0000;
        cpu.gpr[2] = 0x9000;
        services.dispatch_call_with_dll_registry(BRIDGE, &mut cpu, &mut memory, &registry).unwrap();
        assert_eq!(cpu.gpr[0], 0);
        assert_eq!(cpu.last_error, 127);
    }


    #[test]
    fn process_service_merge_rejects_collision_without_partial_extension() {
        let mut process = Win32MemoryServices::new();
        process.register(BRIDGE, Win32MemoryService::Memset).unwrap();

        let mut module = Win32MemoryServices::new();
        module.register(BRIDGE + 1, Win32MemoryService::Memchr).unwrap();
        module.register(BRIDGE, Win32MemoryService::Memmove).unwrap();

        assert_eq!(
            process.merge_from(&module),
            Err(ServiceError::DuplicateBridgeAddress)
        );
        assert!(process.contains(BRIDGE));
        assert!(!process.contains(BRIDGE + 1));
    }
}
