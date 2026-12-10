//! PE32+ TLS directory inventory.
//!
//! Callback VAs are translated to RVAs but never invoked here. Static TLS
//! allocation, TLS index patching, and callback execution remain unimplemented.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TlsDirectory {
    pub raw_data_start_va: u64,
    pub raw_data_end_va: u64,
    pub index_va: u64,
    pub callbacks_va: u64,
    pub zero_fill: u32,
    pub characteristics: u32,
    pub callback_rvas: Vec<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TlsError {
    Truncated,
    InvalidImageRange,
    InvalidRawDataRange,
    CallbackOutsideImage,
    CallbackArrayOutsideImage,
    MisalignedCallbackArray,
    TooManyCallbacks,
    UnterminatedCallbackArray,
}

fn read_u64(bytes: &[u8], offset: usize) -> Result<u64, TlsError> {
    let end = offset.checked_add(8).ok_or(TlsError::Truncated)?;
    let raw = bytes.get(offset..end).ok_or(TlsError::Truncated)?;
    Ok(u64::from_le_bytes(raw.try_into().unwrap()))
}

fn va_to_rva_range(
    va: u64,
    length: u64,
    image_base: u64,
    image_len: u64,
) -> Result<u32, TlsError> {
    let image_end = image_base
        .checked_add(image_len)
        .ok_or(TlsError::InvalidImageRange)?;
    let range_end = va.checked_add(length).ok_or(TlsError::InvalidImageRange)?;
    if va < image_base || range_end > image_end {
        return Err(TlsError::InvalidImageRange);
    }
    let rva = va - image_base;
    u32::try_from(rva).map_err(|_| TlsError::InvalidImageRange)
}

