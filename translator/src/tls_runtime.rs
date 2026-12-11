//! Per-thread initialization plan for PE32+ static TLS.
//!
//! Prepares a thread-local template and mapped callback addresses. It does not
//! allocate OS TLS slots, patch the process image, create threads, or invoke
//! callbacks; those require a real Windows ABI/runtime bridge.

use crate::tls::{parse_tls_directory, TlsError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TlsThreadTemplate {
    pub index_slot_rva: Option<u32>,
    pub tls_index: u32,
    pub initial_data: Vec<u8>,
    pub callback_addresses: Vec<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TlsRuntimeError {
    Parse(TlsError),
    InvalidRawDataRange,
    TlsBlockTooLarge,
    AddressOverflow,
    IndexSlotOutsideImage,
}

impl From<TlsError> for TlsRuntimeError {
    fn from(value: TlsError) -> Self {
        Self::Parse(value)
    }
}

/// Build a bounded static-TLS template. mapped_base must be the actual address
/// at which image is mapped. max_block_bytes bounds raw bytes plus zero-fill.
pub fn build_tls_thread_template(
    image: &[u8],
    mapped_base: u64,
    directory_rva: u32,
    tls_index: u32,
    max_callbacks: usize,
    max_block_bytes: usize,
) -> Result<Option<TlsThreadTemplate>, TlsRuntimeError> {
    if directory_rva == 0 {
        return Ok(None);
    }
    let directory = parse_tls_directory(image, mapped_base, directory_rva, max_callbacks)?
        .ok_or(TlsRuntimeError::InvalidRawDataRange)?;

    let (raw_start, raw_len) = if directory.raw_data_start_va == 0 && directory.raw_data_end_va == 0
    {
        (0usize, 0usize)
    } else {
        let start = directory
            .raw_data_start_va
            .checked_sub(mapped_base)
            .ok_or(TlsRuntimeError::InvalidRawDataRange)?;
        let end = directory
            .raw_data_end_va
            .checked_sub(mapped_base)
            .ok_or(TlsRuntimeError::InvalidRawDataRange)?;
        if end < start {
            return Err(TlsRuntimeError::InvalidRawDataRange);
        }
        let start = usize::try_from(start).map_err(|_| TlsRuntimeError::InvalidRawDataRange)?;
        let end = usize::try_from(end).map_err(|_| TlsRuntimeError::InvalidRawDataRange)?;
        (start, end - start)
    };

    let total_len = raw_len
        .checked_add(directory.zero_fill as usize)
        .ok_or(TlsRuntimeError::TlsBlockTooLarge)?;
    if total_len > max_block_bytes {
        return Err(TlsRuntimeError::TlsBlockTooLarge);
    }
    let raw_end = raw_start
        .checked_add(raw_len)
        .ok_or(TlsRuntimeError::InvalidRawDataRange)?;
    let raw = image
        .get(raw_start..raw_end)
        .ok_or(TlsRuntimeError::InvalidRawDataRange)?;
    let mut initial_data = Vec::with_capacity(total_len);
    initial_data.extend_from_slice(raw);
    initial_data.resize(total_len, 0);

    let index_slot_rva = if directory.index_va == 0 {
        None
    } else {
        let rva = directory
            .index_va
            .checked_sub(mapped_base)
            .ok_or(TlsRuntimeError::IndexSlotOutsideImage)?;
        let rva = u32::try_from(rva).map_err(|_| TlsRuntimeError::IndexSlotOutsideImage)?;
        let end = (rva as usize)
            .checked_add(4)
            .ok_or(TlsRuntimeError::IndexSlotOutsideImage)?;
        if end > image.len() {
            return Err(TlsRuntimeError::IndexSlotOutsideImage);
        }
        Some(rva)
    };

    let callback_addresses = directory
        .callback_rvas
        .iter()
        .map(|rva| {
            mapped_base
                .checked_add(u64::from(*rva))
                .ok_or(TlsRuntimeError::AddressOverflow)
        })
        .collect::<Result<Vec<_>, _>>()?;

    Ok(Some(TlsThreadTemplate {
        index_slot_rva,
        tls_index,
        initial_data,
        callback_addresses,
    }))
}

/// Write the assigned TLS slot number to the validated four-byte image slot.
pub fn write_tls_index(
    image: &mut [u8],
    template: &TlsThreadTemplate,
) -> Result<(), TlsRuntimeError> {
    let Some(rva) = template.index_slot_rva else {
        return Ok(());
    };
    let start = rva as usize;
    let end = start
        .checked_add(4)
        .ok_or(TlsRuntimeError::IndexSlotOutsideImage)?;
    let slot = image
        .get_mut(start..end)
        .ok_or(TlsRuntimeError::IndexSlotOutsideImage)?;
    slot.copy_from_slice(&template.tls_index.to_le_bytes());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn put_u64(bytes: &mut [u8], offset: usize, value: u64) {
        bytes[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
    }
    fn put_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    #[test]
    fn builds_initialized_and_zero_filled_thread_template() {
        let mut image = [0u8; 256];
        put_u64(&mut image, 0x10, 0x7080);
        put_u64(&mut image, 0x18, 0x7084);
        put_u64(&mut image, 0x20, 0x7090);
        put_u64(&mut image, 0x28, 0x70A0);
        put_u32(&mut image, 0x30, 3);
        put_u64(&mut image, 0xA0, 0x70B0);
        put_u64(&mut image, 0xA8, 0);
        image[0x80..0x84].copy_from_slice(&[1, 2, 3, 4]);

        let plan = build_tls_thread_template(&image, 0x7000, 0x10, 7, 4, 64)
            .unwrap()
            .unwrap();
        assert_eq!(plan.index_slot_rva, Some(0x90));
        assert_eq!(plan.tls_index, 7);
        assert_eq!(plan.initial_data, [1, 2, 3, 4, 0, 0, 0]);
        assert_eq!(plan.callback_addresses, [0x70B0]);
    }

    #[test]
    fn writes_assigned_tls_index_only_to_validated_slot() {
        let mut image = [0u8; 128];
        let plan = TlsThreadTemplate {
            index_slot_rva: Some(0x20),
            tls_index: 0x12345678,
            initial_data: vec![],
            callback_addresses: vec![],
        };
        write_tls_index(&mut image, &plan).unwrap();
        assert_eq!(&image[0x20..0x24], &[0x78, 0x56, 0x34, 0x12]);
        let bad = TlsThreadTemplate {
            index_slot_rva: Some(126),
            ..plan
        };
        assert_eq!(
            write_tls_index(&mut image, &bad),
            Err(TlsRuntimeError::IndexSlotOutsideImage)
        );
    }

    #[test]
    fn rejects_oversized_tls_block_and_handles_absent_directory() {
        assert_eq!(build_tls_thread_template(&[], 0x1000, 0, 0, 8, 0), Ok(None));
        let mut image = [0u8; 128];
        put_u64(&mut image, 0x10, 0x1040);
        put_u64(&mut image, 0x18, 0x1040);
        put_u32(&mut image, 0x30, 16);
        assert_eq!(
            build_tls_thread_template(&image, 0x1000, 0x10, 0, 8, 8),
            Err(TlsRuntimeError::TlsBlockTooLarge)
        );
    }
}
