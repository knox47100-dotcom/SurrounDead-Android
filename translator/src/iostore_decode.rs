//! Bounded IoStore block processing. Only the uncompressed ("None") codec is
//! implemented here; encrypted containers and unknown codecs fail closed.
use crate::iostore_reader::IoStoreChunkPayload;
use crate::iostore_toc::IoStoreToc;
use std::fmt;

pub const MAX_IOSTORE_DECODED_CHUNK: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IoStoreDecodeError {
    EncryptedContainer,
    UnknownCompressionMethodIndex(u8),
    UnsupportedCompressionMethod(String),
    BlockSizeMismatch,
    CompressedSizeMismatch,
    InvalidBlockCoverage,
    ChunkTooLarge,
    AllocationFailed,
}
impl fmt::Display for IoStoreDecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { write!(f, "{:?}", self) }
}
impl std::error::Error for IoStoreDecodeError {}

/// Resolve Unreal's implicit slot 0 ("None") and serialized slots 1..N.
pub fn compression_method_name(toc: &IoStoreToc, index: u8) -> Result<&str, IoStoreDecodeError> {
    if index == 0 { return Ok("None"); }
    toc.compression_method_names
        .get(usize::from(index - 1))
        .map(String::as_str)
        .ok_or(IoStoreDecodeError::UnknownCompressionMethodIndex(index))
}