/// Parse one 40-byte IMAGE_TLS_DIRECTORY64 and its null-terminated callback
/// array. Every pointer and range is checked against the mapped image buffer.
pub fn parse_tls_directory(
    image: &[u8],
    image_base: u64,
    directory_rva: u32,
    max_callbacks: usize,
) -> Result<Option<TlsDirectory>, TlsError> {
    if directory_rva == 0 {
        return Ok(None);
    }

    let directory_start = directory_rva as usize;
    let directory_end = directory_start
        .checked_add(40)
        .ok_or(TlsError::Truncated)?;
    let directory = image
        .get(directory_start..directory_end)
        .ok_or(TlsError::Truncated)?;

    let raw_data_start_va = u64::from_le_bytes(directory[0..8].try_into().unwrap());
    let raw_data_end_va = u64::from_le_bytes(directory[8..16].try_into().unwrap());
    let index_va = u64::from_le_bytes(directory[16..24].try_into().unwrap());
    let callbacks_va = u64::from_le_bytes(directory[24..32].try_into().unwrap());
    let zero_fill = u32::from_le_bytes(directory[32..36].try_into().unwrap());
    let characteristics = u32::from_le_bytes(directory[36..40].try_into().unwrap());
    let image_len = image.len() as u64;

    match (raw_data_start_va, raw_data_end_va) {
        (0, 0) => {}
        (start, end) if start <= end => {
            va_to_rva_range(start, end - start, image_base, image_len)
                .map_err(|_| TlsError::InvalidRawDataRange)?;
        }
        _ => return Err(TlsError::InvalidRawDataRange),
    }

    if index_va != 0 {
        va_to_rva_range(index_va, 4, image_base, image_len)
            .map_err(|_| TlsError::InvalidImageRange)?;
    }

    let mut callback_rvas = Vec::new();
    if callbacks_va != 0 {
        if callbacks_va % 8 != 0 {
            return Err(TlsError::MisalignedCallbackArray);
        }
        let callback_array_rva = va_to_rva_range(callbacks_va, 8, image_base, image_len)
            .map_err(|_| TlsError::CallbackArrayOutsideImage)? as usize;
        let mut terminated = false;

        // Permit at most max_callbacks non-null entries plus one null slot.
        for index in 0..=max_callbacks {
            let offset = index
                .checked_mul(8)
                .and_then(|n| callback_array_rva.checked_add(n))
                .ok_or(TlsError::CallbackArrayOutsideImage)?;
            let va = read_u64(image, offset)
                .map_err(|_| TlsError::CallbackArrayOutsideImage)?;
            if va == 0 {
                terminated = true;
                break;
            }
            if callback_rvas.len() == max_callbacks {
                return Err(TlsError::TooManyCallbacks);
            }
            let rva = va_to_rva_range(va, 1, image_base, image_len)
                .map_err(|_| TlsError::CallbackOutsideImage)?;
            callback_rvas.push(rva);
        }

        if !terminated {
            return Err(TlsError::UnterminatedCallbackArray);
        }
    }

    Ok(Some(TlsDirectory {
        raw_data_start_va,
        raw_data_end_va,
        index_va,
        callbacks_va,
        zero_fill,
        characteristics,
        callback_rvas,
    }))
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
    fn absent_tls_directory_is_none() {
        assert_eq!(parse_tls_directory(&[], 0x1000, 0, 8), Ok(None));
    }

    #[test]
    fn rejects_truncated_tls_directory() {
        assert_eq!(
            parse_tls_directory(&[0; 20], 0x1000, 1, 8),
            Err(TlsError::Truncated)
        );
    }

    #[test]
    fn parses_callback_list_and_validates_all_tls_ranges() {
        let mut image = [0u8; 256];
        // TLS directory at RVA 0x10; raw data [0x80,0x90), index at 0x90,
        // callback pointer array at 0xA0; callback target at 0xB0.
        put_u64(&mut image, 0x10, 0x1080);
        put_u64(&mut image, 0x18, 0x1090);
        put_u64(&mut image, 0x20, 0x1090);
        put_u64(&mut image, 0x28, 0x10A0);
        put_u32(&mut image, 0x30, 16);
        put_u32(&mut image, 0x34, 0x100000);
        put_u64(&mut image, 0xA0, 0x10B0);
        put_u64(&mut image, 0xA8, 0);

        let parsed = parse_tls_directory(&image, 0x1000, 0x10, 4)
            .unwrap()
            .unwrap();
        assert_eq!(parsed.callback_rvas, vec![0xB0]);
        assert_eq!(parsed.zero_fill, 16);
        assert_eq!(parsed.characteristics, 0x100000);
    }

    #[test]
    fn enforces_callback_limit_and_parses_terminator() {
        let mut image = [0u8; 128];
        put_u64(&mut image, 0x10, 0x1040);
        put_u64(&mut image, 0x18, 0x1040);
        put_u64(&mut image, 0x28, 0x1060);
        put_u64(&mut image, 0x60, 0x1048);
        put_u64(&mut image, 0x68, 0x1050);
        put_u64(&mut image, 0x70, 0);

        assert_eq!(
            parse_tls_directory(&image, 0x1000, 0x10, 2),
            Ok(Some(TlsDirectory {
                raw_data_start_va: 0x1040,
                raw_data_end_va: 0x1040,
                index_va: 0,
                callbacks_va: 0x1060,
                zero_fill: 0,
                characteristics: 0,
                callback_rvas: vec![0x48, 0x50],
            }))
        );
        assert_eq!(
            parse_tls_directory(&image, 0x1000, 0x10, 1),
            Err(TlsError::TooManyCallbacks)
        );
    }

    #[test]
    fn rejects_invalid_callback_targets_and_misaligned_arrays() {
        let mut image = [0u8; 128];
        put_u64(&mut image, 0x10, 0x1040);
        put_u64(&mut image, 0x18, 0x1040);
        put_u64(&mut image, 0x28, 0x1070);
        put_u64(&mut image, 0x70, 0x2000);
        put_u64(&mut image, 0x78, 0);

        assert_eq!(
            parse_tls_directory(&image, 0x1000, 0x10, 2),
            Err(TlsError::CallbackOutsideImage)
        );

        put_u64(&mut image, 0x28, 0x1071);
        assert_eq!(
            parse_tls_directory(&image, 0x1000, 0x10, 2),
            Err(TlsError::MisalignedCallbackArray)
        );
    }

    #[test]
    fn rejects_invalid_raw_ranges_and_short_index_storage() {
        let mut image = [0u8; 128];
        put_u64(&mut image, 0x10, 0x1050);
        put_u64(&mut image, 0x18, 0x1040);
        assert_eq!(
            parse_tls_directory(&image, 0x1000, 0x10, 2),
            Err(TlsError::InvalidRawDataRange)
        );

        put_u64(&mut image, 0x10, 0);
        put_u64(&mut image, 0x18, 0);
        put_u64(&mut image, 0x20, 0x107F);
        assert_eq!(
            parse_tls_directory(&image, 0x1000, 0x10, 2),
            Err(TlsError::InvalidImageRange)
        );
    }
    #[test]
    fn rejects_unterminated_and_over_limit_callback_arrays() {
        let mut image = [0u8; 96];
        put_u64(&mut image, 0x10, 0x1040);
        put_u64(&mut image, 0x18, 0x1040);
        put_u64(&mut image, 0x28, 0x1050);
        put_u64(&mut image, 0x50, 0x1048);
        put_u64(&mut image, 0x58, 0x1049);
        assert_eq!(
            parse_tls_directory(&image, 0x1000, 0x10, 2),
            Err(TlsError::UnterminatedCallbackArray)
        );
        assert_eq!(
            parse_tls_directory(&image, 0x1000, 0x10, 1),
            Err(TlsError::TooManyCallbacks)
        );
    }

    #[test]
    fn rejects_callback_array_that_runs_past_image_end() {
        let mut image = [0u8; 96];
        put_u64(&mut image, 0x10, 0x1040);
        put_u64(&mut image, 0x18, 0x1040);
        put_u64(&mut image, 0x28, 0x1058);
        assert_eq!(
            parse_tls_directory(&image, 0x1000, 0x10, 2),
            Err(TlsError::CallbackArrayOutsideImage)
        );
    }

}
