//! Maps a rebased PE image into the integer-addressed Windows guest memory.
//!
//! This is deliberately separate from the host mmap loader: guest virtual
//! addresses are never cast to Android pointers. Each contiguous run of pages
//! with identical permissions becomes one checked GuestMemory region.
use std::collections::BTreeMap;

use crate::guest_memory::{GuestMemory, GuestMemoryAccess, GuestMemoryError};
use crate::import_plan::{apply_import_bindings, import_key, plan_import_bindings, ImportPlanError};
use crate::guest_dll_registry::{GuestDllError, GuestDllRegistry};
use crate::win32_imports::{audit_image_import_support, ImportSupportAudit, Win32ImportError, Win32ImportRegistry};
use crate::page_plan::{build_page_protection_plan, PageAccess, PagePlanError};
use crate::pe_image::{map_pe64_image, PeImage, PeImageError};

pub const GUEST_PE_PAGE_SIZE: usize = 4096;
pub const GUEST_PE_ALLOCATION_GRANULARITY: u64 = 0x1_0000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuestPeLoadError {
    Pe(PeImageError),
    PagePlan(PagePlanError),
    Memory(GuestMemoryError),
    Import(ImportPlanError),
    Win32Imports(Win32ImportError),
    GuestDll(GuestDllError),
    MisalignedBase,
    AddressOverflow,
}

impl From<PeImageError> for GuestPeLoadError {
    fn from(value: PeImageError) -> Self { Self::Pe(value) }
}
impl From<PagePlanError> for GuestPeLoadError {
    fn from(value: PagePlanError) -> Self { Self::PagePlan(value) }
}
impl From<GuestMemoryError> for GuestPeLoadError {
    fn from(value: GuestMemoryError) -> Self { Self::Memory(value) }
}
impl From<ImportPlanError> for GuestPeLoadError {
    fn from(value: ImportPlanError) -> Self { Self::Import(value) }
}
impl From<Win32ImportError> for GuestPeLoadError { fn from(value: Win32ImportError) -> Self { Self::Win32Imports(value) } }
impl From<GuestDllError> for GuestPeLoadError { fn from(value: GuestDllError) -> Self { Self::GuestDll(value) } }

/// Static import-coverage report for a parsed PE image. Includes normal and
/// delay-load imports and does not bind thunks or modify the image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeImportAuditReport {
    pub normal_import_count: usize,
    pub delay_import_count: usize,
    pub support: ImportSupportAudit,
}

/// Audit the complete import surface already parsed from a PE image.
/// Unsupported entries may still be supplied by registered guest DLL exports;
/// this report describes only the built-in Win32 bridge allowlist.
pub fn audit_pe_image_import_support(image: &PeImage) -> PeImportAuditReport {
    PeImportAuditReport {
        normal_import_count: image.imports.len(),
        delay_import_count: image.delay_imports.len(),
        support: audit_image_import_support(&image.imports, &image.delay_imports),
    }
}

/// Metadata for an image mapped into GuestMemory. The memory itself remains
/// owned by the caller so that the dispatcher and Windows services share it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestLoadedPeImage {
    pub guest_base: u64,
    pub image_size: usize,
    pub entry_point: u64,
    pub imports_bound: bool,
    pub normal_import_count: usize,
    pub delay_import_count: usize,
    /// Exact region bases inserted into GuestMemory; useful for safe teardown.
    pub mapped_regions: Vec<u64>,
}

/// A PE image mapped with the explicit built-in Win32 import allowlist.
/// The registry must remain alive while guest code can call its thunk tokens.
#[derive(Debug)]
pub struct GuestLoadedPeRuntime {
    pub image: GuestLoadedPeImage,
    pub imports: Win32ImportRegistry,
}

/// Maps a PE and resolves every normal/delay import through the built-in
/// allowlist. Unsupported imports fail before guest memory is modified.
pub fn load_pe_into_guest_with_win32_imports(
    file: &[u8],
    guest_base: u64,
    memory: &mut GuestMemory,
) -> Result<GuestLoadedPeRuntime, GuestPeLoadError> {
    validate_guest_base(guest_base)?;
    let image = map_pe64_image(file, guest_base)?;
    load_pe_image_with_win32_imports(image, guest_base, memory)
}

