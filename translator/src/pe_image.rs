//! PE32+ AMD64 image mapper and import inventory.
//! Maps headers/sections into an RVA-indexed buffer, applies base relocations,
//! and enumerates import names. It does not execute code or implement Win32 APIs.

use crate::base_reloc::{apply_base_relocations, BaseRelocationError, BaseRelocationReport};
use crate::import_plan::{parse_delay_imports, ImportPlanError};
use crate::{parse_runtime_function_table_report, RuntimeFunction};

const AMD64: u16 = 0x8664;
const PE32_PLUS: u16 = 0x20b;
const MAX_SECTIONS: usize = 96;
const MAX_IMAGE: usize = 2 * 1024 * 1024 * 1024;
const MAX_IMPORTS: usize = 1_000_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PeImageError {
    Truncated(&'static str),
    BadDosSignature,
    BadPeSignature,
    UnsupportedMachine(u16),
    UnsupportedOptionalHeader(u16),
    InvalidImageLayout,
    EntryPointOutsideImage,
    EntryPointNotExecutable,
    TooManySections,
    SectionOutsideImage,
    SectionRawDataOutsideFile,
    OverlappingSections,
    DirectoryOutsideImage,
    MissingRelocations,
    RelocationDeltaOutOfRange,
    Relocations(BaseRelocationError),
    InvalidImportDescriptor,
    InvalidImportThunk,
    InvalidImportString,
    TooManyImports,
    DelayImports(ImportPlanError),
    InvalidExceptionDirectory,
}
impl From<BaseRelocationError> for PeImageError {
    fn from(value: BaseRelocationError) -> Self { Self::Relocations(value) }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeSection {
    pub name: String,
    pub virtual_address: u32,
    pub virtual_size: u32,
    pub raw_offset: u32,
    pub raw_size: u32,
    pub characteristics: u32,
}
impl PeSection {
    pub fn executable(&self) -> bool { self.characteristics & 0x2000_0000 != 0 }
    pub fn readable(&self) -> bool { self.characteristics & 0x4000_0000 != 0 }
    pub fn writable(&self) -> bool { self.characteristics & 0x8000_0000 != 0 }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportedSymbol {
    Name { hint: u16, name: String },
    Ordinal(u16),
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeImport {
    pub dll: String,
    pub symbol: ImportedSymbol,
    pub iat_rva: u32,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeImage {
    pub preferred_base: u64,
    pub mapped_base: u64,
    pub entry_point_rva: u32,
    pub size_of_image: u32,
    pub size_of_headers: u32,
    pub sections: Vec<PeSection>,
    pub image: Vec<u8>,
    pub imports: Vec<PeImport>,
    pub delay_imports: Vec<PeImport>,
    /// Validated IMAGE_DIRECTORY_ENTRY_EXCEPTION (.pdata) records for x64 unwind.
    pub runtime_functions: Vec<RuntimeFunction>,
    pub relocation_report: BaseRelocationReport,
}

fn range(total: usize, start: usize, len: usize, error: PeImageError) -> Result<std::ops::Range<usize>, PeImageError> {
    let end = start.checked_add(len).ok_or_else(|| error.clone())?;
    if end > total { return Err(error); }
    Ok(start..end)
}
fn u16at(b: &[u8], p: usize, what: &'static str) -> Result<u16, PeImageError> {
    let r = range(b.len(), p, 2, PeImageError::Truncated(what))?;
    Ok(u16::from_le_bytes(b[r].try_into().unwrap()))
}
fn u32at(b: &[u8], p: usize, what: &'static str) -> Result<u32, PeImageError> {
    let r = range(b.len(), p, 4, PeImageError::Truncated(what))?;
    Ok(u32::from_le_bytes(b[r].try_into().unwrap()))
}
fn u64at(b: &[u8], p: usize, what: &'static str) -> Result<u64, PeImageError> {
    let r = range(b.len(), p, 8, PeImageError::Truncated(what))?;
    Ok(u64::from_le_bytes(b[r].try_into().unwrap()))
}
fn c_string(image: &[u8], rva: usize) -> Result<String, PeImageError> {
    let tail = image.get(rva..).ok_or(PeImageError::InvalidImportString)?;
    let end = tail.iter().take(4096).position(|x| *x == 0).ok_or(PeImageError::InvalidImportString)?;
    let s = std::str::from_utf8(&tail[..end]).map_err(|_| PeImageError::InvalidImportString)?;
    if s.is_empty() { return Err(PeImageError::InvalidImportString); }
    Ok(s.to_owned())
}
fn parse_imports(image: &[u8], rva: u32, size: u32) -> Result<Vec<PeImport>, PeImageError> {
    if rva == 0 || size == 0 { return Ok(Vec::new()); }
    let dir = range(image.len(), rva as usize, size as usize, PeImageError::DirectoryOutsideImage)?;
    let mut cursor = dir.start;
    let mut output = Vec::new();
    let mut terminated = false;
    while cursor.checked_add(20).filter(|e| *e <= dir.end).is_some() {
        let oft = u32at(image, cursor, "import lookup table")?;
        let timestamp = u32at(image, cursor + 4, "import timestamp")?;
        let forwarder = u32at(image, cursor + 8, "import forwarder")?;
        let name_rva = u32at(image, cursor + 12, "import DLL name")?;
        let first_thunk = u32at(image, cursor + 16, "import address table")?;
        if oft == 0 && timestamp == 0 && forwarder == 0 && name_rva == 0 && first_thunk == 0 {
            terminated = true;
            break;
        }
        if name_rva == 0 || first_thunk == 0 { return Err(PeImageError::InvalidImportDescriptor); }
        let dll = c_string(image, name_rva as usize)?;
        let lookup = if oft == 0 { first_thunk } else { oft };
        let mut index = 0usize;
        loop {
            let delta = index.checked_mul(8).ok_or(PeImageError::InvalidImportThunk)?;
            let thunk_rva = (lookup as usize).checked_add(delta).ok_or(PeImageError::InvalidImportThunk)?;
            let thunk = u64at(image, thunk_rva, "import thunk")?;
            if thunk == 0 { break; }
            if output.len() >= MAX_IMPORTS { return Err(PeImageError::TooManyImports); }
            let symbol = if thunk & (1u64 << 63) != 0 {
                ImportedSymbol::Ordinal((thunk & 0xffff) as u16)
            } else {
                let name_at = usize::try_from(thunk).map_err(|_| PeImageError::InvalidImportThunk)?;
                let hint = u16at(image, name_at, "import hint")?;
                let name = c_string(image, name_at.checked_add(2).ok_or(PeImageError::InvalidImportThunk)?)?;
                ImportedSymbol::Name { hint, name }
            };
            let iat = (first_thunk as usize).checked_add(delta).filter(|x| *x <= u32::MAX as usize)
                .ok_or(PeImageError::InvalidImportThunk)?;
            range(image.len(), iat, 8, PeImageError::InvalidImportThunk)?;
            output.push(PeImport { dll: dll.clone(), symbol, iat_rva: iat as u32 });
            index += 1;
        }
        cursor += 20;
    }
    if !terminated { return Err(PeImageError::InvalidImportDescriptor); }
    Ok(output)
}

/// Read one PE32+ data-directory RVA/size pair from the file headers.
/// A directory index beyond NumberOfRvaAndSizes returns (0, 0).
pub fn read_pe_data_directory(file: &[u8], index: usize) -> Result<(u32, u32), PeImageError> {
    if file.get(0..2) != Some(b"MZ") { return Err(PeImageError::BadDosSignature); }
    let pe = u32at(file, 0x3c, "e_lfanew")? as usize;
    if file.get(pe..pe.checked_add(4).ok_or(PeImageError::BadPeSignature)?) != Some(b"PE\0\0") {
        return Err(PeImageError::BadPeSignature);
    }
    let coff = pe.checked_add(4).ok_or(PeImageError::Truncated("COFF"))?;
    let machine = u16at(file, coff, "machine")?;
    if machine != AMD64 { return Err(PeImageError::UnsupportedMachine(machine)); }
    let optional_size = u16at(file, coff + 16, "optional header size")? as usize;
    let opt = coff.checked_add(20).ok_or(PeImageError::Truncated("optional header"))?;
    range(file.len(), opt, optional_size, PeImageError::Truncated("optional header"))?;
    let magic = u16at(file, opt, "optional header magic")?;
    if magic != PE32_PLUS { return Err(PeImageError::UnsupportedOptionalHeader(magic)); }
    if optional_size < 112 { return Err(PeImageError::Truncated("PE32+ optional header")); }
    let count = (u32at(file, opt + 108, "directory count")? as usize)
        .min(optional_size.saturating_sub(112) / 8);
    if index >= count { return Ok((0, 0)); }
    let offset = opt.checked_add(112).and_then(|v| v.checked_add(index.checked_mul(8)?))
        .ok_or(PeImageError::Truncated("data directory"))?;
    Ok((u32at(file, offset, "directory RVA")?, u32at(file, offset + 4, "directory size")?))
}

/// Read the preferred image base from a bounded AMD64 PE32+ header.
pub fn preferred_image_base(file: &[u8]) -> Result<u64, PeImageError> {
    if file.get(0..2) != Some(b"MZ") { return Err(PeImageError::BadDosSignature); }
    let pe = u32at(file, 0x3c, "e_lfanew")? as usize;
    if file.get(pe..pe.checked_add(4).ok_or(PeImageError::BadPeSignature)?) != Some(b"PE\0\0") {
        return Err(PeImageError::BadPeSignature);
    }
    let coff = pe.checked_add(4).ok_or(PeImageError::Truncated("COFF"))?;
    let machine = u16at(file, coff, "machine")?;
    if machine != AMD64 { return Err(PeImageError::UnsupportedMachine(machine)); }
    let optional_size = u16at(file, coff + 16, "optional header size")? as usize;
    let opt = coff.checked_add(20).ok_or(PeImageError::Truncated("optional header"))?;
    range(file.len(), opt, optional_size, PeImageError::Truncated("optional header"))?;
    let magic = u16at(file, opt, "optional header magic")?;
    if magic != PE32_PLUS { return Err(PeImageError::UnsupportedOptionalHeader(magic)); }
    if optional_size < 112 { return Err(PeImageError::Truncated("PE32+ optional header")); }
    u64at(file, opt + 24, "image base")
}

#[cfg(test)]
mod preferred_base_tests {
    use super::*;
    #[test]
    fn reads_preferred_base_from_valid_pe_header() {
        let mut b = vec![0u8; 0x200];
        b[..2].copy_from_slice(b"MZ");
        b[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        b[0x80..0x84].copy_from_slice(b"PE\0\0");
        b[0x84..0x86].copy_from_slice(&AMD64.to_le_bytes());
        b[0x94..0x96].copy_from_slice(&240u16.to_le_bytes());
        b[0x98..0x9a].copy_from_slice(&PE32_PLUS.to_le_bytes());
        b[0xb0..0xb8].copy_from_slice(&0x1400_0000_0u64.to_le_bytes());
        assert_eq!(preferred_image_base(&b), Ok(0x1400_0000_0));
    }
}

/// Parse and validate IMAGE_DIRECTORY_ENTRY_EXCEPTION (.pdata) after sections
/// have been mapped. The directory is a sequence of 12-byte RUNTIME_FUNCTIONs.
fn parse_exception_directory(
    image: &[u8],
    rva: u32,
    size: u32,
) -> Result<Vec<RuntimeFunction>, PeImageError> {
    if rva == 0 && size == 0 { return Ok(Vec::new()); }
    if rva == 0 || size == 0 || size % 12 != 0 {
        return Err(PeImageError::InvalidExceptionDirectory);
    }
    let bytes = range(image.len(), rva as usize, size as usize,
        PeImageError::DirectoryOutsideImage)?;
    let report = parse_runtime_function_table_report(&image[bytes], MAX_IMPORTS);
    if report.truncated || report.trailing_bytes != 0 || report.invalid_records != 0
        || report.overlapping_records != 0 || report.records_examined != report.entries.len()
    {
        return Err(PeImageError::InvalidExceptionDirectory);
    }
    let mut previous_end = 0u32;
    for function in &report.entries {
        if function.begin_rva < previous_end
            || function.end_rva as u64 > image.len() as u64
            || function.unwind_info_rva as u64 >= image.len() as u64
        {
            return Err(PeImageError::InvalidExceptionDirectory);
        }
        previous_end = function.end_rva;
    }
    Ok(report.entries)
}

/// Maps a Windows AMD64 PE32+ file into an image buffer indexed by RVA.
/// Import entries are enumerated, not resolved to Android functions.
pub fn map_pe64_image(file: &[u8], mapped_base: u64) -> Result<PeImage, PeImageError> {
    if file.get(0..2) != Some(b"MZ") { return Err(PeImageError::BadDosSignature); }
    let pe = u32at(file, 0x3c, "e_lfanew")? as usize;
    if file.get(pe..pe.checked_add(4).ok_or(PeImageError::BadPeSignature)?) != Some(b"PE\0\0") {
        return Err(PeImageError::BadPeSignature);
    }
    let coff = pe.checked_add(4).ok_or(PeImageError::Truncated("COFF"))?;
    let machine = u16at(file, coff, "machine")?;
    if machine != AMD64 { return Err(PeImageError::UnsupportedMachine(machine)); }
    let count = u16at(file, coff + 2, "section count")? as usize;
    if count == 0 || count > MAX_SECTIONS { return Err(PeImageError::TooManySections); }
    let optional_size = u16at(file, coff + 16, "optional header size")? as usize;
    let opt = coff.checked_add(20).ok_or(PeImageError::Truncated("optional header"))?;
    range(file.len(), opt, optional_size, PeImageError::Truncated("optional header"))?;
    let magic = u16at(file, opt, "optional header magic")?;
    if magic != PE32_PLUS { return Err(PeImageError::UnsupportedOptionalHeader(magic)); }
    if optional_size < 112 { return Err(PeImageError::Truncated("PE32+ optional header")); }

    let entry = u32at(file, opt + 16, "entry point")?;
    let preferred = u64at(file, opt + 24, "image base")?;
    let section_alignment = u32at(file, opt + 32, "section alignment")?;
    let file_alignment = u32at(file, opt + 36, "file alignment")?;
    let image_size = u32at(file, opt + 56, "SizeOfImage")?;
    let headers_size = u32at(file, opt + 60, "SizeOfHeaders")?;
    let dir_count = (u32at(file, opt + 108, "directory count")? as usize)
        .min(optional_size.saturating_sub(112) / 8);
    if image_size == 0 || image_size as usize > MAX_IMAGE || headers_size == 0
        || headers_size > image_size || section_alignment == 0 || file_alignment == 0 {
        return Err(PeImageError::InvalidImageLayout);
    }
    let directory = |i: usize| -> Result<(u32, u32), PeImageError> {
        if i >= dir_count { return Ok((0, 0)); }
        Ok((u32at(file, opt + 112 + i * 8, "directory RVA")?,
            u32at(file, opt + 116 + i * 8, "directory size")?))
    };
    let (import_rva, import_size) = directory(1)?;
    let (reloc_rva, reloc_size) = directory(5)?;
    let (delay_rva, delay_size) = directory(13)?;
    let (exception_rva, exception_size) = directory(3)?;

    let table = opt.checked_add(optional_size).ok_or(PeImageError::Truncated("section table"))?;
    range(file.len(), table, count.checked_mul(40).ok_or(PeImageError::TooManySections)?,
        PeImageError::Truncated("section table"))?;
    let mut sections = Vec::with_capacity(count);
    let mut virtual_ranges = Vec::new();
    for i in 0..count {
        let p = table + i * 40;
        let raw_name = &file[p..p + 8];
        let name_end = raw_name.iter().position(|x| *x == 0).unwrap_or(8);
        let name = String::from_utf8_lossy(&raw_name[..name_end]).into_owned();
        let virtual_size = u32at(file, p + 8, "section virtual size")?;
        let virtual_address = u32at(file, p + 12, "section RVA")?;
        let raw_size = u32at(file, p + 16, "section raw size")?;
        let raw_offset = u32at(file, p + 20, "section raw offset")?;
        let characteristics = u32at(file, p + 36, "section characteristics")?;
        let mapped_size = virtual_size.max(raw_size);
        if mapped_size != 0 {
            let end = (virtual_address as usize).checked_add(mapped_size as usize)
                .filter(|e| *e <= image_size as usize).ok_or(PeImageError::SectionOutsideImage)?;
            if virtual_address < headers_size { return Err(PeImageError::SectionOutsideImage); }
            virtual_ranges.push((virtual_address as usize, end));
        }
        if raw_size != 0 {
            range(file.len(), raw_offset as usize, raw_size as usize, PeImageError::SectionRawDataOutsideFile)?;
        }
        sections.push(PeSection { name, virtual_address, virtual_size, raw_offset, raw_size, characteristics });
    }
    virtual_ranges.sort_unstable();
    if virtual_ranges.windows(2).any(|w| w[0].1 > w[1].0) { return Err(PeImageError::OverlappingSections); }

    // A nonzero PE entry point must land inside an executable section. This is
    // a structural check only; it does not establish that translated code can run.
    if entry != 0 {
        if entry >= image_size {
            return Err(PeImageError::EntryPointOutsideImage);
        }
        let executable = sections.iter().any(|section| {
            if !section.executable() { return false; }
            let start = section.virtual_address as u64;
            let end = start + section.virtual_size.max(section.raw_size) as u64;
            (entry as u64) >= start && (entry as u64) < end
        });
        if !executable { return Err(PeImageError::EntryPointNotExecutable); }
    }

    let mut image = vec![0u8; image_size as usize];
    let headers = range(file.len(), 0, headers_size as usize, PeImageError::InvalidImageLayout)?;
    image[..headers_size as usize].copy_from_slice(&file[headers]);
    for section in &sections {
        if section.raw_size == 0 { continue; }
        let src = range(file.len(), section.raw_offset as usize, section.raw_size as usize, PeImageError::SectionRawDataOutsideFile)?;
        let dst = range(image.len(), section.virtual_address as usize, section.raw_size as usize, PeImageError::SectionOutsideImage)?;
        image[dst].copy_from_slice(&file[src]);
    }

    let delta128 = mapped_base as i128 - preferred as i128;
    let delta = i64::try_from(delta128).map_err(|_| PeImageError::RelocationDeltaOutOfRange)?;
    let relocation_report = if reloc_rva != 0 && reloc_size != 0 {
        let r = range(image.len(), reloc_rva as usize, reloc_size as usize, PeImageError::DirectoryOutsideImage)?;
        let bytes = image[r].to_vec();
        apply_base_relocations(&mut image, &bytes, delta)?
    } else if delta != 0 {
        return Err(PeImageError::MissingRelocations);
    } else {
        BaseRelocationReport::default()
    };
    let imports = parse_imports(&image, import_rva, import_size)?;
    let delay_imports = parse_delay_imports(&image, delay_rva, delay_size)
        .map_err(PeImageError::DelayImports)?;
    let runtime_functions = parse_exception_directory(&image, exception_rva, exception_size)?;
    Ok(PeImage {
        preferred_base: preferred, mapped_base, entry_point_rva: entry,
        size_of_image: image_size, size_of_headers: headers_size,
        sections, image, imports, delay_imports, runtime_functions, relocation_report,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportCategory {
    Memory, Threads, Filesystem, Networking, Graphics, Audio, Input, Security, Runtime, Unknown,
}
/// Coarse inventory only. No category implies a working Win32 compatibility shim.
pub fn classify_import(dll: &str, symbol: &ImportedSymbol) -> ImportCategory {
    let dll = dll.to_ascii_lowercase();
    let name = match symbol {
        ImportedSymbol::Name { name, .. } => name.to_ascii_lowercase(),
        ImportedSymbol::Ordinal(_) => return ImportCategory::Unknown,
    };
    if dll.contains("ws2_32") || dll.contains("iphlpapi") || dll.contains("winhttp") { ImportCategory::Networking }
    else if dll.contains("d3d") || dll.contains("dxgi") || dll.contains("opengl") { ImportCategory::Graphics }
    else if dll.contains("dsound") || dll.contains("xaudio") || dll.contains("winmm") { ImportCategory::Audio }
    else if dll.contains("user32") || dll.contains("gdi32") || dll.contains("imm32") { ImportCategory::Input }
    else if dll.contains("bcrypt") || dll.contains("crypt") || dll.contains("advapi") { ImportCategory::Security }
    else if dll.contains("msvcp") || dll.contains("vcruntime") || dll.contains("api-ms-win-crt") { ImportCategory::Runtime }
    else if name.contains("virtualalloc") || name.contains("virtualfree") || name.contains("heap") { ImportCategory::Memory }
    else if name.contains("createthread") || name.contains("waitforsingleobject") || name.contains("criticalsection") { ImportCategory::Threads }
    else if name.contains("createfile") || name.contains("readfile") || name.contains("writefile") || name.contains("closehandle") { ImportCategory::Filesystem }
    else { ImportCategory::Unknown }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p16(b: &mut [u8], p: usize, v: u16) { b[p..p+2].copy_from_slice(&v.to_le_bytes()); }
    fn p32(b: &mut [u8], p: usize, v: u32) { b[p..p+4].copy_from_slice(&v.to_le_bytes()); }
    fn p64(b: &mut [u8], p: usize, v: u64) { b[p..p+8].copy_from_slice(&v.to_le_bytes()); }
    fn fixture() -> Vec<u8> {
        let mut b = vec![0u8; 0x600];
        b[..2].copy_from_slice(b"MZ"); p32(&mut b, 0x3c, 0x80);
        b[0x80..0x84].copy_from_slice(b"PE\0\0"); p16(&mut b, 0x84, AMD64);
        p16(&mut b, 0x86, 2); p16(&mut b, 0x94, 240);
        let o = 0x98; p16(&mut b, o, PE32_PLUS); p32(&mut b, o+16, 0x1000);
        p64(&mut b, o+24, 0x140000000); p32(&mut b, o+32, 0x1000);
        p32(&mut b, o+36, 0x200); p32(&mut b, o+56, 0x3000);
        p32(&mut b, o+60, 0x200); p32(&mut b, o+108, 16);
        let s = o+240; b[s..s+5].copy_from_slice(b".text");
        p32(&mut b,s+8,0x100); p32(&mut b,s+12,0x1000); p32(&mut b,s+16,0x200);
        p32(&mut b,s+20,0x200); p32(&mut b,s+36,0x60000020);
        let d=s+40; b[d..d+6].copy_from_slice(b".rdata");
        p32(&mut b,d+8,0x100); p32(&mut b,d+12,0x2000); p32(&mut b,d+16,0x200);
        p32(&mut b,d+20,0x400); p32(&mut b,d+36,0x40000040);
        b[0x200..0x400].fill(0x90); b
    }
    #[test]
    fn maps_sections_and_zero_fills_virtual_tail() {
        let m = map_pe64_image(&fixture(), 0x140000000).unwrap();
        assert_eq!(&m.image[0x1000..0x1004], &[0x90;4]);
        assert_eq!(m.image[0x1200], 0);
        assert_eq!(m.sections.len(), 2);
        assert!(m.sections[0].executable());
        assert!(!m.sections[1].executable());
    }
    #[test]
    fn rejects_entry_point_outside_image_or_in_non_executable_section() {
        let mut b = fixture();
        p32(&mut b, 0x98 + 16, 0x3000);
        assert_eq!(map_pe64_image(&b, 0x140000000), Err(PeImageError::EntryPointOutsideImage));
        let mut b = fixture();
        p32(&mut b, 0x98 + 16, 0x2000);
        assert_eq!(map_pe64_image(&b, 0x140000000), Err(PeImageError::EntryPointNotExecutable));
    }

    #[test]
    fn accepts_entry_point_inside_executable_section() {
        let mapped = map_pe64_image(&fixture(), 0x140000000).unwrap();
        assert_eq!(mapped.entry_point_rva, 0x1000);
    }

    #[test]
    fn rejects_wrong_architecture_and_overlapping_sections() {
        let mut b=fixture(); p16(&mut b,0x84,0x14c);
        assert_eq!(map_pe64_image(&b,0x140000000),Err(PeImageError::UnsupportedMachine(0x14c)));
        let mut b=fixture(); p32(&mut b,0x98+240+40+12,0x1000);
        assert_eq!(map_pe64_image(&b,0x140000000),Err(PeImageError::OverlappingSections));
    }
    #[test]
    fn rejects_rebase_without_relocation_directory() {
        assert_eq!(map_pe64_image(&fixture(),0x150000000),Err(PeImageError::MissingRelocations));
    }
    #[test]
    fn categorizes_import_families_without_claiming_implementation() {
        let s=ImportedSymbol::Name{hint:0,name:"connect".into()};
        assert_eq!(classify_import("WS2_32.dll",&s),ImportCategory::Networking);
        let s=ImportedSymbol::Name{hint:0,name:"VirtualAlloc".into()};
        assert_eq!(classify_import("KERNEL32.dll",&s),ImportCategory::Memory);
    }
    #[test]
    fn parses_named_imports_and_iat_rvas() {
        let mut b = fixture();
        let opt = 0x98;
        // IMAGE_DIRECTORY_ENTRY_IMPORT: RVA 0x2000, one descriptor + terminator.
        p32(&mut b, opt + 112 + 8, 0x2000);
        p32(&mut b, opt + 112 + 12, 40);
        // .rdata raw offset 0x400 corresponds to RVA 0x2000.
        p32(&mut b, 0x400, 0x2040); // OriginalFirstThunk
        p32(&mut b, 0x40c, 0x2080); // DLL name
        p32(&mut b, 0x410, 0x2050); // FirstThunk
        b[0x480..0x48d].copy_from_slice(b"KERNEL32.dll\0");
        p64(&mut b, 0x440, 0x2060);
        p64(&mut b, 0x450, 0x2060);
        p16(&mut b, 0x460, 7);
        b[0x462..0x46f].copy_from_slice(b"VirtualAlloc\0");
        let mapped = map_pe64_image(&b, 0x140000000).unwrap();
        assert_eq!(mapped.imports.len(), 1);
        assert_eq!(mapped.imports[0].dll, "KERNEL32.dll");
        assert_eq!(mapped.imports[0].iat_rva, 0x2050);
        assert_eq!(mapped.imports[0].symbol,
            ImportedSymbol::Name { hint: 7, name: "VirtualAlloc".into() });
        assert_eq!(classify_import(&mapped.imports[0].dll, &mapped.imports[0].symbol), ImportCategory::Memory);
    }

    #[test]
    fn parses_and_validates_x64_exception_directory_runtime_functions() {
        let mut b = fixture();
        let opt = 0x98;
        // IMAGE_DIRECTORY_ENTRY_EXCEPTION is directory index 3.
        p32(&mut b, opt + 112 + 3 * 8, 0x2000);
        p32(&mut b, opt + 116 + 3 * 8, 12);
        // .rdata raw 0x400 maps to RVA 0x2000.
        p32(&mut b, 0x400, 0x1000);
        p32(&mut b, 0x404, 0x1010);
        p32(&mut b, 0x408, 0x2020);
        let mapped = map_pe64_image(&b, 0x140000000).unwrap();
        assert_eq!(mapped.runtime_functions, vec![RuntimeFunction {
            begin_rva: 0x1000, end_rva: 0x1010, unwind_info_rva: 0x2020,
        }]);
    }

    #[test]
    fn rejects_malformed_x64_exception_directory() {
        let mut b = fixture();
        let opt = 0x98;
        p32(&mut b, opt + 112 + 3 * 8, 0x2000);
        p32(&mut b, opt + 116 + 3 * 8, 11);
        assert_eq!(map_pe64_image(&b, 0x140000000),
            Err(PeImageError::InvalidExceptionDirectory));
    }

    #[test]
    fn applies_relocations_after_mapping_sections() {
        let mut b = fixture();
        // A DIR64 relocation in .rdata points to an absolute VA stored in .text.
        p64(&mut b, 0x280, 0x140001234);
        p32(&mut b, 0x98 + 112 + 5 * 8, 0x2100);
        p32(&mut b, 0x98 + 112 + 5 * 8 + 4, 12);
        p32(&mut b, 0x500, 0x1000);
        p32(&mut b, 0x504, 12);
        p16(&mut b, 0x508, 0xA080);
        p16(&mut b, 0x50a, 0);
        let mapped = map_pe64_image(&b, 0x140010000).unwrap();
        assert_eq!(
            u64::from_le_bytes(mapped.image[0x1080..0x1088].try_into().unwrap()),
            0x140011234
        );
        assert_eq!(mapped.relocation_report.dir64_applied, 1);
    }

    #[test]
    fn rejects_truncated_import_directory() {
        let mut b = fixture();
        p32(&mut b, 0x98 + 112 + 8, 0x2ff0);
        p32(&mut b, 0x98 + 112 + 12, 40);
        assert_eq!(map_pe64_image(&b, 0x140000000), Err(PeImageError::DirectoryOutsideImage));
    }

}
