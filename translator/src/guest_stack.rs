//! Explicit guest x64 call-frame model; this is bookkeeping, not a CPU bridge.
//!
//! AArch64 SP must never be substituted for the guest Windows RSP. A real
//! dispatcher must keep guest stack memory separate and translate call/return
//! edges through a code-cache map. This module validates guest stack ranges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuestStack {
    pub base: u64,
    pub size: u64,
    pub rsp: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuestStackError {
    Empty,
    AddressOverflow,
    StackPointerOutsideRange,
    Misaligned,
    OutOfBounds,
}

impl GuestStack {
    pub fn new(base: u64, size: u64, rsp: u64) -> Result<Self, GuestStackError> {
        if size == 0 { return Err(GuestStackError::Empty); }
        let end = base.checked_add(size).ok_or(GuestStackError::AddressOverflow)?;
        if rsp < base || rsp > end { return Err(GuestStackError::StackPointerOutsideRange); }
        Ok(Self { base, size, rsp })
    }

    pub fn end(self) -> Result<u64, GuestStackError> {
        self.base.checked_add(self.size).ok_or(GuestStackError::AddressOverflow)
    }

    /// Reserve bytes below RSP, matching downward-growing x64 stack semantics.
    pub fn reserve(&mut self, bytes: u64, alignment: u64) -> Result<u64, GuestStackError> {
        if alignment == 0 || !alignment.is_power_of_two() {
            return Err(GuestStackError::Misaligned);
        }
        let raw = self.rsp.checked_sub(bytes).ok_or(GuestStackError::OutOfBounds)?;
        let next = raw & !(alignment - 1);
        if next < self.base { return Err(GuestStackError::OutOfBounds); }
        self.rsp = next;
        Ok(next)
    }

    pub fn release(&mut self, bytes: u64) -> Result<u64, GuestStackError> {
        let next = self.rsp.checked_add(bytes).ok_or(GuestStackError::AddressOverflow)?;
        if next > self.end()? { return Err(GuestStackError::OutOfBounds); }
        self.rsp = next;
        Ok(next)
    }

    /// x64 CALL pushes an 8-byte return address. It is only modelled here;
    /// callers must store/load the value in guest memory and dispatch it.
    pub fn call_frame(&mut self, return_address: u64) -> Result<(u64, u64), GuestStackError> {
        let slot = self.reserve(8, 8)?;
        Ok((slot, return_address))
    }

    #[cfg(test)]
    pub fn restore_for_test(&mut self, rsp: u64) -> Result<(), GuestStackError> {
        if rsp < self.base || rsp > self.end()? { return Err(GuestStackError::StackPointerOutsideRange); }
        self.rsp = rsp;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn models_downward_call_stack_and_release() {
        let mut stack = GuestStack::new(0x1000, 0x1000, 0x2000).unwrap();
        let (slot, ret) = stack.call_frame(0x1234).unwrap();
        assert_eq!(slot, 0x1ff8);
        assert_eq!(ret, 0x1234);
        assert_eq!(stack.release(8).unwrap(), 0x2000);
    }
    #[test]
    fn rejects_stack_underflow_overflow_and_bad_alignment() {
        let mut stack = GuestStack::new(0x1000, 0x100, 0x1010).unwrap();
        assert_eq!(stack.reserve(0x20, 8), Err(GuestStackError::OutOfBounds));
        assert_eq!(stack.reserve(8, 3), Err(GuestStackError::Misaligned));
        assert_eq!(stack.release(0x1000), Err(GuestStackError::OutOfBounds));
    }
    #[test]
    fn rejects_invalid_initial_ranges() {
        assert_eq!(GuestStack::new(0x1000, 0, 0x1000), Err(GuestStackError::Empty));
        assert_eq!(GuestStack::new(u64::MAX - 1, 8, u64::MAX), Err(GuestStackError::AddressOverflow));
    }
}
