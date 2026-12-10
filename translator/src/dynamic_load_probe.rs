//! Bounded static hints for dynamic Windows library/symbol loading.
//!
//! This scans data bytes for API-name strings only. A match does not prove
//! that the string is used, that a call site exists, or that the API is invoked.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StringEncoding {
    Ascii,
    Utf16Le,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DynamicLoadHint {
    pub name: &'static str,
    pub encoding: StringEncoding,
    pub offsets: Vec<usize>,
}

const HINT_NAMES: &[&str] = &[
    "LoadLibraryA",
    "LoadLibraryW",
    "LoadLibraryExA",
    "LoadLibraryExW",
    "GetProcAddress",
    "GetModuleHandleA",
    "GetModuleHandleW",
    "LdrLoadDll",
    "LdrGetProcedureAddress",
    "AddDllDirectory",
];

fn ascii_offsets(bytes: &[u8], needle: &[u8], limit: usize) -> Vec<usize> {
    if needle.is_empty() || needle.len() > bytes.len() || limit == 0 {
        return Vec::new();
    }
    bytes
        .windows(needle.len())
        .enumerate()
        .filter_map(|(offset, candidate)| {
            candidate
                .iter()
                .zip(needle)
                .all(|(a, b)| a.eq_ignore_ascii_case(b))
                .then_some(offset)
        })
        .take(limit)
        .collect()
}

fn utf16le_offsets(bytes: &[u8], needle: &[u8], limit: usize) -> Vec<usize> {
    let width = match needle.len().checked_mul(2) {
        Some(value) => value,
        None => return Vec::new(),
    };
    if needle.is_empty() || width > bytes.len() || limit == 0 {
        return Vec::new();
    }
    let mut offsets = Vec::new();
    for offset in (0..=bytes.len() - width).step_by(2) {
        let matches = needle.iter().enumerate().all(|(index, expected)| {
            bytes[offset + index * 2].eq_ignore_ascii_case(expected)
                && bytes[offset + index * 2 + 1] == 0
        });
        if matches {
            offsets.push(offset);
            if offsets.len() == limit {
                break;
            }
        }
    }
    offsets
}

/// Find bounded ASCII and UTF-16LE occurrences of known dynamic-loader API names.
pub fn scan_dynamic_load_hints(bytes: &[u8], max_hits_per_encoding: usize) -> Vec<DynamicLoadHint> {
    let mut hints = Vec::new();
    for name in HINT_NAMES {
        let needle = name.as_bytes();
        let ascii = ascii_offsets(bytes, needle, max_hits_per_encoding);
        if !ascii.is_empty() {
            hints.push(DynamicLoadHint {
                name,
                encoding: StringEncoding::Ascii,
                offsets: ascii,
            });
        }
        let utf16 = utf16le_offsets(bytes, needle, max_hits_per_encoding);
        if !utf16.is_empty() {
            hints.push(DynamicLoadHint {
                name,
                encoding: StringEncoding::Utf16Le,
                offsets: utf16,
            });
        }
    }
    hints
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_ascii_names_case_insensitively() {
        let hints = scan_dynamic_load_hints(b"xxLoadLibraryW\0yygetprocaddress\0", 4);
        assert!(hints.iter().any(|hint| {
            hint.name == "LoadLibraryW"
                && hint.encoding == StringEncoding::Ascii
                && hint.offsets == [2]
        }));
        assert!(hints.iter().any(|hint| {
            hint.name == "GetProcAddress"
                && hint.encoding == StringEncoding::Ascii
        }));
    }

    #[test]
    fn finds_utf16le_names_at_even_offsets() {
        let mut bytes = vec![0xCC, 0xCC];
        for byte in b"GetModuleHandleA" {
            bytes.push(*byte);
            bytes.push(0);
        }
        let hints = scan_dynamic_load_hints(&bytes, 2);
        assert!(hints.iter().any(|hint| {
            hint.name == "GetModuleHandleA"
                && hint.encoding == StringEncoding::Utf16Le
                && hint.offsets == [2]
        }));
    }

    #[test]
    fn enforces_hit_limit_and_ignores_empty_input() {
        let bytes = b"LoadLibraryALoadLibraryALoadLibraryA";
        let hints = scan_dynamic_load_hints(bytes, 1);
        let hint = hints.iter().find(|hint| {
            hint.name == "LoadLibraryA" && hint.encoding == StringEncoding::Ascii
        }).unwrap();
        assert_eq!(hint.offsets.len(), 1);
        assert!(scan_dynamic_load_hints(&[], 4).is_empty());
        assert!(scan_dynamic_load_hints(bytes, 0).is_empty());
    }
}
