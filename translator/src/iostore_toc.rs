//! Bounded, read-only Unreal IoStore TOC header parser.
//!
//! This parses only the fixed 144-byte .utoc header. It does not decrypt,
//! decompress, mount, or interpret the variable-length TOC body or .ucas data.
//! All counts are bounded before they can drive allocations or file reads.

pub const UTOC_MAGIC: &[u8; 16] = b"-==--==--==--==-";
pub const UTOC_HEADER_SIZE: usize = 144;
pub const MAX_TOC_ENTRIES: u32 = 4_000_000;
pub const MAX_COMPRESSED_BLOCKS: u32 = 4_000_000;
pub const MAX_COMPRESSION_METHODS: u32 = 64;
pub const MAX_COMPRESSION_METHOD_NAME_LEN: u32 = 64;
pub const MAX_DIRECTORY_INDEX_SIZE: u32 = 256 * 1024 * 1024;

const FLAG_COMPRESSED: u8 = 1 << 0;
const FLAG_ENCRYPTED: u8 = 1 << 1;
const FLAG_SIGNED: u8 = 1 << 2;
const FLAG_INDEXED: u8 = 1 << 3;
const FLAG_ON_DEMAND: u8 = 1 << 4;
const KNOWN_FLAGS: u8 = FLAG_COMPRESSED | FLAG_ENCRYPTED | FLAG_SIGNED | FLAG_INDEXED | FLAG_ON_DEMAND;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IoStoreHeaderError {
    Truncated,
    BadMagic,
    UnsupportedVersion,
    InvalidHeaderSize,
    InvalidBlockEntrySize,
    InvalidFlags,
    InvalidEntryCount,
    InvalidBlockCount,
    InvalidCompressionTable,
    InvalidDirectoryIndexSize,
    InvalidPartitionInfo,
    InvalidPerfectHashCounts,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IoStoreTocHeader {
    pub version: u8,
    pub entry_count: u32,
    pub compressed_block_count: u32,
    pub compressed_block_entry_size: u32,
    pub compression_method_name_count: u32,
    pub compression_method_name_length: u32,
    pub compression_block_size: u32,
    pub directory_index_size: u32,
    pub partition_count: u32,
    pub container_id: u64,
    pub encryption_key_guid: [u8; 16],
    pub container_flags: u8,
    pub encryption_method: u8,
    pub perfect_hash_seed_count: u32,
    pub partition_size: u64,
    pub chunks_without_perfect_hash_count: u32,
}

impl IoStoreTocHeader {
    pub fn is_compressed(&self) -> bool { self.container_flags & FLAG_COMPRESSED != 0 }
    pub fn is_encrypted(&self) -> bool { self.container_flags & FLAG_ENCRYPTED != 0 }
    pub fn is_signed(&self) -> bool { self.container_flags & FLAG_SIGNED != 0 }
    pub fn is_indexed(&self) -> bool { self.container_flags & FLAG_INDEXED != 0 }
    pub fn is_on_demand(&self) -> bool { self.container_flags & FLAG_ON_DEMAND != 0 }

    /// Minimum body size for the fixed arrays that follow the header.
    /// Optional IVs, signatures, directory index and chunk metadata are
    /// intentionally excluded; a later body parser must account for them.
    pub fn minimum_fixed_body_size(&self) -> Option<u64> {
        let chunks = u64::from(self.entry_count);
        let blocks = u64::from(self.compressed_block_count);
        let mut size = chunks.checked_mul(12)?
            .checked_add(chunks.checked_mul(10)?)?
            .checked_add(blocks.checked_mul(12)?)?
            .checked_add(u64::from(self.compression_method_name_count)
                .checked_mul(u64::from(self.compression_method_name_length))?)?;
        if self.version >= 4 {
            size = size.checked_add(u64::from(self.perfect_hash_seed_count).checked_mul(4)?)?;
        }
        if self.version >= 5 {
            size = size.checked_add(u64::from(self.chunks_without_perfect_hash_count).checked_mul(4)?)?;
        }
        Some(size)
    }
}

/// Parse a .utoc fixed header. The input must contain at least 144 bytes;
/// trailing bytes are permitted because they belong to the TOC body.
pub fn parse_iostore_toc_header(bytes: &[u8]) -> Result<IoStoreTocHeader, IoStoreHeaderError> {
    if bytes.len() < UTOC_HEADER_SIZE { return Err(IoStoreHeaderError::Truncated); }
    if bytes.get(0..16) != Some(UTOC_MAGIC.as_slice()) { return Err(IoStoreHeaderError::BadMagic); }

    let version = bytes[16];
    if !(1..=10).contains(&version) { return Err(IoStoreHeaderError::UnsupportedVersion); }
    if read_u32(bytes, 20)? != UTOC_HEADER_SIZE as u32 { return Err(IoStoreHeaderError::InvalidHeaderSize); }
    let entry_count = read_u32(bytes, 24)?;
    let compressed_block_count = read_u32(bytes, 28)?;
    let compressed_block_entry_size = read_u32(bytes, 32)?;
    let compression_method_name_count = read_u32(bytes, 36)?;
    let compression_method_name_length = read_u32(bytes, 40)?;
    let compression_block_size = read_u32(bytes, 44)?;
    let directory_index_size = read_u32(bytes, 48)?;
    let partition_count_raw = read_u32(bytes, 52)?;
    let container_id = read_u64(bytes, 56)?;
    let mut encryption_key_guid = [0u8; 16];
    encryption_key_guid.copy_from_slice(&bytes[64..80]);
    let container_flags = bytes[80];
    let encryption_method = bytes[81];
    let perfect_hash_seed_count = read_u32(bytes, 84)?;
    let partition_size_raw = read_u64(bytes, 88)?;
    let chunks_without_perfect_hash_count = read_u32(bytes, 96)?;

    if compressed_block_entry_size != 12 { return Err(IoStoreHeaderError::InvalidBlockEntrySize); }
    if container_flags & !KNOWN_FLAGS != 0 { return Err(IoStoreHeaderError::InvalidFlags); }
    if entry_count > MAX_TOC_ENTRIES { return Err(IoStoreHeaderError::InvalidEntryCount); }
    if compressed_block_count > MAX_COMPRESSED_BLOCKS { return Err(IoStoreHeaderError::InvalidBlockCount); }
    if compression_method_name_count > MAX_COMPRESSION_METHODS
        || (compression_method_name_count > 0 && (compression_method_name_length == 0
            || compression_method_name_length > MAX_COMPRESSION_METHOD_NAME_LEN))
        || (compression_method_name_count == 0 && compression_method_name_length > MAX_COMPRESSION_METHOD_NAME_LEN)
        || compression_block_size == 0 {
        return Err(IoStoreHeaderError::InvalidCompressionTable);
    }
    if directory_index_size > MAX_DIRECTORY_INDEX_SIZE
        || (directory_index_size > 0 && (version < 2 || container_flags & FLAG_INDEXED == 0)) {
        return Err(IoStoreHeaderError::InvalidDirectoryIndexSize);
    }
    if version >= 3 {
        if partition_count_raw == 0 || partition_size_raw == 0 {
            return Err(IoStoreHeaderError::InvalidPartitionInfo);
        }
    }
    if version < 4 && perfect_hash_seed_count != 0 {
        return Err(IoStoreHeaderError::InvalidPerfectHashCounts);
    }
    if version < 5 && chunks_without_perfect_hash_count != 0 {
        return Err(IoStoreHeaderError::InvalidPerfectHashCounts);
    }

    Ok(IoStoreTocHeader {
        version, entry_count, compressed_block_count, compressed_block_entry_size,
        compression_method_name_count, compression_method_name_length,
        compression_block_size, directory_index_size,
        partition_count: if version >= 3 { partition_count_raw } else { 1 },
        container_id, encryption_key_guid, container_flags, encryption_method,
        perfect_hash_seed_count,
        partition_size: if version >= 3 { partition_size_raw } else { u64::MAX },
        chunks_without_perfect_hash_count,
    })
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, IoStoreHeaderError> {
    let end = offset.checked_add(4).ok_or(IoStoreHeaderError::Truncated)?;
    let field = bytes.get(offset..end).ok_or(IoStoreHeaderError::Truncated)?;
    Ok(u32::from_le_bytes(field.try_into().map_err(|_| IoStoreHeaderError::Truncated)?))
}

fn read_u64(bytes: &[u8], offset: usize) -> Result<u64, IoStoreHeaderError> {
    let end = offset.checked_add(8).ok_or(IoStoreHeaderError::Truncated)?;
    let field = bytes.get(offset..end).ok_or(IoStoreHeaderError::Truncated)?;
    Ok(u64::from_le_bytes(field.try_into().map_err(|_| IoStoreHeaderError::Truncated)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(version: u8) -> Vec<u8> {
        let mut b = vec![0u8; UTOC_HEADER_SIZE];
        b[..16].copy_from_slice(UTOC_MAGIC);
        b[16] = version;
        put32(&mut b, 20, 144);
        put32(&mut b, 24, 2);
        put32(&mut b, 28, 3);
        put32(&mut b, 32, 12);
        put32(&mut b, 36, 1);
        put32(&mut b, 40, 32);
        put32(&mut b, 44, 65536);
        put32(&mut b, 52, if version >= 3 { 1 } else { 0 });
        put64(&mut b, 88, if version >= 3 { u64::MAX } else { 0 });
        b
    }
    fn put32(b: &mut [u8], o: usize, v: u32) { b[o..o+4].copy_from_slice(&v.to_le_bytes()); }
    fn put64(b: &mut [u8], o: usize, v: u64) { b[o..o+8].copy_from_slice(&v.to_le_bytes()); }

    #[test]
    fn parses_fixed_header_and_legacy_partition_defaults() {
        let h = parse_iostore_toc_header(&fixture(2)).unwrap();
        assert_eq!(h.entry_count, 2);
        assert_eq!(h.partition_count, 1);
        assert_eq!(h.partition_size, u64::MAX);
        assert_eq!(h.minimum_fixed_body_size(), Some(2 * 12 + 2 * 10 + 3 * 12 + 32));
    }

    #[test]
    fn parses_version_three_partition_fields() {
        let h = parse_iostore_toc_header(&fixture(3)).unwrap();
        assert_eq!(h.partition_count, 1);
        assert_eq!(h.partition_size, u64::MAX);
    }

    #[test]
    fn rejects_bad_magic_version_and_truncation() {
        assert_eq!(parse_iostore_toc_header(&[0; 20]), Err(IoStoreHeaderError::Truncated));
        let mut b = fixture(2); b[0] = 0;
        assert_eq!(parse_iostore_toc_header(&b), Err(IoStoreHeaderError::BadMagic));
        let mut b = fixture(11); 
        assert_eq!(parse_iostore_toc_header(&b), Err(IoStoreHeaderError::UnsupportedVersion));
    }

    #[test]
    fn rejects_invalid_sizes_flags_and_counts() {
        let mut b = fixture(3); put32(&mut b, 32, 16);
        assert_eq!(parse_iostore_toc_header(&b), Err(IoStoreHeaderError::InvalidBlockEntrySize));
        let mut b = fixture(3); b[80] = 0x80;
        assert_eq!(parse_iostore_toc_header(&b), Err(IoStoreHeaderError::InvalidFlags));
        let mut b = fixture(3); put32(&mut b, 24, u32::MAX);
        assert_eq!(parse_iostore_toc_header(&b), Err(IoStoreHeaderError::InvalidEntryCount));
    }

    #[test]
    fn rejects_directory_and_partition_inconsistencies() {
        let mut b = fixture(3); put32(&mut b, 48, 64);
        assert_eq!(parse_iostore_toc_header(&b), Err(IoStoreHeaderError::InvalidDirectoryIndexSize));
        let mut b = fixture(3); put32(&mut b, 52, 0);
        assert_eq!(parse_iostore_toc_header(&b), Err(IoStoreHeaderError::InvalidPartitionInfo));
    }

    #[test]
    fn rejects_perfect_hash_fields_before_their_versions() {
        let mut b = fixture(3); put32(&mut b, 84, 1);
        assert_eq!(parse_iostore_toc_header(&b), Err(IoStoreHeaderError::InvalidPerfectHashCounts));
        let mut b = fixture(4); put32(&mut b, 96, 1);
        assert_eq!(parse_iostore_toc_header(&b), Err(IoStoreHeaderError::InvalidPerfectHashCounts));
    }
}
