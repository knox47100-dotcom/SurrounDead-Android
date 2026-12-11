//! Isolated Unicorn x86-64 backend experiment.
//!
//! This crate is deliberately separate from the MIT-licensed translator/runtime.
//! It owns the GPL-2.0 Unicorn dependency and exposes a narrow CPU-only API.
//! It does not implement Windows syscalls, PE loading, DLL lifecycle, or Unreal services.

use unicorn_engine::{Arch, Mode, Prot, RegisterX86, Unicorn};

const PAGE_SIZE: u64 = 0x1000;

const GPR_REGISTERS: [RegisterX86; 16] = [
    RegisterX86::RAX, RegisterX86::RCX, RegisterX86::RDX, RegisterX86::RBX,
    RegisterX86::RSP, RegisterX86::RBP, RegisterX86::RSI, RegisterX86::RDI,
    RegisterX86::R8, RegisterX86::R9, RegisterX86::R10, RegisterX86::R11,
    RegisterX86::R12, RegisterX86::R13, RegisterX86::R14, RegisterX86::R15,
];

const YMM_REGISTERS: [RegisterX86; 16] = [
    RegisterX86::YMM0, RegisterX86::YMM1, RegisterX86::YMM2, RegisterX86::YMM3,
    RegisterX86::YMM4, RegisterX86::YMM5, RegisterX86::YMM6, RegisterX86::YMM7,
    RegisterX86::YMM8, RegisterX86::YMM9, RegisterX86::YMM10, RegisterX86::YMM11,
    RegisterX86::YMM12, RegisterX86::YMM13, RegisterX86::YMM14, RegisterX86::YMM15,
];

/// Architectural state needed to resume a Windows x64 thread in Unicorn.
/// YMM storage preserves both the XMM low halves and AVX upper halves.
#[repr(C)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CpuContext {
    pub gpr: [u64; 16],
    pub rip: u64,
    pub rflags: u64,
    pub ymm: [[u8; 32]; 16],
    pub mxcsr: u32,
    pub fs_base: u64,
    pub gs_base: u64,
}

impl Default for CpuContext {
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

#[derive(Debug)]
pub enum BackendError {
    InvalidMemoryRange,
    Unicorn(unicorn_engine::unicorn_const::uc_error),
}

impl From<unicorn_engine::unicorn_const::uc_error> for BackendError {
    fn from(value: unicorn_engine::unicorn_const::uc_error) -> Self {
        Self::Unicorn(value)
    }
}

/// One isolated x86-64 CPU instance. Guest addresses remain guest virtual addresses.
pub struct X64Cpu {
    engine: Unicorn<'static, ()>,
}

impl X64Cpu {
    pub fn new() -> Result<Self, BackendError> {
        Ok(Self {
            engine: Unicorn::new(Arch::X86, Mode::MODE_64)?,
        })
    }

    /// Map a page-aligned guest range. Permissions are explicit and W^X is enforced.
    pub fn map_memory(
        &mut self,
        address: u64,
        size: u64,
        readable: bool,
        writable: bool,
        executable: bool,
    ) -> Result<(), BackendError> {
        if address == 0
            || size == 0
            || address % PAGE_SIZE != 0
            || size % PAGE_SIZE != 0
            || address.checked_add(size).is_none()
            || (writable && executable)
        {
            return Err(BackendError::InvalidMemoryRange);
        }
        let mut permissions = 0;
        if readable { permissions |= Prot::READ.0; }
        if writable { permissions |= Prot::WRITE.0; }
        if executable { permissions |= Prot::EXEC.0; }
        self.engine.mem_map(address, size, Prot(permissions))?;
        Ok(())
    }

    pub fn write_memory(&mut self, address: u64, bytes: &[u8]) -> Result<(), BackendError> {
        self.engine.mem_write(address, bytes)?;
        Ok(())
    }

    pub fn read_memory(&self, address: u64, output: &mut [u8]) -> Result<(), BackendError> {
        self.engine.mem_read(address, output)?;
        Ok(())
    }

    /// Restore all modeled Windows x64 integer, flags, AVX, and segment-base state.
    pub fn write_context(&mut self, context: &CpuContext) -> Result<(), BackendError> {
        for (register, value) in GPR_REGISTERS.iter().zip(context.gpr.iter()) {
            self.engine.reg_write(*register, *value)?;
        }
        self.engine.reg_write(RegisterX86::RIP, context.rip)?;
        self.engine.reg_write(RegisterX86::RFLAGS, context.rflags)?;
        self.engine.reg_write(RegisterX86::MXCSR, u64::from(context.mxcsr))?;
        self.engine.reg_write(RegisterX86::FS_BASE, context.fs_base)?;
        self.engine.reg_write(RegisterX86::GS_BASE, context.gs_base)?;
        for (register, value) in YMM_REGISTERS.iter().zip(context.ymm.iter()) {
            self.engine.reg_write_long(*register, value)?;
        }
        Ok(())
    }