/// Shared image-level path used by the file loader and deterministic tests.
fn load_pe_image_with_win32_imports(
    mut image: PeImage,
    guest_base: u64,
    memory: &mut GuestMemory,
) -> Result<GuestLoadedPeRuntime, GuestPeLoadError> {
    let all_imports: Vec<_> = image.imports.iter()
        .chain(image.delay_imports.iter()).cloned().collect();
    let imports = Win32ImportRegistry::build(&all_imports)?;
    let bindings = plan_import_bindings(&image, &image.delay_imports, imports.bindings())?;
    apply_import_bindings(&mut image.image, &bindings)?;
    let mapped_regions = map_image_pages(&image, guest_base, memory)?;
    let loaded = GuestLoadedPeImage {
        guest_base,
        image_size: image.size_of_image as usize,
        entry_point: guest_base.checked_add(image.entry_point_rva as u64)
            .ok_or(GuestPeLoadError::AddressOverflow)?,
        imports_bound: true,
        normal_import_count: image.imports.len(),
        delay_import_count: image.delay_imports.len(),
        mapped_regions,
    };
    Ok(GuestLoadedPeRuntime { image: loaded, imports })
}

/// Image loaded with a mixed set of checked Win32 services and registered guest DLL exports.
#[derive(Debug)]
pub struct GuestLoadedPeWithDlls {
    pub image: GuestLoadedPeImage,
    pub win32_imports: Win32ImportRegistry,
    pub guest_dll_import_count: usize,
}

/// Resolve all normal and delay imports using the checked Win32 allowlist first,
/// then the caller's already-registered guest DLL exports. Mapping is transactional
/// with respect to import resolution: unresolved imports fail before guest pages are added.
pub fn load_pe_into_guest_with_dlls(
    file: &[u8],
    guest_base: u64,
    memory: &mut GuestMemory,
    dlls: &GuestDllRegistry,
) -> Result<GuestLoadedPeWithDlls, GuestPeLoadError> {
    load_pe_into_guest_with_dlls_at(
        file, guest_base, memory, dlls,
        crate::win32_imports::DEFAULT_GUEST_THUNK_BASE,
    )
}

/// Load with a caller-assigned thunk range so every module in one process has
/// distinct import addresses and its service table can be safely aggregated.
pub fn load_pe_into_guest_with_dlls_at(
    file: &[u8],
    guest_base: u64,
    memory: &mut GuestMemory,
    dlls: &GuestDllRegistry,
    thunk_base: u64,
) -> Result<GuestLoadedPeWithDlls, GuestPeLoadError> {
    validate_guest_base(guest_base)?;
    let image = map_pe64_image(file, guest_base)?;
    load_pe_image_with_dlls_at(image, guest_base, memory, dlls, thunk_base)
}

fn load_pe_image_with_dlls(
    image: PeImage,
    guest_base: u64,
    memory: &mut GuestMemory,
    dlls: &GuestDllRegistry,
) -> Result<GuestLoadedPeWithDlls, GuestPeLoadError> {
    load_pe_image_with_dlls_at(
        image, guest_base, memory, dlls,
        crate::win32_imports::DEFAULT_GUEST_THUNK_BASE,
    )
}

fn load_pe_image_with_dlls_at(
    mut image: PeImage,
    guest_base: u64,
    memory: &mut GuestMemory,
    dlls: &GuestDllRegistry,
    thunk_base: u64,
) -> Result<GuestLoadedPeWithDlls, GuestPeLoadError> {
    let all_imports: Vec<_> = image.imports.iter().chain(image.delay_imports.iter()).cloned().collect();
    let win32_imports = Win32ImportRegistry::build_supported_at(&all_imports, thunk_base)?;
    let mut bindings = win32_imports.bindings().clone();
    let mut guest_dll_import_count = 0usize;
    for import in &all_imports {
        let key = import_key(import);
        if !bindings.contains_key(&key) {
            let resolved = dlls.resolve_imports(std::slice::from_ref(import))?;
            let address = *resolved.get(&key).ok_or_else(|| GuestPeLoadError::GuestDll(GuestDllError::Import(ImportPlanError::Unresolved { key: key.clone() })))?;
            bindings.insert(key, address);
            guest_dll_import_count += 1;
        }
    }
    let plan = plan_import_bindings(&image, &image.delay_imports, &bindings)?;
    apply_import_bindings(&mut image.image, &plan)?;
    let mapped_regions = map_image_pages(&image, guest_base, memory)?;
    let loaded = GuestLoadedPeImage {
        guest_base,
        image_size: image.size_of_image as usize,
        entry_point: guest_base.checked_add(image.entry_point_rva as u64).ok_or(GuestPeLoadError::AddressOverflow)?,
        imports_bound: true,
        normal_import_count: image.imports.len(),
        delay_import_count: image.delay_imports.len(),
        mapped_regions,
    };
    Ok(GuestLoadedPeWithDlls { image: loaded, win32_imports, guest_dll_import_count })
}

