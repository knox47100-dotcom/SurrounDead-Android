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
    CallSiteMisaligned,
}

/// Layout of a Windows x64 callee-entry stack frame. This records addresses
/// only; the caller still has to write the return address and marshal arguments
/// into guest memory before transferring control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowsX64CallFrame {
    pub callee_rsp: u64,
    pub return_address_slot: u64,
    pub return_address: u64,
    pub shadow_space_start: u64,
    pub shadow_space_size: u64,
}

impl GuestStack {
    pub fn new(base: u64, size: u64, rsp: u64) -> Result<Self, GuestStackError> {
        if size == 0 {
            return Err(GuestStackError::Empty);
        }
        let end = base
            .checked_add(size)
            .ok_or(GuestStackError::AddressOverflow)?;
        if rsp < base || rsp > end {
            return Err(GuestStackError::StackPointerOutsideRange);
        }
        Ok(Self { base, size, rsp })
    }

    pub fn end(self) -> Result<u64, GuestStackError> {
        self.base
            .checked_add(self.size)
            .ok_or(GuestStackError::AddressOverflow)
    }

    /// Set the architectural RSP to a guest address inside this stack.
    pub fn set_rsp(&mut self, rsp: u64) -> Result<(), GuestStackError> {
        if rsp < self.base || rsp > self.end()? {
            return Err(GuestStackError::StackPointerOutsideRange);
        }
        self.rsp = rsp;
        Ok(())
    }

    /// Push an exact byte count without alignment rounding, as x86 PUSH/CALL do.
    pub fn push(&mut self, bytes: u64) -> Result<u64, GuestStackError> {
        let next = self.rsp.checked_sub(bytes).ok_or(GuestStackError::OutOfBounds)?;
        if next < self.base {
            return Err(GuestStackError::OutOfBounds);
        }
        self.rsp = next;
        Ok(next)
    }

    /// Reserve bytes below RSP, matching downward-growing x64 stack semantics.
    pub fn reserve(&mut self, bytes: u64, alignment: u64) -> Result<u64, GuestStackError> {
        if alignment == 0 || !alignment.is_power_of_two() {
            return Err(GuestStackError::Misaligned);
        }
        let raw = self
            .rsp
            .checked_sub(bytes)
            .ok_or(GuestStackError::OutOfBounds)?;
        let next = raw & !(alignment - 1);
        if next < self.base {
            return Err(GuestStackError::OutOfBounds);
        }
        self.rsp = next;
        Ok(next)
    }

    pub fn release(&mut self, bytes: u64) -> Result<u64, GuestStackError> {
        let next = self
            .rsp
            .checked_add(bytes)
            .ok_or(GuestStackError::AddressOverflow)?;
        if next > self.end()? {
            return Err(GuestStackError::OutOfBounds);
        }
        self.rsp = next;
        Ok(next)
    }

    /// x64 CALL pushes an 8-byte return address. This models the slot only;
    /// callers must store/load the value in guest memory and dispatch it.
    pub fn call_frame(&mut self, return_address: u64) -> Result<(u64, u64), GuestStackError> {
        let slot = self.reserve(8, 8)?;
        Ok((slot, return_address))
    }

    /// Model a Windows x64 call from a 16-byte-aligned caller stack.
    ///
    /// The callee enters with RSP % 16 == 8. The 8-byte return-address slot is
    /// at [RSP], followed by the mandatory 32-byte home/shadow area at [RSP+8].
    /// This does not write guest memory or execute a call instruction.
    pub fn prepare_windows_x64_call(
        &mut self,
        return_address: u64,
    ) -> Result<WindowsX64CallFrame, GuestStackError> {
        if self.rsp % 16 != 0 {
            return Err(GuestStackError::CallSiteMisaligned);
        }
        let callee_rsp = self.reserve(40, 8)?;
        let shadow_space_start = callee_rsp
            .checked_add(8)
            .ok_or(GuestStackError::AddressOverflow)?;
        Ok(WindowsX64CallFrame {
            callee_rsp,
            return_address_slot: callee_rsp,
            return_address,
            shadow_space_start,
            shadow_space_size: 32,
        })
    }

