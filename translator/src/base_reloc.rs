//! Bounded PE base-relocation support for a flat, RVA-indexed image buffer.
//!
//! The caller must first lay out PE headers and sections at their RVAs. This
//! module only applies IMAGE_BASE_RELOCATION records to that already-mapped
//! byte buffer; it is not a PE loader and does not resolve imports or protections.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BaseRelocationError {
    TruncatedDirectoryHeader,
    InvalidBlockSize,
    BlockExceedsDirectory,
    UnsupportedRelocationType(u16),
    TargetOutsideImage,
    RelocatedValueOverflow,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BaseRelocationReport {
    pub directory_bytes: usize,
    pub blocks_seen: usize,
    pub entries_seen: usize,
    pub absolute_entries_ignored: usize,
    pub highlow_applied: usize,
    pub dir64_applied: usize,
}

#[derive(Debug, Clone, Copy)]
enum Relocation {
    HighLow { rva: usize, value: u32 },
    Dir64 { rva: usize, value: u64 },
}

fn add_delta_u32(value: u32, delta: i64) -> Result<u32, BaseRelocationError> {
    let relocated = value as i128 + delta as i128;
    u32::try_from(relocated).map_err(|_| BaseRelocationError::RelocatedValueOverflow)
}

fn add_delta_u64(value: u64, delta: i64) -> Result<u64, BaseRelocationError> {
    let relocated = value as i128 + delta as i128;
    u64::try_from(relocated).map_err(|_| BaseRelocationError::RelocatedValueOverflow)
}

