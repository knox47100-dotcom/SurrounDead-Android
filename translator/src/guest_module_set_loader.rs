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
}