    /// Restore the caller's RSP after a modelled Windows x64 call returns.
    /// The frame must be the most recently prepared call frame.
    pub fn finish_windows_x64_call(
        &mut self,
        frame: WindowsX64CallFrame,
    ) -> Result<u64, GuestStackError> {
        if self.rsp != frame.callee_rsp
            || frame.return_address_slot != frame.callee_rsp
            || frame.callee_rsp.checked_add(8) != Some(frame.shadow_space_start)
            || frame.shadow_space_size != 32
        {
            return Err(GuestStackError::OutOfBounds);
        }
        self.release(40)
    }

    #[cfg(test)]
    pub fn restore_for_test(&mut self, rsp: u64) -> Result<(), GuestStackError> {
        if rsp < self.base || rsp > self.end()? {
            return Err(GuestStackError::StackPointerOutsideRange);
        }
        self.rsp = rsp;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_push_does_not_round_rsp_and_set_rsp_checks_stack_bounds() {
        let mut stack = GuestStack::new(0x1000, 0x1000, 0x1ffc).unwrap();
        assert_eq!(stack.push(8), Ok(0x1ff4));
        assert_eq!(stack.rsp, 0x1ff4);
        assert_eq!(stack.set_rsp(0x2000), Ok(()));
        assert_eq!(stack.rsp, 0x2000);
        assert_eq!(
            stack.set_rsp(0x0fff),
            Err(GuestStackError::StackPointerOutsideRange)
        );
        assert_eq!(stack.rsp, 0x2000);
    }

    #[test]
    fn models_downward_call_stack_and_release() {
        let mut stack = GuestStack::new(0x1000, 0x1000, 0x2000).unwrap();
        let (slot, ret) = stack.call_frame(0x1234).unwrap();
        assert_eq!(slot, 0x1ff8);
        assert_eq!(ret, 0x1234);
        assert_eq!(stack.release(8).unwrap(), 0x2000);
    }

    #[test]
    fn models_windows_x64_call_alignment_and_shadow_space() {
        let mut stack = GuestStack::new(0x1000, 0x1000, 0x2000).unwrap();
        let frame = stack.prepare_windows_x64_call(0x1234).unwrap();
        assert_eq!(frame.callee_rsp, 0x1fd8);
        assert_eq!(frame.return_address_slot, 0x1fd8);
        assert_eq!(frame.return_address, 0x1234);
        assert_eq!(frame.shadow_space_start, 0x1fe0);
        assert_eq!(frame.shadow_space_size, 32);
        assert_eq!(frame.callee_rsp % 16, 8);
        assert_eq!(stack.finish_windows_x64_call(frame).unwrap(), 0x2000);
    }

    #[test]
    fn rejects_forged_or_stale_windows_call_frames() {
        let mut stack = GuestStack::new(0x1000, 0x1000, 0x2000).unwrap();
        let frame = stack.prepare_windows_x64_call(0x55).unwrap();
        let forged = WindowsX64CallFrame {
            shadow_space_size: 16,
            ..frame
        };
        assert_eq!(
            stack.finish_windows_x64_call(forged),
            Err(GuestStackError::OutOfBounds)
        );
        assert_eq!(stack.rsp, frame.callee_rsp);
        assert_eq!(stack.finish_windows_x64_call(frame), Ok(0x2000));
        assert_eq!(
            stack.finish_windows_x64_call(frame),
            Err(GuestStackError::OutOfBounds)
        );
    }

    #[test]
    fn rejects_misaligned_or_too_small_windows_call_frames_without_corruption() {
        let mut misaligned = GuestStack::new(0x1000, 0x1000, 0x1ff8).unwrap();
        assert_eq!(
            misaligned.prepare_windows_x64_call(0x55),
            Err(GuestStackError::CallSiteMisaligned)
        );
        assert_eq!(misaligned.rsp, 0x1ff8);

        let mut too_small = GuestStack::new(0x1fe0, 0x20, 0x2000).unwrap();
        assert_eq!(
            too_small.prepare_windows_x64_call(0x55),
            Err(GuestStackError::OutOfBounds)
        );
        assert_eq!(too_small.rsp, 0x2000);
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
        assert_eq!(
            GuestStack::new(0x1000, 0, 0x1000),
            Err(GuestStackError::Empty)
        );
        assert_eq!(
            GuestStack::new(u64::MAX - 1, 8, u64::MAX),
            Err(GuestStackError::AddressOverflow)
        );
    }
}
