//! Bounded, read-only Unreal IoStore .utoc parser.
//!
//! Parses the fixed 144-byte header and the mandatory TOC body tables.
//! It does not decrypt or decompress payloads, mount containers, or decode
//! the optional directory index. Every count and cursor advance is bounded.

pub const UTOC_MAGIC: &[u8; 16] = b"-==--==--==--==-";
pub const UTOC_HEADER_SIZE: usize = 144;
pub const MAX_TOC_ENTRIES: u32 = 4_000_000;
pub const MAX_COMPRESSED_BLOCKS: u32 = 4_000_000;
pub const MAX_COMPRESSION_METHODS: u32 = 64;
pub const MAX_COMPRESSION_METHOD_NAME_LEN: u32 = 64;
pub const MAX_DIRECTORY_INDEX_SIZE: u32 = 256 * 1024 * 1024;
pub const MAX_SIGNATURE_SIZE: u32 = 4096;

const FLAG_COMPRESSED: u8 = 1 << 0;
const FLAG_ENCRYPTED: u8 = 1 << 1;
const FLAG_SIGNED: u8 = 1 << 2;
const FLAG_INDEXED: u8 = 1 << 3;
const FLAG_ON_DEMAND: u8 = 1 << 4;
const KNOWN_FLAGS: u8 = FLAG_COMPRESSED | FLAG_ENCRYPTED | FLAG_SIGNED | FLAG_INDEXED | FLAG_ON_DEMAND;
const ENCRYPTION_AES_CTR: u8 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IoStoreError {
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
    InvalidEncryptionMethod,
    InvalidSignatureSize,
    InvalidChunkPadding,
    InvalidCompressionBlock,
    InvalidChunkRange,
    InvalidCompressionMethodIndex,
    ArithmeticOverflow,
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

    /// Size of mandatory tables through the compression-method name table.
    /// Excludes optional signature, directory index, chunk metadata and v6
    /// on-demand trailers.
    pub fn minimum_fixed_body_size(&self) -> Option<u64> {
        let chunks = u64::from(self.entry_count);
        let blocks = u64::from(self.compressed_block_count);
        let mut size = chunks.checked_mul(12)?
            .checked_add(chunks.checked_mul(10)?)?
            .checked_add(if self.version >= 4 { u64::from(self.perfect_hash_seed_count).checked_mul(4)? } else { 0 })?
            .checked_add(if self.version >= 5 { u64::from(self.chunks_without_perfect_hash_count).checked_mul(4)? } else { 0 })?
            .checked_add(blocks.checked_mul(12)?)?
            .checked_add(if self.version >= 10 && self.encryption_method == ENCRYPTION_AES_CTR {
                blocks.checked_add(if self.is_indexed() { 1 } else { 0 })?.checked_mul(12)?
            } else { 0 })?
            .checked_add(u64::from(self.compression_method_name_count)
                .checked_mul(u64::from(self.compression_method_name_length))?)?;
        if self.is_signed() {
            // Signature size is variable; the fixed minimum includes its 4-byte length only.
            size = size.checked_add(4)?;
        }
        Some(size)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IoStoreChunkId {
    pub id: u64,
    pub index: u16,
    pub chunk_type: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IoStoreChunkRange {
    pub offset: u64,
    pub length: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IoStoreCompressedBlock {
    pub offset: u64,
    pub compressed_size: u32,
    pub uncompressed_size: u32,
    pub compression_method_index: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IoStoreToc {
    pub header: IoStoreTocHeader,
    pub chunks: Vec<IoStoreChunkId>,
    pub chunk_ranges: Vec<IoStoreChunkRange>,
    pub perfect_hash_seeds: Vec<i32>,
    pub chunks_without_perfect_hash: Vec<i32>,
    pub compression_blocks: Vec<IoStoreCompressedBlock>,
    /// Slot 0 is implicit "None"; these are the on-disk names for slots 1..N.
    pub compression_method_names: Vec<String>,
    pub directory_index: Vec<u8>,
    /// Number of bytes parsed from the start of the file.
    pub parsed_bytes: usize,
}

/// Parse a .utoc fixed header. Trailing bytes are the TOC body.
pub fn parse_iostore_toc_header(bytes: &[u8]) -> Result<IoStoreTocHeader, IoStoreError> {
    if bytes.len() < UTOC_HEADER_SIZE { return Err(IoStoreError::Truncated); }
    if bytes.get(0..16) != Some(UTOC_MAGIC.as_slice()) { return Err(IoStoreError::BadMagic); }
    let version = bytes[16];
    if !(1..=10).contains(&version) { return Err(IoStoreError::UnsupportedVersion); }
    if read_u32(bytes, 20)? != UTOC_HEADER_SIZE as u32 { return Err(IoStoreError::InvalidHeaderSize); }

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

    if compressed_block_entry_size != 12 { return Err(IoStoreError::InvalidBlockEntrySize); }
    if container_flags & !KNOWN_FLAGS != 0 { return Err(IoStoreError::InvalidFlags); }
    if entry_count > MAX_TOC_ENTRIES { return Err(IoStoreError::InvalidEntryCount); }
    if compressed_block_count > MAX_COMPRESSED_BLOCKS { return Err(IoStoreError::InvalidBlockCount); }
    if compression_method_name_count > MAX_COMPRESSION_METHODS
        || (compression_method_name_count > 0 && (compression_method_name_length == 0
            || compression_method_name_length > MAX_COMPRESSION_METHOD_NAME_LEN))
        || (compression_method_name_count == 0 && compression_method_name_length > MAX_COMPRESSION_METHOD_NAME_LEN)
        || compression_block_size == 0 {
        return Err(IoStoreError::InvalidCompressionTable);
    }
    if directory_index_size > MAX_DIRECTORY_INDEX_SIZE
        || (directory_index_size > 0 && (version < 2 || container_flags & FLAG_INDEXED == 0)) {
        return Err(IoStoreError::InvalidDirectoryIndexSize);
    }
    if version >= 3 {
        if partition_count_raw == 0 || partition_size_raw == 0 {
            return Err(IoStoreError::InvalidPartitionInfo);
        }
    }
    if version < 4 && perfect_hash_seed_count != 0 {
        return Err(IoStoreError::InvalidPerfectHashCounts);
    }
    if version < 5 && chunks_without_perfect_hash_count != 0 {
        return Err(IoStoreError::InvalidPerfectHashCounts);
    }
    if version < 10 && encryption_method != 0 {
        return Err(IoStoreError::InvalidEncryptionMethod);
    }
    if version >= 10 && encryption_method > ENCRYPTION_AES_CTR {
        return Err(IoStoreError::InvalidEncryptionMethod);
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

/// Parse mandatory TOC arrays and the optional signature/directory-index sections.
/// Chunk metadata and version-6 on-demand trailers remain unparsed and are left
/// in the input after parsed_bytes. This function never reads .ucas payload data.
pub fn parse_iostore_toc(bytes: &[u8]) -> Result<IoStoreToc, IoStoreError> {
    let header = parse_iostore_toc_header(bytes)?;
    let min_body = header.minimum_fixed_body_size().ok_or(IoStoreError::ArithmeticOverflow)?;
    let min_total = (UTOC_HEADER_SIZE as u64).checked_add(min_body).ok_or(IoStoreError::ArithmeticOverflow)?;
    if min_total > bytes.len() as u64 { return Err(IoStoreError::Truncated); }

    let mut c = Cursor { bytes, pos: UTOC_HEADER_SIZE };
    let mut chunks = Vec::with_capacity(header.entry_count as usize);
    for _ in 0..header.entry_count {
        let id = c.u64_le()?;
        let index = c.u16_be()?;
        let padding = c.u8()?;
        let chunk_type = c.u8()?;
        if padding != 0 { return Err(IoStoreError::InvalidChunkPadding); }
        chunks.push(IoStoreChunkId { id, index, chunk_type });
    }

    let mut chunk_ranges = Vec::with_capacity(header.entry_count as usize);
    for _ in 0..header.entry_count {
        let offset = c.u40_be()?;
        let length = c.u40_be()?;
        chunk_ranges.push(IoStoreChunkRange { offset, length });
    }

    let mut perfect_hash_seeds = Vec::new();
    if header.version >= 4 {
        perfect_hash_seeds.reserve(header.perfect_hash_seed_count as usize);
        for _ in 0..header.perfect_hash_seed_count { perfect_hash_seeds.push(c.i32_le()?); }
    }
    let mut chunks_without_perfect_hash = Vec::new();
    if header.version >= 5 {
        chunks_without_perfect_hash.reserve(header.chunks_without_perfect_hash_count as usize);
        for _ in 0..header.chunks_without_perfect_hash_count {
            let index = c.i32_le()?;
            if index < 0 || index as u32 >= header.entry_count { return Err(IoStoreError::InvalidPerfectHashCounts); }
            chunks_without_perfect_hash.push(index);
        }
    }

    let mut compression_blocks = Vec::with_capacity(header.compressed_block_count as usize);
    for _ in 0..header.compressed_block_count {
        let offset = c.u40_le()?;
        let compressed_size = c.u24_le()?;
        let uncompressed_size = c.u24_le()?;
        let compression_method_index = c.u8()?;
        if compressed_size == 0 || uncompressed_size == 0
            || uncompressed_size > header.compression_block_size {
            return Err(IoStoreError::InvalidCompressionBlock);
        }
        if u32::from(compression_method_index) > header.compression_method_name_count {
            return Err(IoStoreError::InvalidCompressionMethodIndex);
        }
        compression_blocks.push(IoStoreCompressedBlock {
            offset, compressed_size, uncompressed_size, compression_method_index,
        });
    }

    // AES-CTR TOCs (version 10+) store one 12-byte IV per block and, if indexed, one for the index.
    if header.version >= 10 && header.encryption_method == ENCRYPTION_AES_CTR {
        let iv_count = header.compressed_block_count
            .checked_add(if header.is_indexed() { 1 } else { 0 })
            .ok_or(IoStoreError::ArithmeticOverflow)?;
        c.skip(usize::try_from(iv_count).map_err(|_| IoStoreError::ArithmeticOverflow)?
            .checked_mul(12).ok_or(IoStoreError::ArithmeticOverflow)?)?;
    }

    let mut compression_method_names = Vec::with_capacity(header.compression_method_name_count as usize);
    for _ in 0..header.compression_method_name_count {
        let raw = c.take(header.compression_method_name_length as usize)?;
        let end = raw.iter().position(|b| *b == 0).unwrap_or(raw.len());
        let name_bytes = &raw[..end];
        if !name_bytes.iter().all(|b| b.is_ascii_graphic() || *b == b' ') {
            return Err(IoStoreError::InvalidCompressionTable);
        }
        compression_method_names.push(String::from_utf8_lossy(name_bytes).into_owned());
    }

    if header.is_signed() {
        let hash_size = c.u32_le()?;
        if hash_size == 0 || hash_size > MAX_SIGNATURE_SIZE { return Err(IoStoreError::InvalidSignatureSize); }
        let sig_bytes = usize::try_from(hash_size).map_err(|_| IoStoreError::ArithmeticOverflow)?
            .checked_mul(2).and_then(|n| n.checked_add((header.compressed_block_count as usize).checked_mul(20)?))
            .ok_or(IoStoreError::ArithmeticOverflow)?;
        c.skip(sig_bytes)?;
    }

    let directory_index = if header.is_indexed() && header.version >= 2 && header.directory_index_size > 0 {
        c.take(header.directory_index_size as usize)?.to_vec()
    } else {
        Vec::new()
    };

    // Validate every chunk's uncompressed range against the total uncompressed
    // stream represented by the block table; offsets are global stream offsets.
    let stream_size = compression_blocks.iter().try_fold(0u64, |sum, b| {
        sum.checked_add(u64::from(b.uncompressed_size)).ok_or(IoStoreError::ArithmeticOverflow)
    })?;
    for range in &chunk_ranges {
        let end = range.offset.checked_add(range.length).ok_or(IoStoreError::ArithmeticOverflow)?;
        if end > stream_size { return Err(IoStoreError::InvalidChunkRange); }
    }

    Ok(IoStoreToc {
        header, chunks, chunk_ranges, perfect_hash_seeds, chunks_without_perfect_hash,
        compression_blocks, compression_method_names, directory_index, parsed_bytes: c.pos,
    })
}

struct Cursor<'a> { bytes: &'a [u8], pos: usize }
impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], IoStoreError> {
        let end = self.pos.checked_add(n).ok_or(IoStoreError::ArithmeticOverflow)?;
        let s = self.bytes.get(self.pos..end).ok_or(IoStoreError::Truncated)?;
        self.pos = end;
        Ok(s)
    }
    fn skip(&mut self, n: usize) -> Result<(), IoStoreError> { self.take(n).map(|_| ()) }
    fn u8(&mut self) -> Result<u8, IoStoreError> { Ok(self.take(1)?[0]) }
    fn u16_be(&mut self) -> Result<u16, IoStoreError> { Ok(u16::from_be_bytes(self.take(2)?.try_into().map_err(|_| IoStoreError::Truncated)?)) }
    fn u32_le(&mut self) -> Result<u32, IoStoreError> { Ok(u32::from_le_bytes(self.take(4)?.try_into().map_err(|_| IoStoreError::Truncated)?)) }
    fn i32_le(&mut self) -> Result<i32, IoStoreError> { Ok(i32::from_le_bytes(self.take(4)?.try_into().map_err(|_| IoStoreError::Truncated)?)) }
    fn u64_le(&mut self) -> Result<u64, IoStoreError> { Ok(u64::from_le_bytes(self.take(8)?.try_into().map_err(|_| IoStoreError::Truncated)?)) }
    fn u40_be(&mut self) -> Result<u64, IoStoreError> { Ok(self.take(5)?.iter().fold(0u64, |v, b| (v << 8) | u64::from(*b))) }
    fn u40_le(&mut self) -> Result<u64, IoStoreError> { Ok(self.take(5)?.iter().rev().fold(0u64, |v, b| (v << 8) | u64::from(*b))) }
    fn u24_le(&mut self) -> Result<u32, IoStoreError> { Ok(self.take(3)?.iter().rev().fold(0u32, |v, b| (v << 8) | u32::from(*b))) }
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, IoStoreError> {
    let end = offset.checked_add(4).ok_or(IoStoreError::Truncated)?;
    Ok(u32::from_le_bytes(bytes.get(offset..end).ok_or(IoStoreError::Truncated)?.try_into().map_err(|_| IoStoreError::Truncated)?))
}
fn read_u64(bytes: &[u8], offset: usize) -> Result<u64, IoStoreError> {
    let end = offset.checked_add(8).ok_or(IoStoreError::Truncated)?;
    Ok(u64::from_le_bytes(bytes.get(offset..end).ok_or(IoStoreError::Truncated)?.try_into().map_err(|_| IoStoreError::Truncated)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn put32(b: &mut [u8], o: usize, v: u32) { b[o..o+4].copy_from_slice(&v.to_le_bytes()); }
    fn put64(b: &mut [u8], o: usize, v: u64) { b[o..o+8].copy_from_slice(&v.to_le_bytes()); }
    fn header(version: u8, entries: u32, blocks: u32) -> Vec<u8> {
        let mut b = vec![0u8; UTOC_HEADER_SIZE];
        b[..16].copy_from_slice(UTOC_MAGIC); b[16] = version;
        put32(&mut b,20,144); put32(&mut b,24,entries); put32(&mut b,28,blocks);
        put32(&mut b,32,12); put32(&mut b,36,1); put32(&mut b,40,32);
        put32(&mut b,44,65536); put32(&mut b,52,if version >= 3 {1} else {0});
        put64(&mut b,88,if version >= 3 {u64::MAX} else {0});
        b
    }
    fn append_chunk(b: &mut Vec<u8>, id: u64, index: u16, kind: u8) {
        b.extend_from_slice(&id.to_le_bytes()); b.extend_from_slice(&index.to_be_bytes()); b.extend_from_slice(&[0,kind]);
    }
    fn append_u40_be(b: &mut Vec<u8>, v: u64) { b.extend_from_slice(&v.to_be_bytes()[3..]); }

    #[test]
    fn parses_header_and_version_defaults() {
        let h = parse_iostore_toc_header(&header(2,2,3)).unwrap();
        assert_eq!(h.partition_count,1); assert_eq!(h.partition_size,u64::MAX);
        assert_eq!(h.minimum_fixed_body_size(),Some(2*12+2*10+3*12+32));
    }
    #[test]
    fn parses_chunk_tables_and_method_names() {
        let mut b=header(3,1,1);
        append_chunk(&mut b,0x1234,1,2);
        append_u40_be(&mut b,0); append_u40_be(&mut b,4096);
        b.extend_from_slice(&[0,0,0,0,0]); // block offset
        b.extend_from_slice(&[0,4,0]); // compressed size 1024
        b.extend_from_slice(&[0,16,0]); // uncompressed size 4096
        b.push(1); // compression method index
        let mut name=[0u8;32]; name[..4].copy_from_slice(b"Zlib"); b.extend_from_slice(&name);
        let toc=parse_iostore_toc(&b).unwrap();
        assert_eq!(toc.chunks[0].id,0x1234); assert_eq!(toc.chunks[0].index,1);
        assert_eq!(toc.chunk_ranges[0].length,4096);
        assert_eq!(toc.compression_blocks[0].compressed_size,1024);
        assert_eq!(toc.compression_method_names[0],"Zlib");
    }
    #[test]
    fn parses_perfect_hash_arrays_in_version_order() {
        let mut b=header(5,1,0); put32(&mut b,84,1); put32(&mut b,96,1);
        append_chunk(&mut b,7,0,1); append_u40_be(&mut b,0); append_u40_be(&mut b,0);
        b.extend_from_slice(&9i32.to_le_bytes()); b.extend_from_slice(&0i32.to_le_bytes());
        b.extend_from_slice(&[0;32]); // mandatory compression-method name table
        let toc=parse_iostore_toc(&b).unwrap();
        assert_eq!(toc.perfect_hash_seeds,vec![9]); assert_eq!(toc.chunks_without_perfect_hash,vec![0]);
    }
    #[test]
    fn parses_directory_index_and_signed_sections() {
        let mut b=header(3,0,0); b[80]=FLAG_INDEXED|FLAG_SIGNED; put32(&mut b,48,3);
        b.extend_from_slice(&[0;32]); // compression name
        b.extend_from_slice(&4u32.to_le_bytes()); b.extend_from_slice(&[1;8]); // two signatures
        b.extend_from_slice(&[2;3]); // directory index
        let toc=parse_iostore_toc(&b).unwrap();
        assert_eq!(toc.directory_index,vec![2;3]);
    }
    #[test]
    fn rejects_bad_magic_version_truncation_and_header_fields() {
        assert_eq!(parse_iostore_toc_header(&[0;20]),Err(IoStoreError::Truncated));
        let mut b=header(2,0,0); b[0]=0; assert_eq!(parse_iostore_toc_header(&b),Err(IoStoreError::BadMagic));
        let b=header(11,0,0); assert_eq!(parse_iostore_toc_header(&b),Err(IoStoreError::UnsupportedVersion));
        let mut b=header(3,0,0); put32(&mut b,32,16); assert_eq!(parse_iostore_toc_header(&b),Err(IoStoreError::InvalidBlockEntrySize));
    }
    #[test]
    fn rejects_bad_counts_flags_partition_and_method() {
        let mut b=header(3,u32::MAX,0); assert_eq!(parse_iostore_toc_header(&b),Err(IoStoreError::InvalidEntryCount));
        let mut b=header(3,0,0); b[80]=0x80; assert_eq!(parse_iostore_toc_header(&b),Err(IoStoreError::InvalidFlags));
        let mut b=header(3,0,0); put32(&mut b,52,0); assert_eq!(parse_iostore_toc_header(&b),Err(IoStoreError::InvalidPartitionInfo));
        let mut b=header(10,0,0); b[81]=3; assert_eq!(parse_iostore_toc_header(&b),Err(IoStoreError::InvalidEncryptionMethod));
    }
    #[test]
    fn rejects_invalid_chunk_ranges_padding_and_compression() {
        let mut b=header(3,1,0); append_chunk(&mut b,1,0,1); append_u40_be(&mut b,0); append_u40_be(&mut b,1);
        b.extend_from_slice(&[0;32]); assert_eq!(parse_iostore_toc(&b),Err(IoStoreError::InvalidChunkRange));
        let mut b=header(3,1,0); append_chunk(&mut b,1,0,1);
        b.extend_from_slice(&[0;10]); // mandatory chunk-range table
        b.extend_from_slice(&[0;32]); // mandatory compression-method name table
        b[UTOC_HEADER_SIZE+10]=1;
        assert_eq!(parse_iostore_toc(&b),Err(IoStoreError::InvalidChunkPadding));
        let mut b=header(3,0,1); b.extend_from_slice(&[0;5]); b.extend_from_slice(&[0;3]); b.extend_from_slice(&[0;3]); b.push(0);
        b.extend_from_slice(&[0;32]); assert_eq!(parse_iostore_toc(&b),Err(IoStoreError::InvalidCompressionBlock));
    }
}
