//! Bounded parser for the PE32+ export directory.
//!
//! Resolves names and ordinals to image RVAs or forwarder strings. It does not
//! load dependency DLLs, resolve API-set contracts, or execute host addresses.
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportTarget {
    ImageRva(u32),
    Forwarder(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeExportTable {
    pub ordinal_base: u32,
    pub by_name: BTreeMap<String, ExportTarget>,
    pub by_ordinal: BTreeMap<u32, ExportTarget>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeExportError {
    EmptyDirectory,
    DirectoryOutsideImage,
    TruncatedDirectory,
    TooManyExports,
    ArrayOutsideImage,
    InvalidName,
    DuplicateName,
    InvalidOrdinalIndex,
    InvalidFunctionRva,
    OrdinalOverflow,
}

fn read_u16(image: &[u8], offset: usize) -> Result<u16, PeExportError> {
    let bytes = image.get(offset..offset.checked_add(2).ok_or(PeExportError::TruncatedDirectory)?)
        .ok_or(PeExportError::TruncatedDirectory)?;
    Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
}
fn read_u32(image: &[u8], offset: usize) -> Result<u32, PeExportError> {
    let bytes = image.get(offset..offset.checked_add(4).ok_or(PeExportError::TruncatedDirectory)?)
        .ok_or(PeExportError::TruncatedDirectory)?;
    Ok(u32::from_le_bytes(bytes.try_into().unwrap()))
}
fn checked_array(image: &[u8], rva: u32, count: usize, width: usize) -> Result<std::ops::Range<usize>, PeExportError> {
    let start = rva as usize;
    let length = count.checked_mul(width).ok_or(PeExportError::ArrayOutsideImage)?;
    let end = start.checked_add(length).ok_or(PeExportError::ArrayOutsideImage)?;
    if end > image.len() { return Err(PeExportError::ArrayOutsideImage); }
    Ok(start..end)
}
fn read_c_string(image: &[u8], rva: u32, max_len: usize) -> Result<String, PeExportError> {
    let tail = image.get(rva as usize..).ok_or(PeExportError::InvalidName)?;
    let end = tail.iter().take(max_len).position(|byte| *byte == 0)
        .ok_or(PeExportError::InvalidName)?;
    if end == 0 { return Err(PeExportError::InvalidName); }
    let value = std::str::from_utf8(&tail[..end]).map_err(|_| PeExportError::InvalidName)?;
    Ok(value.to_owned())
}

/// Parse an IMAGE_EXPORT_DIRECTORY from an already mapped image.
/// All array counts are bounded by max_exports and every RVA is range-checked.
pub fn parse_pe_exports(
    image: &[u8],
    directory_rva: u32,
    directory_size: u32,
    max_exports: usize,
) -> Result<PeExportTable, PeExportError> {
    if directory_rva == 0 || directory_size == 0 { return Err(PeExportError::EmptyDirectory); }
    let dir_start = directory_rva as usize;
    let dir_end = dir_start.checked_add(directory_size as usize)
        .ok_or(PeExportError::DirectoryOutsideImage)?;
    if dir_end > image.len() { return Err(PeExportError::DirectoryOutsideImage); }
    if directory_size < 40 { return Err(PeExportError::TruncatedDirectory); }

    let ordinal_base = read_u32(image, dir_start + 16)?;
    let function_count = read_u32(image, dir_start + 20)? as usize;
    let name_count = read_u32(image, dir_start + 24)? as usize;
    let functions_rva = read_u32(image, dir_start + 28)?;
    let names_rva = read_u32(image, dir_start + 32)?;
    let ordinals_rva = read_u32(image, dir_start + 36)?;
    if function_count > max_exports || name_count > function_count || name_count > max_exports {
        return Err(PeExportError::TooManyExports);
    }
    let functions = checked_array(image, functions_rva, function_count, 4)?;
    let names = checked_array(image, names_rva, name_count, 4)?;
    let ordinals = checked_array(image, ordinals_rva, name_count, 2)?;

    let mut by_ordinal = BTreeMap::new();
    for index in 0..function_count {
        let function_rva = read_u32(image, functions.start + index * 4)?;
        if function_rva == 0 { continue; }
        let ordinal = ordinal_base.checked_add(index as u32).ok_or(PeExportError::OrdinalOverflow)?;
        let target = if (function_rva as usize) >= dir_start && (function_rva as usize) < dir_end {
            let forwarder = read_c_string(image, function_rva, dir_end - function_rva as usize)?;
            ExportTarget::Forwarder(forwarder)
        } else {
            if function_rva as usize >= image.len() { return Err(PeExportError::InvalidFunctionRva); }
            ExportTarget::ImageRva(function_rva)
        };
        by_ordinal.insert(ordinal, target);
    }

    let mut by_name = BTreeMap::new();
    for index in 0..name_count {
        let name_rva = read_u32(image, names.start + index * 4)?;
        let name = read_c_string(image, name_rva, 4096)?;
        let ordinal_index = read_u16(image, ordinals.start + index * 2)? as usize;
        if ordinal_index >= function_count { return Err(PeExportError::InvalidOrdinalIndex); }
        let ordinal = ordinal_base.checked_add(ordinal_index as u32).ok_or(PeExportError::OrdinalOverflow)?;
        let target = by_ordinal.get(&ordinal).ok_or(PeExportError::InvalidFunctionRva)?.clone();
        if by_name.insert(name, target).is_some() { return Err(PeExportError::DuplicateName); }
    }
    Ok(PeExportTable { ordinal_base, by_name, by_ordinal })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn put32(bytes: &mut [u8], at: usize, value: u32) {
        bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    fn put16(bytes: &mut [u8], at: usize, value: u16) {
        bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
    }

    #[test]
    fn resolves_named_and_ordinal_exports_and_preserves_forwarders() {
        let mut image = vec![0u8; 0x400];
        let dir = 0x100;
        put32(&mut image, dir + 16, 1); // ordinal base
        put32(&mut image, dir + 20, 2);
        put32(&mut image, dir + 24, 1);
        put32(&mut image, dir + 28, 0x200);
        put32(&mut image, dir + 32, 0x210);
        put32(&mut image, dir + 36, 0x220);
        put32(&mut image, 0x200, 0x300);
        put32(&mut image, 0x204, 0x150); // forwarder inside export directory
        put32(&mut image, 0x210, 0x230);
        put16(&mut image, 0x220, 0);
        image[0x150..0x15f].copy_from_slice(b"KERNEL32.Sleep\0");
        image[0x230..0x238].copy_from_slice(b"Direct\0");
        let table = parse_pe_exports(&image, 0x100, 0x80, 16).unwrap();
        assert_eq!(table.by_name.get("Direct"), Some(&ExportTarget::ImageRva(0x300)));
        assert_eq!(table.by_ordinal.get(&2), Some(&ExportTarget::Forwarder("KERNEL32.Sleep".into())));
    }

    #[test]
    fn rejects_out_of_range_arrays_names_and_ordinal_indices() {
        let image = vec![0u8; 0x80];
        assert_eq!(parse_pe_exports(&image, 0x70, 0x40, 8), Err(PeExportError::DirectoryOutsideImage));
        assert_eq!(parse_pe_exports(&image, 0, 0, 8), Err(PeExportError::EmptyDirectory));
    }
}
