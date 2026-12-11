//! Validated metadata storage for translated basic blocks plus a bounded cache
//! of executable ARM64 function translations. The cache stores bytes only; the
//! dispatcher remains responsible for guest state, memory permissions and execution.

use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestInstructionMap {
    pub guest_ip: u64,
    pub host_offset: u32,
    pub guest_len: u8,
    pub host_len: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslatedBlock {
    pub guest_start: u64,
    pub guest_end: u64,
    pub arm64_code: Vec<u8>,
    pub instructions: Vec<GuestInstructionMap>,
    pub successors: Vec<u64>,
    pub generation: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeCacheError {
    EmptyGuestRange,
    EmptyHostCode,
    UnalignedHostCode,
    EmptyInstructionMap,
    InvalidInstructionLength,
    NonContiguousGuestMap,
    NonContiguousHostMap,
    GuestRangeMismatch,
    HostRangeMismatch,
    DuplicateBlock,
    OverlappingGuestBlocks,
    GenerationOverflow,
    AddressOverflow,
}

impl TranslatedBlock {
    /// Validate instruction-to-host mapping before the block enters the cache.
    /// The mapping must cover the guest range and every emitted ARM64 byte.
    pub fn validate(&self) -> Result<(), CodeCacheError> {
        if self.guest_start >= self.guest_end {
            return Err(CodeCacheError::EmptyGuestRange);
        }
        if self.arm64_code.is_empty() {
            return Err(CodeCacheError::EmptyHostCode);
        }
        if self.arm64_code.len() % 4 != 0 {
            return Err(CodeCacheError::UnalignedHostCode);
        }
        if self.instructions.is_empty() {
            return Err(CodeCacheError::EmptyInstructionMap);
        }

        let mut expected_guest = self.guest_start;
        let mut expected_host = 0u32;
        for ins in &self.instructions {
            if ins.guest_len == 0 || ins.host_len == 0 || ins.host_len % 4 != 0 {
                return Err(CodeCacheError::InvalidInstructionLength);
            }
            if ins.guest_ip != expected_guest {
                return Err(CodeCacheError::NonContiguousGuestMap);
            }
            if ins.host_offset != expected_host {
                return Err(CodeCacheError::NonContiguousHostMap);
            }
            expected_guest = expected_guest
                .checked_add(ins.guest_len as u64)
                .ok_or(CodeCacheError::AddressOverflow)?;
            expected_host = expected_host
                .checked_add(ins.host_len as u32)
                .ok_or(CodeCacheError::AddressOverflow)?;
        }
        if expected_guest != self.guest_end {
            return Err(CodeCacheError::GuestRangeMismatch);
        }
        if expected_host as usize != self.arm64_code.len() {
            return Err(CodeCacheError::HostRangeMismatch);
        }
        Ok(())
    }

    pub fn contains_guest_ip(&self, ip: u64) -> bool {
        ip >= self.guest_start && ip < self.guest_end
    }

    /// Returns the translated instruction start for an exact guest instruction IP.
    pub fn host_offset_for_guest_ip(&self, ip: u64) -> Option<u32> {
        self.instructions
            .binary_search_by_key(&ip, |entry| entry.guest_ip)
            .ok()
            .map(|index| self.instructions[index].host_offset)
    }
}

#[derive(Debug)]
pub struct CodeCache {
    blocks: BTreeMap<u64, TranslatedBlock>,
    next_generation: u64,
}

impl Default for CodeCache {
    fn default() -> Self {
        Self::new()
    }
}

impl CodeCache {
    pub fn new() -> Self {
        Self {
            blocks: BTreeMap::new(),
            next_generation: 1,
        }
    }

    pub fn len(&self) -> usize {
        self.blocks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    pub fn get(&self, guest_start: u64) -> Option<&TranslatedBlock> {
        self.blocks.get(&guest_start)
    }

    /// Resolve an exact guest instruction address only. Mid-instruction targets
    /// are rejected rather than redirected to the preceding translated opcode.
    pub fn resolve(&self, guest_ip: u64) -> Option<(&TranslatedBlock, u32)> {
        let (_, block) = self.blocks.range(..=guest_ip).next_back()?;
        let offset = block.host_offset_for_guest_ip(guest_ip)?;
        Some((block, offset))
    }

    pub fn insert(&mut self, mut block: TranslatedBlock) -> Result<u64, CodeCacheError> {
        block.validate()?;
        if self.blocks.contains_key(&block.guest_start) {
            return Err(CodeCacheError::DuplicateBlock);
        }

        if let Some((_, previous)) = self.blocks.range(..block.guest_start).next_back() {
            if previous.guest_end > block.guest_start {
                return Err(CodeCacheError::OverlappingGuestBlocks);
            }
        }
        if let Some((next_start, _)) = self.blocks.range(block.guest_start..).next() {
            if *next_start < block.guest_end {
                return Err(CodeCacheError::OverlappingGuestBlocks);
            }
        }

        let generation = self.next_generation;
        self.next_generation = generation
            .checked_add(1)
            .ok_or(CodeCacheError::GenerationOverflow)?;
        block.generation = generation;
        self.blocks.insert(block.guest_start, block);
        Ok(generation)
    }

    /// Remove every cached block intersecting [start, end). Returns removed count.
    /// The caller must ensure no host thread is currently executing removed code;
    /// this structure intentionally provides no unsafe concurrent reclamation.
    pub fn invalidate_range(&mut self, start: u64, end: u64) -> Result<usize, CodeCacheError> {
        if start >= end {
            return Err(CodeCacheError::EmptyGuestRange);
        }
        let keys: Vec<u64> = self
            .blocks
            .iter()
            .filter_map(|(key, block)| {
                (block.guest_start < end && start < block.guest_end).then_some(*key)
            })
            .collect();
        let removed = keys.len();
        for key in keys {
            self.blocks.remove(&key);
        }
        Ok(removed)
    }
}

/// Bounded cache for complete, caller-delimited translated x64 functions.
/// Unlike the metadata-only basic-block cache above, entries retain executable
/// ARM64 bytes and the exact x64 source bytes used to produce them.
#[derive(Debug, Clone)]
pub struct CachedFunctionTranslation {
    pub source_bytes: Vec<u8>,
    pub translation: crate::arm64::Translation,
}

#[derive(Debug)]
pub struct TranslatedFunctionCache {
    entries: BTreeMap<(u64, usize), CachedFunctionTranslation>,
    total_code_bytes: usize,
    max_entries: usize,
    max_code_bytes: usize,
}

impl Default for TranslatedFunctionCache {
    fn default() -> Self { Self::new() }
}

impl TranslatedFunctionCache {
    pub const DEFAULT_MAX_ENTRIES: usize = 128;
    pub const DEFAULT_MAX_CODE_BYTES: usize = 8 * 1024 * 1024;

    pub fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
            total_code_bytes: 0,
            max_entries: Self::DEFAULT_MAX_ENTRIES,
            max_code_bytes: Self::DEFAULT_MAX_CODE_BYTES,
        }
    }

    pub fn len(&self) -> usize { self.entries.len() }
    pub fn is_empty(&self) -> bool { self.entries.is_empty() }
    pub fn total_code_bytes(&self) -> usize { self.total_code_bytes }

    /// Exact source-byte comparison prevents stale translations after code changes.
    pub fn get(&self, guest_start: u64, source: &[u8]) -> Option<&crate::arm64::Translation> {
        let entry = self.entries.get(&(guest_start, source.len()))?;
        (entry.source_bytes == source).then_some(&entry.translation)
    }

    /// Insert a validated translation, evicting oldest-address entries to stay
    /// within deterministic entry and code-byte limits. Oversized entries are
    /// deliberately left uncached; execution can still proceed uncached.
    pub fn insert(
        &mut self,
        guest_start: u64,
        source: &[u8],
        translation: crate::arm64::Translation,
    ) -> bool {
        if source.is_empty() || translation.code.is_empty()
            || translation.code.len() % 4 != 0
            || translation.code.len() > self.max_code_bytes
        {
            return false;
        }
        let key = (guest_start, source.len());
        if let Some(previous) = self.entries.remove(&key) {
            self.total_code_bytes = self.total_code_bytes.saturating_sub(previous.translation.code.len());
        }
        let code_bytes = translation.code.len();
        while !self.entries.is_empty()
            && (self.entries.len() >= self.max_entries
                || self.total_code_bytes.saturating_add(code_bytes) > self.max_code_bytes)
        {
            let Some(oldest_key) = self.entries.keys().next().copied() else { break; };
            if let Some(oldest) = self.entries.remove(&oldest_key) {
                self.total_code_bytes = self.total_code_bytes.saturating_sub(oldest.translation.code.len());
            }
        }
        if self.entries.len() >= self.max_entries
            || self.total_code_bytes.saturating_add(code_bytes) > self.max_code_bytes
        {
            return false;
        }
        self.total_code_bytes += code_bytes;
        self.entries.insert(key, CachedFunctionTranslation {
            source_bytes: source.to_vec(),
            translation,
        });
        true
    }

    /// Invalidate every cached function whose guest byte range intersects [start, end).
    pub fn invalidate_range(&mut self, start: u64, end: u64) -> Result<usize, CodeCacheError> {
        if start >= end { return Err(CodeCacheError::EmptyGuestRange); }
        let keys: Vec<(u64, usize)> = self.entries.iter().filter_map(|(key, entry)| {
            let block_end = key.0.checked_add(entry.source_bytes.len() as u64)?;
            (key.0 < end && start < block_end).then_some(*key)
        }).collect();
        let removed = keys.len();
        for key in keys {
            if let Some(entry) = self.entries.remove(&key) {
                self.total_code_bytes = self.total_code_bytes.saturating_sub(entry.translation.code.len());
            }
        }
        Ok(removed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(start: u64, guest_lengths: &[u8], host_lengths: &[u8]) -> TranslatedBlock {
        let mut guest_ip = start;
        let mut host_offset = 0u32;
        let mut map = Vec::new();
        let mut code = Vec::new();
        for (&guest_len, &host_len) in guest_lengths.iter().zip(host_lengths) {
            map.push(GuestInstructionMap {
                guest_ip,
                host_offset,
                guest_len,
                host_len,
            });
            guest_ip += guest_len as u64;
            host_offset += host_len as u32;
            code.resize(code.len() + host_len as usize, 0);
        }
        TranslatedBlock {
            guest_start: start,
            guest_end: guest_ip,
            arm64_code: code,
            instructions: map,
            successors: Vec::new(),
            generation: 0,
        }
    }

    #[test]
    fn validates_block_and_resolves_only_instruction_boundaries() {
        let mut cache = CodeCache::new();
        let b = block(0x1000, &[2, 3], &[4, 8]);
        assert_eq!(cache.insert(b), Ok(1));
        let (resolved, offset) = cache.resolve(0x1002).unwrap();
        assert_eq!(resolved.guest_end, 0x1005);
        assert_eq!(offset, 4);
        assert!(cache.resolve(0x1001).is_none());
        assert!(cache.resolve(0x1005).is_none());
    }

    #[test]
    fn rejects_overlapping_and_duplicate_guest_ranges() {
        let mut cache = CodeCache::new();
        cache.insert(block(0x1000, &[4], &[4])).unwrap();
        assert_eq!(
            cache.insert(block(0x1000, &[4], &[4])),
            Err(CodeCacheError::DuplicateBlock)
        );
        assert_eq!(
            cache.insert(block(0x1002, &[4], &[4])),
            Err(CodeCacheError::OverlappingGuestBlocks)
        );
    }

    #[test]
    fn rejects_bad_guest_and_host_instruction_maps() {
        let mut b = block(0x1000, &[2, 2], &[4, 4]);
        b.instructions[1].guest_ip = 0x1003;
        assert_eq!(b.validate(), Err(CodeCacheError::NonContiguousGuestMap));

        let mut b = block(0x1000, &[2], &[4]);
        b.instructions[0].host_len = 8;
        assert_eq!(b.validate(), Err(CodeCacheError::HostRangeMismatch));

        let mut b = block(0x1000, &[2], &[4]);
        b.arm64_code.push(0);
        assert_eq!(b.validate(), Err(CodeCacheError::UnalignedHostCode));
    }

    #[test]
    fn invalidates_all_intersecting_blocks_but_not_neighbors() {
        let mut cache = CodeCache::new();
        cache.insert(block(0x1000, &[4], &[4])).unwrap();
        cache.insert(block(0x1004, &[4], &[4])).unwrap();
        cache.insert(block(0x1008, &[4], &[4])).unwrap();
        assert_eq!(cache.invalidate_range(0x1003, 0x1009), Ok(3));
        assert!(cache.is_empty());
    }

    #[test]
    fn rejects_empty_invalidation_range() {
        let mut cache = CodeCache::new();
        assert_eq!(
            cache.invalidate_range(0x1000, 0x1000),
            Err(CodeCacheError::EmptyGuestRange)
        );
    }

    #[test]
    fn default_cache_starts_generations_at_one() {
        let mut cache = CodeCache::default();
        assert_eq!(cache.insert(block(0x2000, &[1], &[4])), Ok(1));
    }
    fn translated(code: &[u8], instruction_count: usize) -> crate::arm64::Translation {
        crate::arm64::Translation { code: code.to_vec(), instruction_count }
    }

    #[test]
    fn translated_function_cache_requires_exact_source_and_replaces_stale_code() {
        let mut cache = TranslatedFunctionCache::new();
        let source = [0xB8, 0x2A, 0, 0, 0, 0xC3];
        assert!(cache.insert(0x4000, &source, translated(&[1, 2, 3, 4], 2)));
        assert_eq!(cache.len(), 1);
        assert_eq!(cache.total_code_bytes(), 4);
        assert_eq!(cache.get(0x4000, &source).unwrap().instruction_count, 2);

        let changed = [0xB8, 0x2B, 0, 0, 0, 0xC3];
        assert!(cache.get(0x4000, &changed).is_none());
        assert!(cache.insert(0x4000, &changed, translated(&[5, 6, 7, 8, 9, 10, 11, 12], 2)));
        assert_eq!(cache.total_code_bytes(), 8);
        assert_eq!(cache.get(0x4000, &changed).unwrap().code, [5, 6, 7, 8, 9, 10, 11, 12]);
    }

    #[test]
    fn translated_function_cache_is_bounded_and_invalidates_intersections() {
        let mut cache = TranslatedFunctionCache::new();
        cache.max_entries = 2;
        assert!(cache.insert(0x1000, &[0x90, 0xC3], translated(&[0, 0, 0, 0], 2)));
        assert!(cache.insert(0x2000, &[0x90, 0xC3], translated(&[1, 0, 0, 0], 2)));
        assert!(cache.insert(0x3000, &[0x90, 0xC3], translated(&[2, 0, 0, 0], 2)));
        assert!(cache.get(0x1000, &[0x90, 0xC3]).is_none());
        assert!(cache.get(0x2000, &[0x90, 0xC3]).is_some());
        assert_eq!(cache.invalidate_range(0x2FFF, 0x3001), Ok(1));
        assert!(cache.get(0x3000, &[0x90, 0xC3]).is_none());
    }

}
