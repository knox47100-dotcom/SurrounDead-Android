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
use crate::guest_pe_loader::{
    load_pe_into_guest_with_dlls, unload_pe_from_guest, GuestLoadedPeWithDlls,
    GuestPeLoadError,
};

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
}

impl From<DependencyGraphError> for GuestModuleSetLoadError {
    fn from(value: DependencyGraphError) -> Self { Self::DependencyGraph(value) }
}
impl From<GuestDllError> for GuestModuleSetLoadError {
    fn from(value: GuestDllError) -> Self { Self::GuestDll(value) }
}
impl From<GuestPeLoadError> for GuestModuleSetLoadError {
    fn from(value: GuestPeLoadError) -> Self { Self::GuestPe(value) }
}

#[derive(Debug)]
pub struct LoadedGuestModule {
    pub name: String,
    pub loaded: GuestLoadedPeWithDlls,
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

    let mut loaded_modules: Vec<LoadedGuestModule> = Vec::with_capacity(ordered_files.len());
    for file in ordered_files {
        match load_pe_into_guest_with_dlls(file.bytes, file.guest_base, memory, &dll_registry) {
            Ok(loaded) => loaded_modules.push(LoadedGuestModule {
                name: normalize_module_name(file.name)?,
                loaded,
            }),
            Err(error) => {
                for module in loaded_modules.iter().rev() {
                    if let Err(rollback_error) = unload_pe_from_guest(&module.loaded.image, memory) {
                        return Err(GuestModuleSetLoadError::RollbackFailed(rollback_error));
                    }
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
    })
}

/// Unmap a successfully loaded module set in reverse dependency order.
/// The caller must first stop all guest threads and complete detach callbacks.
pub fn unload_dependency_closure(
    loaded: LoadedGuestModuleSet,
    memory: &mut GuestMemory,
) -> Result<(), GuestMemoryError> {
    for module in loaded.modules.iter().rev() {
        unload_pe_from_guest(&module.loaded.image, memory)?;
    }
    Ok(())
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
}
