//! Bounded control-flow dispatcher for interpreter-backed guest code ranges.
//!
//! This dispatcher executes only the explicit interpreter subset. It does not
//! execute cached ARM64 bytes, resolve Windows imports, or start Unreal.

use crate::guest_memory::GuestMemory;
use crate::guest_thread::GuestThreadContext;
use crate::interpreter::{step_with_memory, InterpreterError, StepOutcome};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestCodeRegion {
    pub start: u64,
    pub bytes: Vec<u8>,
    end: u64,
}

impl GuestCodeRegion {
    pub fn end(&self) -> u64 {
        self.end
    }

    pub fn contains(&self, ip: u64) -> bool {
        ip >= self.start && ip < self.end
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgramError {
    EmptyRegion,
    AddressOverflow,
    DuplicateRegion,
    OverlappingRegions,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DispatchStop {
    ExternalTarget { target: u64, steps: u64 },
    CodeEnd { rip: u64, steps: u64 },
    InstructionBudgetExhausted { rip: u64, steps: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DispatchError {
    Step(InterpreterError),
}

impl From<InterpreterError> for DispatchError {
    fn from(value: InterpreterError) -> Self {
        Self::Step(value)
    }
}

#[derive(Debug, Default)]
pub struct GuestProgram {
    regions: BTreeMap<u64, GuestCodeRegion>,
}

impl GuestProgram {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.regions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.regions.is_empty()
    }

    pub fn add_region(&mut self, start: u64, bytes: Vec<u8>) -> Result<(), ProgramError> {
        if bytes.is_empty() {
            return Err(ProgramError::EmptyRegion);
        }
        if self.regions.contains_key(&start) {
            return Err(ProgramError::DuplicateRegion);
        }
        let size = u64::try_from(bytes.len()).map_err(|_| ProgramError::AddressOverflow)?;
        let end = start.checked_add(size).ok_or(ProgramError::AddressOverflow)?;
        if let Some((_, previous)) = self.regions.range(..start).next_back() {
            if previous.end > start {
                return Err(ProgramError::OverlappingRegions);
            }
        }
        if let Some((next_start, _)) = self.regions.range(start..).next() {
            if *next_start < end {
                return Err(ProgramError::OverlappingRegions);
            }
        }
        self.regions.insert(start, GuestCodeRegion { start, bytes, end });
        Ok(())
    }

    pub fn region_for(&self, ip: u64) -> Option<&GuestCodeRegion> {
        let (_, region) = self.regions.range(..=ip).next_back()?;
        region.contains(ip).then_some(region)
    }

    /// Run until an external target, an unmapped fall-through, or the instruction
    /// budget is reached. External targets are surfaced, never invoked as host
    /// function pointers.
    pub fn run(
        &self,
        thread: &mut GuestThreadContext,
        memory: &mut GuestMemory,
        instruction_budget: u64,
    ) -> Result<DispatchStop, DispatchError> {
        let mut steps = 0u64;
        while steps < instruction_budget {
            let Some(region) = self.region_for(thread.rip) else {
                return Ok(DispatchStop::ExternalTarget { target: thread.rip, steps });
            };
            let outcome = step_with_memory(thread, &region.bytes, region.start, memory)?;
            steps += 1;
            match outcome {
                StepOutcome::Continue => {}
                StepOutcome::TransferOutsideCode(target) => {
                    if self.region_for(target).is_none() {
                        return Ok(DispatchStop::ExternalTarget { target, steps });
                    }
                }
                StepOutcome::CallOutsideCode(target) => {
                    if self.region_for(target).is_none() {
                        return Ok(DispatchStop::ExternalTarget { target, steps });
                    }
                }
                StepOutcome::CodeRangeEnd => {
                    if self.region_for(thread.rip).is_none() {
                        return Ok(DispatchStop::CodeEnd { rip: thread.rip, steps });
                    }
                }
            }
        }
        Ok(DispatchStop::InstructionBudgetExhausted {
            rip: thread.rip,
            steps,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guest_memory::GuestMemoryAccess;
    use crate::guest_stack::GuestStack;
    use crate::guest_thread::ThreadState;

    fn thread(rip: u64) -> GuestThreadContext {
        let mut gpr = [0; 16];
        gpr[4] = 0x8000;
        GuestThreadContext {
            gpr,
            rip,
            rflags: 2,
            stack: GuestStack::new(0x7000, 0x1000, 0x8000).unwrap(),
            state: ThreadState::Running,
            exit_code: None,
        }
    }

    fn stack_memory() -> GuestMemory {
        let mut memory = GuestMemory::new();
        memory.map(0x7000, 0x1000, GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        memory
    }

    #[test]
    fn dispatches_direct_jump_across_registered_code_regions() {
        let mut program = GuestProgram::new();
        program.add_region(0x1000, vec![0xE9, 0, 0, 0, 0]).unwrap(); // jmp 0x1005
        program.add_region(0x1005, vec![0x90]).unwrap();
        let mut cpu = thread(0x1000);
        let mut memory = stack_memory();
        assert_eq!(
            program.run(&mut cpu, &mut memory, 8),
            Ok(DispatchStop::CodeEnd { rip: 0x1006, steps: 2 })
        );
    }

    #[test]
    fn dispatches_call_and_return_between_code_regions() {
        let mut program = GuestProgram::new();
        program.add_region(0x2000, vec![0xE8, 0xFB, 0x0F, 0, 0, 0x90]).unwrap();
        program.add_region(0x3000, vec![0xC3]).unwrap();
        let mut cpu = thread(0x2000);
        let mut memory = stack_memory();
        assert_eq!(
            program.run(&mut cpu, &mut memory, 8),
            Ok(DispatchStop::CodeEnd { rip: 0x2006, steps: 3 })
        );
        assert_eq!(cpu.gpr[4], 0x8000);
    }

    #[test]
    fn reports_external_targets_without_calling_them() {
        let mut program = GuestProgram::new();
        program.add_region(0x4000, vec![0xE9, 0xFB, 0x0F, 0, 0]).unwrap();
        let mut cpu = thread(0x4000);
        let mut memory = stack_memory();
        assert_eq!(
            program.run(&mut cpu, &mut memory, 8),
            Ok(DispatchStop::ExternalTarget { target: 0x5000, steps: 1 })
        );
    }

    #[test]
    fn stops_infinite_guest_loops_at_the_instruction_budget() {
        let mut program = GuestProgram::new();
        program.add_region(0x6000, vec![0xEB, 0xFE]).unwrap(); // jmp $ 
        let mut cpu = thread(0x6000);
        let mut memory = stack_memory();
        assert_eq!(
            program.run(&mut cpu, &mut memory, 5),
            Ok(DispatchStop::InstructionBudgetExhausted { rip: 0x6000, steps: 5 })
        );
    }

    #[test]
    fn rejects_empty_duplicate_overlapping_and_overflowing_regions() {
        let mut program = GuestProgram::new();
        assert_eq!(program.add_region(0x1000, vec![]), Err(ProgramError::EmptyRegion));
        program.add_region(0x1000, vec![0x90, 0x90]).unwrap();
        assert_eq!(program.add_region(0x1000, vec![0x90]), Err(ProgramError::DuplicateRegion));
        assert_eq!(program.add_region(0x1001, vec![0x90]), Err(ProgramError::OverlappingRegions));
        assert_eq!(program.add_region(u64::MAX, vec![0x90]), Err(ProgramError::AddressOverflow));
    }
}
