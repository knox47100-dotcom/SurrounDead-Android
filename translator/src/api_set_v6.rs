//! Bounded parser and resolver for Windows API-set namespace schema v6.
//!
//! API-set DLL names (api-ms-win-* / ext-ms-win-*) are contracts, not physical
//! DLL files. This module parses the guest's supplied schema blob and resolves
//! a contract to its selected host DLL. It does not invent a host mapping or
//! load the resulting DLL; callers must still load/register that guest module.
use std::collections::BTreeMap;

pub const API_SET_V6_HEADER_SIZE: usize = 28;
pub const API_SET_V6_ENTRY_SIZE: usize = 24;
pub const API_SET_V6_VALUE_SIZE: usize = 20;
pub const MAX_API_SET_ENTRIES: usize = 16_384;
pub const MAX_API_SET_VALUES_PER_ENTRY: usize = 256;
pub const MAX_API_SET_NAME_BYTES: usize = 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiSetError {
    Truncated,
    UnsupportedVersion(u32),
    InvalidNamespaceSize,
    CountLimitExceeded,
    InvalidEntryRange,
    InvalidValueRange,
    InvalidUtf16,
    InvalidName,
    DuplicateContract(String),
    MissingContract(String),
    MissingHost(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiSetValue {
    /// Optional importing-module alias; empty means the default host.
    pub alias: String,
    pub host: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiSetContract {
    pub name: String,
    pub values: Vec<ApiSetValue>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiSetNamespaceV6 {
    pub namespace_size: usize,
    contracts: BTreeMap<String, ApiSetContract>,
}

impl ApiSetNamespaceV6 {
    pub fn parse(bytes: &[u8]) -> Result<Self, ApiSetError> {
        if bytes.len() < API_SET_V6_HEADER_SIZE {
            return Err(ApiSetError::Truncated);
        }
        let version = read_u32(bytes, 0)?;
        if version != 6 {
            return Err(ApiSetError::UnsupportedVersion(version));
        }
        let namespace_size = read_u32(bytes, 4)? as usize;
        let count = read_u32(bytes, 12)? as usize;
        let entry_offset = read_u32(bytes, 16)? as usize;
        if namespace_size < API_SET_V6_HEADER_SIZE || namespace_size > bytes.len() {
            return Err(ApiSetError::InvalidNamespaceSize);
        }
        if count > MAX_API_SET_ENTRIES {
            return Err(ApiSetError::CountLimitExceeded);
        }
        let entries_bytes = count.checked_mul(API_SET_V6_ENTRY_SIZE)
            .ok_or(ApiSetError::InvalidEntryRange)?;
        checked_range(entry_offset, entries_bytes, namespace_size)
            .ok_or(ApiSetError::InvalidEntryRange)?;

        let mut contracts = BTreeMap::new();
        for index in 0..count {
            let at = entry_offset + index * API_SET_V6_ENTRY_SIZE;
            let name_offset = read_u32(bytes, at + 4)? as usize;
            let name_length = read_u32(bytes, at + 8)? as usize;
            let hashed_length = read_u32(bytes, at + 12)? as usize;
            let value_offset = read_u32(bytes, at + 16)? as usize;
            let value_count = read_u32(bytes, at + 20)? as usize;
            if value_count == 0 || value_count > MAX_API_SET_VALUES_PER_ENTRY
                || hashed_length > name_length || hashed_length % 2 != 0 {
                return Err(ApiSetError::InvalidEntryRange);
            }
            let name = read_utf16(bytes, name_offset, name_length, namespace_size)?;
            let key = normalize_contract(&name)?;
            let value_bytes = value_count.checked_mul(API_SET_V6_VALUE_SIZE)
                .ok_or(ApiSetError::InvalidValueRange)?;
            checked_range(value_offset, value_bytes, namespace_size)
                .ok_or(ApiSetError::InvalidValueRange)?;
            let mut values = Vec::with_capacity(value_count);
            for value_index in 0..value_count {
                let value_at = value_offset + value_index * API_SET_V6_VALUE_SIZE;
                let alias_offset = read_u32(bytes, value_at + 4)? as usize;
                let alias_length = read_u32(bytes, value_at + 8)? as usize;
                let host_offset = read_u32(bytes, value_at + 12)? as usize;
                let host_length = read_u32(bytes, value_at + 16)? as usize;
                let alias = if alias_length == 0 { String::new() }
                    else { read_utf16(bytes, alias_offset, alias_length, namespace_size)? };
                let host = read_utf16(bytes, host_offset, host_length, namespace_size)?;
                if host.is_empty() || host.contains('/') || host.contains('\\') {
                    return Err(ApiSetError::InvalidName);
                }
                values.push(ApiSetValue { alias: alias.to_ascii_lowercase(), host });
            }
            if contracts.insert(key.clone(), ApiSetContract { name, values }).is_some() {
                return Err(ApiSetError::DuplicateContract(key));
            }
        }
        Ok(Self { namespace_size, contracts })
    }

    pub fn contract_count(&self) -> usize { self.contracts.len() }

    pub fn resolve(&self, contract: &str, importing_module: Option<&str>) -> Result<&str, ApiSetError> {
        let key = normalize_contract(contract)?;
        let entry = self.contracts.get(&key)
            .ok_or_else(|| ApiSetError::MissingContract(key.clone()))?;
        if let Some(importer) = importing_module {
            let importer = normalize_module(importer);
            if let Some(value) = entry.values.iter().find(|v| !v.alias.is_empty() && normalize_module(&v.alias) == importer) {
                return Ok(&value.host);
            }
        }
        entry.values.iter().find(|v| v.alias.is_empty()).or_else(|| entry.values.first())
            .map(|v| v.host.as_str())
            .ok_or(ApiSetError::MissingHost(key))
    }
}

fn checked_range(offset: usize, length: usize, limit: usize) -> Option<std::ops::Range<usize>> {
    let end = offset.checked_add(length)?;
    if end > limit { None } else { Some(offset..end) }
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, ApiSetError> {
    let slice = bytes.get(offset..offset.checked_add(4).ok_or(ApiSetError::Truncated)?)
        .ok_or(ApiSetError::Truncated)?;
    Ok(u32::from_le_bytes(slice.try_into().map_err(|_| ApiSetError::Truncated)?))
}

fn read_utf16(bytes: &[u8], offset: usize, length: usize, limit: usize) -> Result<String, ApiSetError> {
    if length == 0 || length % 2 != 0 || length > MAX_API_SET_NAME_BYTES {
        return Err(ApiSetError::InvalidName);
    }
    let range = checked_range(offset, length, limit).ok_or(ApiSetError::InvalidEntryRange)?;
    let units = bytes[range].chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]));
    String::from_utf16(&units.collect::<Vec<_>>()).map_err(|_| ApiSetError::InvalidUtf16)
}

fn normalize_contract(value: &str) -> Result<String, ApiSetError> {
    let mut name = value.trim().to_ascii_lowercase();
    if name.is_empty() || name.contains('/') || name.contains('\\') || name.contains('\0') {
        return Err(ApiSetError::InvalidName);
    }
    if let Some(stripped) = name.strip_suffix(".dll") { name = stripped.to_owned(); }
    if !name.starts_with("api-ms-win-") && !name.starts_with("ext-ms-win-") {
        return Err(ApiSetError::InvalidName);
    }
    Ok(name)
}

fn normalize_module(value: &str) -> String {
    let mut name = value.trim().to_ascii_lowercase();
    if !name.ends_with(".dll") { name.push_str(".dll"); }
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put32(b: &mut [u8], at: usize, v: u32) { b[at..at+4].copy_from_slice(&v.to_le_bytes()); }
    fn put16s(b: &mut Vec<u8>, s: &str) -> (u32, u32) {
        let offset = b.len() as u32;
        for unit in s.encode_utf16() { b.extend_from_slice(&unit.to_le_bytes()); }
        (offset, (b.len() as u32) - offset)
    }

    fn fixture() -> Vec<u8> {
        let mut b = vec![0u8; 28 + 24 + 2 * 20];
        put32(&mut b, 0, 6);
        put32(&mut b, 12, 1);
        put32(&mut b, 16, 28);
        // Strings are appended after the fixed tables.
        let (contract, contract_len) = put16s(&mut b, "api-ms-win-core-file-l1-1-0");
        let (alias, alias_len) = put16s(&mut b, "game.exe");
        let (host_alias, host_alias_len) = put16s(&mut b, "kernelbase.dll");
        let (empty_host, empty_host_len) = put16s(&mut b, "kernel32.dll");
        let (empty_alias, _) = put16s(&mut b, "");
        // Rebuild table offsets and fill the one namespace entry.
        let namespace_size = b.len() as u32;
        put32(&mut b, 4, namespace_size);
        put32(&mut b, 32, contract);
        put32(&mut b, 36, contract_len);
        put32(&mut b, 40, contract_len);
        put32(&mut b, 44, 52);
        put32(&mut b, 48, 2);
        // Two value records at offsets 52 and 72.
        put32(&mut b, 56, alias);
        put32(&mut b, 60, alias_len);
        put32(&mut b, 64, host_alias);
        put32(&mut b, 68, host_alias_len);
        put32(&mut b, 76, empty_alias);
        put32(&mut b, 80, 0);
        put32(&mut b, 84, empty_host);
        put32(&mut b, 88, empty_host_len);
        b
    }

    #[test]
    fn parses_contract_and_selects_importer_specific_host_then_default() {
        let ns = ApiSetNamespaceV6::parse(&fixture()).unwrap();
        assert_eq!(ns.contract_count(), 1);
        assert_eq!(ns.resolve("API-MS-WIN-CORE-FILE-L1-1-0.dll", Some("game.exe")), Ok("kernelbase.dll"));
        assert_eq!(ns.resolve("api-ms-win-core-file-l1-1-0", Some("other.dll")), Ok("kernel32.dll"));
    }

    #[test]
    fn rejects_wrong_version_truncation_and_out_of_bounds_entries() {
        let mut b = fixture();
        put32(&mut b, 0, 5);
        assert_eq!(ApiSetNamespaceV6::parse(&b), Err(ApiSetError::UnsupportedVersion(5)));
        assert_eq!(ApiSetNamespaceV6::parse(&[0; 12]), Err(ApiSetError::Truncated));
        let mut bad = fixture();
        put32(&mut bad, 44, u32::MAX);
        assert_eq!(ApiSetNamespaceV6::parse(&bad), Err(ApiSetError::InvalidValueRange));
    }

    #[test]
    fn rejects_non_contract_names_and_odd_utf16_lengths() {
        assert_eq!(normalize_contract("kernel32.dll"), Err(ApiSetError::InvalidName));
        let mut bad = fixture();
        put32(&mut bad, 36, 3);
        put32(&mut bad, 40, 3);
        assert_eq!(ApiSetNamespaceV6::parse(&bad), Err(ApiSetError::InvalidName));
    }
}
