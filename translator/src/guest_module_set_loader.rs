//! Two-phase guest PE module-set loader.
//!
//! Phase one validates the dependency closure and registers every known image's
//! exports before any IAT is bound. Phase two maps images in dependency-first
//! order. This permits forward references and DLL cycles without publishing
//! partially resolved IATs. It is still a loader foundation: it does not run
//! TLS callbacks, DllMain, process startup, or guest code.
use std::collections::{BTreeMap, BTreeSet};

use crate::guest_dependency_graph::{DependencyGraphError, GuestDependencyGraph};
use crate::guest_dll_registry::{GuestDllError, GuestDllRegistry};
use crate::guest_memory::{GuestMemory, GuestMemoryError};
use crate::guest_unwind::{GuestUnwindError, GuestUnwindRegistry};
use crate::pe_image::{map_pe64_image, read_pe_data_directory, PeImageError};
use crate::import_plan::import_key;
use crate::win32_imports::Win32ImportRegistry;
use crate::tls_runtime::{build_tls_thread_template, TlsRuntimeError, TlsThreadTemplate};
use crate::guest_pe_loader::{
    load_pe_into_guest_with_dlls_at, unload_pe_from_guest, GuestLoadedPeWithDlls,
    GuestPeLoadError,
};
use crate::win32_services::{ServiceError, Win32MemoryServices};
use crate::win32_imports::DEFAULT_GUEST_THUNK_BASE;

#[derive(Debug, Clone, Copy)]
pub struct GuestModuleFile<'a> {
    pub name: &'a str,
    pub bytes: &'a [u8],
    pub guest_base: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuestModuleSetLoadError {
    DependencyGraph(DependencyGraphError),
    GuestDll(GuestDllError),
    GuestPe(GuestPeLoadError),
    MissingRoot(String),
    MissingImage(String),
    DuplicateImage(String),
    DuplicateBase(u64),
    InvalidModuleName(String),
    RollbackFailed(GuestMemoryError),
    InvalidImageSize(String),
    AddressRangeOverflow,
    NoGuestAddressSpace,
    PeImage(PeImageError),
    Tls(TlsRuntimeError),
    Win32Services(ServiceError),
    Unwind(GuestUnwindError),
    ImportPreflight { module: String, error: GuestDllError },
}

impl From<DependencyGraphError> for GuestModuleSetLoadError {
    fn from(value: DependencyGraphError) -> Self { Self::DependencyGraph(value) }
}
impl From<PeImageError> for GuestModuleSetLoadError { fn from(value: PeImageError) -> Self { Self::PeImage(value) } }
impl From<TlsRuntimeError> for GuestModuleSetLoadError { fn from(value: TlsRuntimeError) -> Self { Self::Tls(value) } }
impl From<GuestDllError> for GuestModuleSetLoadError {
    fn from(value: GuestDllError) -> Self { Self::GuestDll(value) }
}
impl From<GuestPeLoadError> for GuestModuleSetLoadError {
    fn from(value: GuestPeLoadError) -> Self { Self::GuestPe(value) }
}
impl From<GuestUnwindError> for GuestModuleSetLoadError {
    fn from(value: GuestUnwindError) -> Self { Self::Unwind(value) }
}
impl From<ServiceError> for GuestModuleSetLoadError {
    fn from(value: ServiceError) -> Self { Self::Win32Services(value) }
}

/// Per-module classification of normal and delay-load imports.
/// Unresolved names remain explicit; this report never fabricates API stubs.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GuestModuleImportAudit {
    pub module_name: String,
    pub normal_import_count: usize,
    pub delay_import_count: usize,
    pub win32_supported: Vec<String>,
    pub guest_dll_resolved: Vec<String>,
    pub unresolved: Vec<String>,
}

impl GuestModuleImportAudit {
    pub fn is_complete(&self) -> bool { self.unresolved.is_empty() }
    pub fn total_imports(&self) -> usize {
        self.normal_import_count + self.delay_import_count
    }
}

#[derive(Debug)]
pub struct LoadedGuestModule {
    pub name: String,
    pub loaded: GuestLoadedPeWithDlls,
    /// Stable module identity within this set; used by the process TLS manager.
    pub module_id: u64,
    /// Parsed from the relocated image before the source bytes are discarded.
    pub tls_template: Option<TlsThreadTemplate>,
}

#[derive(Debug)]
pub struct LoadedGuestModuleSet {
    /// Dependency-first module order; the executable root is normally last.
    pub load_order: Vec<String>,
    /// Cyclic dependency edges discovered during planning.
    pub cycle_edges: Vec<(String, String)>,
    pub modules: Vec<LoadedGuestModule>,
    /// Must remain alive while guest code can call the registered DLL exports.
    pub dll_registry: GuestDllRegistry,
    /// One process-wide dispatcher table containing collision-free per-module
    /// Win32 thunk addresses. It must live as long as guest execution.
    pub win32_services: Win32MemoryServices,
    /// Validated .pdata/.xdata metadata retained for process exception dispatch.
    pub unwind_registry: GuestUnwindRegistry,
}

