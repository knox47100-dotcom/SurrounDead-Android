//! Bounded parser for Windows x64 UNWIND_INFO records.
//! This decodes metadata only: it does not register unwind tables or dispatch exceptions.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnwindCode {
    pub code_offset: u8,
    pub operation: u8,
    pub info: u8,
    /// Raw extra slot payload, when the operation consumes extra slots.
    pub extra: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChainedRuntimeFunction {
    pub begin_rva: u32,
    pub end_rva: u32,
    pub unwind_info_rva: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnwindInfo {
    pub version: u8,
    pub flags: u8,
    pub prolog_size: u8,
    pub code_count: u8,
    pub frame_register: u8,
    pub frame_offset: u8,
    pub codes: Vec<UnwindCode>,
    /// Handler RVA for EHANDLER/UHANDLER, retained under the legacy field name.
    pub handler_or_chain_rva: Option<u32>,
    /// RVA of the language-specific handler data immediately after its handler RVA.
    pub handler_data_rva: Option<u32>,
    /// Present only when UNW_FLAG_CHAININFO is set.
    pub chained_function: Option<ChainedRuntimeFunction>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnwindError {
    Truncated,
    UnsupportedVersion,
    InvalidFlags,
    TooManyCodes,
    InvalidOperation,
    InvalidCodeOffset,
    InvalidFrameRegister,
    InvalidChainedFunction,
    InvalidHandlerRva,
}

fn read_u32(image: &[u8], offset: usize) -> Result<u32, UnwindError> {
    let end = offset.checked_add(4).ok_or(UnwindError::Truncated)?;
    let bytes = image.get(offset..end).ok_or(UnwindError::Truncated)?;
    Ok(u32::from_le_bytes(bytes.try_into().unwrap()))
}

fn checked_slot(slots: &[u8], index: usize) -> Result<u16, UnwindError> {
    let offset = index.checked_mul(2).ok_or(UnwindError::Truncated)?;
    let end = offset.checked_add(2).ok_or(UnwindError::Truncated)?;
    let pair = slots.get(offset..end).ok_or(UnwindError::Truncated)?;
    Ok(u16::from_le_bytes([pair[0], pair[1]]))
}

/// Parse a bounded UNWIND_INFO record at an image RVA.
pub fn parse_unwind_info(
    image: &[u8],
    rva: usize,
    max_codes: usize,
) -> Result<UnwindInfo, UnwindError> {
    let header_end = rva.checked_add(4).ok_or(UnwindError::Truncated)?;
    let h = image.get(rva..header_end).ok_or(UnwindError::Truncated)?;
    let version = h[0] & 7;
    let flags = h[0] >> 3;
    if version != 1 && version != 2 {
        return Err(UnwindError::UnsupportedVersion);
    }
    // CHAININFO is mutually exclusive with EHANDLER and UHANDLER.
    if flags & !7 != 0 || (flags & 4 != 0 && flags & 3 != 0) {
        return Err(UnwindError::InvalidFlags);
    }

    let prolog_size = h[1];
    let count = h[2] as usize;
    if count > max_codes {
        return Err(UnwindError::TooManyCodes);
    }
    let frame_register = h[3] & 0x0f;
    let frame_offset = h[3] >> 4;
    if (frame_register == 0 && frame_offset != 0)
        || (frame_register != 0 && !matches!(frame_register, 3 | 5 | 6 | 7 | 12 | 13 | 14 | 15))
    {
        return Err(UnwindError::InvalidFrameRegister);
    }

    let slots_len = count.checked_mul(2).ok_or(UnwindError::Truncated)?;
    let slots_end = header_end
        .checked_add(slots_len)
        .ok_or(UnwindError::Truncated)?;
    let slots = image
        .get(header_end..slots_end)
        .ok_or(UnwindError::Truncated)?;
    let mut codes = Vec::new();
    let mut i = 0usize;
    let mut previous_offset = u8::MAX;

    while i < count {
        let code_offset = slots[i * 2];
        let op_info = slots[i * 2 + 1];
        let operation = op_info & 0x0f;
        let info = op_info >> 4;
        if code_offset > prolog_size || code_offset > previous_offset {
            return Err(UnwindError::InvalidCodeOffset);
        }
        previous_offset = code_offset;

        let extra = match operation {
            0 | 2 | 10 => {
                if operation == 10 && info > 1 {
                    return Err(UnwindError::InvalidOperation);
                }
                0
            }
            1 => match info {
                0 => {
                    i += 1;
                    u32::from(checked_slot(slots, i)?)
                }
                1 => {
                    let low = checked_slot(slots, i + 1)? as u32;
                    let high = checked_slot(slots, i + 2)? as u32;
                    i += 2;
                    low | (high << 16)
                }
                _ => return Err(UnwindError::InvalidOperation),
            },
            3 => {
                if info != 0 {
                    return Err(UnwindError::InvalidOperation);
                }
                0
            }
            4 | 8 => {
                i += 1;
                u32::from(checked_slot(slots, i)?)
            }
            5 | 9 => {
                let low = checked_slot(slots, i + 1)? as u32;
                let high = checked_slot(slots, i + 2)? as u32;
                i += 2;
                low | (high << 16)
            }
            6 if version == 2 => 0, // UWOP_EPILOG
            _ => return Err(UnwindError::InvalidOperation),
        };
        codes.push(UnwindCode {
            code_offset,
            operation,
            info,
            extra,
        });
        i += 1;
    }

    if flags & 4 == 0 {
        let has_set_frame = codes.iter().any(|code| code.operation == 3);
        if (frame_register != 0) != has_set_frame {
            return Err(UnwindError::InvalidFrameRegister);
        }
    }

    let aligned_slots = count.checked_add(1).ok_or(UnwindError::Truncated)? & !1;
    let trailer = header_end
        .checked_add(aligned_slots.checked_mul(2).ok_or(UnwindError::Truncated)?)
        .ok_or(UnwindError::Truncated)?;

    let mut handler_or_chain_rva = None;
    let mut handler_data_rva = None;
    let mut chained_function = None;
    if flags & 4 != 0 {
        let begin_rva = read_u32(image, trailer)?;
        let end_rva = read_u32(image, trailer.checked_add(4).ok_or(UnwindError::Truncated)?)?;
        let unwind_info_rva =
            read_u32(image, trailer.checked_add(8).ok_or(UnwindError::Truncated)?)?;
        if begin_rva >= end_rva
            || end_rva as u64 > image.len() as u64
            || unwind_info_rva == 0
            || unwind_info_rva as u64 >= image.len() as u64
        {
            return Err(UnwindError::InvalidChainedFunction);
        }
        chained_function = Some(ChainedRuntimeFunction {
            begin_rva,
            end_rva,
            unwind_info_rva,
        });
    } else if flags & 3 != 0 {
        let handler_rva = read_u32(image, trailer)?;
        if handler_rva as u64 >= image.len() as u64 {
            return Err(UnwindError::InvalidHandlerRva);
        }
        handler_or_chain_rva = Some(handler_rva);
        let data_rva = trailer.checked_add(4).ok_or(UnwindError::Truncated)?;
        if data_rva > image.len() { return Err(UnwindError::Truncated); }
        handler_data_rva = Some(u32::try_from(data_rva).map_err(|_| UnwindError::Truncated)?);
    }

    Ok(UnwindInfo {
        version,
        flags,
        prolog_size,
        code_count: count as u8,
        frame_register,
        frame_offset,
        codes,
        handler_or_chain_rva,
        handler_data_rva,
        chained_function,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_simple_push_nonvol_unwind_code() {
        // Version 1, one slot, PUSH_NONVOL RBX at prolog offset 1.
        let bytes = [1, 1, 1, 0, 1, 0x30, 0, 0];
        let parsed = parse_unwind_info(&bytes, 0, 8).unwrap();
        assert_eq!(parsed.version, 1);
        assert_eq!(parsed.codes[0].operation, 0);
        assert_eq!(parsed.codes[0].info, 3);
    }

    #[test]
    fn parses_alloc_large_with_one_and_two_extra_slots() {
        let one = [1, 4, 2, 0, 4, 0x01, 0x20, 0, 0, 0];
        let parsed = parse_unwind_info(&one, 0, 8).unwrap();
        assert_eq!(parsed.codes[0].extra, 0x20);

        let two = [1, 4, 3, 0, 4, 0x11, 0x34, 0x12, 0x78, 0x56, 0, 0];
        let parsed = parse_unwind_info(&two, 0, 8).unwrap();
        assert_eq!(parsed.codes[0].extra, 0x5678_1234);
    }

    #[test]
    fn parses_handler_and_chained_function_trailers() {
        let handler = [9, 0, 0, 0, 0x04, 0, 0, 0];
        let parsed_handler = parse_unwind_info(&handler, 0, 8).unwrap();
        assert_eq!(parsed_handler.handler_or_chain_rva, Some(4));
        assert_eq!(parsed_handler.handler_data_rva, Some(8));

        let chain = [0x21, 0, 0, 0, 1, 0, 0, 0, 4, 0, 0, 0, 8, 0, 0, 0];
        let parsed = parse_unwind_info(&chain, 0, 8).unwrap();
        assert_eq!(
            parsed.chained_function,
            Some(ChainedRuntimeFunction {
                begin_rva: 1,
                end_rva: 4,
                unwind_info_rva: 8,
            })
        );
    }

    #[test]
    fn rejects_truncated_unsupported_and_invalid_records() {
        assert_eq!(
            parse_unwind_info(&[1, 0], 0, 8),
            Err(UnwindError::Truncated)
        );
        assert_eq!(
            parse_unwind_info(&[7, 0, 0, 0], 0, 8),
            Err(UnwindError::UnsupportedVersion)
        );
        assert_eq!(
            parse_unwind_info(&[0x29, 0, 0, 0], 0, 8),
            Err(UnwindError::InvalidFlags)
        );
        assert_eq!(
            parse_unwind_info(&[1, 1, 1, 0, 2, 0x30, 0, 0], 0, 8),
            Err(UnwindError::InvalidCodeOffset)
        );
        assert_eq!(
            parse_unwind_info(&[1, 1, 1, 0, 1, 0x31, 0, 0], 0, 8),
            Err(UnwindError::InvalidOperation)
        );
    }

    #[test]
    fn rejects_volatile_or_stack_pointer_frame_registers() {
        for register in [1u8, 2, 4, 8, 9, 10, 11] {
            let header = [1, 0, 0, register, 0, 0, 0, 0];
            assert_eq!(parse_unwind_info(&header, 0, 8), Err(UnwindError::InvalidFrameRegister));
        }
    }

    #[test]
    fn rejects_truncated_extra_slots_and_chained_records() {
        assert_eq!(
            parse_unwind_info(&[1, 1, 1, 0, 1, 0x01], 0, 8),
            Err(UnwindError::Truncated)
        );
        let bad_chain = [0x21, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        assert_eq!(
            parse_unwind_info(&bad_chain, 0, 8),
            Err(UnwindError::InvalidChainedFunction)
        );
    }
}
