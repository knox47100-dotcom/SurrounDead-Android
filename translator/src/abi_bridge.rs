//! Integer-argument ABI description for future Windows-x64-to-Android bridges.
//!
//! This module only describes where scalar arguments live. It does not read
//! guest memory, call native functions, marshal floating-point/vector values,
//! or implement a callable ABI trampoline.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Win64ArgumentLocation {
    Register { register: Win64IntegerRegister },
    Stack { offset_from_entry_rsp: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Win64IntegerRegister {
    Rcx,
    Rdx,
    R8,
    R9,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aapcs64IntegerRegister {
    X0,
    X1,
    X2,
    X3,
    X4,
    X5,
    X6,
    X7,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IntegerArgumentMapping {
    pub argument_index: u8,
    pub guest: Win64ArgumentLocation,
    pub host: Option<Aapcs64IntegerRegister>,
}

/// Windows x64 passes its first four integer/pointer arguments in RCX, RDX,
/// R8, and R9. Later arguments begin at RSP+0x28 at callee entry: 8 bytes for
/// the return address plus the 32-byte shadow/home area. AAPCS64 passes its
/// first eight integer/pointer arguments in X0-X7.
pub fn map_integer_arguments(argument_count: u8) -> Vec<IntegerArgumentMapping> {
    (0..argument_count)
        .map(|index| {
            let guest = match index {
                0 => Win64ArgumentLocation::Register {
                    register: Win64IntegerRegister::Rcx,
                },
                1 => Win64ArgumentLocation::Register {
                    register: Win64IntegerRegister::Rdx,
                },
                2 => Win64ArgumentLocation::Register {
                    register: Win64IntegerRegister::R8,
                },
                3 => Win64ArgumentLocation::Register {
                    register: Win64IntegerRegister::R9,
                },
                n => Win64ArgumentLocation::Stack {
                    offset_from_entry_rsp: 0x28 + (u32::from(n) - 4) * 8,
                },
            };
            let host = match index {
                0 => Some(Aapcs64IntegerRegister::X0),
                1 => Some(Aapcs64IntegerRegister::X1),
                2 => Some(Aapcs64IntegerRegister::X2),
                3 => Some(Aapcs64IntegerRegister::X3),
                4 => Some(Aapcs64IntegerRegister::X4),
                5 => Some(Aapcs64IntegerRegister::X5),
                6 => Some(Aapcs64IntegerRegister::X6),
                7 => Some(Aapcs64IntegerRegister::X7),
                _ => None,
            };
            IntegerArgumentMapping {
                argument_index: index,
                guest,
                host,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_first_four_windows_register_arguments_to_aapcs64() {
        let map = map_integer_arguments(4);
        assert_eq!(map.len(), 4);
        assert_eq!(
            map[0].guest,
            Win64ArgumentLocation::Register {
                register: Win64IntegerRegister::Rcx
            }
        );
        assert_eq!(
            map[1].guest,
            Win64ArgumentLocation::Register {
                register: Win64IntegerRegister::Rdx
            }
        );
        assert_eq!(
            map[2].guest,
            Win64ArgumentLocation::Register {
                register: Win64IntegerRegister::R8
            }
        );
        assert_eq!(
            map[3].guest,
            Win64ArgumentLocation::Register {
                register: Win64IntegerRegister::R9
            }
        );
        assert_eq!(map[0].host, Some(Aapcs64IntegerRegister::X0));
        assert_eq!(map[3].host, Some(Aapcs64IntegerRegister::X3));
    }

    #[test]
    fn maps_stack_arguments_after_return_address_and_shadow_space() {
        let map = map_integer_arguments(7);
        assert_eq!(
            map[4].guest,
            Win64ArgumentLocation::Stack {
                offset_from_entry_rsp: 0x28
            }
        );
        assert_eq!(
            map[5].guest,
            Win64ArgumentLocation::Stack {
                offset_from_entry_rsp: 0x30
            }
        );
        assert_eq!(
            map[6].guest,
            Win64ArgumentLocation::Stack {
                offset_from_entry_rsp: 0x38
            }
        );
        assert_eq!(map[4].host, Some(Aapcs64IntegerRegister::X4));
        assert_eq!(map[6].host, Some(Aapcs64IntegerRegister::X6));
    }

    #[test]
    fn marks_arguments_beyond_aapcs_register_capacity_as_host_stack_work() {
        let map = map_integer_arguments(10);
        assert_eq!(map[7].host, Some(Aapcs64IntegerRegister::X7));
        assert_eq!(
            map[8].guest,
            Win64ArgumentLocation::Stack {
                offset_from_entry_rsp: 0x48
            }
        );
        assert_eq!(map[8].host, None);
        assert_eq!(
            map[9].guest,
            Win64ArgumentLocation::Stack {
                offset_from_entry_rsp: 0x50
            }
        );
        assert_eq!(map[9].host, None);
    }

    #[test]
    fn zero_arguments_produce_an_empty_mapping() {
        assert!(map_integer_arguments(0).is_empty());
    }
}
