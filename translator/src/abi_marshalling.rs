//! Windows x64 integer/pointer argument marshalling into an AAPCS64 call packet.
//!
//! This copies scalar values only. It is not a callable ABI trampoline: floating
//! point/vector arguments, aggregate classification, variadic calls, return
//! values, register preservation and the actual native call remain unimplemented.
use crate::guest_memory::{GuestMemory, GuestMemoryError};
use crate::guest_thread::GuestThreadContext;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AbiMarshalError {
    GuestMemory(GuestMemoryError),
    StackPointerMismatch,
    ArgumentCountTooLarge,
}

impl From<GuestMemoryError> for AbiMarshalError {
    fn from(value: GuestMemoryError) -> Self { Self::GuestMemory(value) }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aapcs64CallPacket {
    /// X0-X7 values. Unused trailing slots are zero.
    pub integer_registers: [u64; 8],
    /// Arguments that must be placed in the host stack argument area, in order.
    pub stack_arguments: Vec<u64>,
    pub argument_count: u8,
}

/// Marshal the integer/pointer subset of a Windows x64 call.
/// At callee entry, arguments 1-4 are in RCX/RDX/R8/R9; argument 5 begins at
/// RSP+0x28 after the return address and 32-byte home area.
pub fn marshal_win64_integer_arguments(
    thread: &GuestThreadContext,
    memory: &GuestMemory,
    argument_count: u8,
) -> Result<Aapcs64CallPacket, AbiMarshalError> {
    if thread.gpr[4] != thread.stack.rsp {
        return Err(AbiMarshalError::StackPointerMismatch);
    }
    let mut packet = Aapcs64CallPacket {
        integer_registers: [0; 8],
        stack_arguments: Vec::new(),
        argument_count,
    };
    let register_sources = [1usize, 2, 8, 9];
    for index in 0..usize::from(argument_count) {
        let value = match index {
            0..=3 => thread.gpr[register_sources[index]],
            n => {
                let offset = 0x28u64
                    .checked_add(u64::try_from(n - 4).map_err(|_| AbiMarshalError::ArgumentCountTooLarge)?
                        .checked_mul(8).ok_or(AbiMarshalError::ArgumentCountTooLarge)?)
                    .ok_or(AbiMarshalError::ArgumentCountTooLarge)?;
                let address = thread.stack.rsp.checked_add(offset)
                    .ok_or(AbiMarshalError::ArgumentCountTooLarge)?;
                memory.read_u64(address)?
            }
        };
        if index < 8 {
            packet.integer_registers[index] = value;
        } else {
            packet.stack_arguments.push(value);
        }
    }
    Ok(packet)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guest_memory::GuestMemoryAccess;
    use crate::guest_stack::GuestStack;
    use crate::guest_thread::ThreadState;

    fn thread() -> GuestThreadContext {
        let rsp = 0x8000;
        let mut gpr = [0u64; 16];
        gpr[1] = 0x11; // RCX
        gpr[2] = 0x22; // RDX
        gpr[8] = 0x88; // R8
        gpr[9] = 0x99; // R9
        gpr[4] = rsp;  // RSP
        GuestThreadContext {
            gpr, rip: 0x1234, rflags: 2, ymm: [[0; 32]; 16], mxcsr: 0x1F80, fs_base: 0, gs_base: 0, last_error: 0, process_id: 1, thread_id: 1,
            stack: GuestStack::new(0x7000, 0x2000, rsp).unwrap(),
            state: ThreadState::Running, exit_code: None,
        }
    }

    #[test]
    fn marshals_first_four_register_arguments() {
        let memory = GuestMemory::new();
        let packet = marshal_win64_integer_arguments(&thread(), &memory, 4).unwrap();
        assert_eq!(&packet.integer_registers[..4], &[0x11, 0x22, 0x88, 0x99]);
        assert!(packet.stack_arguments.is_empty());
    }

    #[test]
    fn marshals_home_area_following_stack_arguments_and_spills() {
        let mut memory = GuestMemory::new();
        let mut stack = vec![0u8; 0x80];
        for (i, value) in [0x55u64, 0x66, 0x77, 0x88, 0x99].iter().enumerate() {
            let offset = 0x28 + i * 8;
            stack[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
        }
        memory.map(0x8000, stack.len(), GuestMemoryAccess::READ_WRITE, &stack).unwrap();
        let packet = marshal_win64_integer_arguments(&thread(), &memory, 9).unwrap();
        assert_eq!(&packet.integer_registers, &[0x11,0x22,0x88,0x99,0x55,0x66,0x77,0x88]);
        assert_eq!(packet.stack_arguments, vec![0x99]);
    }

    #[test]
    fn rejects_unmapped_stack_arguments_and_mismatched_rsp() {
        let memory = GuestMemory::new();
        assert!(matches!(marshal_win64_integer_arguments(&thread(), &memory, 5), Err(AbiMarshalError::GuestMemory(_))));
        let mut bad = thread();
        bad.gpr[4] += 8;
        assert_eq!(marshal_win64_integer_arguments(&bad, &memory, 4), Err(AbiMarshalError::StackPointerMismatch));
    }
}