/// Reconstructs exactly one chunk from the compressed blocks returned by the
/// bounded reader. Compressed codecs are deliberately rejected until a vetted
/// decoder is linked; no ciphertext or unknown stream is ever passed through.
pub fn decode_iostore_chunk(
    toc: &IoStoreToc,
    payload: &IoStoreChunkPayload,
    max_output_bytes: u64,
) -> Result<Vec<u8>, IoStoreDecodeError> {
    if toc.header.is_encrypted() {
        return Err(IoStoreDecodeError::EncryptedContainer);
    }
    if payload.uncompressed_length > max_output_bytes
        || payload.uncompressed_length > MAX_IOSTORE_DECODED_CHUNK
        || payload.uncompressed_length > usize::MAX as u64
    {
        return Err(IoStoreDecodeError::ChunkTooLarge);
    }

    let output_len = payload.uncompressed_length as usize;
    let mut output = Vec::new();
    output.try_reserve_exact(output_len).map_err(|_| IoStoreDecodeError::AllocationFailed)?;
    output.resize(output_len, 0);

    let mut covered = 0u64;
    let mut compressed_total = 0u64;
    for block in &payload.blocks {
        let method = compression_method_name(toc, block.descriptor.compression_method_index)?;
        if method != "None" {
            return Err(IoStoreDecodeError::UnsupportedCompressionMethod(method.to_owned()));
        }
        let expected = usize::try_from(block.descriptor.uncompressed_size)
            .map_err(|_| IoStoreDecodeError::BlockSizeMismatch)?;
        let compressed_expected = usize::try_from(block.descriptor.compressed_size)
            .map_err(|_| IoStoreDecodeError::CompressedSizeMismatch)?;
        if block.compressed.len() != compressed_expected {
            return Err(IoStoreDecodeError::CompressedSizeMismatch);
        }
        if block.compressed.len() != expected {
            return Err(IoStoreDecodeError::BlockSizeMismatch);
        }
        compressed_total = compressed_total.checked_add(block.compressed.len() as u64)
            .ok_or(IoStoreDecodeError::CompressedSizeMismatch)?;
        if block.chunk_offset != covered {
            return Err(IoStoreDecodeError::InvalidBlockCoverage);
        }
        let source_start = usize::try_from(block.block_offset)
            .map_err(|_| IoStoreDecodeError::InvalidBlockCoverage)?;
        let copy_len = usize::try_from(block.chunk_length)
            .map_err(|_| IoStoreDecodeError::InvalidBlockCoverage)?;
        let source_end = source_start.checked_add(copy_len)
            .ok_or(IoStoreDecodeError::InvalidBlockCoverage)?;
        let target_start = usize::try_from(block.chunk_offset)
            .map_err(|_| IoStoreDecodeError::InvalidBlockCoverage)?;
        let target_end = target_start.checked_add(copy_len)
            .ok_or(IoStoreDecodeError::InvalidBlockCoverage)?;
        if source_end > block.compressed.len() || target_end > output.len() {
            return Err(IoStoreDecodeError::InvalidBlockCoverage);
        }
        output[target_start..target_end]
            .copy_from_slice(&block.compressed[source_start..source_end]);
        covered = covered.checked_add(block.chunk_length)
            .ok_or(IoStoreDecodeError::InvalidBlockCoverage)?;
    }
    if covered != payload.uncompressed_length {
        return Err(IoStoreDecodeError::InvalidBlockCoverage);
    }
    if compressed_total != payload.compressed_bytes_read {
        return Err(IoStoreDecodeError::CompressedSizeMismatch);
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::iostore_reader::{IoStoreChunkBlock, IoStoreChunkPayload};
    use crate::iostore_toc::{IoStoreCompressedBlock, IoStoreTocHeader};

    fn toc(encrypted: bool, names: Vec<String>) -> IoStoreToc {
        IoStoreToc {
            header: IoStoreTocHeader {
                version: 3, entry_count: 0, compressed_block_count: 0,
                compressed_block_entry_size: 12, compression_method_name_count: names.len() as u32,
                compression_method_name_length: 8, compression_block_size: 65536,
                directory_index_size: 0, partition_count: 1, container_id: 0,
                encryption_key_guid: [0; 16], container_flags: if encrypted { 2 } else { 0 },
                encryption_method: 0, perfect_hash_seed_count: 0, partition_size: u64::MAX,
                chunks_without_perfect_hash_count: 0,
            },
            chunks: vec![], chunk_ranges: vec![], perfect_hash_seeds: vec![],
            chunks_without_perfect_hash: vec![], compression_blocks: vec![],
            compression_method_names: names, directory_index: vec![], parsed_bytes: 144,
        }
    }
    fn block(data: &[u8], block_offset: u64, chunk_offset: u64, chunk_length: u64, method: u8) -> IoStoreChunkBlock {
        IoStoreChunkBlock {
            block_index: 0, block_offset, chunk_offset, chunk_length,
            compressed: data.to_vec(),
            descriptor: IoStoreCompressedBlock {
                offset: 0, compressed_size: data.len() as u32,
                uncompressed_size: data.len() as u32, compression_method_index: method,
            },
        }
    }
    #[test]
    fn reconstructs_uncompressed_chunk_across_block_boundaries() {
        let t = toc(false, vec![]);
        let p = IoStoreChunkPayload { chunk_index: 0, uncompressed_length: 6,
            blocks: vec![block(b"abcd", 2, 0, 2, 0), block(b"EFGH", 0, 2, 4, 0)],
            compressed_bytes_read: 8 };
        assert_eq!(decode_iostore_chunk(&t, &p, 16).unwrap(), b"cdEFGH");
    }
    #[test]
    fn rejects_encrypted_containers() {
        let t = toc(true, vec![]);
        let p = IoStoreChunkPayload { chunk_index: 0, uncompressed_length: 0, blocks: vec![], compressed_bytes_read: 0 };
        assert_eq!(decode_iostore_chunk(&t, &p, 16), Err(IoStoreDecodeError::EncryptedContainer));
    }
    #[test]
    fn rejects_compressed_and_unknown_methods() {
        let t = toc(false, vec!["Oodle".into()]);
        let p = IoStoreChunkPayload { chunk_index: 0, uncompressed_length: 4,
            blocks: vec![block(b"data", 0, 0, 4, 1)], compressed_bytes_read: 4 };
        assert_eq!(decode_iostore_chunk(&t, &p, 16), Err(IoStoreDecodeError::UnsupportedCompressionMethod("Oodle".into())));
        assert_eq!(compression_method_name(&t, 2), Err(IoStoreDecodeError::UnknownCompressionMethodIndex(2)));
    }
    #[test]
    fn rejects_size_mismatch_gaps_and_output_over_limit() {
        let t = toc(false, vec![]);
        let mismatch = IoStoreChunkPayload { chunk_index: 0, uncompressed_length: 4,
            blocks: vec![block(b"abc", 0, 0, 4, 0)], compressed_bytes_read: 3 };
        assert_eq!(decode_iostore_chunk(&t, &mismatch, 16), Err(IoStoreDecodeError::BlockSizeMismatch));
        let mut compressed_mismatch = mismatch.clone();
        compressed_mismatch.blocks[0].descriptor.compressed_size = 4;
        assert_eq!(decode_iostore_chunk(&t, &compressed_mismatch, 16), Err(IoStoreDecodeError::CompressedSizeMismatch));
        let mut uncompressed_mismatch = mismatch.clone();
        uncompressed_mismatch.blocks[0].compressed = b"abcd".to_vec();
        uncompressed_mismatch.blocks[0].descriptor.compressed_size = 4;
        uncompressed_mismatch.compressed_bytes_read = 4;
        assert_eq!(decode_iostore_chunk(&t, &uncompressed_mismatch, 16), Err(IoStoreDecodeError::BlockSizeMismatch));
        let gap = IoStoreChunkPayload { chunk_index: 0, uncompressed_length: 4,
            blocks: vec![block(b"abcd", 0, 1, 3, 0)], compressed_bytes_read: 4 };
        assert_eq!(decode_iostore_chunk(&t, &gap, 16), Err(IoStoreDecodeError::InvalidBlockCoverage));
        let too_big = IoStoreChunkPayload { chunk_index: 0, uncompressed_length: 4, blocks: vec![], compressed_bytes_read: 0 };
        assert_eq!(decode_iostore_chunk(&t, &too_big, 2), Err(IoStoreDecodeError::ChunkTooLarge));
    }
}