/// Applies PE IMAGE_BASE_RELOCATION records to a flat image buffer indexed by
/// RVA. Supported types are ABSOLUTE (padding), HIGHLOW (32-bit), and DIR64
/// (64-bit). All records and arithmetic are validated before any bytes change,
/// so malformed input cannot leave a partially relocated image.
pub fn apply_base_relocations(
    image: &mut [u8],
    directory: &[u8],
    image_base_delta: i64,
) -> Result<BaseRelocationReport, BaseRelocationError> {
    let mut report = BaseRelocationReport {
        directory_bytes: directory.len(),
        ..BaseRelocationReport::default()
    };
    let mut cursor = 0usize;
    let mut operations = Vec::new();

    while cursor < directory.len() {
        if directory.len() - cursor < 8 {
            if directory[cursor..].iter().all(|byte| *byte == 0) {
                break;
            }
            return Err(BaseRelocationError::TruncatedDirectoryHeader);
        }

        let page_rva = u32::from_le_bytes(directory[cursor..cursor + 4].try_into().unwrap());
        let block_size =
            u32::from_le_bytes(directory[cursor + 4..cursor + 8].try_into().unwrap()) as usize;

        // A zero-filled tail is directory padding, not a relocation block.
        if page_rva == 0
            && block_size == 0
            && directory[cursor..].iter().all(|byte| *byte == 0)
        {
            break;
        }
        if block_size < 8 || (block_size - 8) % 2 != 0 {
            return Err(BaseRelocationError::InvalidBlockSize);
        }
        let block_end = cursor
            .checked_add(block_size)
            .filter(|end| *end <= directory.len())
            .ok_or(BaseRelocationError::BlockExceedsDirectory)?;

        report.blocks_seen += 1;
        for entry_bytes in directory[cursor + 8..block_end].chunks_exact(2) {
            report.entries_seen += 1;
            let entry = u16::from_le_bytes(entry_bytes.try_into().unwrap());
            let relocation_type = entry >> 12;
            let offset = (entry & 0x0fff) as usize;
            let rva = (page_rva as usize)
                .checked_add(offset)
                .ok_or(BaseRelocationError::TargetOutsideImage)?;

            match relocation_type {
                0 => report.absolute_entries_ignored += 1,
                3 => {
                    let end = rva
                        .checked_add(4)
                        .filter(|end| *end <= image.len())
                        .ok_or(BaseRelocationError::TargetOutsideImage)?;
                    let value = u32::from_le_bytes(image[rva..end].try_into().unwrap());
                    operations.push(Relocation::HighLow {
                        rva,
                        value: add_delta_u32(value, image_base_delta)?,
                    });
                }
                10 => {
                    let end = rva
                        .checked_add(8)
                        .filter(|end| *end <= image.len())
                        .ok_or(BaseRelocationError::TargetOutsideImage)?;
                    let value = u64::from_le_bytes(image[rva..end].try_into().unwrap());
                    operations.push(Relocation::Dir64 {
                        rva,
                        value: add_delta_u64(value, image_base_delta)?,
                    });
                }
                other => return Err(BaseRelocationError::UnsupportedRelocationType(other)),
            }
        }
        cursor = block_end;
    }

    // Commit only after the complete directory has passed validation.
    for operation in operations {
        match operation {
            Relocation::HighLow { rva, value } => {
                image[rva..rva + 4].copy_from_slice(&value.to_le_bytes());
                report.highlow_applied += 1;
            }
            Relocation::Dir64 { rva, value } => {
                image[rva..rva + 8].copy_from_slice(&value.to_le_bytes());
                report.dir64_applied += 1;
            }
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(page_rva: u32, entries: &[u16]) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&page_rva.to_le_bytes());
        bytes.extend_from_slice(&((8 + entries.len() * 2) as u32).to_le_bytes());
        for entry in entries {
            bytes.extend_from_slice(&entry.to_le_bytes());
        }
        bytes
    }

    #[test]
    fn applies_dir64_highlow_and_ignores_absolute_padding() {
        let mut image = vec![0u8; 0x3000];
        image[0x1010..0x1018].copy_from_slice(&0x0000_0001_4000_1234u64.to_le_bytes());
        image[0x1020..0x1024].copy_from_slice(&0x1234_5678u32.to_le_bytes());
        let directory = block(0x1000, &[0xA010, 0x3020, 0x0000]);

        let report = apply_base_relocations(&mut image, &directory, 0x10000).unwrap();
        assert_eq!(report.blocks_seen, 1);
        assert_eq!(report.entries_seen, 3);
        assert_eq!(report.absolute_entries_ignored, 1);
        assert_eq!(report.dir64_applied, 1);
        assert_eq!(report.highlow_applied, 1);
        assert_eq!(
            u64::from_le_bytes(image[0x1010..0x1018].try_into().unwrap()),
            0x0000_0001_4001_1234
        );
        assert_eq!(
            u32::from_le_bytes(image[0x1020..0x1024].try_into().unwrap()),
            0x1235_5678
        );
    }

    #[test]
    fn supports_negative_relocation_delta() {
        let mut image = vec![0u8; 0x2000];
        image[0x1008..0x1010].copy_from_slice(&0x1000u64.to_le_bytes());
        let directory = block(0x1000, &[0xA008]);
        apply_base_relocations(&mut image, &directory, -0x100).unwrap();
        assert_eq!(
            u64::from_le_bytes(image[0x1008..0x1010].try_into().unwrap()),
            0xF00
        );
    }

    #[test]
    fn rejects_unsupported_type_without_mutating_image() {
        let mut image = vec![0x5Au8; 0x2000];
        let before = image.clone();
        let directory = block(0x1000, &[0x4010]);
        assert_eq!(
            apply_base_relocations(&mut image, &directory, 0x1000),
            Err(BaseRelocationError::UnsupportedRelocationType(4))
        );
        assert_eq!(image, before);
    }

    #[test]
    fn rejects_out_of_bounds_target_without_mutating_image() {
        let mut image = vec![0x5Au8; 0x1000];
        let before = image.clone();
        let directory = block(0x1000, &[0xAFFF]);
        assert_eq!(
            apply_base_relocations(&mut image, &directory, 0x1000),
            Err(BaseRelocationError::TargetOutsideImage)
        );
        assert_eq!(image, before);
    }

    #[test]
    fn rejects_truncated_or_malformed_blocks() {
        let mut image = vec![0u8; 0x2000];
        assert_eq!(
            apply_base_relocations(&mut image, &[1, 2, 3], 0),
            Err(BaseRelocationError::TruncatedDirectoryHeader)
        );
        let mut malformed = Vec::new();
        malformed.extend_from_slice(&0x1000u32.to_le_bytes());
        malformed.extend_from_slice(&9u32.to_le_bytes());
        malformed.push(0);
        assert_eq!(
            apply_base_relocations(&mut image, &malformed, 0),
            Err(BaseRelocationError::InvalidBlockSize)
        );
    }

    #[test]
    fn validates_relocated_value_overflow_before_mutation() {
        let mut image = vec![0u8; 0x2000];
        image[0x1008..0x1010].copy_from_slice(&u64::MAX.to_le_bytes());
        let before = image.clone();
        let directory = block(0x1000, &[0xA008]);
        assert_eq!(
            apply_base_relocations(&mut image, &directory, 1),
            Err(BaseRelocationError::RelocatedValueOverflow)
        );
        assert_eq!(image, before);
    }

    #[test]
    fn accepts_zero_filled_directory_padding() {
        let mut image = vec![0u8; 0x1000];
        let mut directory = block(0x1000, &[0]);
        directory.extend_from_slice(&[0; 4]);
        let report = apply_base_relocations(&mut image, &directory, 0).unwrap();
        assert_eq!(report.blocks_seen, 1);
        assert_eq!(report.absolute_entries_ignored, 1);
    }
}