/// Load a complete supplied dependency closure as one rollback-capable
/// transaction. System DLLs may be absent from the input only when every imported
/// symbol from them is covered by the checked Win32 bridge allowlist. Any
/// unresolved import fails closed and all mappings made by this transaction
/// are removed before returning the error.
pub fn load_dependency_closure(
    graph: &GuestDependencyGraph,
    roots: &[&str],
    files: &[GuestModuleFile<'_>],
    memory: &mut GuestMemory,
    max_exports_per_module: usize,
) -> Result<LoadedGuestModuleSet, GuestModuleSetLoadError> {
    let plan = graph.plan(roots)?;
    if let Some((_, missing_root)) = plan.missing_modules.iter()
        .find(|(importer, _)| importer == "<root>") {
        return Err(GuestModuleSetLoadError::MissingRoot(missing_root.clone()));
    }

    let mut by_name = BTreeMap::new();
    let mut bases = BTreeSet::new();
    for file in files {
        let key = normalize_module_name(file.name)?;
        if by_name.insert(key.clone(), file).is_some() {
            return Err(GuestModuleSetLoadError::DuplicateImage(key));
        }
        if !bases.insert(file.guest_base) {
            return Err(GuestModuleSetLoadError::DuplicateBase(file.guest_base));
        }
    }

    let mut ordered_files = Vec::with_capacity(plan.load_order.len());
    for name in &plan.load_order {
        let file = by_name.get(name)
            .ok_or_else(|| GuestModuleSetLoadError::MissingImage(name.clone()))?;
        ordered_files.push(*file);
    }

    // Register every known export table first. No guest pages are mapped yet.
    // This permits mutually dependent DLLs to resolve each other's imports.
    let mut dll_registry = GuestDllRegistry::new(32);
    for file in &ordered_files {
        dll_registry.register_pe_file_exports(
            file.name, file.bytes, file.guest_base, max_exports_per_module,
        )?;
    }

    // Resolve the complete static import closure for every image before the
    // first guest page is committed. This catches a missing export in a late
    // dependency without relying on map-then-rollback as the first validation.
    // Built-in services and registered guest exports follow the same precedence
    // as the actual loader; delay imports are included, not silently skipped.
    for (module_position, file) in ordered_files.iter().enumerate() {
        let mapped = map_pe64_image(file.bytes, file.guest_base)?;
        let imports: Vec<_> = mapped.imports.iter()
            .chain(mapped.delay_imports.iter()).cloned().collect();
        let thunk_base = DEFAULT_GUEST_THUNK_BASE
            .checked_add((module_position as u64).checked_mul(0x1000_0000)
                .ok_or(GuestModuleSetLoadError::AddressRangeOverflow)?)
            .ok_or(GuestModuleSetLoadError::AddressRangeOverflow)?;
        let report = audit_module_imports(
            file.name, &mapped.imports, &mapped.delay_imports, &dll_registry, thunk_base,
        )?;
        if let Some(key) = report.unresolved.first() {
            if let Some(import) = imports.iter().find(|import| import_key(import) == *key) {
                dll_registry.resolve_imports(std::slice::from_ref(import)).map_err(|error|
                    GuestModuleSetLoadError::ImportPreflight {
                        module: report.module_name.clone(),
                        error,
                    })?;
            }
        }
    }

    // Validate and retain every TLS template before mapping any image. A malformed
    // TLS directory therefore cannot leak a partially mapped dependency closure.
    let mut tls_templates = Vec::with_capacity(ordered_files.len());
    let mut unwind_registry = GuestUnwindRegistry::new();
    for (module_position, file) in ordered_files.iter().enumerate() {
        // Map once during preflight so both TLS and x64 exception metadata are
        // validated before the first guest page is committed.
        let mapped = map_pe64_image(file.bytes, file.guest_base)?;
        let (tls_rva, tls_size) = read_pe_data_directory(file.bytes, 9)?;
        let template = if tls_rva == 0 && tls_size == 0 {
            None
        } else {
            if tls_rva == 0 || tls_size < 40 {
                return Err(GuestModuleSetLoadError::Tls(TlsRuntimeError::InvalidRawDataRange));
            }
            build_tls_thread_template(
                &mapped.image, file.guest_base, tls_rva,
                u32::try_from(module_position + 1)
                    .map_err(|_| GuestModuleSetLoadError::AddressRangeOverflow)?,
                128, 1024 * 1024,
            )?
        };
        tls_templates.push(template);

        // Register every module's x64 runtime-function table before mapping any
        // module. Empty .pdata is valid for leaf-only/no-unwind images.
        if !mapped.runtime_functions.is_empty() {
            let mut pdata = Vec::with_capacity(mapped.runtime_functions.len() * 12);
            for function in &mapped.runtime_functions {
                pdata.extend_from_slice(&function.begin_rva.to_le_bytes());
                pdata.extend_from_slice(&function.end_rva.to_le_bytes());
                pdata.extend_from_slice(&function.unwind_info_rva.to_le_bytes());
            }
            let (pdata_rva, pdata_size) = read_pe_data_directory(file.bytes, 3)?;
            if pdata_rva == 0 || u64::from(pdata_size) < pdata.len() as u64 {
                return Err(GuestModuleSetLoadError::Unwind(GuestUnwindError::InvalidTable));
            }
            unwind_registry.register_module_at(
                (module_position as u64) + 1,
                file.guest_base,
                &mapped.image,
                pdata_rva,
                &pdata,
                mapped.runtime_functions.len(),
                256,
            )?;
        }
    }

    let mut loaded_modules: Vec<LoadedGuestModule> = Vec::with_capacity(ordered_files.len());
    let mut win32_services = Win32MemoryServices::new();
    for (module_position, (file, tls_template)) in
        ordered_files.into_iter().zip(tls_templates.into_iter()).enumerate()
    {
        // Reserve a separate 256 MiB thunk-address window per module. This
        // prevents identical import names in different DLLs from aliasing.
        let thunk_base = DEFAULT_GUEST_THUNK_BASE
            .checked_add((module_position as u64).checked_mul(0x1000_0000)
                .ok_or(GuestModuleSetLoadError::AddressRangeOverflow)?)
            .ok_or(GuestModuleSetLoadError::AddressRangeOverflow)?;
        match load_pe_into_guest_with_dlls_at(
            file.bytes, file.guest_base, memory, &dll_registry, thunk_base,
        ) {
            Ok(loaded) => {
                // A process-wide thunk collision is a load-transaction failure:
                // remove the just-mapped image as well as every earlier module.
                if let Err(error) = win32_services.merge_from(loaded.win32_imports.services()) {
                    let mut rollback_failure =
                        unload_pe_from_guest(&loaded.image, memory).err();
                    for module in loaded_modules.iter().rev() {
                        if let Err(rollback_error) =
                            unload_pe_from_guest(&module.loaded.image, memory)
                        {
                            if rollback_failure.is_none() {
                                rollback_failure = Some(rollback_error);
                            }
                        }
                    }
                    if let Some(rollback_error) = rollback_failure {
                        return Err(GuestModuleSetLoadError::RollbackFailed(rollback_error));
                    }
                    return Err(GuestModuleSetLoadError::Win32Services(error));
                }
                loaded_modules.push(LoadedGuestModule {
                    name: normalize_module_name(file.name)?,
                    loaded,
                    module_id: (module_position as u64) + 1,
                    tls_template,
                });
            },
            Err(error) => {
                let mut rollback_failure = None;
                for module in loaded_modules.iter().rev() {
                    if let Err(rollback_error) = unload_pe_from_guest(&module.loaded.image, memory) {
                        if rollback_failure.is_none() {
                            rollback_failure = Some(rollback_error);
                        }
                    }
                }
                if let Some(rollback_error) = rollback_failure {
                    return Err(GuestModuleSetLoadError::RollbackFailed(rollback_error));
                }
                return Err(GuestModuleSetLoadError::GuestPe(error));
            }
        }
    }

    Ok(LoadedGuestModuleSet {
        load_order: plan.load_order,
        cycle_edges: plan.cycle_edges,
        modules: loaded_modules,
        dll_registry,
        win32_services,
        unwind_registry,
    })
}

/// Classify normal and delay imports without mapping an image or changing its IAT.
pub fn audit_module_imports(
    module_name: &str,
    normal_imports: &[crate::pe_image::PeImport],
    delay_imports: &[crate::pe_image::PeImport],
    dll_registry: &GuestDllRegistry,
    thunk_base: u64,
) -> Result<GuestModuleImportAudit, GuestModuleSetLoadError> {
    let imports: Vec<_> = normal_imports.iter().chain(delay_imports.iter()).cloned().collect();
    let builtins = Win32ImportRegistry::build_supported_at(&imports, thunk_base)
        .map_err(|error| GuestModuleSetLoadError::GuestPe(
            GuestPeLoadError::Win32Imports(error)))?;
    let mut report = GuestModuleImportAudit {
        module_name: normalize_module_name(module_name)
            .unwrap_or_else(|_| module_name.to_ascii_lowercase()),
        normal_import_count: normal_imports.len(),
        delay_import_count: delay_imports.len(),
        ..GuestModuleImportAudit::default()
    };
    let mut win32 = BTreeSet::new();
    let mut guest = BTreeSet::new();
    let mut unresolved = BTreeSet::new();
    for import in &imports {
        let key = import_key(import);
        if builtins.bindings().contains_key(&key) {
            win32.insert(key);
        } else if dll_registry.resolve_imports(std::slice::from_ref(import)).is_ok() {
            guest.insert(key);
        } else {
            unresolved.insert(key);
        }
    }
    report.win32_supported = win32.into_iter().collect();
    report.guest_dll_resolved = guest.into_iter().collect();
    report.unresolved = unresolved.into_iter().collect();
    Ok(report)
}

/// Validate one module's normal and delay imports without binding its IAT
/// or mutating guest memory. The same Win32-first, guest-export-second policy
/// is used by the mapping path.
fn preflight_module_imports(
    module_name: &str,
    imports: &[crate::pe_image::PeImport],
    dll_registry: &GuestDllRegistry,
    thunk_base: u64,
) -> Result<(), GuestModuleSetLoadError> {
    let report = audit_module_imports(module_name, imports, &[], dll_registry, thunk_base)?;
    if let Some(key) = report.unresolved.first() {
        if let Some(import) = imports.iter().find(|import| import_key(import) == *key) {
            dll_registry.resolve_imports(std::slice::from_ref(import)).map_err(|error|
                GuestModuleSetLoadError::ImportPreflight {
                    module: report.module_name.clone(),
                    error,
                })?;
        }
    }
    Ok(())
}

/// Unmap a successfully loaded module set in reverse dependency order.
/// The caller must first stop all guest threads and complete detach callbacks.
pub fn unload_dependency_closure(
    loaded: LoadedGuestModuleSet,
    memory: &mut GuestMemory,
) -> Result<(), GuestMemoryError> {
    let mut first_error = None;
    for module in loaded.modules.iter().rev() {
        if let Err(error) = unload_pe_from_guest(&module.loaded.image, memory) {
            if first_error.is_none() {
                first_error = Some(error);
            }
        }
    }
    match first_error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

fn normalize_module_name(name: &str) -> Result<String, GuestModuleSetLoadError> {
    let value = name.trim();
    if value.is_empty() || value.contains('/') || value.contains('\\') || value.contains('\0') {
        return Err(GuestModuleSetLoadError::InvalidModuleName(value.to_owned()));
    }
    let lower = value.to_ascii_lowercase();
    Ok(if lower.ends_with(".dll") || lower.ends_with(".exe") {
        lower
    } else {
        format!("{lower}.dll")
    })
}


/// PE input before the runtime assigns a guest virtual address.
#[derive(Debug, Clone, Copy)]
pub struct GuestModuleSource<'a> {
    pub name: &'a str,
    pub bytes: &'a [u8],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestModuleAddress {
    pub name: String,
    pub base: u64,
    pub image_size: u64,
    pub reserved_size: u64,
    pub used_preferred_base: bool,
}

pub const DEFAULT_GUEST_MODULE_BASE: u64 = 0x0000_0001_0000_0000;
pub const GUEST_MODULE_ADDRESS_LIMIT: u64 = 0x0000_7FFF_FFFF_FFFF;
const GUEST_MODULE_GRANULARITY: u64 = 0x1_0000;

/// Plan deterministic, non-overlapping guest image ranges. Preferred PE bases
/// are preserved when available; collisions are assigned first-fit ranges from
/// fallback_base. This performs metadata parsing only and changes no memory.
pub fn plan_guest_module_addresses(
    graph: &GuestDependencyGraph,
    roots: &[&str],
    files: &[GuestModuleSource<'_>],
    fallback_base: u64,
) -> Result<Vec<GuestModuleAddress>, GuestModuleSetLoadError> {
    use crate::pe_image::{map_pe64_image, preferred_image_base};

    let plan = graph.plan(roots)?;
    if let Some((_, missing_root)) = plan.missing_modules.iter()
        .find(|(importer, _)| importer == "<root>") {
        return Err(GuestModuleSetLoadError::MissingRoot(missing_root.clone()));
    }
    let mut by_name = BTreeMap::new();
    for file in files {
        let key = normalize_module_name(file.name)?;
        if by_name.insert(key.clone(), file).is_some() {
            return Err(GuestModuleSetLoadError::DuplicateImage(key));
        }
    }
    let mut reserved = Vec::<(u64, u64)>::new();
    let mut fallback_cursor = align_module_address(fallback_base)?;
    let mut output = Vec::with_capacity(plan.load_order.len());

    for name in &plan.load_order {
        let file = by_name.get(name)
            .ok_or_else(|| GuestModuleSetLoadError::MissingImage(name.clone()))?;
        let preferred = preferred_image_base(file.bytes)
            .map_err(DependencyGraphError::InvalidPe)?;
        let parsed = map_pe64_image(file.bytes, preferred)
            .map_err(DependencyGraphError::InvalidPe)?;
        let image_size = u64::from(parsed.size_of_image);
        if image_size == 0 {
            return Err(GuestModuleSetLoadError::InvalidImageSize(name.clone()));
        }
        let reserved_size = align_module_size(image_size)?;
        let preferred_end = preferred.checked_add(reserved_size)
            .ok_or(GuestModuleSetLoadError::AddressRangeOverflow)?;
        let preferred_available = preferred != 0
            && preferred % GUEST_MODULE_GRANULARITY == 0
            && preferred_end <= GUEST_MODULE_ADDRESS_LIMIT
            && !overlaps_any(preferred, preferred_end, &reserved);

        let (base, used_preferred_base) = if preferred_available {
            (preferred, true)
        } else {
            let mut candidate = fallback_cursor;
            loop {
                let end = candidate.checked_add(reserved_size)
                    .ok_or(GuestModuleSetLoadError::AddressRangeOverflow)?;
                if end > GUEST_MODULE_ADDRESS_LIMIT {
                    return Err(GuestModuleSetLoadError::NoGuestAddressSpace);
                }
                if !overlaps_any(candidate, end, &reserved) {
                    fallback_cursor = align_module_address(end)?;
                    break (candidate, false);
                }
                let next = reserved.iter()
                    .filter(|(start, stop)| candidate < *stop && *start < end)
                    .map(|(_, stop)| *stop)
                    .max()
                    .unwrap_or(end);
                candidate = align_module_address(next)?;
            }
        };
        let end = base.checked_add(reserved_size)
            .ok_or(GuestModuleSetLoadError::AddressRangeOverflow)?;
        reserved.push((base, end));
        output.push(GuestModuleAddress {
            name: name.clone(),
            base,
            image_size,
            reserved_size,
            used_preferred_base,
        });
    }
    Ok(output)
}

/// Address-planned convenience entry point. It still fails closed on missing
/// imports or unsupported Win32 APIs and does not invoke TLS/DllMain or execute
/// the process entry point.
pub fn load_dependency_closure_auto(
    graph: &GuestDependencyGraph,
    roots: &[&str],
    files: &[GuestModuleSource<'_>],
    memory: &mut GuestMemory,
    max_exports_per_module: usize,
    fallback_base: u64,
) -> Result<(LoadedGuestModuleSet, Vec<GuestModuleAddress>), GuestModuleSetLoadError> {
    let addresses = plan_guest_module_addresses(graph, roots, files, fallback_base)?;
    let mut by_name: BTreeMap<String, &GuestModuleSource<'_>> = BTreeMap::new();
    for file in files {
        by_name.insert(normalize_module_name(file.name)?, file);
    }
    let mapped_inputs: Vec<GuestModuleFile<'_>> = addresses.iter().map(|address| {
        let source = by_name.get(&address.name)
            .ok_or_else(|| GuestModuleSetLoadError::MissingImage(address.name.clone()))?;
        Ok(GuestModuleFile {
            name: source.name,
            bytes: source.bytes,
            guest_base: address.base,
        })
    }).collect::<Result<_, GuestModuleSetLoadError>>()?;
    let loaded = load_dependency_closure(
        graph, roots, &mapped_inputs, memory, max_exports_per_module,
    )?;
    Ok((loaded, addresses))
}

fn align_module_address(value: u64) -> Result<u64, GuestModuleSetLoadError> {
    value.checked_add(GUEST_MODULE_GRANULARITY - 1)
        .map(|aligned| aligned & !(GUEST_MODULE_GRANULARITY - 1))
        .ok_or(GuestModuleSetLoadError::AddressRangeOverflow)
}

fn align_module_size(value: u64) -> Result<u64, GuestModuleSetLoadError> {
    align_module_address(value)
}

fn overlaps_any(start: u64, end: u64, reserved: &[(u64, u64)]) -> bool {
    reserved.iter().any(|(other_start, other_end)| start < *other_end && *other_start < end)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_pe(preferred_base: u64) -> Vec<u8> {
        let mut bytes = vec![0u8; 0x400];
        bytes[0..2].copy_from_slice(b"MZ");
        bytes[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        bytes[0x80..0x84].copy_from_slice(b"PE\0\0");
        bytes[0x84..0x86].copy_from_slice(&0x8664u16.to_le_bytes());
        bytes[0x86..0x88].copy_from_slice(&1u16.to_le_bytes());
        bytes[0x94..0x96].copy_from_slice(&240u16.to_le_bytes());
        let optional = 0x98;
        bytes[optional..optional + 2].copy_from_slice(&0x20bu16.to_le_bytes());
        bytes[optional + 16..optional + 20].copy_from_slice(&0x1000u32.to_le_bytes());
        bytes[optional + 24..optional + 32].copy_from_slice(&preferred_base.to_le_bytes());
        bytes[optional + 32..optional + 36].copy_from_slice(&0x1000u32.to_le_bytes());
        bytes[optional + 36..optional + 40].copy_from_slice(&0x200u32.to_le_bytes());
        bytes[optional + 56..optional + 60].copy_from_slice(&0x2000u32.to_le_bytes());
        bytes[optional + 60..optional + 64].copy_from_slice(&0x200u32.to_le_bytes());
        bytes[optional + 108..optional + 112].copy_from_slice(&16u32.to_le_bytes());
        let section = optional + 240;
        bytes[section..section + 5].copy_from_slice(b".text");
        bytes[section + 8..section + 12].copy_from_slice(&0x1000u32.to_le_bytes());
        bytes[section + 12..section + 16].copy_from_slice(&0x1000u32.to_le_bytes());
        bytes[section + 16..section + 20].copy_from_slice(&0x200u32.to_le_bytes());
        bytes[section + 20..section + 24].copy_from_slice(&0x200u32.to_le_bytes());
        bytes[section + 36..section + 40].copy_from_slice(&0x6000_0020u32.to_le_bytes());
        bytes[0x200..0x202].copy_from_slice(&[0x90, 0xC3]);
        bytes
    }

    fn fixture_pe_with_tls(preferred_base: u64) -> Vec<u8> {
        let mut bytes = fixture_pe(preferred_base);
        let optional = 0x98;
        // IMAGE_DIRECTORY_ENTRY_TLS (index 9), RVA 0x1100, size 40.
        let tls_directory = optional + 112 + 9 * 8;
        bytes[tls_directory..tls_directory + 4].copy_from_slice(&0x1100u32.to_le_bytes());
        bytes[tls_directory + 4..tls_directory + 8].copy_from_slice(&40u32.to_le_bytes());
        // IMAGE_TLS_DIRECTORY64 in the mapped image at RVA 0x1100.
        let directory = 0x300;
        bytes[directory..directory + 8].copy_from_slice(&(preferred_base + 0x1180).to_le_bytes());
        bytes[directory + 8..directory + 16].copy_from_slice(&(preferred_base + 0x1184).to_le_bytes());
        bytes[directory + 16..directory + 24].copy_from_slice(&(preferred_base + 0x1190).to_le_bytes());
        bytes[directory + 24..directory + 32].copy_from_slice(&0u64.to_le_bytes());
        bytes[directory + 32..directory + 36].copy_from_slice(&4u32.to_le_bytes());
        bytes[0x380..0x384].copy_from_slice(&[0x11, 0x22, 0x33, 0x44]);
        bytes
    }

    #[test]
    fn module_import_audit_classifies_normal_delay_guest_and_missing_symbols() {
        use crate::pe_exports::{ExportTarget, PeExportTable};
        use crate::pe_image::{ImportedSymbol, PeImport};
        let mut dlls = GuestDllRegistry::new(8);
        let mut exports = PeExportTable {
            ordinal_base: 1,
            by_name: BTreeMap::new(),
            by_ordinal: BTreeMap::new(),
        };
        exports.by_name.insert("RuntimeReady".into(), ExportTarget::ImageRva(0x1234));
        exports.by_ordinal.insert(1, ExportTarget::ImageRva(0x1234));
        dlls.register_module("runtime.dll", 0x1_4000_0000, 0x2000, exports).unwrap();

        let normal = [
            PeImport {
                dll: "KERNEL32.dll".into(),
                symbol: ImportedSymbol::Name { hint: 0, name: "VirtualAlloc".into() },
                iat_rva: 0x1200,
            },
            PeImport {
                dll: "runtime.dll".into(),
                symbol: ImportedSymbol::Name { hint: 0, name: "RuntimeReady".into() },
                iat_rva: 0x1208,
            },
        ];
        let delay = [PeImport {
            dll: "vcruntime140.dll".into(),
            symbol: ImportedSymbol::Name { hint: 0, name: "__CxxFrameHandler4".into() },
            iat_rva: 0x1210,
        }];
        let report = audit_module_imports(
            "game.exe", &normal, &delay, &dlls, DEFAULT_GUEST_THUNK_BASE,
        ).unwrap();
        assert_eq!(report.normal_import_count, 2);
        assert_eq!(report.delay_import_count, 1);
        assert_eq!(report.total_imports(), 3);
        assert_eq!(report.win32_supported, vec!["kernel32.dll!VirtualAlloc"]);
        assert_eq!(report.guest_dll_resolved, vec!["runtime.dll!RuntimeReady"]);
        assert_eq!(report.unresolved, vec!["vcruntime140.dll!__CxxFrameHandler4"]);
        assert!(!report.is_complete());
    }

    #[test]
    fn import_preflight_accepts_implemented_win32_services_without_guest_dlls() {
        use crate::pe_image::{ImportedSymbol, PeImport};
        let imports = [PeImport {
            dll: "KERNEL32.dll".into(),
            symbol: ImportedSymbol::Name { hint: 0, name: "VirtualAlloc".into() },
            iat_rva: 0x1200,
        }];
        let dlls = GuestDllRegistry::new(8);
        assert_eq!(
            preflight_module_imports("game.exe", &imports, &dlls, DEFAULT_GUEST_THUNK_BASE),
            Ok(()),
        );
    }

    #[test]
    fn import_preflight_rejects_missing_exports_before_guest_mapping() {
        use crate::pe_image::{ImportedSymbol, PeImport};
        let imports = [PeImport {
            dll: "vcruntime140.dll".into(),
            symbol: ImportedSymbol::Name { hint: 0, name: "__CxxFrameHandler4".into() },
            iat_rva: 0x1200,
        }];
        let dlls = GuestDllRegistry::new(8);
        let error = preflight_module_imports(
            "game.exe", &imports, &dlls, DEFAULT_GUEST_THUNK_BASE,
        ).unwrap_err();
        assert!(matches!(
            error,
            GuestModuleSetLoadError::ImportPreflight { module, .. } if module == "game.exe"
        ));
    }

    #[test]
    fn import_preflight_accepts_exports_from_registered_guest_dlls() {
        use crate::pe_exports::{ExportTarget, PeExportTable};
        use crate::pe_image::{ImportedSymbol, PeImport};
        let mut dlls = GuestDllRegistry::new(8);
        let mut exports = PeExportTable {
            ordinal_base: 1,
            by_name: BTreeMap::new(),
            by_ordinal: BTreeMap::new(),
        };
        exports.by_name.insert("GameRuntimeInit".into(), ExportTarget::ImageRva(0x1234));
        exports.by_ordinal.insert(1, ExportTarget::ImageRva(0x1234));
        dlls.register_module("gameruntime.dll", 0x1_4000_0000, 0x2000, exports).unwrap();
        let imports = [PeImport {
            dll: "gameruntime.dll".into(),
            symbol: ImportedSymbol::Name { hint: 0, name: "GameRuntimeInit".into() },
            iat_rva: 0x1200,
        }];
        assert_eq!(
            preflight_module_imports("game.exe", &imports, &dlls, DEFAULT_GUEST_THUNK_BASE),
            Ok(()),
        );
    }

    #[test]
    fn module_set_retains_relocated_static_tls_template_and_stable_identity() {
        let mut graph = GuestDependencyGraph::new();
        graph.insert("game.exe", std::iter::empty::<&str>()).unwrap();
        let image = fixture_pe_with_tls(0x1_4000_0000);
        let files = [GuestModuleFile {
            name: "game.exe", bytes: &image, guest_base: 0x1_4000_0000,
        }];
        let mut memory = GuestMemory::new();
        let loaded = load_dependency_closure(
            &graph, &["game.exe"], &files, &mut memory, 1024,
        ).unwrap();
        let module = &loaded.modules[0];
        assert_eq!(module.module_id, 1);
        let template = module.tls_template.as_ref().unwrap();
        assert_eq!(template.tls_index, 1);
        assert_eq!(template.index_slot_rva, Some(0x1190));
        assert_eq!(template.initial_data, [0x11, 0x22, 0x33, 0x44, 0, 0, 0, 0]);
        assert!(template.callback_addresses.is_empty());
        unload_dependency_closure(loaded, &mut memory).unwrap();
        assert_eq!(memory.region_count(), 0);
    }

    #[test]
    fn malformed_tls_metadata_is_rejected_before_any_module_mapping() {
        let mut graph = GuestDependencyGraph::new();
        graph.insert("game.exe", std::iter::empty::<&str>()).unwrap();
        let mut image = fixture_pe(0x1_4000_0000);
        let tls_directory = 0x98 + 112 + 9 * 8;
        image[tls_directory..tls_directory + 4].copy_from_slice(&0x1100u32.to_le_bytes());
        image[tls_directory + 4..tls_directory + 8].copy_from_slice(&8u32.to_le_bytes());
        let files = [GuestModuleFile {
            name: "game.exe", bytes: &image, guest_base: 0x1_4000_0000,
        }];
        let mut memory = GuestMemory::new();
        let result = load_dependency_closure(
            &graph, &["game.exe"], &files, &mut memory, 1024,
        );
        assert!(matches!(result, Err(GuestModuleSetLoadError::Tls(_))));
        assert_eq!(memory.region_count(), 0);
    }

    #[test]
    fn rejects_unknown_root_before_touching_guest_memory() {
        let graph = GuestDependencyGraph::new();
        let mut memory = GuestMemory::new();
        let result = load_dependency_closure(&graph, &["game.exe"], &[], &mut memory, 1000);
        assert!(matches!(result, Err(GuestModuleSetLoadError::MissingRoot(name)) if name == "game.exe"));
        assert_eq!(memory.region_count(), 0);
    }

    #[test]
    fn rejects_missing_reachable_image_before_touching_guest_memory() {
        let mut graph = GuestDependencyGraph::new();
        graph.insert("game.exe", ["engine.dll"]).unwrap();
        graph.insert("engine.dll", std::iter::empty::<&str>()).unwrap();
        let mut memory = GuestMemory::new();
        let result = load_dependency_closure(&graph, &["game.exe"], &[], &mut memory, 1000);
        assert!(matches!(result, Err(GuestModuleSetLoadError::MissingImage(name)) if name == "engine.dll"));
        assert_eq!(memory.region_count(), 0);
    }

    #[test]
    fn rejects_duplicate_image_names_and_bases_before_mapping() {
        let mut graph = GuestDependencyGraph::new();
        graph.insert("game.exe", std::iter::empty::<&str>()).unwrap();
        let dummy = b"not a PE";
        let files = [
            GuestModuleFile { name: "game.exe", bytes: dummy, guest_base: 0x1_4000_0000 },
            GuestModuleFile { name: "GAME.EXE", bytes: dummy, guest_base: 0x1_5000_0000 },
        ];
        let mut memory = GuestMemory::new();
        let result = load_dependency_closure(&graph, &["game.exe"], &files, &mut memory, 1000);
        assert!(matches!(result, Err(GuestModuleSetLoadError::DuplicateImage(name)) if name == "game.exe"));
        assert_eq!(memory.region_count(), 0);
    }

    #[test]
    fn rejects_duplicate_guest_bases_before_mapping() {
        let mut graph = GuestDependencyGraph::new();
        graph.insert("game.exe", ["engine.dll"]).unwrap();
        graph.insert("engine.dll", std::iter::empty::<&str>()).unwrap();
        let dummy = b"not a PE";
        let files = [
            GuestModuleFile { name: "game.exe", bytes: dummy, guest_base: 0x1_4000_0000 },
            GuestModuleFile { name: "engine.dll", bytes: dummy, guest_base: 0x1_4000_0000 },
        ];
        let mut memory = GuestMemory::new();
        let result = load_dependency_closure(&graph, &["game.exe"], &files, &mut memory, 1000);
        assert!(matches!(result, Err(GuestModuleSetLoadError::DuplicateBase(base)) if base == 0x1_4000_0000));
        assert_eq!(memory.region_count(), 0);
    }

    #[test]
    fn module_address_alignment_is_checked_and_deterministic() {
        assert_eq!(align_module_address(0x10001), Ok(0x20000));
        assert_eq!(align_module_size(0x20000), Ok(0x20000));
        assert_eq!(align_module_address(u64::MAX), Err(GuestModuleSetLoadError::AddressRangeOverflow));
        assert!(overlaps_any(0x18000, 0x28000, &[(0x20000, 0x30000)]));
        assert!(!overlaps_any(0x10000, 0x20000, &[(0x20000, 0x30000)]));
    }

    #[test]
    fn deterministic_address_plan_resolves_preferred_base_collisions() {
        let mut graph = GuestDependencyGraph::new();
        graph.insert("game.exe", ["a.dll", "b.dll"]).unwrap();
        graph.insert("a.dll", std::iter::empty::<&str>()).unwrap();
        graph.insert("b.dll", std::iter::empty::<&str>()).unwrap();
        let a = fixture_pe(0x1_4000_0000);
        let b = fixture_pe(0x1_4000_0000);
        let game = fixture_pe(0x1_4000_0000);
        let files = [
            GuestModuleSource { name: "game.exe", bytes: &game },
            GuestModuleSource { name: "a.dll", bytes: &a },
            GuestModuleSource { name: "b.dll", bytes: &b },
        ];
        let plan = plan_guest_module_addresses(
            &graph, &["game.exe"], &files, DEFAULT_GUEST_MODULE_BASE,
        ).unwrap();
        assert_eq!(plan.len(), 3);
        assert_eq!(plan[0].name, "a.dll");
        assert!(plan[0].used_preferred_base);
        assert!(plan.iter().filter(|entry| entry.used_preferred_base).count() == 1);
        for left in &plan {
            for right in &plan {
                if left.name != right.name {
                    let left_end = left.base + left.reserved_size;
                    let right_end = right.base + right.reserved_size;
                    assert!(left_end <= right.base || right_end <= left.base);
                }
            }
        }
    }

    #[test]
    fn automatic_module_set_load_maps_and_unloads_all_synthetic_pe_images() {
        let mut graph = GuestDependencyGraph::new();
        graph.insert("game.exe", ["engine.dll"]).unwrap();
        graph.insert("engine.dll", std::iter::empty::<&str>()).unwrap();
        let game = fixture_pe(0x1_5000_0000);
        let engine = fixture_pe(0x1_4000_0000);
        let files = [
            GuestModuleSource { name: "game.exe", bytes: &game },
            GuestModuleSource { name: "engine.dll", bytes: &engine },
        ];
        let mut memory = GuestMemory::new();
        let (loaded, addresses) = load_dependency_closure_auto(
            &graph, &["game.exe"], &files, &mut memory, 1024,
            DEFAULT_GUEST_MODULE_BASE,
        ).unwrap();
        assert_eq!(loaded.modules.len(), 2);
        assert_eq!(addresses.len(), 2);
        assert!(memory.region_count() > 0);
        unload_dependency_closure(loaded, &mut memory).unwrap();
        assert_eq!(memory.region_count(), 0);
    }
}
