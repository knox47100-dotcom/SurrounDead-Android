//! End-to-end native PE mapping pipeline (still not an execution environment).
//!
//! Performs a bounded preflight map, reserves host memory at its actual address,
//! remaps/rebases the PE at that address, copies it, and applies W^X page
//! protections. The default path leaves imports unresolved; the strict path only binds
//! imports from a caller-supplied registry. No entry point is called.
use crate::import_plan::{apply_import_bindings, plan_import_bindings, ImportPlanError};
use crate::page_plan::{build_page_protection_plan, PagePlanError};
use crate::pe_image::{map_pe64_image, preferred_image_base, PeImage, PeImageError};
use crate::runtime_memory::{host_page_size, RuntimeMemoryError, RuntimeRegion};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeLoadError {
    Pe(PeImageError),
    Memory(RuntimeMemoryError),
    PagePlan(PagePlanError),
    Import(ImportPlanError),
}

impl From<PeImageError> for RuntimeLoadError {
    fn from(value: PeImageError) -> Self {
        Self::Pe(value)
    }
}
impl From<RuntimeMemoryError> for RuntimeLoadError {
    fn from(value: RuntimeMemoryError) -> Self {
        Self::Memory(value)
    }
}
impl From<PagePlanError> for RuntimeLoadError {
    fn from(value: PagePlanError) -> Self {
        Self::PagePlan(value)
    }
}
impl From<ImportPlanError> for RuntimeLoadError {
    fn from(value: ImportPlanError) -> Self {
        Self::Import(value)
    }
}

/// Owns a rebased image and its host mapping. Import tables are only inventoried.
pub struct LoadedPeImage {
    pub image: PeImage,
    pub memory: RuntimeRegion,
    /// True only when the caller explicitly supplied a bridge registry and all
    /// normal and delay imports were bound from it.
    pub imports_bound: bool,
}

impl std::fmt::Debug for LoadedPeImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoadedPeImage")
            .field(
                "mapped_base",
                &format_args!("0x{:016X}", self.memory.base_address()),
            )
            .field("image_size", &self.image.size_of_image)
            .field("entry_point_rva", &self.image.entry_point_rva)
            .field("imports_bound", &self.imports_bound)
            .field("normal_import_count", &self.image.imports.len())
            .field("delay_import_count", &self.image.delay_imports.len())
            .finish()
    }
}

/// Maps an AMD64 PE into ordinary host memory, relocates it, and applies W^X.
///
/// This function does NOT resolve imports, register TLS/unwind metadata, bridge
/// the Windows x64 ABI, or execute guest instructions. It is a loader primitive.
pub fn load_pe_image(file: &[u8]) -> Result<LoadedPeImage, RuntimeLoadError> {
    load_pe_image_internal(file, None)
}

/// Strict variant: resolves every normal and delay-load IAT entry from a caller-supplied
/// registry of real, ABI-compatible bridge addresses. It fails before mapping if any
/// imported symbol is missing; it never substitutes placeholder function pointers.
pub fn load_pe_image_with_bridges(
    file: &[u8],
    registry: &BTreeMap<String, u64>,
) -> Result<LoadedPeImage, RuntimeLoadError> {
    load_pe_image_internal(file, Some(registry))
}

fn load_pe_image_internal(
    file: &[u8],
    registry: Option<&BTreeMap<String, u64>>,
) -> Result<LoadedPeImage, RuntimeLoadError> {
    let page_size = host_page_size()?;

    // First pass validates the PE and obtains SizeOfImage without changing it.
    let preferred_base = preferred_image_base(file)?;
    let preflight = map_pe64_image(file, preferred_base)?;
    let image_size = preflight.size_of_image as usize;
    drop(preflight);

    // mmap chooses the real address. Re-map the file using that address so the
    // PE relocation delta is calculated against the memory actually reserved.
    let mut memory = RuntimeRegion::reserve(image_size, page_size)?;
    let mut image = map_pe64_image(file, memory.base_address())?;
    if let Some(registry) = registry {
        let bindings = plan_import_bindings(&image, &image.delay_imports, registry)?;
        apply_import_bindings(&mut image.image, &bindings)?;
    }
    let plan = build_page_protection_plan(&image, page_size)?;
    memory.populate(&image.image)?;
    memory.apply_protection_plan(&plan)?;

    Ok(LoadedPeImage {
        image,
        memory,
        imports_bound: registry.is_some(),
    })
}
