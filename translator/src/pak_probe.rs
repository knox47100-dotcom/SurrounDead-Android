//! Bounded, read-only Unreal Pak footer parser.
//!
//! Parses known FPakInfo footer layouts (versions 1-11) without reading,
//! decrypting, decompressing or mounting the index. Unknown versions/layouts
//! fail closed. The caller supplies a tail window ending exactly at EOF.

pub const PAK_MAGIC: u32 = 0x5A6F_12E1;
pub const PAK_MAGIC_BYTES: [u8; 4] = PAK_MAGIC.to_le_bytes();
pub const MAX_TAIL_SCAN_BYTES: usize = 1024 * 1024;
const COMMON_FIELDS_LEN: usize = 44;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PakFooter {
    /// Absolute start of the complete serialized footer (including any GUID/flag).
    pub footer_offset: u64,
    pub version: u32,
    pub index_offset: u64,
    pub index_size: u64,
    pub index_hash_sha1: [u8; 20],
    pub encrypted_index: Option<bool>,
    pub encryption_key_guid: Option<[u8; 16]>,
    pub frozen_index: Option<bool>,
    pub compression_methods: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PakProbeError {
    TailTooLarge,
    TailOutsideFile,
    TailDoesNotReachEndOfFile,
    NoValidFooter,
}

/// Parse known footer candidates from a bounded file tail.
/// Versions 8 and 9 have historical layout variants; both known v8 sizes are
/// tried. Compression names are reported only, never interpreted as codecs.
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

    // Candidate layouts are ordered largest-first to avoid accepting a shorter
    // false-positive footer embedded inside a newer footer's metadata.
    const CANDIDATES: &[(usize, usize, usize, bool)] = &[
        (222, 17, 5, true),  // v9: GUID + encrypted + common + frozen + 5 names
        (221, 17, 5, false), // v8B, v10, v11
        (189, 17, 4, false), // v8A
        (61, 17, 0, false),  // v7
        (45, 1, 0, false),   // v4-v6
        (44, 0, 0, false),   // v1-v3
    ];

    for &(total_len, prefix_len, method_count, frozen_present) in CANDIDATES {
        if tail.len() < total_len {
            continue;
        }
        // FPakInfo is serialized at the physical end of a .pak. Do not
        // accept a plausible-looking footer embedded earlier in the tail:
        // that can be stale data or arbitrary payload bytes.
        let pos = tail.len() - total_len;
        let magic_pos = pos + prefix_len;
        if tail.get(magic_pos..magic_pos + 4) != Some(PAK_MAGIC_BYTES.as_slice()) {
            continue;
        }
        let version = read_u32(tail, magic_pos + 4)?;
        let expected = match version {
            1..=3 => (44, 0, 0, false),
            4..=6 => (45, 1, 0, false),
            7 => (61, 17, 0, false),
            8 if total_len == 189 => (189, 17, 4, false),
            8 if total_len == 221 => (221, 17, 5, false),
            9 => (222, 17, 5, true),
            10..=11 => (221, 17, 5, false),
            _ => continue,
        };
        if (total_len, prefix_len, method_count, frozen_present) != expected {
            continue;
        }

        let footer_offset = match tail_offset.checked_add(pos as u64) {
            Some(value) => value,
            None => continue,
        };
        let encrypted_index = if version >= 4 {
            match tail[pos + if version >= 7 { 16 } else { 0 }] {
                0 => Some(false),
                1 => Some(true),
                _ => continue,
            }
        } else {
            Some(false)
        };
        let encryption_key_guid = if version >= 7 {
            let mut guid = [0u8; 16];
            guid.copy_from_slice(&tail[pos..pos + 16]);
            Some(guid)
        } else {
            None
        };

        let index_offset = read_u64(tail, magic_pos + 8)?;
        let index_size = read_u64(tail, magic_pos + 16)?;
        let mut index_hash_sha1 = [0u8; 20];
        index_hash_sha1.copy_from_slice(&tail[magic_pos + 24..magic_pos + 44]);
        let index_end = match index_offset.checked_add(index_size) {
            Some(value) => value,
            None => continue,
        };
        if index_size == 0 || index_end > footer_offset || index_end > file_size {
            continue;
        }

        let mut cursor = magic_pos + COMMON_FIELDS_LEN;
        let frozen_index = if frozen_present {
            let flag = tail[cursor];
            cursor += 1;
            match flag {
                0 => Some(false),
                1 => Some(true),
                _ => continue,
            }
        } else {
            None
        };

        let mut compression_methods = if version < 8 {
            vec!["Zlib".to_string(), "Gzip".to_string(), "Oodle".to_string()]
        } else {
            Vec::with_capacity(method_count)
        };
        if version >= 8 {
            let names_bytes = method_count * 32;
            if cursor
                .checked_add(names_bytes)
                .filter(|end| *end <= pos + total_len)
                .is_none()
            {
                continue;
            }
            let mut valid = true;
            for slot in 0..method_count {
                let start = cursor + slot * 32;
                let raw = &tail[start..start + 32];
                let end = raw.iter().position(|byte| *byte == 0).unwrap_or(raw.len());
                if end == 0 {
                    continue;
                }
                if !raw[..end].iter().all(|byte| (0x20..=0x7e).contains(byte))
                    || raw[end..].iter().any(|byte| *byte != 0)
                {
                    valid = false;
                    break;
                }
                compression_methods.push(String::from_utf8_lossy(&raw[..end]).into_owned());
            }
            if !valid {
                continue;
            }
        }

        return Ok(PakFooter {
            footer_offset,
            version,
            index_offset,
            index_size,
            index_hash_sha1,
            encrypted_index,
            encryption_key_guid,
            frozen_index,
            compression_methods,
        });
    }
    Err(PakProbeError::NoValidFooter)
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, PakProbeError> {
    let end = offset.checked_add(4).ok_or(PakProbeError::NoValidFooter)?;
    let field = bytes.get(offset..end).ok_or(PakProbeError::NoValidFooter)?;
    Ok(u32::from_le_bytes(
        field.try_into().expect("fixed-size slice"),
    ))
}

fn read_u64(bytes: &[u8], offset: usize) -> Result<u64, PakProbeError> {
    let end = offset.checked_add(8).ok_or(PakProbeError::NoValidFooter)?;
    let field = bytes.get(offset..end).ok_or(PakProbeError::NoValidFooter)?;
    Ok(u64::from_le_bytes(
        field.try_into().expect("fixed-size slice"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_footer(version: u32, encrypted: u8, names: usize, frozen: Option<u8>) -> Vec<u8> {
        let prefix = if version >= 7 {
            17
        } else if version >= 4 {
            1
        } else {
            0
        };
        let names_len = names * 32;
        let frozen_len = if frozen.is_some() { 1 } else { 0 };
        let mut bytes = vec![0xCC; 128];
        if version >= 7 {
            bytes.extend_from_slice(&[0xA5; 16]);
            bytes.push(encrypted);
        } else if version >= 4 {
            bytes.push(encrypted);
        }
        bytes.extend_from_slice(&PAK_MAGIC_BYTES);
        bytes.extend_from_slice(&version.to_le_bytes());
        bytes.extend_from_slice(&16u64.to_le_bytes());
        bytes.extend_from_slice(&64u64.to_le_bytes());
        bytes.extend_from_slice(&[0x5A; 20]);
        if let Some(flag) = frozen {
            bytes.push(flag);
        }
        for name in ["Zlib", "Oodle", "LZ4", "Zstd", ""].iter().take(names) {
            let mut slot = [0u8; 32];
            slot[..name.len()].copy_from_slice(name.as_bytes());
            bytes.extend_from_slice(&slot);
        }
        assert_eq!(
            bytes.len(),
            128 + prefix + COMMON_FIELDS_LEN + frozen_len + names_len
        );
        bytes
    }

    #[test]
    fn parses_legacy_versions_without_serialized_encryption_flag() {
        let bytes = make_footer(3, 0, 0, None);
        let footer = probe_pak_footer(bytes.len() as u64, 0, &bytes).unwrap();
        assert_eq!(footer.version, 3);
        assert_eq!(footer.encrypted_index, Some(false));
        assert_eq!(footer.compression_methods, ["Zlib", "Gzip", "Oodle"]);
    }

    #[test]
    fn parses_v4_to_v6_encryption_flag_before_magic() {
        let bytes = make_footer(6, 1, 0, None);
        let footer = probe_pak_footer(bytes.len() as u64, 0, &bytes).unwrap();
        assert_eq!(footer.encrypted_index, Some(true));
        assert_eq!(footer.footer_offset, 128);
    }

    #[test]
    fn parses_v7_guid_and_encryption_flag() {
        let bytes = make_footer(7, 1, 0, None);
        let footer = probe_pak_footer(bytes.len() as u64, 0, &bytes).unwrap();
        assert_eq!(footer.encryption_key_guid, Some([0xA5; 16]));
        assert_eq!(footer.encrypted_index, Some(true));
    }

    #[test]
    fn parses_both_known_v8_layout_sizes() {
        for (names, expected_len) in [(4, 189usize), (5, 221usize)] {
            let bytes = make_footer(8, 0, names, None);
            let footer = probe_pak_footer(bytes.len() as u64, 0, &bytes).unwrap();
            assert_eq!(footer.compression_methods.len(), 4);
            assert_eq!(bytes.len() - 128, expected_len);
        }
    }

    #[test]
    fn parses_v9_frozen_flag_and_v10_v11_layouts() {
        let v9 = make_footer(9, 0, 5, Some(1));
        let parsed = probe_pak_footer(v9.len() as u64, 0, &v9).unwrap();
        assert_eq!(parsed.frozen_index, Some(true));
        for version in [10, 11] {
            let bytes = make_footer(version, 0, 5, None);
            assert_eq!(
                probe_pak_footer(bytes.len() as u64, 0, &bytes)
                    .unwrap()
                    .version,
                version
            );
        }
    }

    #[test]
    fn rejects_noncanonical_flags_and_unknown_versions() {
        let mut bytes = make_footer(6, 0, 0, None);
        bytes[128] = 7;
        assert_eq!(
            probe_pak_footer(bytes.len() as u64, 0, &bytes),
            Err(PakProbeError::NoValidFooter)
        );
        let mut unknown = make_footer(11, 0, 5, None);
        let magic = 128 + 17;
        unknown[magic + 4..magic + 8].copy_from_slice(&12u32.to_le_bytes());
        assert_eq!(
            probe_pak_footer(unknown.len() as u64, 0, &unknown),
            Err(PakProbeError::NoValidFooter)
        );
    }

    #[test]
    fn rejects_footer_candidate_not_at_physical_eof() {
        let valid = make_footer(6, 0, 0, None);
        let mut bytes = valid.clone();
        bytes.extend_from_slice(&[0xEE; 32]);
        assert_eq!(
            probe_pak_footer(bytes.len() as u64, 0, &bytes),
            Err(PakProbeError::NoValidFooter)
        );
    }

    #[test]
    fn rejects_bad_index_bounds_and_tail_windows() {
        let mut bytes = make_footer(11, 0, 5, None);
        let magic = 128 + 17;
        bytes[magic + 8..magic + 16].copy_from_slice(&u64::MAX.to_le_bytes());
        assert_eq!(
            probe_pak_footer(bytes.len() as u64, 0, &bytes),
            Err(PakProbeError::NoValidFooter)
        );
        assert_eq!(
            probe_pak_footer(100, 0, &[0; 45]),
            Err(PakProbeError::TailDoesNotReachEndOfFile)
        );
        let oversized = vec![0; MAX_TAIL_SCAN_BYTES + 1];
        assert_eq!(
            probe_pak_footer(oversized.len() as u64, 0, &oversized),
            Err(PakProbeError::TailTooLarge)
        );
    }
}
