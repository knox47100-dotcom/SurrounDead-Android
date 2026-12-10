//! Bounded, read-only probe for the common Unreal Pak footer prefix.
//!
//! This deliberately does not parse the Pak index, decrypt it, decompress entries,
//! or mount a virtual filesystem. The caller supplies only a bounded tail window
//! read from the user's existing file. Unknown footer extensions are left opaque.

pub const PAK_MAGIC: u32 = 0x5A6F_12E1;
pub const PAK_MAGIC_BYTES: [u8; 4] = PAK_MAGIC.to_le_bytes();
pub const MAX_TAIL_SCAN_BYTES: usize = 1024 * 1024;
const COMMON_FOOTER_PREFIX_LEN: usize = 45;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PakFooter {
    /// Absolute byte offset of the Pak magic within the container.
    pub footer_offset: u64,
    pub version: u32,
    pub index_offset: u64,
    pub index_size: u64,
    pub index_hash_sha1: [u8; 20],
    /// None means the flag byte was not present or was not a canonical bool.
    pub encrypted_index: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PakProbeError {
    TailTooLarge,
    TailOutsideFile,
    TailDoesNotReachEndOfFile,
    NoValidFooter,
}

/// Scan a caller-provided tail window for a structurally plausible common Pak
/// footer prefix. The window must end exactly at EOF and be at most 1 MiB.
/// All offsets are checked; no index bytes are read by this function.
pub fn probe_pak_footer(
    file_size: u64,
    tail_offset: u64,
    tail: &[u8],
) -> Result<PakFooter, PakProbeError> {
    if tail.len() > MAX_TAIL_SCAN_BYTES {
        return Err(PakProbeError::TailTooLarge);
    }
    let tail_len = u64::try_from(tail.len()).map_err(|_| PakProbeError::TailOutsideFile)?;
    let tail_end = tail_offset
        .checked_add(tail_len)
        .ok_or(PakProbeError::TailOutsideFile)?;
    if tail_end > file_size {
        return Err(PakProbeError::TailOutsideFile);
    }
    if tail_end != file_size {
        return Err(PakProbeError::TailDoesNotReachEndOfFile);
    }
    if tail.len() < COMMON_FOOTER_PREFIX_LEN {
        return Err(PakProbeError::NoValidFooter);
    }

    // Search from the end because modern Pak versions can append versioned
    // footer data after the common prefix.
    for pos in (0..=tail.len() - COMMON_FOOTER_PREFIX_LEN).rev() {
        if tail[pos..pos + 4] != PAK_MAGIC_BYTES {
            continue;
        }
        let footer_offset = match tail_offset.checked_add(pos as u64) {
            Some(value) => value,
            None => continue,
        };
        let version = read_u32(&tail[pos + 4..pos + 8]);
        let index_offset = read_u64(&tail[pos + 8..pos + 16]);
        let index_size = read_u64(&tail[pos + 16..pos + 24]);
        let mut index_hash_sha1 = [0u8; 20];
        index_hash_sha1.copy_from_slice(&tail[pos + 24..pos + 44]);
        let encrypted_index = match tail[pos + 44] {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        };

        let Some(index_end) = index_offset.checked_add(index_size) else {
            continue;
        };
        // The index must be non-empty, entirely before its footer, and inside
        // the actual container. This rejects most accidental magic matches.
        if index_size == 0 || index_end > footer_offset || index_end > file_size {
            continue;
        }

        return Ok(PakFooter {
            footer_offset,
            version,
            index_offset,
            index_size,
            index_hash_sha1,
            encrypted_index,
        });
    }

    Err(PakProbeError::NoValidFooter)
}

fn read_u32(bytes: &[u8]) -> u32 {
    u32::from_le_bytes(bytes[0..4].try_into().expect("fixed-size slice"))
}

fn read_u64(bytes: &[u8]) -> u64 {
    u64::from_le_bytes(bytes[0..8].try_into().expect("fixed-size slice"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_file(extra_after_footer: &[u8], encrypted: u8) -> (u64, u64, Vec<u8>) {
        let mut file = vec![0xCC; 128];
        let footer_at = file.len();
        file.extend_from_slice(&PAK_MAGIC_BYTES);
        file.extend_from_slice(&11u32.to_le_bytes());
        file.extend_from_slice(&16u64.to_le_bytes());
        file.extend_from_slice(&64u64.to_le_bytes());
        file.extend_from_slice(&[0x5A; 20]);
        file.push(encrypted);
        file.extend_from_slice(extra_after_footer);
        let file_size = file.len() as u64;
        let tail_offset = 0;
        (file_size, tail_offset, file)
    }

    #[test]
    fn finds_common_footer_prefix_and_reports_encrypted_index_flag() {
        let (size, offset, bytes) = synthetic_file(&[0xAA; 80], 1);
        let footer = probe_pak_footer(size, offset, &bytes).unwrap();
        assert_eq!(footer.footer_offset, 128);
        assert_eq!(footer.version, 11);
        assert_eq!(footer.index_offset, 16);
        assert_eq!(footer.index_size, 64);
        assert_eq!(footer.index_hash_sha1, [0x5A; 20]);
        assert_eq!(footer.encrypted_index, Some(true));
    }

    #[test]
    fn reports_unencrypted_index() {
        let (size, offset, bytes) = synthetic_file(&[], 0);
        assert_eq!(
            probe_pak_footer(size, offset, &bytes).unwrap().encrypted_index,
            Some(false)
        );
    }

    #[test]
    fn rejects_footer_with_index_past_footer() {
        let (size, offset, mut bytes) = synthetic_file(&[], 0);
        let footer_at = 128;
        bytes[footer_at + 8..footer_at + 16].copy_from_slice(&u64::MAX.to_le_bytes());
        assert_eq!(
            probe_pak_footer(size, offset, &bytes),
            Err(PakProbeError::NoValidFooter)
        );
    }

    #[test]
    fn rejects_window_that_does_not_reach_eof() {
        assert_eq!(
            probe_pak_footer(100, 0, &[0; 45]),
            Err(PakProbeError::TailDoesNotReachEndOfFile)
        );
    }

    #[test]
    fn rejects_window_larger_than_scan_limit() {
        let bytes = vec![0; MAX_TAIL_SCAN_BYTES + 1];
        assert_eq!(
            probe_pak_footer(bytes.len() as u64, 0, &bytes),
            Err(PakProbeError::TailTooLarge)
        );
    }

    #[test]
    fn ignores_false_magic_with_invalid_index_bounds() {
        let mut bytes = vec![0u8; 96];
        bytes[8..12].copy_from_slice(&PAK_MAGIC_BYTES);
        bytes[12..16].copy_from_slice(&11u32.to_le_bytes());
        bytes[16..24].copy_from_slice(&80u64.to_le_bytes());
        bytes[24..32].copy_from_slice(&40u64.to_le_bytes());
        let size = bytes.len() as u64;
        assert_eq!(
            probe_pak_footer(size, 0, &bytes),
            Err(PakProbeError::NoValidFooter)
        );
    }
}
