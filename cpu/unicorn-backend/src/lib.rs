//! Isolated Unicorn x86-64 backend experiment.
//!
//! This crate is deliberately separate from the MIT-licensed translator/runtime.
//! It owns the GPL-2.0 Unicorn dependency and exposes a narrow CPU-only API.
//! It does not implement Windows syscalls, PE loading, DLL lifecycle, or Unreal services.

use unicorn_engine::{Arch, Mode, Prot, RegisterX86, Unicorn};

const PAGE_SIZE: u64 = 0x1000;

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