/// Maps an AMD64 PE into the guest address space. Imports remain unresolved
/// unless a complete, caller-provided bridge registry is supplied. No code is
/// executed and no host pointer is exposed to guest code.
pub fn load_pe_into_guest(
    file: &[u8],
    guest_base: u64,
    memory: &mut GuestMemory,
    registry: Option<&BTreeMap<String, u64>>,
) -> Result<GuestLoadedPeImage, GuestPeLoadError> {
    validate_guest_base(guest_base)?;

    let mut image = map_pe64_image(file, guest_base)?;
    if let Some(registry) = registry {
        let bindings = plan_import_bindings(&image, &image.delay_imports, registry)?;
        apply_import_bindings(&mut image.image, &bindings)?;
    }
    map_image_pages(&image, guest_base, memory)
        .map(|mapped_regions| GuestLoadedPeImage {
            guest_base,
            image_size: image.size_of_image as usize,
            entry_point: guest_base + image.entry_point_rva as u64,
            imports_bound: registry.is_some(),
            normal_import_count: image.imports.len(),
            delay_import_count: image.delay_imports.len(),
            mapped_regions,
        })
}

fn validate_guest_base(guest_base: u64) -> Result<(), GuestPeLoadError> {
    if guest_base % GUEST_PE_ALLOCATION_GRANULARITY != 0 {
        return Err(GuestPeLoadError::MisalignedBase);
    }
    Ok(())
}

fn to_guest_access(access: PageAccess) -> GuestMemoryAccess {
    GuestMemoryAccess { read: access.read, write: access.write, execute: access.execute }
}

fn map_image_pages(
    image: &PeImage,
    guest_base: u64,
    memory: &mut GuestMemory,
) -> Result<Vec<u64>, GuestPeLoadError> {
    let plan = build_page_protection_plan(image, GUEST_PE_PAGE_SIZE)?;
    let image_end = guest_base
        .checked_add(image.size_of_image as u64)
        .ok_or(GuestPeLoadError::AddressOverflow)?;
    let mut inserted = Vec::new();
    let mut page = 0usize;

    while page < plan.pages.len() {
        let access = plan.pages[page];
        let first = page;
        page += 1;
        while page < plan.pages.len() && plan.pages[page] == access {
            page += 1;
        }

        let offset = first.checked_mul(plan.page_size)
            .ok_or(GuestPeLoadError::AddressOverflow)?;
        let region_base = guest_base.checked_add(offset as u64)
            .ok_or(GuestPeLoadError::AddressOverflow)?;
        if region_base >= image_end {
            break;
        }
        let region_end_offset = page.checked_mul(plan.page_size)
            .ok_or(GuestPeLoadError::AddressOverflow)?
            .min(image.size_of_image as usize);
        let region_size = region_end_offset - offset;
        let initial = image.image.get(offset..region_end_offset)
            .ok_or(GuestPeLoadError::AddressOverflow)?;

        if let Err(error) = memory.map(region_base, region_size, to_guest_access(access), initial) {
            for base in inserted.iter().rev() {
                let _ = memory.unmap(*base);
            }
            return Err(GuestPeLoadError::Memory(error));
        }
        inserted.push(region_base);
    }

    if inserted.is_empty() {
        return Err(GuestPeLoadError::AddressOverflow);
    }
    Ok(inserted)
}

