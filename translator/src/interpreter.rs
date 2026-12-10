//! Single-step interpreter for a deliberately small, register-only x86-64 subset.
//!
//! This is the first execution path that consumes GuestThreadContext directly.
//! Memory operands, calls/returns, SIMD, atomics, exceptions, and OS services
//! are rejected; unsupported instructions never partially update thread state.

use crate::guest_thread::{GuestThreadContext, ThreadExecutionError};
use crate::x64_flags::{FlagError, X64Condition, X64Flags};
use iced_x86::{Decoder, DecoderOptions, FlowControl, Mnemonic, OpKind, Register};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepOutcome {
    Continue,
    /// Control transferred outside this bounded code slice; a future dispatcher
    /// must resolve the target in the translated-code map or service bridge.
    TransferOutsideCode(u64),
    /// The next sequential RIP is exactly at or beyond the supplied code range.
    CodeRangeEnd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InterpreterError {
    EmptyCode,
    AddressRangeOverflow,
    RipOutsideCode,
    InvalidInstruction,
    UnsupportedInstruction,
    UnsupportedRegister,
    ThreadExecution(ThreadExecutionError),
    Flags(FlagError),
}

impl From<ThreadExecutionError> for InterpreterError {
    fn from(value: ThreadExecutionError) -> Self {
        Self::ThreadExecution(value)
    }
}

impl From<FlagError> for InterpreterError {
    fn from(value: FlagError) -> Self {
        Self::Flags(value)
    }
}

fn gpr64(reg: Register) -> Option<usize> {
    Some(match reg {
        Register::RAX => 0,
        Register::RCX => 1,
        Register::RDX => 2,
        Register::RBX => 3,
        Register::RSP => 4,
        Register::RBP => 5,
        Register::RSI => 6,
        Register::RDI => 7,
        Register::R8 => 8,
        Register::R9 => 9,
        Register::R10 => 10,
        Register::R11 => 11,
        Register::R12 => 12,
        Register::R13 => 13,
        Register::R14 => 14,
        Register::R15 => 15,
        _ => return None,
    })
}

fn gpr32(reg: Register) -> Option<usize> {
    Some(match reg {
        Register::EAX => 0,
        Register::ECX => 1,
        Register::EDX => 2,
        Register::EBX => 3,
        Register::ESP => 4,
        Register::EBP => 5,
        Register::ESI => 6,
        Register::EDI => 7,
        Register::R8D => 8,
        Register::R9D => 9,
        Register::R10D => 10,
        Register::R11D => 11,
        Register::R12D => 12,
        Register::R13D => 13,
        Register::R14D => 14,
        Register::R15D => 15,
        _ => return None,
    })
}

fn register_view(reg: Register) -> Option<(usize, u32)> {
    if let Some(index) = gpr64(reg) {
        Some((index, 64))
    } else {
        gpr32(reg).map(|index| (index, 32))
    }
}

fn read_register(thread: &GuestThreadContext, reg: Register) -> Result<(usize, u32, u64), InterpreterError> {
    let (index, width) = register_view(reg).ok_or(InterpreterError::UnsupportedRegister)?;
    let value = thread.gpr[index];
    let value = if width == 32 { value & 0xffff_ffff } else { value };
    Ok((index, width, value))
}

fn write_register(
    thread: &mut GuestThreadContext,
    index: usize,
    width: u32,
    value: u64,
) -> Result<(), InterpreterError> {
    let slot = thread.gpr.get_mut(index).ok_or(InterpreterError::UnsupportedRegister)?;
    *slot = match width {
        32 => value & 0xffff_ffff,
        64 => value,
        _ => return Err(InterpreterError::UnsupportedRegister),
    };
    Ok(())
}

fn condition(mnemonic: Mnemonic) -> Option<X64Condition> {
    Some(match mnemonic {
        Mnemonic::Jo => X64Condition::Overflow,
        Mnemonic::Jno => X64Condition::NotOverflow,
        Mnemonic::Jb => X64Condition::Below,
        Mnemonic::Jae => X64Condition::AboveOrEqual,
        Mnemonic::Je => X64Condition::Equal,
        Mnemonic::Jne => X64Condition::NotEqual,
        Mnemonic::Jbe => X64Condition::BelowOrEqual,
        Mnemonic::Ja => X64Condition::Above,
        Mnemonic::Js => X64Condition::Sign,
        Mnemonic::Jns => X64Condition::NotSign,
        Mnemonic::Jp => X64Condition::Parity,
        Mnemonic::Jnp => X64Condition::NotParity,
        Mnemonic::Jl => X64Condition::Less,
        Mnemonic::Jge => X64Condition::GreaterOrEqual,
        Mnemonic::Jle => X64Condition::LessOrEqual,
        Mnemonic::Jg => X64Condition::Greater,
        _ => return None,
    })
}

/// Execute exactly one decoded instruction at thread.RIP from a bounded code slice.
/// code_base is the guest virtual address corresponding to code[0].
pub fn step(
    thread: &mut GuestThreadContext,
    code: &[u8],
    code_base: u64,
) -> Result<StepOutcome, InterpreterError> {
    if code.is_empty() {
        return Err(InterpreterError::EmptyCode);
    }
    let code_size = u64::try_from(code.len()).map_err(|_| InterpreterError::AddressRangeOverflow)?;
    let code_end = code_base.checked_add(code_size).ok_or(InterpreterError::AddressRangeOverflow)?;
    if thread.rip < code_base || thread.rip >= code_end {
        return Err(InterpreterError::RipOutsideCode);
    }
    let offset = usize::try_from(thread.rip - code_base).map_err(|_| InterpreterError::RipOutsideCode)?;
    let mut decoder = Decoder::with_ip(64, &code[offset..], thread.rip, DecoderOptions::NONE);
    if !decoder.can_decode() {
        return Err(InterpreterError::InvalidInstruction);
    }
    let ins = decoder.decode();
    if ins.is_invalid() {
        return Err(InterpreterError::InvalidInstruction);
    }
    let next_ip = ins.next_ip();

    if ins.mnemonic() == Mnemonic::Nop && ins.op_count() == 0 {
        thread.rip = next_ip;
    } else if ins.mnemonic() == Mnemonic::Cdqe && ins.op_count() == 0 {
        thread.gpr[0] = (thread.gpr[0] as u32 as i32 as i64) as u64;
        thread.rip = next_ip;
    } else if ins.mnemonic() == Mnemonic::Movsxd
        && ins.op_count() == 2
        && ins.op0_kind() == OpKind::Register
        && ins.op1_kind() == OpKind::Register
    {
        let dst = gpr64(ins.op0_register()).ok_or(InterpreterError::UnsupportedRegister)?;
        let src = gpr32(ins.op1_register()).ok_or(InterpreterError::UnsupportedRegister)?;
        thread.gpr[dst] = (thread.gpr[src] as u32 as i32 as i64) as u64;
        thread.rip = next_ip;
    } else if ins.mnemonic() == Mnemonic::Mov
        && ins.op_count() == 2
        && ins.op0_kind() == OpKind::Register
        && ins.op1_kind() == OpKind::Register
    {
        let (dst, width) = register_view(ins.op0_register()).ok_or(InterpreterError::UnsupportedRegister)?;
        let (_, src_width, value) = read_register(thread, ins.op1_register())?;
        if width != src_width {
            return Err(InterpreterError::UnsupportedInstruction);
        }
        write_register(thread, dst, width, value)?;
        thread.rip = next_ip;
    } else if matches!(ins.mnemonic(), Mnemonic::Add | Mnemonic::Sub)
        && ins.op_count() == 2
        && ins.op0_kind() == OpKind::Register
        && ins.op1_kind() == OpKind::Register
    {
        let (dst, width) = register_view(ins.op0_register()).ok_or(InterpreterError::UnsupportedRegister)?;
        let (_, src_width, rhs) = read_register(thread, ins.op1_register())?;
        if width != src_width {
            return Err(InterpreterError::UnsupportedInstruction);
        }
        if ins.mnemonic() == Mnemonic::Add {
            thread.add_gpr(dst, rhs, width)?;
        } else {
            thread.sub_gpr(dst, rhs, width)?;
        }
        thread.rip = next_ip;
    } else if ins.mnemonic() == Mnemonic::Cmp
        && ins.op_count() == 2
        && ins.op0_kind() == OpKind::Register
        && ins.op1_kind() == OpKind::Register
    {
        let (_, width) = register_view(ins.op0_register()).ok_or(InterpreterError::UnsupportedRegister)?;
        let (_, rhs_width, rhs) = read_register(thread, ins.op1_register())?;
        let (_, lhs_width, lhs) = read_register(thread, ins.op0_register())?;
        if width != rhs_width || width != lhs_width {
            return Err(InterpreterError::UnsupportedInstruction);
        }
        let mut flags = X64Flags::from_bits(thread.rflags);
        flags.sub(lhs, rhs, width)?;
        thread.rflags = flags.bits();
        thread.rip = next_ip;
    } else if matches!(ins.mnemonic(), Mnemonic::And | Mnemonic::Or | Mnemonic::Xor | Mnemonic::Test)
        && ins.op_count() == 2
        && ins.op0_kind() == OpKind::Register
        && ins.op1_kind() == OpKind::Register
    {
        let (dst, width) = register_view(ins.op0_register()).ok_or(InterpreterError::UnsupportedRegister)?;
        let (_, rhs_width, rhs) = read_register(thread, ins.op1_register())?;
        let (_, lhs_width, lhs) = read_register(thread, ins.op0_register())?;
        if width != rhs_width || width != lhs_width {
            return Err(InterpreterError::UnsupportedInstruction);
        }
        let result = match ins.mnemonic() {
            Mnemonic::And | Mnemonic::Test => lhs & rhs,
            Mnemonic::Or => lhs | rhs,
            Mnemonic::Xor => lhs ^ rhs,
            _ => unreachable!(),
        };
        let mut flags = X64Flags::from_bits(thread.rflags);
        flags.logic_result(result, width)?;
        thread.rflags = flags.bits();
        if ins.mnemonic() != Mnemonic::Test {
            write_register(thread, dst, width, result)?;
        }
        thread.rip = next_ip;
    } else if ins.mnemonic() == Mnemonic::Jmp
        && ins.op_count() == 1
        && matches!(ins.op0_kind(), OpKind::NearBranch16 | OpKind::NearBranch32 | OpKind::NearBranch64)
        && ins.flow_control() == FlowControl::UnconditionalBranch
    {
        let target = ins.near_branch_target();
        thread.rip = target;
        if target < code_base || target >= code_end {
            return Ok(StepOutcome::TransferOutsideCode(target));
        }
    } else if ins.flow_control() == FlowControl::ConditionalBranch
        && ins.op_count() == 1
        && matches!(ins.op0_kind(), OpKind::NearBranch16 | OpKind::NearBranch32 | OpKind::NearBranch64)
    {
        let condition = condition(ins.mnemonic()).ok_or(InterpreterError::UnsupportedInstruction)?;
        if thread.condition_holds(condition) {
            let target = ins.near_branch_target();
            thread.rip = target;
            if target < code_base || target >= code_end {
                return Ok(StepOutcome::TransferOutsideCode(target));
            }
        } else {
            thread.rip = next_ip;
        }
    } else {
        return Err(InterpreterError::UnsupportedInstruction);
    }

    if thread.rip >= code_end {
        Ok(StepOutcome::CodeRangeEnd)
    } else {
        Ok(StepOutcome::Continue)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guest_stack::GuestStack;
    use crate::guest_thread::ThreadState;

    fn thread(rip: u64) -> GuestThreadContext {
        GuestThreadContext {
            gpr: [0; 16],
            rip,
            rflags: 2,
            stack: GuestStack::new(0x7000, 0x1000, 0x8000).unwrap(),
            state: ThreadState::Running,
            exit_code: None,
        }
    }

    #[test]
    fn steps_register_add_then_evaluates_conditional_branch() {
        // add eax, ecx; je +2; nop; nop
        let code = [0x01, 0xC8, 0x74, 0x02, 0x90, 0x90];
        let mut cpu = thread(0x1000);
        cpu.gpr[0] = 1;
        cpu.gpr[1] = 2;
        assert_eq!(step(&mut cpu, &code, 0x1000), Ok(StepOutcome::Continue));
        assert_eq!(cpu.gpr[0], 3);
        assert_eq!(cpu.rip, 0x1002);
        assert_eq!(step(&mut cpu, &code, 0x1000), Ok(StepOutcome::Continue));
        assert_eq!(cpu.rip, 0x1004); // ZF=0, branch not taken.
        assert_eq!(step(&mut cpu, &code, 0x1000), Ok(StepOutcome::Continue));
        assert_eq!(cpu.rip, 0x1005);
        assert_eq!(step(&mut cpu, &code, 0x1000), Ok(StepOutcome::CodeRangeEnd));
        assert_eq!(cpu.rip, 0x1006);
    }

    #[test]
    fn steps_cmp_and_parity_branch_using_architectural_pf() {
        // cmp eax, ecx; jp +1; nop; nop
        let code = [0x39, 0xC8, 0x7A, 0x01, 0x90, 0x90];
        let mut cpu = thread(0x2000);
        cpu.gpr[0] = 7;
        cpu.gpr[1] = 7;
        assert_eq!(step(&mut cpu, &code, 0x2000), Ok(StepOutcome::Continue));
        assert_ne!(cpu.rflags & (1 << 2), 0);
        assert_eq!(step(&mut cpu, &code, 0x2000), Ok(StepOutcome::Continue));
        assert_eq!(cpu.rip, 0x2005); // JP taken to the final NOP.
    }

    #[test]
    fn supports_cdqe_movsxd_and_zero_extending_32_bit_mov() {
        // mov eax, ecx; cdqe; movsxd rdx, eax
        let code = [0x89, 0xC8, 0x48, 0x98, 0x48, 0x63, 0xD0];
        let mut cpu = thread(0x3000);
        cpu.gpr[1] = 0xFFFF_FFFF;
        assert_eq!(step(&mut cpu, &code, 0x3000), Ok(StepOutcome::Continue));
        assert_eq!(cpu.gpr[0], 0xFFFF_FFFF); // MOV EAX zero-extends the register.
        assert_eq!(step(&mut cpu, &code, 0x3000), Ok(StepOutcome::Continue));
        assert_eq!(cpu.gpr[0], 0xFFFF_FFFF_FFFF_FFFF); // CDQE sign-extends.
        assert_eq!(step(&mut cpu, &code, 0x3000), Ok(StepOutcome::CodeRangeEnd));
        assert_eq!(cpu.gpr[2], 0xFFFF_FFFF_FFFF_FFFF);
    }

    #[test]
    fn rejects_memory_operands_and_calls_without_mutating_context() {
        // add rax, [rcx] and call rel32 are deliberately outside this interpreter.
        let mut cpu = thread(0x4000);
        cpu.gpr[0] = 9;
        let before = cpu.clone();
        assert_eq!(
            step(&mut cpu, &[0x48, 0x03, 0x01], 0x4000),
            Err(InterpreterError::UnsupportedInstruction)
        );
        assert_eq!(cpu, before);
        assert_eq!(
            step(&mut cpu, &[0xE8, 0, 0, 0, 0], 0x4000),
            Err(InterpreterError::UnsupportedInstruction)
        );
        assert_eq!(cpu, before);
    }

    #[test]
    fn reports_external_direct_branches_for_dispatch() {
        let mut cpu = thread(0x5000);
        let code = [0xE9, 0xFB, 0x0F, 0, 0]; // jmp outside the supplied code.
        assert_eq!(
            step(&mut cpu, &code, 0x5000),
            Ok(StepOutcome::TransferOutsideCode(0x6000))
        );
        assert_eq!(cpu.rip, 0x6000);
    }

    #[test]
    fn rejects_rip_outside_code_without_mutation() {
        let mut cpu = thread(0x7000);
        let before = cpu.clone();
        assert_eq!(step(&mut cpu, &[0x90], 0x5000), Err(InterpreterError::RipOutsideCode));
        assert_eq!(cpu, before);
    }
}