    /// Snapshot all modeled Windows x64 integer, flags, AVX, and segment-base state.
    pub fn read_context(&self) -> Result<CpuContext, BackendError> {
        let mut context = CpuContext::default();
        for (index, register) in GPR_REGISTERS.iter().enumerate() {
            context.gpr[index] = self.engine.reg_read(*register)?;
        }
        context.rip = self.engine.reg_read(RegisterX86::RIP)?;
        context.rflags = self.engine.reg_read(RegisterX86::RFLAGS)?;
        context.mxcsr = self.engine.reg_read(RegisterX86::MXCSR)? as u32;
        context.fs_base = self.engine.reg_read(RegisterX86::FS_BASE)?;
        context.gs_base = self.engine.reg_read(RegisterX86::GS_BASE)?;
        for (index, register) in YMM_REGISTERS.iter().enumerate() {
            let value = self.engine.reg_read_long(*register)?;
            if value.len() != 32 {
                return Err(BackendError::InvalidMemoryRange);
            }
            context.ymm[index].copy_from_slice(&value);
        }
        Ok(context)
    }

    pub fn set_rip(&mut self, value: u64) -> Result<(), BackendError> {
        self.engine.reg_write(RegisterX86::RIP, value)?;
        Ok(())
    }

    pub fn rip(&self) -> Result<u64, BackendError> {
        Ok(self.engine.reg_read(RegisterX86::RIP)?)
    }

    pub fn set_gpr(&mut self, register: RegisterX86, value: u64) -> Result<(), BackendError> {
        self.engine.reg_write(register, value)?;
        Ok(())
    }

    pub fn gpr(&self, register: RegisterX86) -> Result<u64, BackendError> {
        Ok(self.engine.reg_read(register)?)
    }

    /// Run at most max_instructions, stopping at until_address or timeout.
    /// A zero instruction limit is rejected to avoid unbounded guest execution.
    pub fn run(
        &mut self,
        begin: u64,
        until_address: u64,
        timeout_micros: u64,
        max_instructions: usize,
    ) -> Result<(), BackendError> {
        if begin == 0 || until_address <= begin || max_instructions == 0 {
            return Err(BackendError::InvalidMemoryRange);
        }
        self.engine.emu_start(begin, until_address, timeout_micros, max_instructions)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODE: u64 = 0x1000;

    #[test]
    fn executes_x64_integer_code_and_returns_architectural_registers() {
        let mut cpu = X64Cpu::new().unwrap();
        cpu.map_memory(CODE, PAGE_SIZE, true, false, true).unwrap();
        // mov eax, 40 ; add eax, 2
        let code = [0xB8, 40, 0, 0, 0, 0x83, 0xC0, 0x02];
        cpu.write_memory(CODE, &code).unwrap();
        cpu.run(CODE, CODE + code.len() as u64, 0, 2).unwrap();
        assert_eq!(cpu.gpr(RegisterX86::RAX).unwrap(), 42);
        assert_eq!(cpu.rip().unwrap(), CODE + code.len() as u64);
    }

    #[test]
    fn round_trips_windows_x64_integer_flags_avx_and_segment_state() {
        let mut cpu = X64Cpu::new().unwrap();
        let mut context = CpuContext::default();
        context.gpr[0] = 0x1122_3344_5566_7788;
        context.gpr[4] = 0x7000_1000;
        context.rip = 0x1400_1234;
        context.rflags = 0x246;
        context.ymm[0][..16].copy_from_slice(&[0xA5; 16]);
        context.ymm[0][16..].copy_from_slice(&[0x5A; 16]);
        context.ymm[15] = [0x3C; 32];
        context.mxcsr = 0x1F80;
        context.fs_base = 0x7000_0000;
        context.gs_base = 0x7100_0000;
        cpu.write_context(&context).unwrap();
        assert_eq!(cpu.read_context().unwrap(), context);
    }

    #[test]
    fn executes_sse2_and_preserves_vector_state() {
        let mut cpu = X64Cpu::new().unwrap();
        cpu.map_memory(CODE, PAGE_SIZE, true, false, true).unwrap();
        // pxor xmm0, xmm0
        let code = [0x66, 0x0F, 0xEF, 0xC0];
        cpu.write_memory(CODE, &code).unwrap();
        let mut context = CpuContext::default();
        context.ymm[0] = [0xFF; 32];
        cpu.write_context(&context).unwrap();
        cpu.run(CODE, CODE + code.len() as u64, 0, 1).unwrap();
        let after = cpu.read_context().unwrap();
        assert_eq!(&after.ymm[0][..16], &[0; 16]);
    }

    #[test]
    fn rejects_writable_executable_guest_mapping() {
        let mut cpu = X64Cpu::new().unwrap();
        assert!(matches!(
            cpu.map_memory(CODE, PAGE_SIZE, true, true, true),
            Err(BackendError::InvalidMemoryRange)
        ));
    }

    #[test]
    fn rejects_unbounded_execution_requests() {
        let mut cpu = X64Cpu::new().unwrap();
        assert!(matches!(
            cpu.run(CODE, CODE + 1, 0, 0),
            Err(BackendError::InvalidMemoryRange)
        ));
    }
}