/// Removes only the regions created by this image mapping. The caller must
/// ensure no guest thread is using the image before calling this function.
pub fn unload_pe_from_guest(
    loaded: &GuestLoadedPeImage,
    memory: &mut GuestMemory,
) -> Result<(), GuestMemoryError> {
    for base in loaded.mapped_regions.iter().rev() {
        memory.unmap(*base)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::base_reloc::BaseRelocationReport;
    use crate::pe_image::PeSection;

    fn fixture_image() -> PeImage {
        let mut bytes = vec![0u8; 0x3000];
        bytes[0x1000..0x1004].copy_from_slice(&[0x90, 0x90, 0xC3, 0xCC]);
        bytes[0x2000..0x2004].copy_from_slice(b"DATA");
        PeImage {
            preferred_base: 0x1400_0000_0,
            mapped_base: 0x1400_0000_0,
            entry_point_rva: 0x1000,
            size_of_image: 0x3000,
            size_of_headers: 0x1000,
            sections: vec![
                PeSection { name: ".text".into(), virtual_address: 0x1000, virtual_size: 0x1000, raw_offset: 0, raw_size: 0, characteristics: 0x6000_0020 },
                PeSection { name: ".data".into(), virtual_address: 0x2000, virtual_size: 0x1000, raw_offset: 0, raw_size: 0, characteristics: 0xC000_0040 },
            ],
            image: bytes,
            imports: Vec::new(),
            delay_imports: Vec::new(),
            runtime_functions: Vec::new(),
            relocation_report: BaseRelocationReport::default(),
        }
    }

    #[test]
    fn integrated_loader_binds_supported_imports_before_mapping_image() {
        use crate::pe_image::{ImportedSymbol, PeImport};
        let mut image = fixture_image();
        image.imports.push(PeImport {
            dll: "KERNEL32.dll".into(),
            symbol: ImportedSymbol::Name { hint: 0, name: "VirtualAlloc".into() },
            iat_rva: 0x2100,
        });
        let mut memory = GuestMemory::new();
        let loaded = load_pe_image_with_win32_imports(image, 0x1_4000_0000, &mut memory).unwrap();
        assert!(loaded.image.imports_bound);
        assert_eq!(loaded.image.normal_import_count, 1);
        let key = "kernel32.dll!VirtualAlloc";
        let thunk = loaded.imports.bindings().get(key).copied().unwrap();
        assert_eq!(memory.read_u64(0x1_4000_2100), Ok(thunk));
        assert!(loaded.imports.contains(thunk));
    }

    #[test]
    fn integrated_loader_rejects_unknown_import_before_mapping_any_pages() {
        use crate::pe_image::{ImportedSymbol, PeImport};
        let mut image = fixture_image();
        image.imports.push(PeImport {
            dll: "KERNEL32.dll".into(),
            symbol: ImportedSymbol::Name { hint: 0, name: "CreateFileW".into() },
            iat_rva: 0x2100,
        });
        let mut memory = GuestMemory::new();
        assert!(matches!(
            load_pe_image_with_win32_imports(image, 0x1_4000_0000, &mut memory),
            Err(GuestPeLoadError::Win32Imports(_))
        ));
        assert_eq!(memory.read(0x1_4000_0000, 1), Err(GuestMemoryError::UnmappedAddress));
    }

    #[test]
    fn parsed_pe_import_audit_covers_normal_and_delay_tables_without_binding() {
        use crate::pe_image::{ImportedSymbol, PeImport};
        let mut image = fixture_image();
        image.imports.push(PeImport {
            dll: "kernel32.dll".into(),
            symbol: ImportedSymbol::Name { hint: 0, name: "VirtualAlloc".into() },
            iat_rva: 0x2100,
        });
        image.delay_imports.push(PeImport {
            dll: "xinput1_4.dll".into(),
            symbol: ImportedSymbol::Name { hint: 0, name: "XInputGetState".into() },
            iat_rva: 0x2108,
        });
        let report = audit_pe_image_import_support(&image);
        assert_eq!(report.normal_import_count, 1);
        assert_eq!(report.delay_import_count, 1);
        assert_eq!(report.support.total_unique(), 2);
        assert_eq!(report.support.supported, vec!["kernel32.dll!VirtualAlloc"]);
        assert_eq!(report.support.unsupported, vec!["xinput1_4.dll!XInputGetState"]);
        assert_eq!(&image.image[0x2100..0x2110], &[0; 16]);
    }

    #[test]
    fn maps_headers_code_and_data_with_distinct_guest_permissions() {
        let mut memory = GuestMemory::new();
        let image = fixture_image();
        let regions = map_image_pages(&image, 0x1_4000_0000, &mut memory).unwrap();

        assert_eq!(regions, vec![0x1_4000_0000, 0x1_4000_1000, 0x1_4000_2000]);
        assert_eq!(memory.access(regions[0]), Ok(GuestMemoryAccess::READ_ONLY));
        assert_eq!(memory.access(regions[1]), Ok(GuestMemoryAccess::READ_EXECUTE));
        assert_eq!(memory.access(regions[2]), Ok(GuestMemoryAccess::READ_WRITE));
        assert_eq!(memory.read(0x1_4000_1000, 4), Ok(vec![0x90, 0x90, 0xC3, 0xCC]));
        assert_eq!(memory.read(0x1_4000_2000, 4), Ok(b"DATA".to_vec()));
        assert_eq!(memory.write(0x1_4000_1000, &[0xCC]), Err(GuestMemoryError::AccessDenied));
        assert_eq!(memory.write(0x1_4000_2000, b"EDIT"), Ok(()));
    }

    #[test]
    fn rejects_guest_base_alignment_before_mutating_memory() {
        let mut memory = GuestMemory::new();
        assert_eq!(validate_guest_base(0x1_4000_1000), Err(GuestPeLoadError::MisalignedBase));
        assert_eq!(validate_guest_base(0x1_4000_0000), Ok(()));
        assert_eq!(memory.region_count(), 0);
    }

    #[test]
    fn rolls_back_regions_when_a_later_mapping_collides() {
        let mut memory = GuestMemory::new();
        memory.map(0x1_4000_2000, 0x1000, GuestMemoryAccess::READ_ONLY, &[]).unwrap();
        let image = fixture_image();
        let result = map_image_pages(&image, 0x1_4000_0000, &mut memory);
        assert_eq!(result, Err(GuestPeLoadError::Memory(GuestMemoryError::OverlappingRegion)));
        assert_eq!(memory.region_count(), 1);
        assert_eq!(memory.access(0x1_4000_2000), Ok(GuestMemoryAccess::READ_ONLY));
        assert_eq!(memory.access(0x1_4000_0000), Err(GuestMemoryError::UnmappedAddress));
    }

    #[test]
    fn unload_removes_only_the_loaded_image_regions() {
        let mut memory = GuestMemory::new();
        let image = fixture_image();
        let regions = map_image_pages(&image, 0x1_4000_0000, &mut memory).unwrap();
        let loaded = GuestLoadedPeImage {
            guest_base: 0x1_4000_0000,
            image_size: image.size_of_image as usize,
            entry_point: 0x1_4000_1000,
            imports_bound: false,
            normal_import_count: 0,
            delay_import_count: 0,
            mapped_regions: regions,
        };
        unload_pe_from_guest(&loaded, &mut memory).unwrap();
        assert_eq!(memory.region_count(), 0);
    }
    #[test]
    fn binds_guest_dll_exports_into_main_image_iat() {
        use crate::guest_dll_registry::GuestDllRegistry;
        use crate::pe_exports::{ExportTarget, PeExportTable};
        use crate::pe_image::{ImportedSymbol, PeImport};
        use std::collections::BTreeMap;
        let mut image = fixture_image();
        image.imports.push(PeImport {
            dll: "sample.dll".into(),
            symbol: ImportedSymbol::Name { hint: 0, name: "Run".into() },
            iat_rva: 0x2100,
        });
        image.delay_imports.push(PeImport {
            dll: "sample.dll".into(),
            symbol: ImportedSymbol::Name { hint: 0, name: "RunDelay".into() },
            iat_rva: 0x2108,
        });
        let exports = PeExportTable {
            ordinal_base: 1,
            by_name: BTreeMap::from([
                ("Run".to_owned(), ExportTarget::ImageRva(0x1234)),
                ("RunDelay".to_owned(), ExportTarget::ImageRva(0x2345)),
            ]),
            by_ordinal: BTreeMap::from([(1, ExportTarget::ImageRva(0x1234)), (2, ExportTarget::ImageRva(0x2345))]),
        };
        let mut dlls = GuestDllRegistry::new(8);
        dlls.register_module("sample.dll", 0x1_5000_0000, 0x4000, exports).unwrap();
        let mut memory = GuestMemory::new();
        let loaded = load_pe_image_with_dlls(image, 0x1_4000_0000, &mut memory, &dlls).unwrap();
        assert_eq!(loaded.guest_dll_import_count, 2);
        assert_eq!(memory.read_u64(0x1_4000_2100), Ok(0x1_5000_1234));
        assert_eq!(memory.read_u64(0x1_4000_2108), Ok(0x1_5000_2345));
    }

}
