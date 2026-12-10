//! Minimal guest Windows x64 thread-context bookkeeping.
//! Does not create host threads, emulate synchronization, or execute guest code.
use crate::guest_stack::GuestStack;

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
    pub stack: GuestStack,
    pub state: ThreadState,
    pub exit_code: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadContextError {
    InvalidTransition,
    AlreadyExited,
}

impl GuestThreadContext {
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
    fn follows_valid_guest_thread_lifecycle() {
        let mut t = GuestThreadContext {
            gpr: [0; 16],
            rip: 0x1000,
            rflags: 2,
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
