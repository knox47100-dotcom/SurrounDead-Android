//! Single-step interpreter for a deliberately small, register-only x86-64 subset.
//!
//! This is the first execution path that consumes GuestThreadContext directly.
//! Only a narrow MOV memory subset is enabled through checked GuestMemory.
//! Other memory operations, calls/returns, SIMD, atomics, exceptions, and OS
//! services are rejected; unsupported instructions never partially update state.

use crate::guest_memory::{GuestMemory, GuestMemoryError};
use crate::guest_stack::GuestStackError;
use crate::guest_thread::{GuestThreadContext, ThreadExecutionError};
use crate::x64_flags::{FlagError, X64Condition, X64Flags};
use iced_x86::{Decoder, DecoderOptions, FlowControl, MemorySize, Mnemonic, OpKind, Register};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepOutcome {
    Continue,
    /// Control transferred outside this bounded code slice; a future dispatcher
    /// must resolve the target in the translated-code map or service bridge.
    TransferOutsideCode(u64),
    /// A CALL target outside this code slice; the dispatcher may resolve an import service.
    CallOutsideCode(u64),
    /// The next sequential RIP is exactly at or beyond the supplied code range.
    CodeRangeEnd,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InterpreterError {
    EmptyCode,
    AddressRangeOverflow,
    RipOutsideCode,
    InvalidInstruction,
    UnsupportedInstruction,
    UnsupportedRegister,
    ThreadExecution(ThreadExecutionError),
    GuestMemory(GuestMemoryError),
    GuestStack(GuestStackError),
    StackPointerMismatch,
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

impl From<GuestMemoryError> for InterpreterError {
    fn from(value: GuestMemoryError) -> Self {
        Self::GuestMemory(value)
    }
}

impl From<GuestStackError> for InterpreterError {
    fn from(value: GuestStackError) -> Self {
        Self::GuestStack(value)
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

fn gpr8(reg: Register) -> Option<usize> {
    Some(match reg {
        Register::AL => 0,
        Register::CL => 1,
        Register::DL => 2,
        Register::BL => 3,
        Register::SPL => 4,
        Register::BPL => 5,
        Register::SIL => 6,
        Register::DIL => 7,
        Register::R8L => 8,
        Register::R9L => 9,
        Register::R10L => 10,
        Register::R11L => 11,
        Register::R12L => 12,
        Register::R13L => 13,
        Register::R14L => 14,
        Register::R15L => 15,
        _ => return None,
    })
}

fn gpr16(reg: Register) -> Option<usize> {
    Some(match reg {
        Register::AX => 0, Register::CX => 1, Register::DX => 2, Register::BX => 3,
        Register::SP => 4, Register::BP => 5, Register::SI => 6, Register::DI => 7,
        Register::R8W => 8, Register::R9W => 9, Register::R10W => 10, Register::R11W => 11,
        Register::R12W => 12, Register::R13W => 13, Register::R14W => 14, Register::R15W => 15,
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
    } else if let Some(index) = gpr32(reg) {
        Some((index, 32))
    } else if let Some(index) = gpr16(reg) {
        Some((index, 16))
    } else {
        gpr8(reg).map(|index| (index, 8))
    }
}

fn read_register(thread: &GuestThreadContext, reg: Register) -> Result<(usize, u32, u64), InterpreterError> {
    let (index, width) = register_view(reg).ok_or(InterpreterError::UnsupportedRegister)?;
    let value = thread.gpr[index];
    let value = match width {
        8 => value & 0xff,
        16 => value & 0xffff,
        32 => value & 0xffff_ffff,
        _ => value,
    };
    Ok((index, width, value))
}

fn write_register(
    thread: &mut GuestThreadContext,
    index: usize,
    width: u32,
    value: u64,
) -> Result<(), InterpreterError> {
    if !matches!(width, 8 | 16 | 32 | 64) {
        return Err(InterpreterError::UnsupportedRegister);
    }
    thread.write_gpr_value(index, value, width)?;
    Ok(())
}

fn memory_width(size: MemorySize) -> Option<u32> {
    Some(match size {
        MemorySize::UInt8 | MemorySize::Int8 => 8,
        MemorySize::UInt16 | MemorySize::Int16 => 16,
        MemorySize::UInt32 | MemorySize::Int32 => 32,
        MemorySize::UInt64 | MemorySize::Int64 => 64,
        _ => return None,
    })
}

fn effective_address(
    thread: &GuestThreadContext,
    ins: &iced_x86::Instruction,
    gs_base: Option<u64>,
) -> Result<u64, InterpreterError> {
    let segment = ins.segment_prefix();
    if segment != Register::None && segment != Register::GS {
        return Err(InterpreterError::UnsupportedInstruction);
    }
    if ins.is_ip_rel_memory_operand() {
        return Ok(ins.ip_rel_memory_address());
    }
    let base = ins.memory_base();
    let index = ins.memory_index();
    if base == Register::None && index == Register::None && segment == Register::None {
        return Err(InterpreterError::UnsupportedInstruction);
    }
    let mut address = if segment == Register::GS {
        gs_base.ok_or(InterpreterError::UnsupportedInstruction)?
    } else { 0u64 };
    if base != Register::None {
        let base_index = gpr64(base).ok_or(InterpreterError::UnsupportedRegister)?;
        address = address.wrapping_add(thread.gpr[base_index]);
    }
    if index != Register::None {
        let index_register = gpr64(index).ok_or(InterpreterError::UnsupportedRegister)?;
        let scale = ins.memory_index_scale();
        if !matches!(scale, 1 | 2 | 4 | 8) {
            return Err(InterpreterError::UnsupportedInstruction);
        }
        address = address.wrapping_add(thread.gpr[index_register].wrapping_mul(u64::from(scale)));
    }
    address = address.wrapping_add(ins.memory_displacement64() as i64 as u64);
    Ok(address)
}

fn read_memory_value(
    memory: &GuestMemory,
    address: u64,
    width: u32,
) -> Result<u64, InterpreterError> {
    let length = usize::try_from(width / 8).map_err(|_| InterpreterError::UnsupportedInstruction)?;
    let bytes = memory.read(address, length)?;
    let mut value = [0u8; 8];
    value[..length].copy_from_slice(&bytes);
    Ok(u64::from_le_bytes(value))
}

fn write_memory_value(
    memory: &mut GuestMemory,
    address: u64,
    width: u32,
    value: u64,
) -> Result<(), InterpreterError> {
    let length = usize::try_from(width / 8).map_err(|_| InterpreterError::UnsupportedInstruction)?;
    memory.write(address, &value.to_le_bytes()[..length])?;
    Ok(())
}

fn immediate_value(
    ins: &iced_x86::Instruction,
    width: u32,
) -> Option<u64> {
    match (ins.op1_kind(), width) {
        (OpKind::Immediate8to32, 32) => Some(ins.immediate8() as i8 as i32 as u32 as u64),
        (OpKind::Immediate8to64, 64) => Some(ins.immediate8() as i8 as i64 as u64),
        (OpKind::Immediate32, 32) => Some(ins.immediate32() as u64),
        (OpKind::Immediate32to64, 64) => Some(ins.immediate32() as i32 as i64 as u64),
        (OpKind::Immediate64, 64) => Some(ins.immediate64()),
        _ => None,
    }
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
    step_inner(thread, code, code_base, None, None)
}

/// Execute one instruction with checked guest-memory access enabled.
pub fn step_with_memory(
    thread: &mut GuestThreadContext,
    code: &[u8],
    code_base: u64,
    memory: &mut GuestMemory,
) -> Result<StepOutcome, InterpreterError> {
    step_inner(thread, code, code_base, Some(memory), None)
}

/// Execute one instruction with checked memory and an explicit guest GS base.
/// Only GS-relative effective addresses are enabled; FS and other segments fail closed.
pub fn step_with_memory_and_gs_base(
    thread: &mut GuestThreadContext,
    code: &[u8],
    code_base: u64,
    memory: &mut GuestMemory,
    gs_base: u64,
) -> Result<StepOutcome, InterpreterError> {
    step_inner(thread, code, code_base, Some(memory), Some(gs_base))
}

fn step_inner(
    thread: &mut GuestThreadContext,
    code: &[u8],
    code_base: u64,
    mut memory: Option<&mut GuestMemory>,
    gs_base: Option<u64>,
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
    let locked = ins.has_lock_prefix();
    // LOCK is accepted only for supported memory read-modify-write operations.
    // The mutable GuestMemory borrow serializes the operation within this
    // single-threaded interpreter; a parallel guest scheduler still needs a
    // shared atomic-memory backend before concurrent guest threads are enabled.
    if locked && !(matches!(ins.mnemonic(), Mnemonic::Add | Mnemonic::Sub | Mnemonic::And | Mnemonic::Or | Mnemonic::Xor | Mnemonic::Xchg | Mnemonic::Cmpxchg)
        && ins.op0_kind() == OpKind::Memory) {
        return Err(InterpreterError::UnsupportedInstruction);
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
        let value = (thread.gpr[src] as u32 as i32 as i64) as u64;
        thread.write_gpr_value(dst, value, 64)?;
        thread.rip = next_ip;
    } else if ins.mnemonic() == Mnemonic::Lea
        && ins.op_count() == 2
        && ins.op0_kind() == OpKind::Register
        && ins.op1_kind() == OpKind::Memory
    {
        // LEA computes the effective offset; segment bases are deliberately
        // rejected because they are not part of the x86 LEA address calculation.
        if ins.segment_prefix() != Register::None {
            return Err(InterpreterError::UnsupportedInstruction);
        }
        let (dst, width) = if let Some(index) = gpr64(ins.op0_register()) {
            (index, 64)
        } else if let Some(index) = gpr32(ins.op0_register()) {
            (index, 32)
        } else {
            return Err(InterpreterError::UnsupportedRegister);
        };
        let address = effective_address(thread, &ins, None)?;
        write_register(thread, dst, width, address)?;
        thread.rip = next_ip;
    } else if ins.mnemonic() == Mnemonic::Mov && ins.op_count() == 2 {
        match (ins.op0_kind(), ins.op1_kind()) {
            (OpKind::Register, OpKind::Immediate32 | OpKind::Immediate32to64 | OpKind::Immediate64) => {
                let (dst, width) = register_view(ins.op0_register()).ok_or(InterpreterError::UnsupportedRegister)?;
                let value = immediate_value(&ins, width).ok_or(InterpreterError::UnsupportedInstruction)?;
                write_register(thread, dst, width, value)?;
            }
            (OpKind::Register, OpKind::Register) => {
                let (dst, width) = register_view(ins.op0_register()).ok_or(InterpreterError::UnsupportedRegister)?;
                let (_, src_width, value) = read_register(thread, ins.op1_register())?;
                if width != src_width {
                    return Err(InterpreterError::UnsupportedInstruction);
                }
                write_register(thread, dst, width, value)?;
            }
            (OpKind::Register, OpKind::Memory) => {
                let (dst, width) = register_view(ins.op0_register()).ok_or(InterpreterError::UnsupportedRegister)?;
                let src_width = memory_width(ins.memory_size()).ok_or(InterpreterError::UnsupportedInstruction)?;
                if width != src_width {
                    return Err(InterpreterError::UnsupportedInstruction);
                }
                let address = effective_address(thread, &ins, gs_base)?;
                let memory = memory.as_deref_mut().ok_or(InterpreterError::UnsupportedInstruction)?;
                let value = read_memory_value(memory, address, width)?;
                write_register(thread, dst, width, value)?;
            }
            (OpKind::Memory, OpKind::Register) => {
                let (_, width, value) = read_register(thread, ins.op1_register())?;
                let dst_width = memory_width(ins.memory_size()).ok_or(InterpreterError::UnsupportedInstruction)?;
                if width != dst_width {
                    return Err(InterpreterError::UnsupportedInstruction);
                }
                let address = effective_address(thread, &ins, gs_base)?;
                let memory = memory.as_deref_mut().ok_or(InterpreterError::UnsupportedInstruction)?;
                write_memory_value(memory, address, width, value)?;
            }
            _ => return Err(InterpreterError::UnsupportedInstruction),
        }
        thread.rip = next_ip;
    } else if matches!(ins.mnemonic(), Mnemonic::Shl | Mnemonic::Shr | Mnemonic::Sar)
        && ins.op_count() == 2
    {
        let (width, destination, address, operand) = match ins.op0_kind() {
            OpKind::Register => {
                let (dst, width, value) = read_register(thread, ins.op0_register())?;
                (width, Some((dst, width)), None, value)
            }
            OpKind::Memory => {
                let width = memory_width(ins.memory_size()).ok_or(InterpreterError::UnsupportedInstruction)?;
                let address = effective_address(thread, &ins, gs_base)?;
                let memory = memory.as_deref_mut().ok_or(InterpreterError::UnsupportedInstruction)?;
                (width, None, Some(address), read_memory_value(memory, address, width)?)
            }
            _ => return Err(InterpreterError::UnsupportedInstruction),
        };
        let raw_count = match ins.op1_kind() {
            OpKind::Immediate8 => u32::from(ins.immediate8()),
            OpKind::Register if ins.op1_register() == Register::CL => (thread.gpr[1] & 0xff) as u32,
            _ => return Err(InterpreterError::UnsupportedInstruction),
        };
        let count_mask = if width == 64 { 0x3f } else { 0x1f };
        let count = raw_count & count_mask;
        if count > width {
            return Err(InterpreterError::UnsupportedInstruction);
        }
        let mut flags = X64Flags::from_bits(thread.rflags);
        let result = match ins.mnemonic() {
            Mnemonic::Shl => flags.shift_left(operand, width, count)?,
            Mnemonic::Shr => flags.shift_right(operand, width, count)?,
            Mnemonic::Sar => flags.shift_arithmetic_right(operand, width, count)?,
            _ => return Err(InterpreterError::UnsupportedInstruction),
        };
        if let Some((dst, dst_width)) = destination {
            write_register(thread, dst, dst_width, result)?;
        } else if let Some(address) = address {
            let memory = memory.as_deref_mut().ok_or(InterpreterError::UnsupportedInstruction)?;
            write_memory_value(memory, address, width, result)?;
        }
        if count != 0 {
            thread.rflags = flags.bits();
        }
        thread.rip = next_ip;
    } else if ins.mnemonic() == Mnemonic::Xchg && ins.op_count() == 2 {
        let (width, old_destination, destination_register, destination_address) = match ins.op0_kind() {
            OpKind::Register => {
                let (index, width, value) = read_register(thread, ins.op0_register())?;
                (width, value, Some(index), None)
            }
            OpKind::Memory => {
                let width = memory_width(ins.memory_size()).ok_or(InterpreterError::UnsupportedInstruction)?;
                let address = effective_address(thread, &ins, gs_base)?;
                let memory = memory.as_deref_mut().ok_or(InterpreterError::UnsupportedInstruction)?;
                (width, read_memory_value(memory, address, width)?, None, Some(address))
            }
            _ => return Err(InterpreterError::UnsupportedInstruction),
        };
        let (source_index, source_width, source_value) = read_register(thread, ins.op1_register())?;
        if source_width != width { return Err(InterpreterError::UnsupportedInstruction); }
        let mut updated = thread.clone();
        write_register(&mut updated, source_index, width, old_destination)?;
        if let Some(destination_index) = destination_register {
            write_register(&mut updated, destination_index, width, source_value)?;
        } else if let Some(address) = destination_address {
            let memory = memory.as_deref_mut().ok_or(InterpreterError::UnsupportedInstruction)?;
            write_memory_value(memory, address, width, source_value)?;
        }
        updated.rip = next_ip;
        *thread = updated;
    } else if ins.mnemonic() == Mnemonic::Cmpxchg && ins.op_count() == 2 {
        let (width, old_destination, destination_register, destination_address) = match ins.op0_kind() {
            OpKind::Register => {
                let (index, width, value) = read_register(thread, ins.op0_register())?;
                (width, value, Some(index), None)
            }
            OpKind::Memory => {
                let width = memory_width(ins.memory_size()).ok_or(InterpreterError::UnsupportedInstruction)?;
                let address = effective_address(thread, &ins, gs_base)?;
                let memory = memory.as_deref_mut().ok_or(InterpreterError::UnsupportedInstruction)?;
                (width, read_memory_value(memory, address, width)?, None, Some(address))
            }
            _ => return Err(InterpreterError::UnsupportedInstruction),
        };
        let (source_index, source_width, source_value) = read_register(thread, ins.op1_register())?;
        if source_width != width { return Err(InterpreterError::UnsupportedInstruction); }
        let accumulator = match width { 8 => Register::AL, 16 => Register::AX, 32 => Register::EAX, 64 => Register::RAX, _ => return Err(InterpreterError::UnsupportedInstruction) };
        let (_, _, accumulator_value) = read_register(thread, accumulator)?;
        let mut updated = thread.clone();
        let mut flags = X64Flags::from_bits(thread.rflags);
        flags.sub(accumulator_value, old_destination, width)?;
        if accumulator_value & ((1u64 << (width - 1)) | ((1u64 << (width - 1)) - 1))
            == old_destination & ((1u64 << (width - 1)) | ((1u64 << (width - 1)) - 1)) {
            if let Some(destination_index) = destination_register {
                write_register(&mut updated, destination_index, width, source_value)?;
            } else if let Some(address) = destination_address {
                let memory = memory.as_deref_mut().ok_or(InterpreterError::UnsupportedInstruction)?;
                write_memory_value(memory, address, width, source_value)?;
            }
        } else {
            write_register(&mut updated, 0, width, old_destination)?;
        }
        // The source register is read-only for CMPXCHG; keep it referenced
        // only to validate its architectural width above.
        let _ = source_index;
        updated.rflags = flags.bits();
        updated.rip = next_ip;
        *thread = updated;
    } else if ins.mnemonic() == Mnemonic::Neg && ins.op_count() == 1 {
        match ins.op0_kind() {
            OpKind::Register => {
                let (dst, width, operand) = read_register(thread, ins.op0_register())?;
                let mut flags = X64Flags::from_bits(thread.rflags);
                let result = flags.neg(operand, width)?;
                write_register(thread, dst, width, result)?;
                thread.rflags = flags.bits();
            }
            OpKind::Memory => {
                let width = memory_width(ins.memory_size())
                    .ok_or(InterpreterError::UnsupportedInstruction)?;
                let address = effective_address(thread, &ins, gs_base)?;
                let memory = memory.as_deref_mut()
                    .ok_or(InterpreterError::UnsupportedInstruction)?;
                let operand = read_memory_value(memory, address, width)?;
                let mut flags = X64Flags::from_bits(thread.rflags);
                let result = flags.neg(operand, width)?;
                // Commit flags only after the checked guest-memory write succeeds.
                write_memory_value(memory, address, width, result)?;
                thread.rflags = flags.bits();
            }
            _ => return Err(InterpreterError::UnsupportedInstruction),
        }
        thread.rip = next_ip;
    } else if matches!(ins.mnemonic(), Mnemonic::Add | Mnemonic::Sub)
        && ins.op_count() == 2
    {
        match (ins.op0_kind(), ins.op1_kind()) {
            (OpKind::Register, OpKind::Immediate8to32 | OpKind::Immediate8to64 | OpKind::Immediate32 | OpKind::Immediate32to64) => {
                let (dst, width) = register_view(ins.op0_register()).ok_or(InterpreterError::UnsupportedRegister)?;
                let rhs = immediate_value(&ins, width).ok_or(InterpreterError::UnsupportedInstruction)?;
                if ins.mnemonic() == Mnemonic::Add {
                    thread.add_gpr(dst, rhs, width)?;
                } else {
                    thread.sub_gpr(dst, rhs, width)?;
                }
            }
            (OpKind::Register, OpKind::Register) => {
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
            }
            (OpKind::Register, OpKind::Memory) => {
                let (dst, width) = register_view(ins.op0_register()).ok_or(InterpreterError::UnsupportedRegister)?;
                let src_width = memory_width(ins.memory_size()).ok_or(InterpreterError::UnsupportedInstruction)?;
                if width != src_width {
                    return Err(InterpreterError::UnsupportedInstruction);
                }
                let address = effective_address(thread, &ins, gs_base)?;
                let memory = memory.as_deref_mut().ok_or(InterpreterError::UnsupportedInstruction)?;
                let rhs = read_memory_value(memory, address, width)?;
                if ins.mnemonic() == Mnemonic::Add {
                    thread.add_gpr(dst, rhs, width)?;
                } else {
                    thread.sub_gpr(dst, rhs, width)?;
                }
            }
            (OpKind::Memory, OpKind::Register) => {
                let (_, width, rhs) = read_register(thread, ins.op1_register())?;
                let dst_width = memory_width(ins.memory_size()).ok_or(InterpreterError::UnsupportedInstruction)?;
                if width != dst_width {
                    return Err(InterpreterError::UnsupportedInstruction);
                }
                let address = effective_address(thread, &ins, gs_base)?;
                let memory = memory.as_deref_mut().ok_or(InterpreterError::UnsupportedInstruction)?;
                let lhs = read_memory_value(memory, address, width)?;
                let mut flags = X64Flags::from_bits(thread.rflags);
                let result = if ins.mnemonic() == Mnemonic::Add {
                    flags.add(lhs, rhs, width)?
                } else {
                    flags.sub(lhs, rhs, width)?
                };
                write_memory_value(memory, address, width, result)?;
                thread.rflags = flags.bits();
            }
            _ => return Err(InterpreterError::UnsupportedInstruction),
        }
        thread.rip = next_ip;
    } else if ins.mnemonic() == Mnemonic::Cmp && ins.op_count() == 2 {
        let (lhs, rhs, width) = match (ins.op0_kind(), ins.op1_kind()) {
            (OpKind::Register, OpKind::Immediate8to32 | OpKind::Immediate8to64 | OpKind::Immediate32 | OpKind::Immediate32to64) => {
                let (_, width, lhs) = read_register(thread, ins.op0_register())?;
                let rhs = immediate_value(&ins, width).ok_or(InterpreterError::UnsupportedInstruction)?;
                (lhs, rhs, width)
            }
            (OpKind::Register, OpKind::Register) => {
                let (_, lhs_width, lhs) = read_register(thread, ins.op0_register())?;
                let (_, rhs_width, rhs) = read_register(thread, ins.op1_register())?;
                if lhs_width != rhs_width {
                    return Err(InterpreterError::UnsupportedInstruction);
                }
                (lhs, rhs, lhs_width)
            }
            (OpKind::Register, OpKind::Memory) => {
                let (_, width, lhs) = read_register(thread, ins.op0_register())?;
                if memory_width(ins.memory_size()) != Some(width) {
                    return Err(InterpreterError::UnsupportedInstruction);
                }
                let address = effective_address(thread, &ins, gs_base)?;
                let memory = memory.as_deref_mut().ok_or(InterpreterError::UnsupportedInstruction)?;
                (lhs, read_memory_value(memory, address, width)?, width)
            }
            (OpKind::Memory, OpKind::Register) => {
                let (_, width, rhs) = read_register(thread, ins.op1_register())?;
                if memory_width(ins.memory_size()) != Some(width) {
                    return Err(InterpreterError::UnsupportedInstruction);
                }
                let address = effective_address(thread, &ins, gs_base)?;
                let memory = memory.as_deref_mut().ok_or(InterpreterError::UnsupportedInstruction)?;
                (read_memory_value(memory, address, width)?, rhs, width)
            }
            _ => return Err(InterpreterError::UnsupportedInstruction),
        };
        let mut flags = X64Flags::from_bits(thread.rflags);
        flags.sub(lhs, rhs, width)?;
        thread.rflags = flags.bits();
        thread.rip = next_ip;
    } else if matches!(ins.mnemonic(), Mnemonic::And | Mnemonic::Or | Mnemonic::Xor | Mnemonic::Test)
        && ins.op_count() == 2
    {
        let (lhs, rhs, width, destination) = match (ins.op0_kind(), ins.op1_kind()) {
            (OpKind::Register, OpKind::Immediate8to32 | OpKind::Immediate8to64 | OpKind::Immediate32 | OpKind::Immediate32to64) => {
                let (dst, width, lhs) = read_register(thread, ins.op0_register())?;
                let rhs = immediate_value(&ins, width).ok_or(InterpreterError::UnsupportedInstruction)?;
                (lhs, rhs, width, Some((dst, width)))
            }
            (OpKind::Register, OpKind::Register) => {
                let (dst, width, lhs) = read_register(thread, ins.op0_register())?;
                let (_, rhs_width, rhs) = read_register(thread, ins.op1_register())?;
                if width != rhs_width {
                    return Err(InterpreterError::UnsupportedInstruction);
                }
                (lhs, rhs, width, Some((dst, width)))
            }
            (OpKind::Register, OpKind::Memory) => {
                let (dst, width, lhs) = read_register(thread, ins.op0_register())?;
                if memory_width(ins.memory_size()) != Some(width) {
                    return Err(InterpreterError::UnsupportedInstruction);
                }
                let address = effective_address(thread, &ins, gs_base)?;
                let memory = memory.as_deref_mut().ok_or(InterpreterError::UnsupportedInstruction)?;
                (lhs, read_memory_value(memory, address, width)?, width, Some((dst, width)))
            }
            (OpKind::Memory, OpKind::Register) => {
                let (_, width, rhs) = read_register(thread, ins.op1_register())?;
                if memory_width(ins.memory_size()) != Some(width) {
                    return Err(InterpreterError::UnsupportedInstruction);
                }
                let address = effective_address(thread, &ins, gs_base)?;
                let memory = memory.as_deref_mut().ok_or(InterpreterError::UnsupportedInstruction)?;
                (read_memory_value(memory, address, width)?, rhs, width, None)
            }
            _ => return Err(InterpreterError::UnsupportedInstruction),
        };
        let result = match ins.mnemonic() {
            Mnemonic::And | Mnemonic::Test => lhs & rhs,
            Mnemonic::Or => lhs | rhs,
            Mnemonic::Xor => lhs ^ rhs,
            _ => unreachable!(),
        };
        let mut flags = X64Flags::from_bits(thread.rflags);
        flags.logic_result(result, width)?;
        if ins.mnemonic() != Mnemonic::Test {
            if let Some((dst, dst_width)) = destination {
                write_register(thread, dst, dst_width, result)?;
            } else {
                let address = effective_address(thread, &ins, gs_base)?;
                let memory = memory.as_deref_mut().ok_or(InterpreterError::UnsupportedInstruction)?;
                write_memory_value(memory, address, width, result)?;
            }
        }
        thread.rflags = flags.bits();
        thread.rip = next_ip;
    } else if matches!(ins.mnemonic(), Mnemonic::Push | Mnemonic::Pop)
        && ins.op_count() == 1
        && ins.op0_kind() == OpKind::Register
    {
        if thread.gpr[4] != thread.stack.rsp {
            return Err(InterpreterError::StackPointerMismatch);
        }
        let register = gpr64(ins.op0_register()).ok_or(InterpreterError::UnsupportedRegister)?;
        let memory = memory.as_deref_mut().ok_or(InterpreterError::UnsupportedInstruction)?;
        if ins.mnemonic() == Mnemonic::Push {
            // x86 PUSH RSP stores the pre-decrement architectural RSP value.
            let value = thread.gpr[register];
            let mut stack = thread.stack;
            let slot = stack.push(8)?;
            memory.write_u64(slot, value)?;
            thread.stack = stack;
            thread.gpr[4] = stack.rsp;
        } else {
            let value = memory.read_u64(thread.stack.rsp)?;
            let mut stack = thread.stack;
            if register == 4 {
                // POP RSP replaces RSP with the popped value, not old RSP + 8.
                stack.set_rsp(value)?;
                thread.stack = stack;
                thread.gpr[4] = value;
            } else {
                stack.release(8)?;
                thread.write_gpr_value(register, value, 64)?;
                thread.stack = stack;
                thread.gpr[4] = stack.rsp;
            }
        }
        thread.rip = next_ip;
    } else if ins.mnemonic() == Mnemonic::Call
        && ins.op_count() == 1
        && matches!(ins.op0_kind(), OpKind::Register | OpKind::Memory)
        && ins.flow_control() == FlowControl::IndirectCall
    {
        if thread.gpr[4] != thread.stack.rsp {
            return Err(InterpreterError::StackPointerMismatch);
        }
        let target = if ins.op0_kind() == OpKind::Register {
            let index = gpr64(ins.op0_register()).ok_or(InterpreterError::UnsupportedRegister)?;
            thread.gpr[index]
        } else {
            let address = effective_address(thread, &ins, gs_base)?;
            let memory = memory.as_deref_mut().ok_or(InterpreterError::UnsupportedInstruction)?;
            read_memory_value(memory, address, 64)?
        };
        let memory = memory.as_deref_mut().ok_or(InterpreterError::UnsupportedInstruction)?;
        let mut stack = thread.stack;
        let return_slot = stack.push(8)?;
        memory.write_u64(return_slot, next_ip)?;
        thread.stack = stack;
        thread.gpr[4] = stack.rsp;
        thread.rip = target;
        if target < code_base || target >= code_end {
            return Ok(StepOutcome::CallOutsideCode(target));
        }
    } else if ins.mnemonic() == Mnemonic::Call
        && ins.op_count() == 1
        && matches!(ins.op0_kind(), OpKind::NearBranch16 | OpKind::NearBranch32 | OpKind::NearBranch64)
        && ins.flow_control() == FlowControl::Call
    {
        if thread.gpr[4] != thread.stack.rsp {
            return Err(InterpreterError::StackPointerMismatch);
        }
        let target = ins.near_branch_target();
        let memory = memory.as_deref_mut().ok_or(InterpreterError::UnsupportedInstruction)?;
        let mut stack = thread.stack;
        let return_slot = stack.push(8)?;
        memory.write_u64(return_slot, next_ip)?;
        thread.stack = stack;
        thread.gpr[4] = stack.rsp;
        thread.rip = target;
        if target < code_base || target >= code_end {
            return Ok(StepOutcome::CallOutsideCode(target));
        }
    } else if ins.mnemonic() == Mnemonic::Ret && ins.op_count() == 0
        && ins.flow_control() == FlowControl::Return
    {
        if thread.gpr[4] != thread.stack.rsp {
            return Err(InterpreterError::StackPointerMismatch);
        }
        let memory = memory.as_deref_mut().ok_or(InterpreterError::UnsupportedInstruction)?;
        let return_address = memory.read_u64(thread.stack.rsp)?;
        let mut stack = thread.stack;
        stack.release(8)?;
        thread.stack = stack;
        thread.gpr[4] = stack.rsp;
        thread.rip = return_address;
        if return_address < code_base || return_address >= code_end {
            return Ok(StepOutcome::TransferOutsideCode(return_address));
        }
    } else if ins.mnemonic() == Mnemonic::Jmp
        && ins.op_count() == 1
        && matches!(ins.op0_kind(), OpKind::Register | OpKind::Memory)
        && ins.flow_control() == FlowControl::IndirectBranch
    {
        let target = if ins.op0_kind() == OpKind::Register {
            let index = gpr64(ins.op0_register()).ok_or(InterpreterError::UnsupportedRegister)?;
            thread.gpr[index]
        } else {
            let address = effective_address(thread, &ins, gs_base)?;
            let memory = memory.as_deref_mut().ok_or(InterpreterError::UnsupportedInstruction)?;
            read_memory_value(memory, address, 64)?
        };
        thread.rip = target;
        if target < code_base || target >= code_end {
            return Ok(StepOutcome::TransferOutsideCode(target));
        }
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
        let mut gpr = [0; 16];
        gpr[4] = 0x8000;
        GuestThreadContext {
            gpr,
            rip,
            rflags: 2,
            last_error: 0,
            process_id: 1,
            thread_id: 1,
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
    fn executes_shifts_for_register_and_checked_memory_operands() {
        let mut cpu = thread(0x3700);
        cpu.gpr[0] = 0x81;
        let shl_al = [0xD0, 0xE0]; // shl al, 1
        assert_eq!(step(&mut cpu, &shl_al, 0x3700), Ok(StepOutcome::CodeRangeEnd));
        assert_eq!(cpu.gpr[0] & 0xff, 0x02);
        assert_ne!(cpu.rflags & 1, 0);

        cpu.rip = 0x3710;
        cpu.gpr[0] = 0x8000_0001;
        cpu.gpr[1] = 1;
        let sar_eax_cl = [0xD3, 0xF8]; // sar eax, cl
        assert_eq!(step(&mut cpu, &sar_eax_cl, 0x3710), Ok(StepOutcome::CodeRangeEnd));
        assert_eq!(cpu.gpr[0], 0xC000_0000);

        let mut memory = GuestMemory::new();
        memory.map(0xB300, 2, crate::guest_memory::GuestMemoryAccess::READ_WRITE, &[0x01, 0x80]).unwrap();
        cpu.rip = 0x3720;
        cpu.gpr[3] = 0xB300;
        let shl_word = [0x66, 0xD1, 0x23]; // shl word ptr [rbx], 1
        assert_eq!(step_with_memory(&mut cpu, &shl_word, 0x3720, &mut memory), Ok(StepOutcome::CodeRangeEnd));
        assert_eq!(memory.read(0xB300, 2), Ok(vec![0x02, 0x00]));
    }

    #[test]
    fn shift_write_fault_preserves_flags_rip_and_memory() {
        let mut memory = GuestMemory::new();
        memory.map(0xB400, 1, crate::guest_memory::GuestMemoryAccess::READ_ONLY, &[0x80]).unwrap();
        let mut cpu = thread(0x3730);
        cpu.gpr[3] = 0xB400;
        let before = cpu.clone();
        let code = [0xD0, 0x23]; // shl byte ptr [rbx], 1
        assert_eq!(step_with_memory(&mut cpu, &code, 0x3730, &mut memory), Err(InterpreterError::GuestMemory(GuestMemoryError::AccessDenied)));
        assert_eq!(cpu, before);
        assert_eq!(memory.read(0xB400, 1), Ok(vec![0x80]));
    }

    #[test]
    fn executes_register_neg_with_width_correct_results_and_x86_flags() {
        // neg rax; neg r9d; neg al
        let mut cpu = thread(0x3800);
        cpu.gpr[0] = 5;
        let neg_rax = [0x48, 0xF7, 0xD8];
        assert_eq!(step(&mut cpu, &neg_rax, 0x3800), Ok(StepOutcome::CodeRangeEnd));
        assert_eq!(cpu.gpr[0], u64::MAX - 4);
        assert_ne!(cpu.rflags & 1, 0); // NEG of nonzero sets CF.
        assert_ne!(cpu.rflags & (1 << 7), 0); // Negative result sets SF.

        cpu.rip = 0x3810;
        cpu.gpr[9] = 0x8000_0000;
        let neg_r9d = [0x41, 0xF7, 0xD9];
        assert_eq!(step(&mut cpu, &neg_r9d, 0x3810), Ok(StepOutcome::CodeRangeEnd));
        assert_eq!(cpu.gpr[9], 0x8000_0000); // 32-bit write zero-extends the same bit pattern.
        assert_ne!(cpu.rflags & (1 << 11), 0); // Signed minimum overflows.

        cpu.rip = 0x3820;
        cpu.gpr[0] = 0x1234_0000_0000_0000;
        let neg_al = [0xF6, 0xD8];
        assert_eq!(step(&mut cpu, &neg_al, 0x3820), Ok(StepOutcome::CodeRangeEnd));
        assert_eq!(cpu.gpr[0], 0x1234_0000_0000_0000); // AL was zero; upper bits preserved.
        assert_eq!(cpu.rflags & 1, 0);
        assert_ne!(cpu.rflags & (1 << 6), 0); // ZF set for zero.
    }

    #[test]
    fn executes_xchg_and_cmpxchg_with_width_correct_accumulator_semantics() {
        let mut memory = GuestMemory::new();
        memory.map(0xB280, 8, crate::guest_memory::GuestMemoryAccess::READ_WRITE, &7u64.to_le_bytes()).unwrap();
        let mut cpu = thread(0x3680);
        cpu.gpr[3] = 0xB280;
        cpu.gpr[1] = 0x1122;
        let xchg = [0x48, 0x87, 0x0B]; // xchg qword ptr [rbx], rcx
        assert_eq!(step_with_memory(&mut cpu, &xchg, 0x3680, &mut memory), Ok(StepOutcome::CodeRangeEnd));
        assert_eq!(memory.read_u64(0xB280), Ok(0x1122));
        assert_eq!(cpu.gpr[1], 7);

        cpu.rip = 0x3690;
        cpu.gpr[0] = 0x1122;
        cpu.gpr[1] = 0x3344;
        let cmpxchg = [0x48, 0x0F, 0xB1, 0x0B]; // cmpxchg [rbx], rcx
        assert_eq!(step_with_memory(&mut cpu, &cmpxchg, 0x3690, &mut memory), Ok(StepOutcome::CodeRangeEnd));
        assert_eq!(memory.read_u64(0xB280), Ok(0x3344));
        assert_eq!(cpu.gpr[0], 0x1122);
        assert_ne!(cpu.rflags & (1 << 6), 0); // accumulator equalled destination

        cpu.rip = 0x36A0;
        cpu.gpr[0] = 9;
        cpu.gpr[1] = 0x5566;
        assert_eq!(step_with_memory(&mut cpu, &cmpxchg, 0x36A0, &mut memory), Ok(StepOutcome::CodeRangeEnd));
        assert_eq!(memory.read_u64(0xB280), Ok(0x3344));
        assert_eq!(cpu.gpr[0], 0x3344); // failed compare loads destination into RAX
        assert_ne!(cpu.rflags & 1, 0); // unsigned borrow
    }

    #[test]
    fn lock_prefix_is_allowed_only_for_supported_memory_rmw_forms() {
        let mut memory = GuestMemory::new();
        memory.map(0xB2C0, 8, crate::guest_memory::GuestMemoryAccess::READ_WRITE, &1u64.to_le_bytes()).unwrap();
        let mut cpu = thread(0x36B0);
        cpu.gpr[3] = 0xB2C0;
        cpu.gpr[0] = 2;
        let lock_add = [0xF0, 0x48, 0x01, 0x03];
        assert_eq!(step_with_memory(&mut cpu, &lock_add, 0x36B0, &mut memory), Ok(StepOutcome::CodeRangeEnd));
        assert_eq!(memory.read_u64(0xB2C0), Ok(3));

        cpu.rip = 0x36C0;
        let invalid_lock_register = [0xF0, 0x48, 0x01, 0xC8];
        let before = cpu.clone();
        assert_eq!(step_with_memory(&mut cpu, &invalid_lock_register, 0x36C0, &mut memory), Err(InterpreterError::UnsupportedInstruction));
        assert_eq!(cpu, before);
    }

    #[test]
    fn executes_checked_memory_neg_and_preserves_state_on_write_fault() {
        let mut memory = GuestMemory::new();
        memory.map(0xB100, 8, crate::guest_memory::GuestMemoryAccess::READ_WRITE,
            &7u64.to_le_bytes()).unwrap();
        let mut cpu = thread(0x3900);
        cpu.gpr[3] = 0xB100;
        let neg_qword_ptr_rbx = [0x48, 0xF7, 0x1B];
        assert_eq!(step_with_memory(&mut cpu, &neg_qword_ptr_rbx, 0x3900, &mut memory),
            Ok(StepOutcome::CodeRangeEnd));
        assert_eq!(memory.read_u64(0xB100), Ok(u64::MAX - 6));
        assert_ne!(cpu.rflags & 1, 0);

        let mut read_only = GuestMemory::new();
        read_only.map(0xB200, 8, crate::guest_memory::GuestMemoryAccess::READ_ONLY,
            &9u64.to_le_bytes()).unwrap();
        cpu.rip = 0x3910;
        cpu.gpr[3] = 0xB200;
        let before = cpu.clone();
        assert_eq!(step_with_memory(&mut cpu, &neg_qword_ptr_rbx, 0x3910, &mut read_only),
            Err(InterpreterError::GuestMemory(GuestMemoryError::AccessDenied)));
        assert_eq!(cpu, before);
        assert_eq!(read_only.read_u64(0xB200), Ok(9));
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
    fn executes_checked_memory_arithmetic_compare_and_logic() {
        let mut memory = GuestMemory::new();
        memory.map(0xB000, 8, crate::guest_memory::GuestMemoryAccess::READ_WRITE, &5u64.to_le_bytes()).unwrap();
        let mut cpu = thread(0xA000);
        cpu.gpr[3] = 0xB000; // RBX
        cpu.gpr[0] = 3; // RAX

        let add_memory = [0x48, 0x01, 0x03]; // add [rbx], rax
        assert_eq!(step_with_memory(&mut cpu, &add_memory, 0xA000, &mut memory), Ok(StepOutcome::CodeRangeEnd));
        assert_eq!(memory.read_u64(0xB000), Ok(8));

        cpu.rip = 0xA100;
        let add_register = [0x48, 0x03, 0x03]; // add rax, [rbx]
        assert_eq!(step_with_memory(&mut cpu, &add_register, 0xA100, &mut memory), Ok(StepOutcome::CodeRangeEnd));
        assert_eq!(cpu.gpr[0], 11);

        cpu.rip = 0xA200;
        let compare_memory = [0x48, 0x39, 0x03]; // cmp [rbx], rax
        assert_eq!(step_with_memory(&mut cpu, &compare_memory, 0xA200, &mut memory), Ok(StepOutcome::CodeRangeEnd));
        assert_ne!(cpu.rflags & 1, 0); // 8 - 11 borrows.
        assert_eq!(memory.read_u64(0xB000), Ok(8));

        cpu.rip = 0xA300;
        let xor_memory = [0x48, 0x31, 0x03]; // xor [rbx], rax
        assert_eq!(step_with_memory(&mut cpu, &xor_memory, 0xA300, &mut memory), Ok(StepOutcome::CodeRangeEnd));
        assert_eq!(memory.read_u64(0xB000), Ok(3));

        cpu.rip = 0xA400;
        let test_memory = [0x48, 0x85, 0x03]; // test rax, [rbx]
        assert_eq!(step_with_memory(&mut cpu, &test_memory, 0xA400, &mut memory), Ok(StepOutcome::CodeRangeEnd));
        assert_eq!(cpu.gpr[0], 11); // TEST never writes its register operand.
    }

    #[test]
    fn locked_memory_arithmetic_is_rejected_without_state_or_memory_changes() {
        let mut memory = GuestMemory::new();
        memory.map(0xC000, 8, crate::guest_memory::GuestMemoryAccess::READ_WRITE, &5u64.to_le_bytes()).unwrap();
        let mut cpu = thread(0xB000);
        cpu.gpr[3] = 0xC000;
        cpu.gpr[0] = 2;
        let before = cpu.clone();
        let code = [0xF0, 0x48, 0x01, 0x03]; // lock add [rbx], rax
        assert_eq!(step_with_memory(&mut cpu, &code, 0xB000, &mut memory), Err(InterpreterError::UnsupportedInstruction));
        assert_eq!(cpu, before);
        assert_eq!(memory.read_u64(0xC000), Ok(5));
    }

    #[test]
    fn memory_write_fault_does_not_update_flags_or_rip() {
        let mut memory = GuestMemory::new();
        memory.map(0xD000, 8, crate::guest_memory::GuestMemoryAccess::READ_ONLY, &5u64.to_le_bytes()).unwrap();
        let mut cpu = thread(0xC000);
        cpu.gpr[3] = 0xD000;
        cpu.gpr[0] = 2;
        let before = cpu.clone();
        let code = [0x48, 0x01, 0x03]; // add [rbx], rax
        assert_eq!(step_with_memory(&mut cpu, &code, 0xC000, &mut memory), Err(InterpreterError::GuestMemory(GuestMemoryError::AccessDenied)));
        assert_eq!(cpu, before);
        assert_eq!(memory.read_u64(0xD000), Ok(5));
    }
    #[test]
    fn executes_register_push_pop_through_checked_guest_stack() {
        let mut memory = GuestMemory::new();
        memory.map(0x7000, 0x1000, crate::guest_memory::GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        let mut cpu = thread(0xF000);
        cpu.gpr[1] = 0x1234_5678_9ABC_DEF0; // RCX
        let push_pop = [0x51, 0x5A]; // push rcx; pop rdx
        assert_eq!(step_with_memory(&mut cpu, &push_pop, 0xF000, &mut memory), Ok(StepOutcome::Continue));
        assert_eq!(cpu.stack.rsp, 0x7ff8);
        assert_eq!(memory.read_u64(0x7ff8), Ok(0x1234_5678_9ABC_DEF0));
        assert_eq!(step_with_memory(&mut cpu, &push_pop, 0xF000, &mut memory), Ok(StepOutcome::CodeRangeEnd));
        assert_eq!(cpu.gpr[2], 0x1234_5678_9ABC_DEF0);
        assert_eq!(cpu.gpr[4], 0x8000);

        cpu.rip = 0xF100;
        let push_rsp_pop_rax = [0x54, 0x58]; // push rsp; pop rax
        assert_eq!(step_with_memory(&mut cpu, &push_rsp_pop_rax, 0xF100, &mut memory), Ok(StepOutcome::Continue));
        assert_eq!(memory.read_u64(0x7ff8), Ok(0x8000)); // pre-decrement RSP
        assert_eq!(step_with_memory(&mut cpu, &push_rsp_pop_rax, 0xF100, &mut memory), Ok(StepOutcome::CodeRangeEnd));
        assert_eq!(cpu.gpr[0], 0x8000);
        assert_eq!(cpu.gpr[4], 0x8000);
    }

    #[test]
    fn pop_rsp_uses_popped_value_and_rejects_out_of_stack_values() {
        let mut memory = GuestMemory::new();
        let mut stack_bytes = vec![0u8; 0x1000];
        stack_bytes[0xff8..0x1000].copy_from_slice(&0x7ff0u64.to_le_bytes());
        memory.map(0x7000, 0x1000, crate::guest_memory::GuestMemoryAccess::READ_WRITE, &stack_bytes).unwrap();
        let mut cpu = thread(0x10000);
        cpu.stack.set_rsp(0x7ff8).unwrap();
        cpu.gpr[4] = 0x7ff8;
        assert_eq!(step_with_memory(&mut cpu, &[0x5C], 0x10000, &mut memory), Ok(StepOutcome::CodeRangeEnd));
        assert_eq!(cpu.gpr[4], 0x7ff0);
        assert_eq!(cpu.stack.rsp, 0x7ff0);

        cpu.rip = 0x10100;
        cpu.stack.set_rsp(0x7ff8).unwrap();
        cpu.gpr[4] = 0x7ff8;
        memory.write_u64(0x7ff8, 0x9000).unwrap();
        let before = cpu.clone();
        assert_eq!(step_with_memory(&mut cpu, &[0x5C], 0x10100, &mut memory), Err(InterpreterError::GuestStack(GuestStackError::StackPointerOutsideRange)));
        assert_eq!(cpu, before);
    }

    #[test]
    fn push_pop_memory_faults_leave_thread_state_unchanged() {
        let mut memory = GuestMemory::new();
        memory.map(0x7000, 0x1000, crate::guest_memory::GuestMemoryAccess::READ_ONLY, &[]).unwrap();
        let mut cpu = thread(0x11000);
        cpu.gpr[1] = 7;
        let before = cpu.clone();
        assert_eq!(step_with_memory(&mut cpu, &[0x51], 0x11000, &mut memory), Err(InterpreterError::GuestMemory(GuestMemoryError::AccessDenied)));
        assert_eq!(cpu, before);

        let mut write_only_memory = GuestMemory::new();
        write_only_memory.map(0x7000, 0x1000, crate::guest_memory::GuestMemoryAccess { read: false, write: true, execute: false }, &[]).unwrap();
        cpu.rip = 0x11100;
        cpu.stack.set_rsp(0x7ff8).unwrap();
        cpu.gpr[4] = 0x7ff8;
        let before_pop = cpu.clone();
        assert_eq!(step_with_memory(&mut cpu, &[0x5A], 0x11100, &mut write_only_memory), Err(InterpreterError::GuestMemory(GuestMemoryError::AccessDenied)));
        assert_eq!(cpu, before_pop);
    }
    #[test]
    fn executes_indirect_call_and_jump_targets_from_registers_and_memory() {
        let mut memory = GuestMemory::new();
        memory.map(0x7000, 0x1000, crate::guest_memory::GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        memory.map(0x9000, 8, crate::guest_memory::GuestMemoryAccess::READ_ONLY, &0x3000u64.to_le_bytes()).unwrap();
        let mut cpu = thread(0x12000);
        cpu.gpr[0] = 0x2000; // RAX target
        assert_eq!(
            step_with_memory(&mut cpu, &[0xFF, 0xD0], 0x12000, &mut memory), // call rax
            Ok(StepOutcome::CallOutsideCode(0x2000))
        );
        assert_eq!(memory.read_u64(0x7ff8), Ok(0x12002));
        assert_eq!(cpu.gpr[4], 0x7ff8);

        cpu.rip = 0x12100;
        cpu.stack.set_rsp(0x8000).unwrap();
        cpu.gpr[4] = 0x8000;
        cpu.gpr[3] = 0x9000; // RBX points to a guest IAT-like slot
        let indirect_memory_call = [0xFF, 0x13]; // call qword ptr [rbx]
        assert_eq!(
            step_with_memory(&mut cpu, &indirect_memory_call, 0x12100, &mut memory),
            Ok(StepOutcome::CallOutsideCode(0x3000))
        );
        assert_eq!(memory.read_u64(0x7ff8), Ok(0x12102));

        cpu.rip = 0x12200;
        cpu.gpr[0] = 0x4000;
        let indirect_jump = [0xFF, 0xE0]; // jmp rax
        assert_eq!(
            step_with_memory(&mut cpu, &indirect_jump, 0x12200, &mut memory),
            Ok(StepOutcome::TransferOutsideCode(0x4000))
        );
    }
    #[test]
    fn calls_and_returns_use_checked_guest_stack_memory() {
        let code = [0xE8, 0x01, 0, 0, 0, 0x90, 0xC3]; // call +1; nop; ret
        let mut memory = GuestMemory::new();
        memory.map(0x7000, 0x1000, crate::guest_memory::GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        let mut cpu = thread(0x1000);
        assert_eq!(step_with_memory(&mut cpu, &code, 0x1000, &mut memory), Ok(StepOutcome::Continue));
        assert_eq!(cpu.rip, 0x1006);
        assert_eq!(cpu.stack.rsp, 0x7ff8);
        assert_eq!(cpu.gpr[4], 0x7ff8);
        assert_eq!(memory.read_u64(0x7ff8), Ok(0x1005));

        assert_eq!(step_with_memory(&mut cpu, &code, 0x1000, &mut memory), Ok(StepOutcome::Continue));
        assert_eq!(cpu.rip, 0x1005);
        assert_eq!(cpu.stack.rsp, 0x8000);
        assert_eq!(cpu.gpr[4], 0x8000);
        assert_eq!(step_with_memory(&mut cpu, &code, 0x1000, &mut memory), Ok(StepOutcome::Continue));
        assert_eq!(cpu.rip, 0x1006);
    }

    #[test]
    fn call_and_return_fail_closed_on_stack_mismatch_or_memory_fault() {
        let call = [0xE8, 0, 0, 0, 0];
        let mut memory = GuestMemory::new();
        memory.map(0x7000, 0x1000, crate::guest_memory::GuestMemoryAccess::READ_ONLY, &[]).unwrap();
        let mut cpu = thread(0x2000);
        let before = cpu.clone();
        assert_eq!(
            step_with_memory(&mut cpu, &call, 0x2000, &mut memory),
            Err(InterpreterError::GuestMemory(GuestMemoryError::AccessDenied))
        );
        assert_eq!(cpu, before);

        cpu.gpr[4] = 0x7ff8;
        let before_mismatch = cpu.clone();
        assert_eq!(step_with_memory(&mut cpu, &call, 0x2000, &mut memory), Err(InterpreterError::StackPointerMismatch));
        assert_eq!(cpu, before_mismatch);
    }

    #[test]
    fn return_to_outside_code_is_reported_to_dispatcher() {
        let mut memory = GuestMemory::new();
        let mut stack_bytes = vec![0u8; 0x1000];
        stack_bytes[0xff8..0x1000].copy_from_slice(&0x9000u64.to_le_bytes());
        memory.map(0x7000, 0x1000, crate::guest_memory::GuestMemoryAccess::READ_WRITE, &stack_bytes).unwrap();
        let mut cpu = thread(0x3000);
        cpu.stack.rsp = 0x7ff8;
        cpu.gpr[4] = 0x7ff8;
        assert_eq!(
            step_with_memory(&mut cpu, &[0xC3], 0x3000, &mut memory),
            Ok(StepOutcome::TransferOutsideCode(0x9000))
        );
        assert_eq!(cpu.rip, 0x9000);
        assert_eq!(cpu.gpr[4], 0x8000);
    }
    #[test]
    fn decodes_movabs_immediate_as_full_64_bit_value() {
        let bytes = [0x48, 0xB8, 0x88, 0x77, 0x66, 0x55, 0x44, 0x33, 0x22, 0x11];
        let mut decoder = Decoder::with_ip(64, &bytes, 0xD300, DecoderOptions::NONE);
        let ins = decoder.decode();
        assert_eq!(ins.mnemonic(), Mnemonic::Mov);
        assert_eq!(ins.op0_kind(), OpKind::Register);
        assert_eq!(ins.op1_kind(), OpKind::Immediate64);
        assert_eq!(immediate_value(&ins, 64), Some(0x1122_3344_5566_7788));
    }
    #[test]
    fn executes_register_immediates_with_x64_sign_extension_and_width_rules() {
        let mut cpu = thread(0xD000);
        let add_negative = [0x48, 0x83, 0xC0, 0xFF]; // add rax, -1
        assert_eq!(step(&mut cpu, &add_negative, 0xD000), Ok(StepOutcome::CodeRangeEnd));
        assert_eq!(cpu.gpr[0], u64::MAX);

        cpu.rip = 0xD100;
        cpu.gpr[0] = 0;
        let sub_one = [0x83, 0xE8, 0x01]; // sub eax, 1
        assert_eq!(step(&mut cpu, &sub_one, 0xD100), Ok(StepOutcome::CodeRangeEnd));
        assert_eq!(cpu.gpr[0], 0xFFFF_FFFF);
        assert_ne!(cpu.rflags & 1, 0);

        cpu.rip = 0xD200;
        let compare_max = [0x3D, 0xFF, 0xFF, 0xFF, 0xFF]; // cmp eax, -1 (imm32 bit pattern)
        assert_eq!(step(&mut cpu, &compare_max, 0xD200), Ok(StepOutcome::CodeRangeEnd));
        assert!(cpu.condition_holds(X64Condition::Equal));

        cpu.rip = 0xD300;
        let move_imm64 = [0x48, 0xB8, 0x88, 0x77, 0x66, 0x55, 0x44, 0x33, 0x22, 0x11];
        assert_eq!(step(&mut cpu, &move_imm64, 0xD300), Ok(StepOutcome::CodeRangeEnd));
        assert_eq!(cpu.gpr[0], 0x1122_3344_5566_7788);
    }

    #[test]
    fn supports_sign_extended_imm32_for_64_bit_register_logic() {
        let mut cpu = thread(0xE000);
        cpu.gpr[0] = u64::MAX;
        let and_imm8 = [0x48, 0x83, 0xE0, 0x0F]; // and rax, 0x0f
        assert_eq!(step(&mut cpu, &and_imm8, 0xE000), Ok(StepOutcome::CodeRangeEnd));
        assert_eq!(cpu.gpr[0], 0x0F);
        assert!(!cpu.condition_holds(X64Condition::Sign));
    }
    #[test]
    fn loads_and_stores_register_values_through_checked_guest_memory() {
        let mut memory = GuestMemory::new();
        memory.map(0x9000, 16, crate::guest_memory::GuestMemoryAccess::READ_WRITE,
            &0x1122_3344_5566_7788u64.to_le_bytes()).unwrap();
        let mut cpu = thread(0x6000);
        cpu.gpr[3] = 0x9000; // RBX
        let load = [0x48, 0x8B, 0x03]; // mov rax, [rbx]
        assert_eq!(step_with_memory(&mut cpu, &load, 0x6000, &mut memory), Ok(StepOutcome::CodeRangeEnd));
        assert_eq!(cpu.gpr[0], 0x1122_3344_5566_7788);

        cpu.rip = 0x6100;
        cpu.gpr[0] = 0xAABB_CCDD_EEFF_0011;
        let store = [0x48, 0x89, 0x03]; // mov [rbx], rax
        assert_eq!(step_with_memory(&mut cpu, &store, 0x6100, &mut memory), Ok(StepOutcome::CodeRangeEnd));
        assert_eq!(memory.read_u64(0x9000), Ok(0xAABB_CCDD_EEFF_0011));
    }

    #[test]
    fn supports_indexed_and_rip_relative_guest_memory_addresses() {
        let mut memory = GuestMemory::new();
        memory.map(0xA000, 32, crate::guest_memory::GuestMemoryAccess::READ_WRITE, &[]).unwrap();
        memory.write_u64(0xA018, 0x1234_5678_9ABC_DEF0).unwrap();
        let mut cpu = thread(0x7000);
        cpu.gpr[3] = 0xA000; // RBX
        cpu.gpr[1] = 3; // RCX, scaled by 8
        let indexed = [0x48, 0x8B, 0x04, 0xCB]; // mov rax, [rbx+rcx*8]
        assert_eq!(step_with_memory(&mut cpu, &indexed, 0x7000, &mut memory), Ok(StepOutcome::CodeRangeEnd));
        assert_eq!(cpu.gpr[0], 0x1234_5678_9ABC_DEF0);

        let mut rip_cpu = thread(0x8000);
        let rip_load = [0x48, 0x8B, 0x05, 0x09, 0, 0, 0]; // target = 0x8010
        memory.map(0x8010, 8, crate::guest_memory::GuestMemoryAccess::READ_ONLY,
            &0x0FED_CBA9_8765_4321u64.to_le_bytes()).unwrap();
        assert_eq!(step_with_memory(&mut rip_cpu, &rip_load, 0x8000, &mut memory), Ok(StepOutcome::CodeRangeEnd));
        assert_eq!(rip_cpu.gpr[0], 0x0FED_CBA9_8765_4321);
    }

    #[test]
    fn read_only_memory_loads_succeed_and_store_faults_do_not_mutate_state() {
        let mut memory = GuestMemory::new();
        memory.map(0x9000, 8, crate::guest_memory::GuestMemoryAccess::READ_ONLY, &[0; 8]).unwrap();
        let mut cpu = thread(0x9000);
        cpu.gpr[3] = 0x9000;
        let before = cpu.clone();
        let load = [0x48, 0x8B, 0x03];
        assert_eq!(step_with_memory(&mut cpu, &load, 0x9000, &mut memory), Ok(StepOutcome::CodeRangeEnd));
        assert_eq!(cpu.gpr[0], 0);
        assert_eq!(cpu.rip, before.rip + 3);

        cpu.rip = 0x9100;
        let before_store = cpu.clone();
        let store = [0x48, 0x89, 0x03];
        assert!(matches!(
            step_with_memory(&mut cpu, &store, 0x9100, &mut memory),
            Err(InterpreterError::GuestMemory(GuestMemoryError::AccessDenied))
        ));
        assert_eq!(cpu, before_store);
    }

    #[test]
    fn unmapped_guest_load_fails_without_mutating_thread_context() {
        let mut memory = GuestMemory::new();
        let mut cpu = thread(0x9200);
        cpu.gpr[3] = 0xDEAD_0000;
        let before = cpu.clone();
        let load = [0x48, 0x8B, 0x03];
        assert_eq!(
            step_with_memory(&mut cpu, &load, 0x9200, &mut memory),
            Err(InterpreterError::GuestMemory(GuestMemoryError::UnmappedAddress))
        );
        assert_eq!(cpu, before);
    }
    #[test]
    fn executes_lea_base_index_displacement_and_zero_extends_32_bit_destination() {
        let mut cpu = thread(0x4A00);
        cpu.gpr[3] = 0x1000; // RBX
        cpu.gpr[1] = 5; // RCX
        cpu.rflags = 0x8D7;
        // lea rax, [rbx + rcx*4 + 0x20]
        let lea64 = [0x48, 0x8D, 0x44, 0x8B, 0x20];
        assert_eq!(step(&mut cpu, &lea64, 0x4A00), Ok(StepOutcome::CodeRangeEnd));
        assert_eq!(cpu.gpr[0], 0x1034);
        assert_eq!(cpu.rflags, 0x8D7);

        cpu.rip = 0x4B00;
        cpu.gpr[0] = u64::MAX;
        // lea eax, [rbx + 0x30] — 32-bit destination zero-extends.
        let lea32 = [0x8D, 0x43, 0x30];
        assert_eq!(step(&mut cpu, &lea32, 0x4B00), Ok(StepOutcome::CodeRangeEnd));
        assert_eq!(cpu.gpr[0], 0x1030);
        assert_eq!(cpu.rflags, 0x8D7);
    }

    #[test]
    fn executes_rip_relative_lea_without_reading_guest_memory() {
        let mut cpu = thread(0x5000);
        // lea rdx, [rip + 0x1234]; next RIP is 0x5007.
        let code = [0x48, 0x8D, 0x15, 0x34, 0x12, 0, 0];
        assert_eq!(step(&mut cpu, &code, 0x5000), Ok(StepOutcome::CodeRangeEnd));
        assert_eq!(cpu.gpr[2], 0x623B);
    }

    #[test]
    fn rejects_segment_overridden_lea_without_mutating_context() {
        let mut cpu = thread(0x5100);
        cpu.gpr[3] = 0x1000;
        let before = cpu.clone();
        // lea rax, gs:[rbx+0x10]
        let code = [0x65, 0x48, 0x8D, 0x43, 0x10];
        assert_eq!(step(&mut cpu, &code, 0x5100), Err(InterpreterError::UnsupportedInstruction));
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
    #[test]
    fn resolves_gs_relative_absolute_memory_operand_from_explicit_guest_base() {
        let mut memory = GuestMemory::new();
        memory.map(0x9068, 8, crate::guest_memory::GuestMemoryAccess::READ_WRITE,
            &0x1122_3344_5566_7788u64.to_le_bytes()).unwrap();
        let mut cpu = thread(0xA500);
        let code = [0x65, 0x48, 0x8B, 0x04, 0x25, 0x68, 0x00, 0x00, 0x00]; // mov rax, gs:[0x68]
        assert_eq!(
            step_with_memory_and_gs_base(&mut cpu, &code, 0xA500, &mut memory, 0x9000),
            Ok(StepOutcome::CodeRangeEnd)
        );
        assert_eq!(cpu.gpr[0], 0x1122_3344_5566_7788);
    }

    #[test]
    fn rejects_gs_relative_operand_without_guest_gs_base() {
        let mut memory = GuestMemory::new();
        memory.map(0x9068, 8, crate::guest_memory::GuestMemoryAccess::READ_WRITE, &[0; 8]).unwrap();
        let mut cpu = thread(0xA600);
        let code = [0x65, 0x48, 0x8B, 0x04, 0x25, 0x68, 0x00, 0x00, 0x00];
        assert_eq!(
            step_with_memory(&mut cpu, &code, 0xA600, &mut memory),
            Err(InterpreterError::UnsupportedInstruction)
        );
    }

}
