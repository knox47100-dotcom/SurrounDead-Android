//! Strict import planning for PE64 images.
//! Parses delay-load imports and resolves normal + delay IAT slots atomically.
//! This module does not provide Windows API implementations: callers must
//! supply verified native bridge addresses for every imported symbol.

use crate::pe_image::{ImportedSymbol, PeImage, PeImport};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportPlanError {
    Truncated(&'static str),
    DirectoryOutsideImage,
    InvalidDescriptor,
    UnsupportedDelayImportAttributes(u32),
    InvalidThunk,
    InvalidString,
    TooManyImports,
    Unresolved { key: String },
    InvalidIatSlot(u32),
    NullBridgeAddress { key: String },
    DuplicateIatSlot(u32),
}

fn span(total: usize, start: usize, len: usize) -> Result<std::ops::Range<usize>, ImportPlanError> {
    let end = start.checked_add(len).ok_or(ImportPlanError::DirectoryOutsideImage)?;
    if end > total { return Err(ImportPlanError::DirectoryOutsideImage); }
    Ok(start..end)
}
fn read_u32(b: &[u8], p: usize, what: &'static str) -> Result<u32, ImportPlanError> {
    let r = span(b.len(), p, 4).map_err(|_| ImportPlanError::Truncated(what))?;
    Ok(u32::from_le_bytes(b[r].try_into().unwrap()))
}
fn read_u64(b: &[u8], p: usize) -> Result<u64, ImportPlanError> {
    let r = span(b.len(), p, 8).map_err(|_| ImportPlanError::InvalidThunk)?;
    Ok(u64::from_le_bytes(b[r].try_into().unwrap()))
}
fn c_string(b: &[u8], p: usize) -> Result<String, ImportPlanError> {
    let tail = b.get(p..).ok_or(ImportPlanError::InvalidString)?;
    let end = tail.iter().take(4096).position(|x| *x == 0).ok_or(ImportPlanError::InvalidString)?;
    let s = std::str::from_utf8(&tail[..end]).map_err(|_| ImportPlanError::InvalidString)?;
    if s.is_empty() { return Err(ImportPlanError::InvalidString); }
    Ok(s.to_owned())
}

/// Parse IMAGE_DELAYLOAD_DESCRIPTOR records (PE data-directory index 13).
/// Only RVA-based descriptors (Attributes bit 0) are accepted. Legacy VA-based
/// descriptors are rejected instead of guessed or silently mis-relocated.
pub fn parse_delay_imports(image: &[u8], rva: u32, size: u32) -> Result<Vec<PeImport>, ImportPlanError> {
    if rva == 0 || size == 0 { return Ok(Vec::new()); }
    let dir = span(image.len(), rva as usize, size as usize)?;
    let mut cursor = dir.start;
    let mut terminated = false;
    let mut out = Vec::new();
    while cursor.checked_add(32).filter(|end| *end <= dir.end).is_some() {
        let fields: Vec<u32> = (0..8).map(|i| read_u32(image, cursor + i * 4, "delay descriptor"))
            .collect::<Result<_, _>>()?;
        if fields.iter().all(|v| *v == 0) { terminated = true; break; }
        let attrs = fields[0];
        if attrs & 1 == 0 { return Err(ImportPlanError::UnsupportedDelayImportAttributes(attrs)); }
        let name_rva = fields[1] as usize;
        let iat_rva = fields[3] as usize;
        let int_rva = if fields[4] == 0 { iat_rva } else { fields[4] as usize };
        if name_rva == 0 || iat_rva == 0 || int_rva == 0 { return Err(ImportPlanError::InvalidDescriptor); }
        let dll = c_string(image, name_rva)?;
        let mut index = 0usize;
        loop {
            let delta = index.checked_mul(8).ok_or(ImportPlanError::InvalidThunk)?;
            let lookup_at = int_rva.checked_add(delta).ok_or(ImportPlanError::InvalidThunk)?;
            let thunk = read_u64(image, lookup_at)?;
            if thunk == 0 { break; }
            if out.len() >= 1_000_000 { return Err(ImportPlanError::TooManyImports); }
            let symbol = if thunk & (1u64 << 63) != 0 {
                ImportedSymbol::Ordinal((thunk & 0xffff) as u16)
            } else {
                let at = usize::try_from(thunk).map_err(|_| ImportPlanError::InvalidThunk)?;
                let hint_range = span(image.len(), at, 2).map_err(|_| ImportPlanError::InvalidThunk)?;
                let hint = u16::from_le_bytes(image[hint_range].try_into().unwrap());
                ImportedSymbol::Name { hint, name: c_string(image, at.checked_add(2).ok_or(ImportPlanError::InvalidThunk)?)? }
            };
            let slot = iat_rva.checked_add(delta).filter(|v| *v <= u32::MAX as usize)
                .ok_or(ImportPlanError::InvalidThunk)?;
            span(image.len(), slot, 8).map_err(|_| ImportPlanError::InvalidThunk)?;
            out.push(PeImport { dll: dll.clone(), symbol, iat_rva: slot as u32 });
            index += 1;
        }
        cursor += 32;
    }
    if !terminated { return Err(ImportPlanError::InvalidDescriptor); }
    Ok(out)
}

/// Stable key used by the bridge registry: lowercase DLL plus !symbol or !#ordinal.
pub fn import_key(import: &PeImport) -> String {
    let symbol = match &import.symbol {
        ImportedSymbol::Name { name, .. } => name.clone(),
        ImportedSymbol::Ordinal(value) => format!("#{value}"),
    };
    format!("{}!{}", import.dll.to_ascii_lowercase(), symbol)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IatWrite {
    pub rva: u32,
    pub address: u64,
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportBindingPlan {
    pub writes: Vec<IatWrite>,
}

/// Resolve every normal and delay-load import before producing any IAT writes.
/// Missing symbols fail the entire operation; no partial binding plan is returned.
/// The registry contains addresses of real, ABI-compatible bridge functions only.
pub fn plan_import_bindings(
    image: &PeImage,
    delay_imports: &[PeImport],
    registry: &BTreeMap<String, u64>,
) -> Result<ImportBindingPlan, ImportPlanError> {
    let mut writes = Vec::with_capacity(image.imports.len() + delay_imports.len());
    let mut occupied_slots = std::collections::BTreeSet::new();
    for import in image.imports.iter().chain(delay_imports.iter()) {
        let key = import_key(import);
        let address = *registry.get(&key).ok_or_else(|| ImportPlanError::Unresolved { key: key.clone() })?;
        if address == 0 { return Err(ImportPlanError::NullBridgeAddress { key }); }
        if !occupied_slots.insert(import.iat_rva) {
            return Err(ImportPlanError::DuplicateIatSlot(import.iat_rva));
        }
        let end = (import.iat_rva as usize).checked_add(8).ok_or(ImportPlanError::InvalidIatSlot(import.iat_rva))?;
        if end > image.image.len() { return Err(ImportPlanError::InvalidIatSlot(import.iat_rva)); }
        writes.push(IatWrite { rva: import.iat_rva, address, key });
    }
    Ok(ImportBindingPlan { writes })
}

/// Apply a previously complete plan. All destinations are validated before the
/// first byte changes, so malformed plans cannot partially patch the image.
pub fn apply_import_bindings(image: &mut [u8], plan: &ImportBindingPlan) -> Result<(), ImportPlanError> {
    for write in &plan.writes {
        let end = (write.rva as usize).checked_add(8).ok_or(ImportPlanError::InvalidIatSlot(write.rva))?;
        if end > image.len() { return Err(ImportPlanError::InvalidIatSlot(write.rva)); }
    }
    for write in &plan.writes {
        let start = write.rva as usize;
        image[start..start + 8].copy_from_slice(&write.address.to_le_bytes());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::base_reloc::BaseRelocationReport;
    use crate::pe_image::PeSection;

    fn image() -> PeImage {
        PeImage {
            preferred_base: 0x140000000, mapped_base: 0x140000000,
            entry_point_rva: 0x1000, size_of_image: 0x3000, size_of_headers: 0x200,
            sections: vec![PeSection { name: ".rdata".into(), virtual_address: 0x2000,
                virtual_size: 0x1000, raw_offset: 0, raw_size: 0, characteristics: 0x40000040 }],
            image: vec![0; 0x3000], delay_imports: vec![], runtime_functions: vec![], imports: vec![PeImport {
                dll: "KERNEL32.dll".into(), symbol: ImportedSymbol::Name { hint: 0, name: "VirtualAlloc".into() },
                iat_rva: 0x2100,
            }], relocation_report: BaseRelocationReport::default(),
        }
    }

    #[test]
    fn resolves_all_imports_or_fails_without_partial_plan() {
        let img = image();
        let empty = BTreeMap::new();
        assert_eq!(plan_import_bindings(&img, &[], &empty),
            Err(ImportPlanError::Unresolved { key: "kernel32.dll!VirtualAlloc".into() }));
        let mut registry = BTreeMap::new();
        registry.insert("kernel32.dll!VirtualAlloc".into(), 0x70001000);
        let plan = plan_import_bindings(&img, &[], &registry).unwrap();
        assert_eq!(plan.writes.len(), 1);
        let mut bytes = img.image.clone();
        apply_import_bindings(&mut bytes, &plan).unwrap();
        assert_eq!(u64::from_le_bytes(bytes[0x2100..0x2108].try_into().unwrap()), 0x70001000);
    }

    #[test]
    fn rejects_null_bridge_addresses_and_duplicate_iat_slots() {
        let img = image();
        let mut registry = BTreeMap::new();
        registry.insert("kernel32.dll!VirtualAlloc".into(), 0);
        assert_eq!(plan_import_bindings(&img, &[], &registry),
            Err(ImportPlanError::NullBridgeAddress { key: "kernel32.dll!VirtualAlloc".into() }));
        let mut duplicate = img.clone();
        duplicate.imports.push(duplicate.imports[0].clone());
        registry.insert("kernel32.dll!VirtualAlloc".into(), 0x70001000);
        assert_eq!(plan_import_bindings(&duplicate, &[], &registry),
            Err(ImportPlanError::DuplicateIatSlot(0x2100)));
    }

    #[test]
    fn delay_import_parser_reads_rva_descriptor_and_named_symbol() {
        let mut b = vec![0u8; 0x400];
        b[0x100..0x10d].copy_from_slice(b"KERNEL32.dll\0");
        // descriptor at 0x20: attrs, name, module, IAT, INT, bound, unload, timestamp
        for (i,v) in [1u32,0x100,0,0x180,0x140,0,0,0].iter().enumerate() {
            b[0x20+i*4..0x24+i*4].copy_from_slice(&v.to_le_bytes());
        }
        // IAT/INT thunks: INT at 0x140 -> IMAGE_IMPORT_BY_NAME at 0x260
        b[0x140..0x148].copy_from_slice(&0x260u64.to_le_bytes());
        b[0x148..0x150].copy_from_slice(&0u64.to_le_bytes());
        b[0x260..0x262].copy_from_slice(&7u16.to_le_bytes());
        b[0x262..0x268].copy_from_slice(b"Sleep\0");
        b[0x180..0x188].copy_from_slice(&0u64.to_le_bytes());
        b[0x188..0x190].copy_from_slice(&0u64.to_le_bytes());
        // zero descriptor terminator follows
        let imports = parse_delay_imports(&b, 0x20, 64).unwrap();
        assert_eq!(imports.len(), 1);
        assert_eq!(imports[0].dll, "KERNEL32.dll");
        assert_eq!(import_key(&imports[0]), "kernel32.dll!Sleep");
    }

    #[test]
    fn rejects_va_based_delay_imports_instead_of_guessing() {
        let mut b = vec![0u8; 64];
        b[0..4].copy_from_slice(&0u32.to_le_bytes());
        b[4..8].copy_from_slice(&1u32.to_le_bytes());
        assert_eq!(parse_delay_imports(&b, 1, 32),
            Err(ImportPlanError::UnsupportedDelayImportAttributes(0x01000000)));
    }

    #[test]
    fn validates_all_iat_slots_before_writing() {
        let mut bytes = vec![0u8; 32];
        let plan = ImportBindingPlan { writes: vec![
            IatWrite { rva: 0, address: 0x1122, key: "a".into() },
            IatWrite { rva: 30, address: 0x3344, key: "b".into() },
        ]};
        assert_eq!(apply_import_bindings(&mut bytes, &plan), Err(ImportPlanError::InvalidIatSlot(30)));
        assert_eq!(&bytes[0..8], &[0;8]);
    }
}
