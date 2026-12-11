//! Architectural x86-64 status flags and conditional-code evaluation.
//!
//! This models RFLAGS semantics independently of AArch64 NZCV. It is a
//! correctness layer for a future interpreter/dispatcher; it does not itself
//! execute translated code or make the current direct-branch lowering complete.

const CF: u64 = 1 << 0;
const RESERVED_ONE: u64 = 1 << 1;
const PF: u64 = 1 << 2;
const AF: u64 = 1 << 4;
const ZF: u64 = 1 << 6;
const SF: u64 = 1 << 7;
const IF: u64 = 1 << 9;
const DF: u64 = 1 << 10;
const OF: u64 = 1 << 11;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum X64Condition {
    Overflow,
    NotOverflow,
    Below,
    AboveOrEqual,
    Equal,
    NotEqual,
    BelowOrEqual,
    Above,
    Sign,
    NotSign,
    Parity,
    NotParity,
    Less,
    GreaterOrEqual,
    LessOrEqual,
    Greater,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlagError {
    InvalidOperandWidth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct X64Flags {
    bits: u64,
}

impl Default for X64Flags {
    fn default() -> Self {
        Self::from_bits(RESERVED_ONE)
    }
}

impl X64Flags {
    pub fn from_bits(bits: u64) -> Self {
        Self { bits: bits | RESERVED_ONE }
    }

    pub fn bits(self) -> u64 {
        self.bits | RESERVED_ONE
    }

    fn set(&mut self, mask: u64, value: bool) {
        if value {
            self.bits |= mask;
        } else {
            self.bits &= !mask;
        }
    }

    fn get(self, mask: u64) -> bool {
        self.bits & mask != 0
    }

    fn width_mask(width: u32) -> Result<(u64, u64), FlagError> {
        match width {
            8 | 16 | 32 => Ok(((1u64 << width) - 1, 1u64 << (width - 1))),
            64 => Ok((u64::MAX, 1u64 << 63)),
            _ => Err(FlagError::InvalidOperandWidth),
        }
    }

    fn set_common_result_flags(&mut self, result: u64, sign_bit: u64) {
        let value = result & sign_bit;
        self.set(ZF, result == 0);
        self.set(SF, value != 0);
        self.set(PF, (result as u8).count_ones() % 2 == 0);
    }

    /// Update arithmetic status flags for an unsigned/signed ADD operation.
    /// Other RFLAGS bits (including IF/DF) are preserved.
    pub fn add(&mut self, lhs: u64, rhs: u64, width: u32) -> Result<u64, FlagError> {
        let (mask, sign_bit) = Self::width_mask(width)?;
        let a = lhs & mask;
        let b = rhs & mask;
        let wide = u128::from(a) + u128::from(b);
        let result = (wide as u64) & mask;
        self.set(CF, wide > u128::from(mask));
        self.set(AF, ((a ^ b ^ result) & 0x10) != 0);
        self.set(OF, (!(a ^ b) & (a ^ result) & sign_bit) != 0);
        self.set_common_result_flags(result, sign_bit);
        Ok(result)
    }

    /// Update arithmetic status flags for a SUB/CMP operation.
    pub fn sub(&mut self, lhs: u64, rhs: u64, width: u32) -> Result<u64, FlagError> {
        let (mask, sign_bit) = Self::width_mask(width)?;
        let a = lhs & mask;
        let b = rhs & mask;
        let result = a.wrapping_sub(b) & mask;
        self.set(CF, a < b);
        self.set(AF, ((a ^ b ^ result) & 0x10) != 0);
        self.set(OF, ((a ^ b) & (a ^ result) & sign_bit) != 0);
        self.set_common_result_flags(result, sign_bit);
        Ok(result)
    }

    /// Update architectural status flags for x86 NEG (0 - operand).
    /// CF is set iff the original operand was nonzero; OF is set only for
    /// the most-negative signed value. Other RFLAGS bits are preserved.
    pub fn neg(&mut self, operand: u64, width: u32) -> Result<u64, FlagError> {
        let (mask, sign_bit) = Self::width_mask(width)?;
        let value = operand & mask;
        let result = value.wrapping_neg() & mask;
        self.set(CF, value != 0);
        self.set(AF, ((value ^ result) & 0x10) != 0);
        self.set(OF, value == sign_bit);
        self.set_common_result_flags(result, sign_bit);
        Ok(result)
    }

    /// Update flags for AND/OR/XOR/TEST. AF is architecturally undefined for
    /// these operations, so its previous value is preserved rather than
    /// pretending that x86 defines it.
    pub fn logic_result(&mut self, result: u64, width: u32) -> Result<u64, FlagError> {
        let (mask, sign_bit) = Self::width_mask(width)?;
        let value = result & mask;
        self.set(CF, false);
        self.set(OF, false);
        self.set_common_result_flags(value, sign_bit);
        Ok(value)
    }

    /// Architectural SHL/SHR/SAR flags for nonzero counts up to the operand width.
    /// Undefined AF and multi-bit OF are preserved instead of guessed.
    pub fn shift_left(&mut self, operand: u64, width: u32, count: u32) -> Result<u64, FlagError> {
        let (mask, sign_bit) = Self::width_mask(width)?;
        if count > width { return Err(FlagError::InvalidOperandWidth); }
        let value = operand & mask;
        if count == 0 { return Ok(value); }
        let result = value.wrapping_shl(count) & mask;
        self.set(CF, ((value >> (width - count)) & 1) != 0);
        if count == 1 { self.set(OF, ((result & sign_bit) != 0) ^ self.get(CF)); }
        self.set_common_result_flags(result, sign_bit);
        Ok(result)
    }

    pub fn shift_right(&mut self, operand: u64, width: u32, count: u32) -> Result<u64, FlagError> {
        let (mask, sign_bit) = Self::width_mask(width)?;
        if count > width { return Err(FlagError::InvalidOperandWidth); }
        let value = operand & mask;
        if count == 0 { return Ok(value); }
        self.set(CF, ((value >> (count - 1)) & 1) != 0);
        let result = value >> count;
        if count == 1 { self.set(OF, (value & sign_bit) != 0); }
        self.set_common_result_flags(result, sign_bit);
        Ok(result)
    }

    pub fn shift_arithmetic_right(&mut self, operand: u64, width: u32, count: u32) -> Result<u64, FlagError> {
        let (mask, sign_bit) = Self::width_mask(width)?;
        if count > width { return Err(FlagError::InvalidOperandWidth); }
        let value = operand & mask;
        if count == 0 { return Ok(value); }
        self.set(CF, ((value >> (count - 1)) & 1) != 0);
        let signed = match width {
            8 => (value as u8 as i8) as i64,
            16 => (value as u16 as i16) as i64,
            32 => (value as u32 as i32) as i64,
            64 => value as i64,
            _ => return Err(FlagError::InvalidOperandWidth),
        };
        let result = ((signed >> count) as u64) & mask;
        if count == 1 { self.set(OF, false); }
        self.set_common_result_flags(result, sign_bit);
        Ok(result)
    }

    pub fn condition_holds(self, condition: X64Condition) -> bool {
        let cf = self.get(CF);
        let pf = self.get(PF);
        let zf = self.get(ZF);
        let sf = self.get(SF);
        let of = self.get(OF);
        match condition {
            X64Condition::Overflow => of,
            X64Condition::NotOverflow => !of,
            X64Condition::Below => cf,
            X64Condition::AboveOrEqual => !cf,
            X64Condition::Equal => zf,
            X64Condition::NotEqual => !zf,
            X64Condition::BelowOrEqual => cf || zf,
            X64Condition::Above => !cf && !zf,
            X64Condition::Sign => sf,
            X64Condition::NotSign => !sf,
            X64Condition::Parity => pf,
            X64Condition::NotParity => !pf,
            X64Condition::Less => sf != of,
            X64Condition::GreaterOrEqual => sf == of,
            X64Condition::LessOrEqual => zf || sf != of,
            X64Condition::Greater => !zf && sf == of,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_sets_carry_zero_sign_parity_auxiliary_and_overflow() {
        let mut flags = X64Flags::default();
        assert_eq!(flags.add(0xff, 1, 8), Ok(0));
        let bits = flags.bits();
        assert_ne!(bits & CF, 0);
        assert_ne!(bits & ZF, 0);
        assert_ne!(bits & PF, 0);
        assert_ne!(bits & AF, 0);
        assert_eq!(bits & SF, 0);
        assert_eq!(bits & OF, 0);

        assert_eq!(flags.add(0x7f, 1, 8), Ok(0x80));
        let bits = flags.bits();
        assert_eq!(bits & CF, 0);
        assert_ne!(bits & OF, 0);
        assert_ne!(bits & SF, 0);
        assert_eq!(bits & ZF, 0);
    }

    #[test]
    fn sub_sets_borrow_and_signed_overflow() {
        let mut flags = X64Flags::default();
        assert_eq!(flags.sub(0, 1, 8), Ok(0xff));
        assert_ne!(flags.bits() & CF, 0);
        assert_ne!(flags.bits() & SF, 0);
        assert_eq!(flags.bits() & ZF, 0);

        assert_eq!(flags.sub(0x80, 1, 8), Ok(0x7f));
        assert_ne!(flags.bits() & OF, 0);
        assert_eq!(flags.bits() & SF, 0);
    }

    #[test]
    fn neg_sets_x86_carry_auxiliary_and_overflow_flags() {
        let mut flags = X64Flags::from_bits(IF | DF);
        assert_eq!(flags.neg(0, 8), Ok(0));
        let zero = flags.bits();
        assert_eq!(zero & CF, 0);
        assert_eq!(zero & OF, 0);
        assert_ne!(zero & ZF, 0);
        assert_eq!(zero & (IF | DF), IF | DF);

        assert_eq!(flags.neg(1, 8), Ok(0xff));
        let negative_one = flags.bits();
        assert_ne!(negative_one & CF, 0);
        assert_ne!(negative_one & SF, 0);
        assert_ne!(negative_one & AF, 0);
        assert_eq!(negative_one & OF, 0);
        assert_ne!(negative_one & PF, 0);

        assert_eq!(flags.neg(0x80, 8), Ok(0x80));
        let signed_minimum = flags.bits();
        assert_ne!(signed_minimum & CF, 0);
        assert_ne!(signed_minimum & OF, 0);
        assert_ne!(signed_minimum & SF, 0);
        assert_eq!(signed_minimum & ZF, 0);

        assert_eq!(flags.neg(0x1_0000_0000, 32), Ok(0));
        assert_eq!(flags.neg(1, 64), Ok(u64::MAX));
        assert_eq!(flags.neg(1, 24), Err(FlagError::InvalidOperandWidth));
    }

    #[test]
    fn logic_updates_defined_flags_and_preserves_undefined_auxiliary_flag() {
        let mut flags = X64Flags::from_bits(AF | CF | OF | IF);
        assert_eq!(flags.logic_result(0b1011, 8), Ok(0b1011));
        let bits = flags.bits();
        assert_eq!(bits & (CF | OF), 0);
        assert_ne!(bits & AF, 0);
        assert_ne!(bits & IF, 0);
        assert_eq!(bits & SF, 0);
        assert_eq!(bits & ZF, 0);
        assert_eq!(bits & PF, 0);
    }

    #[test]
    fn shifts_match_x86_result_and_defined_flags() {
        let mut flags = X64Flags::from_bits(IF | DF | AF);
        assert_eq!(flags.shift_left(0x81, 8, 1), Ok(0x02));
        assert_ne!(flags.bits() & CF, 0);
        assert_ne!(flags.bits() & OF, 0);
        assert_eq!(flags.bits() & PF, 0); // 0x02 has odd parity.
        assert_ne!(flags.bits() & AF, 0);
        assert_eq!(flags.bits() & (IF | DF), IF | DF);

        assert_eq!(flags.shift_right(0x81, 8, 1), Ok(0x40));
        assert_ne!(flags.bits() & CF, 0);
        assert_ne!(flags.bits() & OF, 0);

        assert_eq!(flags.shift_arithmetic_right(0x81, 8, 1), Ok(0xC0));
        assert_ne!(flags.bits() & CF, 0);
        assert_eq!(flags.bits() & OF, 0);
        assert_eq!(flags.shift_arithmetic_right(0x8000_0000, 32, 31), Ok(0xFFFF_FFFF));
        assert_eq!(flags.shift_left(1, 8, 0), Ok(1));
        assert_eq!(flags.shift_right(1, 8, 9), Err(FlagError::InvalidOperandWidth));
    }

    #[test]
    fn evaluates_all_sixteen_x86_condition_codes() {
        let flags = X64Flags::from_bits(CF | PF | ZF | SF);
        let cases = [
            (X64Condition::Overflow, false),
            (X64Condition::NotOverflow, true),
            (X64Condition::Below, true),
            (X64Condition::AboveOrEqual, false),
            (X64Condition::Equal, true),
            (X64Condition::NotEqual, false),
            (X64Condition::BelowOrEqual, true),
            (X64Condition::Above, false),
            (X64Condition::Sign, true),
            (X64Condition::NotSign, false),
            (X64Condition::Parity, true),
            (X64Condition::NotParity, false),
            (X64Condition::Less, true),
            (X64Condition::GreaterOrEqual, false),
            (X64Condition::LessOrEqual, true),
            (X64Condition::Greater, false),
        ];
        for (condition, expected) in cases {
            assert_eq!(flags.condition_holds(condition), expected, "{condition:?}");
        }
    }

    #[test]
    fn rejects_invalid_widths_and_preserves_reserved_rflags_bit() {
        let mut flags = X64Flags::default();
        assert_eq!(flags.add(1, 1, 24), Err(FlagError::InvalidOperandWidth));
        assert_eq!(flags.sub(1, 1, 128), Err(FlagError::InvalidOperandWidth));
        assert_eq!(flags.logic_result(1, 0), Err(FlagError::InvalidOperandWidth));
        assert_ne!(flags.bits() & RESERVED_ONE, 0);
    }

    #[test]
    fn preserves_interrupt_and_direction_flags_across_arithmetic() {
        let mut flags = X64Flags::from_bits(IF | DF);
        flags.add(1, 2, 64).unwrap();
        assert_eq!(flags.bits() & (IF | DF), IF | DF);
    }
}
