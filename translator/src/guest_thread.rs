//! Minimal guest Windows x64 thread-context bookkeeping.
//! Does not create host threads, emulate synchronization, or execute guest code.
use crate::guest_stack::{GuestStack, GuestStackError};
use crate::x64_flags::{FlagError, X64Condition, X64Flags};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadState {
    Created,
    Runnable,
    Running,
    Blocked,
    Exited,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestThreadContext {
    /// Windows x64 integer registers in architectural order RAX..R15.
    pub gpr: [u64; 16],
    pub rip: u64,
    pub rflags: u64,
    /// YMM stores XMM low halves and AVX upper halves.
    pub ymm: [[u8; 32]; 16],
    pub mxcsr: u32,
    /// Windows x64 thread-local segment bases.
    pub fs_base: u64,
    pub gs_base: u64,
    pub last_error: u32,
    pub process_id: u32,
    pub thread_id: u32,
    pub stack: GuestStack,
    pub state: ThreadState,
    pub exit_code: Option<u32>,
}

/// Stable CPU-only state packet shared with the isolated x86-64 backend.
#[repr(C)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestCpuState {
    pub gpr: [u64; 16],
    pub rip: u64,
    pub rflags: u64,
    pub ymm: [[u8; 32]; 16],
    pub mxcsr: u32,
    pub fs_base: u64,
    pub gs_base: u64,
}

