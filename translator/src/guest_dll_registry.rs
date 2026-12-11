//! Guest DLL export registry and bounded forwarder resolver.
//!
//! Modules must already be mapped into guest memory by a caller. This module
//! never loads host DLLs or turns guest addresses into host function pointers.
use std::collections::{BTreeMap, BTreeSet};

use crate::import_plan::{import_key, ImportPlanError};
use crate::dispatcher::{DispatchError, DispatchStop, GuestProgram};
use crate::guest_thread::GuestThreadContext;
use crate::guest_memory::{GuestMemory, GuestMemoryError};
use crate::pe_exports::{parse_pe_exports, ExportTarget, PeExportError, PeExportTable};
use crate::pe_image::{map_pe64_image, read_pe_data_directory, PeImageError, PeImport};
use crate::api_set_v6::{ApiSetError, ApiSetNamespaceV6};
use crate::guest_peb::{read_api_set_namespace_from_peb, GuestPebError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestDllModule {
    pub name: String,
    pub guest_base: u64,
    pub image_size: u64,
    pub entry_point: Option<u64>,
    pub exports: PeExportTable,
    /// Windows-style LoadLibrary reference count; mapping ownership stays with the loader.
    pub reference_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuestDllError {
    InvalidModuleName,
    InvalidImageRange,
    DuplicateModule(String),
    UnknownModule(String),
    MissingExport { module: String, symbol: String },
    InvalidForwarder(String),
    ForwarderCycle(String),
    ForwarderDepthExceeded,
    AddressOverflow,
    Import(ImportPlanError),
    PeImage(PeImageError),
    PeExport(PeExportError),
    Dispatch(DispatchError),
    GuestMemory(GuestMemoryError),
    InvalidGuestSymbolString,
    InvalidGuestModuleString,
    ModuleReferenceCountOverflow,
    ApiSet(ApiSetError),
    Peb(GuestPebError),
}

impl From<ImportPlanError> for GuestDllError { fn from(value: ImportPlanError) -> Self { Self::Import(value) } }
impl From<PeImageError> for GuestDllError { fn from(value: PeImageError) -> Self { Self::PeImage(value) } }
impl From<PeExportError> for GuestDllError { fn from(value: PeExportError) -> Self { Self::PeExport(value) } }

#[derive(Debug, Default)]
pub struct GuestDllRegistry {
    modules: BTreeMap<String, GuestDllModule>,
    max_forwarder_depth: usize,
}

impl GuestDllRegistry {
    pub fn new(max_forwarder_depth: usize) -> Self {
        Self { modules: BTreeMap::new(), max_forwarder_depth }
    }

    pub fn module_count(&self) -> usize { self.modules.len() }

    pub fn get_module_handle_a_from_guest(&self, pointer: u64, memory: &GuestMemory) -> Result<u64, GuestDllError> {
        let bytes = read_guest_ansi_z(pointer, memory)?;
        let name = std::str::from_utf8(&bytes).map_err(|_| GuestDllError::InvalidGuestModuleString)?;
        self.module_handle(name)
    }

    pub fn get_module_handle_w_from_guest(&self, pointer: u64, memory: &GuestMemory) -> Result<u64, GuestDllError> {
        let units = read_guest_utf16_z(pointer, memory)?;
        let name = String::from_utf16(&units).map_err(|_| GuestDllError::InvalidGuestModuleString)?;
        self.module_handle(&name)
    }

    pub fn acquire_module(&mut self, name: &str) -> Result<u32, GuestDllError> {
        let key = normalize_module(name)?;
        let module = self.modules.get_mut(&key).ok_or(GuestDllError::UnknownModule(key))?;
        module.reference_count = module.reference_count.checked_add(1)
            .ok_or(GuestDllError::ModuleReferenceCountOverflow)?;
        Ok(module.reference_count)
    }

    /// At zero, removes registry metadata only; the owning loader must perform
    /// notifications, prove the module is idle, and unmap its guest regions.
    pub fn release_module_reference(&mut self, name: &str) -> Result<(u32, Option<GuestDllModule>), GuestDllError> {
        let key = normalize_module(name)?;
        let module = self.modules.get_mut(&key).ok_or(GuestDllError::UnknownModule(key.clone()))?;
        if module.reference_count == 0 { return Err(GuestDllError::InvalidImageRange); }
        module.reference_count -= 1;
        let remaining = module.reference_count;
        if remaining == 0 {
            Ok((0, self.modules.remove(&key)))
        } else {
            Ok((remaining, None))
        }
    }

    /// Resolve GetProcAddress' LPCSTR argument directly from bounded guest memory.
    /// Values <= 0xffff are treated as MAKEINTRESOURCE-style ordinals.
    pub fn get_proc_address_from_guest(
        &self, module_base: u64, symbol_pointer: u64, memory: &GuestMemory,
    ) -> Result<u64, GuestDllError> {
        if symbol_pointer <= 0xffff {
            return self.get_proc_address_ordinal(module_base, symbol_pointer as u32);
        }
        let mut bytes = Vec::new();
        for offset in 0..4096u64 {
            let address = symbol_pointer.checked_add(offset).ok_or(GuestDllError::AddressOverflow)?;
            let byte = memory.read(address, 1).map_err(GuestDllError::GuestMemory)?[0];
            if byte == 0 { break; }
            bytes.push(byte);
        }
        if bytes.is_empty() || bytes.len() >= 4096 {
            return Err(GuestDllError::InvalidGuestSymbolString);
        }
        let name = std::str::from_utf8(&bytes)
            .map_err(|_| GuestDllError::InvalidGuestSymbolString)?;
        self.get_proc_address(module_base, name)
    }

    /// Return the guest HMODULE-like base for an already registered module.
    pub fn module_handle(&self, name: &str) -> Result<u64, GuestDllError> {
        let key = normalize_module(name)?;
        self.modules.get(&key).map(|module| module.guest_base)
            .ok_or(GuestDllError::UnknownModule(key))
    }

    /// Resolve GetProcAddress-style lookup for an already loaded guest module.
    pub fn get_proc_address(&self, module_base: u64, symbol: &str) -> Result<u64, GuestDllError> {
        let module = self.modules.values().find(|module| module.guest_base == module_base)
            .ok_or_else(|| GuestDllError::UnknownModule(format!("base:{module_base:#x}")))?;
        self.resolve_name(&module.name, symbol)
    }

    pub fn get_proc_address_ordinal(&self, module_base: u64, ordinal: u32) -> Result<u64, GuestDllError> {
        let module = self.modules.values().find(|module| module.guest_base == module_base)
            .ok_or_else(|| GuestDllError::UnknownModule(format!("base:{module_base:#x}")))?;
        self.resolve_ordinal(&module.name, ordinal)
    }


    pub fn set_entry_point(&mut self, name: &str, entry_point: Option<u64>) -> Result<(), GuestDllError> {
        let key = normalize_module(name)?;
        let module = self.modules.get_mut(&key).ok_or(GuestDllError::UnknownModule(key))?;
        if let Some(address) = entry_point {
            let end = module.guest_base.checked_add(module.image_size).ok_or(GuestDllError::InvalidImageRange)?;
            if address < module.guest_base || address >= end { return Err(GuestDllError::InvalidImageRange); }
        }
        module.entry_point = entry_point;
        Ok(())
    }


    /// Invoke the registered module entry point (DllMain) if the PE has one.
    /// The caller explicitly selects the loader reason and is responsible for lifecycle order.
    pub fn invoke_entry_point(
        &self,
        name: &str,
        program: &GuestProgram,
        thread: &mut GuestThreadContext,
        memory: &mut crate::guest_memory::GuestMemory,
        reason: u32,
        reserved: u64,
        instruction_budget: u64,
    ) -> Result<Option<(DispatchStop, bool)>, GuestDllError> {
        let key = normalize_module(name)?;
        let module = self.modules.get(&key).ok_or(GuestDllError::UnknownModule(key))?;
        let Some(entry_point) = module.entry_point else { return Ok(None); };
        program.run_dll_main(thread, memory, entry_point, module.guest_base, reason, reserved, instruction_budget)
            .map(Some).map_err(GuestDllError::Dispatch)
    }

    /// Invoke DllMain while supplying the calling guest thread's TEB as GS base.
    pub fn invoke_entry_point_with_gs_base(
        &self,
        name: &str,
        program: &GuestProgram,
        thread: &mut GuestThreadContext,
        memory: &mut crate::guest_memory::GuestMemory,
        reason: u32,
        reserved: u64,
        instruction_budget: u64,
        gs_base: u64,
    ) -> Result<Option<(DispatchStop, bool)>, GuestDllError> {
        let key = normalize_module(name)?;
        let module = self.modules.get(&key).ok_or(GuestDllError::UnknownModule(key))?;
        let Some(entry_point) = module.entry_point else { return Ok(None); };
        program.run_dll_main_with_gs_base(thread, memory, entry_point, module.guest_base,
            reason, reserved, instruction_budget, gs_base).map(Some).map_err(GuestDllError::Dispatch)
    }

    /// Invoke DllMain with bridged Win32 services, guest VM/heap managers and GS context.
    pub fn invoke_entry_point_with_runtime_and_gs_base(
        &self, name: &str, program: &GuestProgram, thread: &mut GuestThreadContext,
        memory: &mut crate::guest_memory::GuestMemory, reason: u32, reserved: u64,
        instruction_budget: u64, services: &crate::win32_services::Win32MemoryServices,
        virtual_memory: &mut crate::guest_virtual_memory::GuestVirtualMemory,
        heaps: &mut crate::guest_heap::GuestHeapManager, gs_base: u64,
    ) -> Result<Option<(DispatchStop, bool)>, GuestDllError> {
        let key = normalize_module(name)?;
        let module = self.modules.get(&key).ok_or(GuestDllError::UnknownModule(key))?;
        let Some(entry_point) = module.entry_point else { return Ok(None); };
        program.run_dll_main_with_runtime_and_gs_base(thread, memory, entry_point,
            module.guest_base, reason, reserved, instruction_budget, services,
            virtual_memory, heaps, gs_base).map(Some).map_err(GuestDllError::Dispatch)
    }

    /// Invoke DllMain with the process-wide import table, VM/heap managers,
    /// DLL export registry and the calling thread's GS base.
    pub fn invoke_entry_point_with_full_runtime_and_gs_base(
        &self, name: &str, program: &GuestProgram, thread: &mut GuestThreadContext,
        memory: &mut crate::guest_memory::GuestMemory, reason: u32, reserved: u64,
        budget: u64, services: &crate::win32_services::Win32MemoryServices,
        virtual_memory: &mut crate::guest_virtual_memory::GuestVirtualMemory,
        heaps: &mut crate::guest_heap::GuestHeapManager,
        registry: &GuestDllRegistry, gs_base: u64,
    ) -> Result<Option<(DispatchStop, bool)>, GuestDllError> {
        let key = normalize_module(name)?;
        let module = self.modules.get(&key).ok_or(GuestDllError::UnknownModule(key))?;
        let Some(entry_point) = module.entry_point else { return Ok(None); };
        program.run_dll_main_with_full_runtime_and_gs_base(
            thread, memory, entry_point, module.guest_base, reason, reserved, budget,
            services, virtual_memory, heaps, registry, gs_base,
        ).map(Some).map_err(GuestDllError::Dispatch)
    }

    pub fn entry_point(&self, name: &str) -> Result<Option<u64>, GuestDllError> {
        let key = normalize_module(name)?;
        self.modules.get(&key).map(|module| module.entry_point)
            .ok_or(GuestDllError::UnknownModule(key))
    }

    /// Parse and register a PE DLL's exports for its chosen guest base.
    /// The caller must separately map this DLL into GuestMemory before executing
    /// code or publishing its addresses to another image's IAT.
    pub fn register_pe_file_exports(
        &mut self,
        name: &str,
        file: &[u8],
        guest_base: u64,
        max_exports: usize,
    ) -> Result<(), GuestDllError> {
        let image = map_pe64_image(file, guest_base)?;
        let (export_rva, export_size) = read_pe_data_directory(file, 0)?;
        // Executables and some DLLs legitimately have no export directory.
        // Register an empty table so they can still participate in dependency
        // loading without fabricating exports.
        let exports = if export_rva == 0 || export_size == 0 {
            PeExportTable {
                ordinal_base: 0,
                by_name: BTreeMap::new(),
                by_ordinal: BTreeMap::new(),
            }
        } else {
            parse_pe_exports(&image.image, export_rva, export_size, max_exports)?
        };
        let entry_point = if image.entry_point_rva == 0 { None } else {
            Some(guest_base.checked_add(u64::from(image.entry_point_rva)).ok_or(GuestDllError::AddressOverflow)?)
        };
        self.register_module(name, guest_base, u64::from(image.size_of_image), exports)?;
        if let Some(module) = self.modules.get_mut(&normalize_module(name)?) {
            module.entry_point = entry_point;
        }
        Ok(())
    }


    pub fn register_module(
        &mut self,
        name: &str,
        guest_base: u64,
        image_size: u64,
        exports: PeExportTable,
    ) -> Result<(), GuestDllError> {
        let normalized = normalize_module(name)?;
        if image_size == 0 || guest_base.checked_add(image_size).is_none() {
            return Err(GuestDllError::InvalidImageRange);
        }
        if self.modules.contains_key(&normalized) {
            return Err(GuestDllError::DuplicateModule(normalized));
        }
        self.modules.insert(normalized.clone(), GuestDllModule {
            name: normalized, guest_base, image_size, entry_point: None, exports, reference_count: 1,
        });
        Ok(())
    }

    pub fn resolve_name(&self, module: &str, name: &str) -> Result<u64, GuestDllError> {
        let mut visited = BTreeSet::new();
        self.resolve_inner(&normalize_module(module)?, &name.to_owned(), &mut visited, 0, None)
    }

    pub fn resolve_ordinal(&self, module: &str, ordinal: u32) -> Result<u64, GuestDllError> {
        let mut visited = BTreeSet::new();
        self.resolve_inner(&normalize_module(module)?, &format!("#{ordinal}"), &mut visited, 0, None)
    }

    /// Resolve an export while translating API-set contracts encountered in
    /// forwarded exports. The namespace is supplied by the process loader;
    /// the importing module is the module containing the forwarder.
    pub fn resolve_name_with_api_set(
        &self, module: &str, name: &str, namespace: &ApiSetNamespaceV6,
    ) -> Result<u64, GuestDllError> {
        let mut visited = BTreeSet::new();
        self.resolve_inner(&normalize_module(module)?, name, &mut visited, 0, Some(namespace))
    }

    pub fn resolve_ordinal_with_api_set(
        &self, module: &str, ordinal: u32, namespace: &ApiSetNamespaceV6,
    ) -> Result<u64, GuestDllError> {
        let mut visited = BTreeSet::new();
        self.resolve_inner(&normalize_module(module)?, &format!("#{ordinal}"), &mut visited, 0, Some(namespace))
    }

    fn resolve_inner(
        &self,
        module_name: &str,
        symbol: &str,
        visited: &mut BTreeSet<(String, String)>,
        depth: usize,
        api_set: Option<&ApiSetNamespaceV6>,
    ) -> Result<u64, GuestDllError> {
        if depth >= self.max_forwarder_depth { return Err(GuestDllError::ForwarderDepthExceeded); }
        let key = (module_name.to_owned(), symbol.to_owned());
        if !visited.insert(key.clone()) {
            return Err(GuestDllError::ForwarderCycle(format!("{}!{}", module_name, symbol)));
        }
        let module = self.modules.get(module_name)
            .ok_or_else(|| GuestDllError::UnknownModule(module_name.to_owned()))?;
        let target = if let Some(ordinal_text) = symbol.strip_prefix('#') {
            let ordinal = ordinal_text.parse::<u32>()
                .map_err(|_| GuestDllError::MissingExport { module: module_name.to_owned(), symbol: symbol.to_owned() })?;
            module.exports.by_ordinal.get(&ordinal)
        } else {
            module.exports.by_name.get(symbol)
        }.ok_or_else(|| GuestDllError::MissingExport { module: module_name.to_owned(), symbol: symbol.to_owned() })?;

        match target {
            ExportTarget::ImageRva(rva) => {
                if u64::from(*rva) >= module.image_size {
                    return Err(GuestDllError::InvalidImageRange);
                }
                module.guest_base.checked_add(u64::from(*rva)).ok_or(GuestDllError::AddressOverflow)
            }
            ExportTarget::Forwarder(forwarder) => {
                let (forward_module, forward_symbol) = forwarder.rsplit_once('.')
                    .ok_or_else(|| GuestDllError::InvalidForwarder(forwarder.clone()))?;
                let mut forward_module = normalize_module(forward_module)
                    .map_err(|_| GuestDllError::InvalidForwarder(forwarder.clone()))?;
                if forward_symbol.is_empty() {
                    return Err(GuestDllError::InvalidForwarder(forwarder.clone()));
                }
                if let Some(namespace) = api_set {
                    let lower = forward_module.to_ascii_lowercase();
                    if lower.starts_with("api-ms-win-") || lower.starts_with("ext-ms-win-") {
                        forward_module = normalize_module(namespace
                            .resolve(&forward_module, Some(module_name))
                            .map_err(GuestDllError::ApiSet)?)
                            .map_err(|_| GuestDllError::InvalidForwarder(forwarder.clone()))?;
                    }
                }
                self.resolve_inner(&forward_module, forward_symbol, visited, depth + 1, api_set)
            }
        }
    }

    /// Resolve imports after translating API-set contract names through a
    /// caller-supplied Windows API-set v6 namespace. The selected host DLL must
    /// already be registered; this does not locate, map, or load DLL files.
    pub fn resolve_imports_with_api_set(
        &self,
        imports: &[PeImport],
        namespace: &ApiSetNamespaceV6,
        importing_module: Option<&str>,
    ) -> Result<BTreeMap<String, u64>, GuestDllError> {
        let mut resolved = BTreeMap::new();
        for import in imports {
            let lower = import.dll.to_ascii_lowercase();
            let dll = if lower.starts_with("api-ms-win-") || lower.starts_with("ext-ms-win-") {
                namespace.resolve(&import.dll, importing_module)
                    .map_err(GuestDllError::ApiSet)?.to_owned()
            } else {
                import.dll.clone()
            };
            let address = match &import.symbol {
                crate::pe_image::ImportedSymbol::Name { name, .. } =>
                    self.resolve_name_with_api_set(&dll, name, namespace)?,
                crate::pe_image::ImportedSymbol::Ordinal(ordinal) =>
                    self.resolve_ordinal_with_api_set(&dll, u32::from(*ordinal), namespace)?,
            };
            resolved.insert(import_key(import), address);
        }
        Ok(resolved)
    }

    /// Resolve an export using the API-set namespace reached through the
    /// guest process's PEB ApiSetMap pointer.
    pub fn resolve_name_from_peb(
        &self,
        module: &str,
        name: &str,
        peb_base: u64,
        memory: &GuestMemory,
    ) -> Result<u64, GuestDllError> {
        let namespace = read_api_set_namespace_from_peb(peb_base, memory)
            .map_err(GuestDllError::Peb)?;
        self.resolve_name_with_api_set(module, name, &namespace)
    }

    /// Resolve a complete PE import list using the API-set namespace found
    /// through the guest PEB. DLL files must still be loaded and registered.
    pub fn resolve_imports_from_peb(
        &self,
        imports: &[PeImport],
        peb_base: u64,
        memory: &GuestMemory,
        importing_module: Option<&str>,
    ) -> Result<BTreeMap<String, u64>, GuestDllError> {
        let namespace = read_api_set_namespace_from_peb(peb_base, memory)
            .map_err(GuestDllError::Peb)?;
        self.resolve_imports_with_api_set(imports, &namespace, importing_module)
    }

    /// Build a complete import-key to guest-address map. Any missing dependency
    /// or export rejects the whole map; callers can then bind normal and delay IATs atomically.
    pub fn resolve_imports(&self, imports: &[PeImport]) -> Result<BTreeMap<String, u64>, GuestDllError> {
        let mut resolved = BTreeMap::new();
        for import in imports {
            let address = match &import.symbol {
                crate::pe_image::ImportedSymbol::Name { name, .. } => self.resolve_name(&import.dll, name)?,
                crate::pe_image::ImportedSymbol::Ordinal(ordinal) => self.resolve_ordinal(&import.dll, u32::from(*ordinal))?,
            };
            resolved.insert(import_key(import), address);
        }
        Ok(resolved)
    }
}

fn read_guest_ansi_z(pointer: u64, memory: &GuestMemory) -> Result<Vec<u8>, GuestDllError> {
    if pointer == 0 { return Err(GuestDllError::InvalidGuestModuleString); }
    let mut bytes = Vec::new();
    for offset in 0..32_768u64 {
        let address = pointer.checked_add(offset).ok_or(GuestDllError::AddressOverflow)?;
        let byte = memory.read(address, 1).map_err(GuestDllError::GuestMemory)?[0];
        if byte == 0 {
            if bytes.is_empty() { return Err(GuestDllError::InvalidGuestModuleString); }
            return Ok(bytes);
        }
        bytes.push(byte);
    }
    Err(GuestDllError::InvalidGuestModuleString)
}

fn read_guest_utf16_z(pointer: u64, memory: &GuestMemory) -> Result<Vec<u16>, GuestDllError> {
    if pointer == 0 || pointer % 2 != 0 { return Err(GuestDllError::InvalidGuestModuleString); }
    let mut units = Vec::new();
    for index in 0..16_384u64 {
        let offset = index.checked_mul(2).ok_or(GuestDllError::AddressOverflow)?;
        let address = pointer.checked_add(offset).ok_or(GuestDllError::AddressOverflow)?;
        let bytes = memory.read(address, 2).map_err(GuestDllError::GuestMemory)?;
        let unit = u16::from_le_bytes([bytes[0], bytes[1]]);
        if unit == 0 {
            if units.is_empty() { return Err(GuestDllError::InvalidGuestModuleString); }
            return Ok(units);
        }
        units.push(unit);
    }
    Err(GuestDllError::InvalidGuestModuleString)
}

fn normalize_module(name: &str) -> Result<String, GuestDllError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.contains('/') || trimmed.contains('\\') || trimmed.contains('\0') {
        return Err(GuestDllError::InvalidModuleName);
    }
    let lower = trimmed.to_ascii_lowercase();
    Ok(if lower.rsplit_once('.').map_or(false, |(_, ext)| ext == "dll" || ext == "exe") {
        lower
    } else {
        format!("{lower}.dll")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pe_exports::ExportTarget;
    use std::collections::BTreeMap;

    fn exports(entries: &[(&str, u32)], ordinals: &[(u32, ExportTarget)]) -> PeExportTable {
        PeExportTable {
            ordinal_base: 1,
            by_name: entries.iter().map(|(name, rva)| ((*name).to_owned(), ExportTarget::ImageRva(*rva))).collect(),
            by_ordinal: ordinals.iter().cloned().collect(),
        }
    }

    #[test]
    fn resolves_guest_export_by_name_ordinal_and_forwarder() {
        let mut registry = GuestDllRegistry::new(8);
        registry.register_module("KERNELBASE", 0x7000_0000, 0x10000,
            exports(&[("Sleep", 0x1200)], &[(1, ExportTarget::ImageRva(0x1200))])).unwrap();
        let mut kernel32 = exports(&[], &[(7, ExportTarget::Forwarder("KERNELBASE.Sleep".into()))]);
        kernel32.by_name.insert("Sleep".into(), ExportTarget::Forwarder("KERNELBASE.Sleep".into()));
        registry.register_module("kernel32.dll", 0x7100_0000, 0x10000, kernel32).unwrap();
        assert_eq!(registry.resolve_name("KERNEL32", "Sleep"), Ok(0x7000_1200));
        assert_eq!(registry.resolve_ordinal("kernel32.dll", 7), Ok(0x7000_1200));
    }

    #[test]
    fn rejects_missing_modules_forwarder_cycles_and_out_of_range_exports() {
        let mut registry = GuestDllRegistry::new(4);
        let mut cyc = exports(&[], &[(1, ExportTarget::Forwarder("B.Func".into()))]);
        cyc.by_name.insert("Func".into(), ExportTarget::Forwarder("B.Func".into()));
        registry.register_module("A", 0x1000, 0x1000, cyc).unwrap();
        let mut b = exports(&[], &[(1, ExportTarget::Forwarder("A.Func".into()))]);
        b.by_name.insert("Func".into(), ExportTarget::Forwarder("A.Func".into()));
        registry.register_module("B", 0x3000, 0x1000, b).unwrap();
        assert!(matches!(registry.resolve_name("A", "Func"), Err(GuestDllError::ForwarderCycle(_))));
        assert!(matches!(registry.resolve_name("missing", "Func"), Err(GuestDllError::UnknownModule(_))));
        let mut bad = exports(&[], &[(1, ExportTarget::ImageRva(0x2000))]);
        bad.by_name.insert("Bad".into(), ExportTarget::ImageRva(0x2000));
        registry.register_module("C", 0x5000, 0x1000, bad).unwrap();
        assert_eq!(registry.resolve_name("C", "Bad"), Err(GuestDllError::InvalidImageRange));
    }
    #[test]
    fn resolves_api_set_contracts_inside_forwarded_exports() {
        fn put32(bytes: &mut [u8], at: usize, value: u32) {
            bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
        fn append_utf16(bytes: &mut Vec<u8>, value: &str) -> (u32, u32) {
            let offset = bytes.len() as u32;
            for unit in value.encode_utf16() {
                bytes.extend_from_slice(&unit.to_le_bytes());
            }
            (offset, bytes.len() as u32 - offset)
        }

        let mut blob = vec![0u8; 72];
        put32(&mut blob, 0, 6);
        put32(&mut blob, 12, 1);
        put32(&mut blob, 16, 28);
        let (contract, contract_len) = append_utf16(&mut blob, "api-ms-win-core-file-l1-1-0");
        let (host, host_len) = append_utf16(&mut blob, "kernelbase.dll");
        let size = blob.len() as u32;
        put32(&mut blob, 4, size);
        put32(&mut blob, 32, contract);
        put32(&mut blob, 36, contract_len);
        put32(&mut blob, 40, contract_len);
        put32(&mut blob, 44, 52);
        put32(&mut blob, 48, 1);
        put32(&mut blob, 64, host);
        put32(&mut blob, 68, host_len);
        let namespace = ApiSetNamespaceV6::parse(&blob).unwrap();

        let mut registry = GuestDllRegistry::new(8);
        let mut source = exports(&[], &[]);
        source.by_name.insert(
            "Open".into(),
            ExportTarget::Forwarder("api-ms-win-core-file-l1-1-0.Open".into()),
        );
        registry.register_module("source.dll", 0x1000, 0x1000, source).unwrap();
        registry.register_module(
            "kernelbase.dll",
            0x3000,
            0x1000,
            exports(&[("Open", 0x240)], &[]),
        ).unwrap();

        assert_eq!(
            registry.resolve_name_with_api_set("source.dll", "Open", &namespace),
            Ok(0x3240),
        );
    }

    #[test]
    fn resolves_forwarded_api_set_export_via_guest_peb_mapping() {
        use crate::guest_memory::GuestMemoryAccess;
        use crate::guest_peb::GuestPebManager;

        fn put32(bytes: &mut [u8], at: usize, value: u32) {
            bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
        fn append_utf16(bytes: &mut Vec<u8>, value: &str) -> (u32, u32) {
            let offset = bytes.len() as u32;
            for unit in value.encode_utf16() { bytes.extend_from_slice(&unit.to_le_bytes()); }
            (offset, bytes.len() as u32 - offset)
        }
        let mut blob = vec![0u8; 72];
        put32(&mut blob, 0, 6);
        put32(&mut blob, 12, 1);
        put32(&mut blob, 16, 28);
        let (contract, contract_len) = append_utf16(&mut blob, "api-ms-win-core-file-l1-1-0");
        let (host, host_len) = append_utf16(&mut blob, "kernelbase.dll");
        let size = blob.len() as u32;
        put32(&mut blob, 4, size);
        put32(&mut blob, 32, contract);
        put32(&mut blob, 36, contract_len);
        put32(&mut blob, 40, contract_len);
        put32(&mut blob, 44, 52);
        put32(&mut blob, 48, 1);
        put32(&mut blob, 64, host);
        put32(&mut blob, 68, host_len);

        let mut memory = GuestMemory::new();
        let mut pebs = GuestPebManager::new();
        pebs.create_process(8, 0x10000, 0x20000, &blob, &mut memory).unwrap();

        let mut registry = GuestDllRegistry::new(8);
        let mut source = exports(&[], &[]);
        source.by_name.insert(
            "Open".into(),
            ExportTarget::Forwarder("api-ms-win-core-file-l1-1-0.Open".into()),
        );
        registry.register_module("source.dll", 0x4000, 0x1000, source).unwrap();
        registry.register_module(
            "kernelbase.dll", 0x6000, 0x1000,
            exports(&[("Open", 0x180)], &[]),
        ).unwrap();
        assert_eq!(
            registry.resolve_name_from_peb("source.dll", "Open", 0x10000, &memory),
            Ok(0x6180),
        );
        assert_eq!(memory.access(0x20000), Ok(GuestMemoryAccess::READ_ONLY));
    }

    #[test]
    fn invokes_registered_guest_dll_entry_point_through_dispatcher() {
        use crate::dispatcher::{DispatchStop, GuestProgram};
        use crate::guest_memory::{GuestMemory, GuestMemoryAccess};
        use crate::guest_stack::GuestStack;
        use crate::guest_thread::GuestThreadContext;
        let mut registry = GuestDllRegistry::new(4);
        registry.register_module("module.dll", 0x7000, 0x2000, exports(&[], &[])).unwrap();
        registry.set_entry_point("module", Some(0x7100)).unwrap();
        assert_eq!(registry.entry_point("module.dll"), Ok(Some(0x7100)));
        let mut program = GuestProgram::new();
        program.add_region(0x7100, vec![0xB8, 1, 0, 0, 0, 0xC3]).unwrap();
        let mut memory = GuestMemory::new();
        memory.map(0x7000, 0x2000, GuestMemoryAccess::READ_EXECUTE, &[]).unwrap();
        memory.map(0x9000, 0x1000, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        let mut thread = GuestThreadContext::new(0x5000, GuestStack::new(0x9000, 0x1000, 0xA000).unwrap(), 1, 1);
        let result = registry.invoke_entry_point("module", &program, &mut thread, &mut memory, 1, 0, 8).unwrap().unwrap();
        assert_eq!(result, (DispatchStop::ExternalTarget { target: 0xFFFF_FFFF_FFFF_FFF0, steps: 2 }, true));
        assert_eq!(thread.rip, 0x5000);
    }

    #[test]
    fn resolves_get_proc_address_and_module_handle_for_registered_modules() {
        let mut registry = GuestDllRegistry::new(8);
        registry.register_module("sample", 0x8000, 0x1000,
            exports(&[("Open", 0x200)], &[(1, ExportTarget::ImageRva(0x200))])).unwrap();
        assert_eq!(registry.module_handle("SAMPLE.dll"), Ok(0x8000));
        assert_eq!(registry.get_proc_address(0x8000, "Open"), Ok(0x8200));
        assert_eq!(registry.get_proc_address_ordinal(0x8000, 1), Ok(0x8200));
        assert!(matches!(registry.get_proc_address(0x9000, "Open"), Err(GuestDllError::UnknownModule(_))));
    }

    #[test]
    fn reads_get_proc_address_name_and_ordinal_from_guest_memory() {
        use crate::guest_memory::GuestMemoryAccess;
        let mut registry = GuestDllRegistry::new(4);
        registry.register_module("sample", 0xA000, 0x1000,
            exports(&[("Open", 0x200)], &[(1, ExportTarget::ImageRva(0x200))])).unwrap();
        let mut memory = GuestMemory::new();
        memory.map(0xB0000, 16, GuestMemoryAccess::READ_ONLY, b"Open\0").unwrap();
        assert_eq!(registry.get_proc_address_from_guest(0xA000, 0xB0000, &memory), Ok(0xA200));
        assert_eq!(registry.get_proc_address_from_guest(0xA000, 1, &memory), Ok(0xA200));
    }


    #[test]
    fn get_module_handle_reads_bounded_ansi_and_utf16_names() {
        let mut registry = GuestDllRegistry::new(8);
        registry.register_module("kernel32.dll", 0x7100_0000, 0x10000,
            exports(&[("Sleep", 0x1200)], &[])).unwrap();
        let mut memory = GuestMemory::new();
        memory.map(0x20_000, 0x1000,
            crate::guest_memory::GuestMemoryAccess { read: true, write: true, execute: false }, &[]).unwrap();
        memory.write(0x20_100, b"KERNEL32.DLL\0").unwrap();
        let wide: Vec<u8> = "kernel32.dll".encode_utf16().flat_map(u16::to_le_bytes).chain([0, 0]).collect();
        memory.write(0x20_200, &wide).unwrap();
        assert_eq!(registry.get_module_handle_a_from_guest(0x20_100, &memory), Ok(0x7100_0000));
        assert_eq!(registry.get_module_handle_w_from_guest(0x20_200, &memory), Ok(0x7100_0000));
        assert_eq!(registry.get_module_handle_a_from_guest(0, &memory), Err(GuestDllError::InvalidGuestModuleString));
    }

    #[test]
    fn module_reference_counts_remove_only_registry_metadata_at_zero() {
        let mut registry = GuestDllRegistry::new(8);
        registry.register_module("kernel32", 0x7100_0000, 0x10000,
            exports(&[("Sleep", 0x1200)], &[])).unwrap();
        assert_eq!(registry.acquire_module("KERNEL32.DLL"), Ok(2));
        let (remaining, removed) = registry.release_module_reference("kernel32").unwrap();
        assert_eq!(remaining, 1);
        assert!(removed.is_none());
        let (remaining, removed) = registry.release_module_reference("kernel32.dll").unwrap();
        assert_eq!(remaining, 0);
        assert_eq!(removed.unwrap().reference_count, 0);
        assert_eq!(registry.module_count(), 0);
    }

}