impl Default for GuestCpuState {
    fn default() -> Self {
        Self {
            gpr: [0; 16],
            rip: 0,
            rflags: 2,
            ymm: [[0; 32]; 16],
            mxcsr: 0x1F80,
            fs_base: 0,
            gs_base: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadContextError {
    InvalidTransition,
    AlreadyExited,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadExecutionError {
    InvalidRegisterIndex,
    GuestStack(GuestStackError),
    Flags(FlagError),
}

impl From<FlagError> for ThreadExecutionError {
    fn from(value: FlagError) -> Self {
        Self::Flags(value)
    }
}

impl GuestThreadContext {
    /// Construct a guest thread with architectural RSP synchronized to its
    /// checked guest stack and Windows per-thread metadata initialized.
    pub fn new(entry_rip: u64, stack: GuestStack, process_id: u32, thread_id: u32) -> Self {
        let mut gpr = [0; 16];
        gpr[4] = stack.rsp;
        Self {
            gpr,
            rip: entry_rip,
            rflags: 2,
            ymm: [[0; 32]; 16],
            mxcsr: 0x1F80,
            fs_base: 0,
            gs_base: 0,
            last_error: 0,
            process_id,
            thread_id,
            stack,
            state: ThreadState::Running,
            exit_code: None,
        }
    }

    /// Export the architectural CPU state for the isolated x86-64 backend.
    pub fn cpu_state(&self) -> GuestCpuState {
        GuestCpuState {
            gpr: self.gpr,
            rip: self.rip,
            rflags: self.rflags,
            ymm: self.ymm,
            mxcsr: self.mxcsr,
            fs_base: self.fs_base,
            gs_base: self.gs_base,
        }
    }

    /// Apply a CPU snapshot atomically; validate RSP before changing any state.
    pub fn apply_cpu_state(&mut self, state: &GuestCpuState) -> Result<(), ThreadExecutionError> {
        let mut stack = self.stack.clone();
        stack.set_rsp(state.gpr[4]).map_err(ThreadExecutionError::GuestStack)?;
        self.gpr = state.gpr;
        self.rip = state.rip;
        self.rflags = state.rflags;
        self.ymm = state.ymm;
        self.mxcsr = state.mxcsr;
        self.fs_base = state.fs_base;
        self.gs_base = state.gs_base;
        self.stack = stack;
        Ok(())
    }

    /// Evaluate an x86 conditional branch from architectural RFLAGS.
    pub fn condition_holds(&self, condition: X64Condition) -> bool {
        X64Flags::from_bits(self.rflags).condition_holds(condition)
    }

    /// Execute a bounded integer ADD on one architectural GPR and update RFLAGS.
    /// 8/16-bit writes preserve upper bits; 32-bit writes zero-extend as x86-64 requires.
    pub fn add_gpr(
        &mut self,
        destination: usize,
        rhs: u64,
        width: u32,
    ) -> Result<u64, ThreadExecutionError> {
        let lhs = *self.gpr.get(destination).ok_or(ThreadExecutionError::InvalidRegisterIndex)?;
        let mut flags = X64Flags::from_bits(self.rflags);
        let result = flags.add(lhs, rhs, width)?;
        self.write_gpr_value(destination, result, width)?;
        self.rflags = flags.bits();
        Ok(result)
    }

    /// Execute a bounded integer SUB/CMP-style operation and update RFLAGS.
    pub fn sub_gpr(
        &mut self,
        destination: usize,
        rhs: u64,
        width: u32,
    ) -> Result<u64, ThreadExecutionError> {
        let lhs = *self.gpr.get(destination).ok_or(ThreadExecutionError::InvalidRegisterIndex)?;
        let mut flags = X64Flags::from_bits(self.rflags);
        let result = flags.sub(lhs, rhs, width)?;
        self.write_gpr_value(destination, result, width)?;
        self.rflags = flags.bits();
        Ok(result)
    }

    pub fn write_gpr_value(
        &mut self,
        destination: usize,
        result: u64,
        width: u32,
    ) -> Result<(), ThreadExecutionError> {
        let old = *self.gpr.get(destination).ok_or(ThreadExecutionError::InvalidRegisterIndex)?;
        let value = match width {
            8 => (old & !0xff) | (result & 0xff),
            16 => (old & !0xffff) | (result & 0xffff),
            32 => result & 0xffff_ffff,
            64 => result,
            _ => return Err(ThreadExecutionError::Flags(FlagError::InvalidOperandWidth)),
        };
        if destination == 4 {
            self.stack.set_rsp(value).map_err(ThreadExecutionError::GuestStack)?;
        }
        self.gpr[destination] = value;
        Ok(())
    }

    pub fn transition(&mut self, next: ThreadState) -> Result<(), ThreadContextError> {
        use ThreadState::*;
        if self.state == Exited {
            return Err(ThreadContextError::AlreadyExited);
        }
        let valid = matches!(
            (self.state, next),
            (Created, Runnable)
                | (Runnable, Running)
                | (Running, Runnable)
                | (Running, Blocked)
                | (Blocked, Runnable)
                | (Running, Exited)
                | (Blocked, Exited)
                | (Runnable, Exited)
        );
        if !valid {
            return Err(ThreadContextError::InvalidTransition);
        }
        self.state = next;
        Ok(())
    }
    pub fn exit(&mut self, code: u32) -> Result<(), ThreadContextError> {
        self.transition(ThreadState::Exited)?;
        self.exit_code = Some(code);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn constructor_initializes_windows_metadata_and_synchronized_rsp() {
        let stack = GuestStack::new(0x7000, 0x1000, 0x8000).unwrap();
        let thread = GuestThreadContext::new(0x1400_1000, stack, 77, 9);
        assert_eq!(thread.rip, 0x1400_1000);
        assert_eq!(thread.gpr[4], 0x8000);
        assert_eq!(thread.stack.rsp, 0x8000);
        assert_eq!(thread.last_error, 0);
        assert_eq!(thread.process_id, 77);
        assert_eq!(thread.thread_id, 9);
        assert_eq!(thread.rflags, 2);
    }

    #[test]
    fn writes_to_rsp_keep_thread_register_and_guest_stack_in_sync() {
        let mut t = GuestThreadContext {
            gpr: [0; 16],
            rip: 0x1000,
            rflags: 2,
            ymm: [[0; 32]; 16],
            mxcsr: 0x1F80,
            fs_base: 0,
            gs_base: 0,
            last_error: 0,
            process_id: 1,
            thread_id: 1,
            stack: GuestStack::new(0x1000, 0x1000, 0x2000).unwrap(),
            state: ThreadState::Running,
            exit_code: None,
        };
        t.gpr[4] = 0x2000;
        assert_eq!(t.write_gpr_value(4, 0x1ff8, 64), Ok(()));
        assert_eq!(t.gpr[4], 0x1ff8);
        assert_eq!(t.stack.rsp, 0x1ff8);
        assert_eq!(
            t.write_gpr_value(4, 0x0fff, 64),
            Err(ThreadExecutionError::GuestStack(GuestStackError::StackPointerOutsideRange))
        );
        assert_eq!(t.gpr[4], 0x1ff8);
        assert_eq!(t.stack.rsp, 0x1ff8);
    }
    #[test]
    fn executes_width_correct_add_sub_and_conditional_checks_in_thread_context() {
        let mut t = GuestThreadContext {
            gpr: [0; 16],
            rip: 0x1000,
            rflags: 2,
            ymm: [[0; 32]; 16],
            mxcsr: 0x1F80,
            fs_base: 0,
            gs_base: 0,
            last_error: 0,
            process_id: 1,
            thread_id: 1,
            stack: GuestStack::new(0x1000, 0x1000, 0x2000).unwrap(),
            state: ThreadState::Running,
            exit_code: None,
        };
        t.gpr[0] = 0x1234_00ff;
        assert_eq!(t.add_gpr(0, 1, 8), Ok(0));
        assert_eq!(t.gpr[0], 0x1234_0000); // AL write preserves upper bits.
        assert!(t.condition_holds(X64Condition::Equal));
        assert!(t.condition_holds(X64Condition::Below));

        t.gpr[1] = 0xffff_ffff_ffff_ffff;
        assert_eq!(t.add_gpr(1, 1, 32), Ok(0));
        assert_eq!(t.gpr[1], 0); // 32-bit GPR writes zero-extend.
        assert!(t.condition_holds(X64Condition::Equal));

        t.gpr[2] = 0x80;
        assert_eq!(t.sub_gpr(2, 1, 8), Ok(0x7f));
        assert_eq!(t.gpr[2], 0x7f);
        assert!(t.condition_holds(X64Condition::Overflow));
    }

    #[test]
    fn rejects_invalid_register_indices_and_operand_widths_without_mutation() {
        let mut t = GuestThreadContext {
            gpr: [0; 16],
            rip: 0,
            rflags: 2,
            ymm: [[0; 32]; 16],
            mxcsr: 0x1F80,
            fs_base: 0,
            gs_base: 0,
            last_error: 0,
            process_id: 1,
            thread_id: 1,
            stack: GuestStack::new(0x1000, 0x1000, 0x2000).unwrap(),
            state: ThreadState::Running,
            exit_code: None,
        };
        assert_eq!(t.add_gpr(16, 1, 64), Err(ThreadExecutionError::InvalidRegisterIndex));
        assert_eq!(t.add_gpr(0, 1, 24), Err(ThreadExecutionError::Flags(FlagError::InvalidOperandWidth)));
        assert_eq!(t.gpr, [0; 16]);
        assert_eq!(t.rflags, 2);
    }

    #[test]
    fn cpu_state_round_trip_preserves_avx_and_segment_registers() {
        let stack = GuestStack::new(0x1000, 0x1000, 0x2000).unwrap();
        let mut thread = GuestThreadContext::new(0x1400_1000, stack, 1, 1);
        let mut state = GuestCpuState::default();
        state.gpr[4] = 0x1FF0;
        state.gpr[0] = 0x1122_3344_5566_7788;
        state.rip = 0x1400_1234;
        state.rflags = 0x246;
        state.ymm[0] = [0xA5; 32];
        state.ymm[15] = [0x5A; 32];
        state.fs_base = 0x7000_0000;
        state.gs_base = 0x7100_0000;
        thread.apply_cpu_state(&state).unwrap();
        assert_eq!(thread.cpu_state(), state);
        assert_eq!(thread.stack.rsp, 0x1FF0);
    }

    #[test]
    fn invalid_cpu_snapshot_does_not_partially_mutate_thread() {
        let stack = GuestStack::new(0x1000, 0x1000, 0x2000).unwrap();
        let mut thread = GuestThreadContext::new(0x1400_1000, stack, 1, 1);
        let before = thread.clone();
        let mut invalid = thread.cpu_state();
        invalid.gpr[0] = 99;
        invalid.gpr[4] = 0x0FFF;
        assert!(thread.apply_cpu_state(&invalid).is_err());
        assert_eq!(thread, before);
    }

    #[test]
    fn follows_valid_guest_thread_lifecycle() {
        let mut t = GuestThreadContext {
            gpr: [0; 16],
            rip: 0x1000,
            rflags: 2,
            ymm: [[0; 32]; 16],
            mxcsr: 0x1F80,
            fs_base: 0,
            gs_base: 0,
            last_error: 0,
            process_id: 1,
            thread_id: 1,
            stack: GuestStack::new(0x1000, 0x1000, 0x2000).unwrap(),
            state: ThreadState::Created,
            exit_code: None,
        };
        t.transition(ThreadState::Runnable).unwrap();
        t.transition(ThreadState::Running).unwrap();
        t.transition(ThreadState::Blocked).unwrap();
        t.transition(ThreadState::Runnable).unwrap();
        t.exit(7).unwrap();
        assert_eq!(t.exit_code, Some(7));
        assert_eq!(
            t.transition(ThreadState::Runnable),
            Err(ThreadContextError::AlreadyExited)
        );
    }
    #[test]
    fn rejects_impossible_transitions() {
        let mut t = GuestThreadContext {
            gpr: [0; 16],
            rip: 0,
            rflags: 2,
            ymm: [[0; 32]; 16],
            mxcsr: 0x1F80,
            fs_base: 0,
            gs_base: 0,
            last_error: 0,
            process_id: 1,
            thread_id: 1,
            stack: GuestStack::new(0x1000, 0x1000, 0x2000).unwrap(),
            state: ThreadState::Created,
            exit_code: None,
        };
        assert_eq!(
            t.transition(ThreadState::Running),
            Err(ThreadContextError::InvalidTransition)
        );
    }
}
