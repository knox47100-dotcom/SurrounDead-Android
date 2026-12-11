//! Isolated Unicorn x86-64 and AArch64 CPU execution backends.
//!
//! This crate is deliberately separate from the MIT-licensed translator/runtime.
//! It owns the GPL-2.0 Unicorn dependency and exposes a narrow CPU-only API.
//! It does not implement Windows syscalls, PE loading, DLL lifecycle, or Unreal services.

use std::cell::RefCell;
use std::rc::Rc;
use unicorn_engine::unicorn_const::{HookType, MemType};
use unicorn_engine::{Arch, Mode, Prot, RegisterARM64, RegisterX86, Unicorn};

const PAGE_SIZE: u64 = 0x1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuestAccessKind { Read, Write, Execute }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuestPage {
    pub bytes: [u8; PAGE_SIZE as usize],
    pub readable: bool,
    pub writable: bool,
    pub executable: bool,
}

/// Adapter contract for lazy, permission-checked access to the runtime's
/// authoritative guest address space. Pages are transferred only on demand.
pub trait GuestMemoryProvider {
    fn map_page(&mut self, page_base: u64, access: GuestAccessKind)
        -> Result<Option<GuestPage>, ()>;
    fn write_page(&mut self, page_base: u64, bytes: &[u8; PAGE_SIZE as usize])
        -> Result<(), ()>;
}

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
    MemoryProvider,
    Unicorn(unicorn_engine::unicorn_const::uc_error),
}

impl From<unicorn_engine::unicorn_const::uc_error> for BackendError {
    fn from(value: unicorn_engine::unicorn_const::uc_error) -> Self {
        Self::Unicorn(value)
    }
}

/// One isolated x86-64 CPU instance. Guest addresses remain guest virtual addresses.
pub struct X64Cpu<'a> {
    engine: Unicorn<'a, ()>,
    memory_provider: Option<Rc<RefCell<&'a mut dyn GuestMemoryProvider>>>,
    mapped_pages: Rc<RefCell<Vec<(u64, bool)>>>,
}

impl X64Cpu<'static> {
    pub fn new() -> Result<Self, BackendError> {
        Ok(Self {
            engine: Unicorn::new(Arch::X86, Mode::MODE_64)?,
            memory_provider: None,
            mapped_pages: Rc::new(RefCell::new(Vec::new())),
        })
    }
}

impl<'a> X64Cpu<'a> {
    /// Create a CPU whose unmapped guest pages are supplied lazily by the
    /// runtime. The provider remains borrowed for the lifetime of this CPU.
    pub fn with_memory_provider(
        provider: &'a mut dyn GuestMemoryProvider,
    ) -> Result<Self, BackendError> {
        let mut engine = Unicorn::new(Arch::X86, Mode::MODE_64)?;
        let provider = Rc::new(RefCell::new(provider));
        let mapped_pages = Rc::new(RefCell::new(Vec::new()));
        let provider_hook = Rc::clone(&provider);
        let pages_hook = Rc::clone(&mapped_pages);
        engine.add_mem_hook(HookType::MEM_INVALID, 1, 0,
            move |uc, mem_type, address, _size, _value| {
                let access = match mem_type {
                    MemType::READ_UNMAPPED => GuestAccessKind::Read,
                    MemType::WRITE_UNMAPPED => GuestAccessKind::Write,
                    MemType::FETCH_UNMAPPED => GuestAccessKind::Execute,
                    _ => return false,
                };
                let page_base = address & !(PAGE_SIZE - 1);
                let page = match provider_hook.borrow_mut().map_page(page_base, access) {
                    Ok(Some(page)) => page,
                    _ => return false,
                };
                if (page.writable && page.executable)
                    || (access == GuestAccessKind::Read && !page.readable)
                    || (access == GuestAccessKind::Write && !page.writable)
                    || (access == GuestAccessKind::Execute && !page.executable)
                {
                    return false;
                }
                let mut permissions = 0;
                if page.readable { permissions |= Prot::READ.0; }
                if page.writable { permissions |= Prot::WRITE.0; }
                if page.executable { permissions |= Prot::EXEC.0; }
                if uc.mem_map(page_base, PAGE_SIZE, Prot(permissions)).is_err()
                    || uc.mem_write(page_base, &page.bytes).is_err()
                {
                    return false;
                }
                pages_hook.borrow_mut().push((page_base, page.writable));
                true
            })?;
        Ok(Self {
            engine,
            memory_provider: Some(provider),
            mapped_pages,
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
    fn sync_writable_pages(&mut self) -> Result<(), BackendError> {
        let Some(provider) = self.memory_provider.as_ref().cloned() else {
            return Ok(());
        };
        let pages = self.mapped_pages.borrow().clone();
        for (page_base, writable) in pages {
            if !writable { continue; }
            let mut bytes = [0u8; PAGE_SIZE as usize];
            self.engine.mem_read(page_base, &mut bytes)?;
            provider.borrow_mut().write_page(page_base, &bytes)
                .map_err(|_| BackendError::MemoryProvider)?;
        }
        Ok(())
    }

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
        let execution = self.engine.emu_start(begin, until_address, timeout_micros, max_instructions);
        let sync = self.sync_writable_pages();
        execution?;
        sync?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODE: u64 = 0x1000;

    struct FixtureMemory {
        pages: std::collections::BTreeMap<u64, GuestPage>,
    }

    impl GuestMemoryProvider for FixtureMemory {
        fn map_page(&mut self, page_base: u64, _access: GuestAccessKind)
            -> Result<Option<GuestPage>, ()>
        {
            Ok(self.pages.get(&page_base).copied())
        }

        fn write_page(&mut self, page_base: u64, bytes: &[u8; PAGE_SIZE as usize])
            -> Result<(), ()>
        {
            let page = self.pages.get_mut(&page_base).ok_or(())?;
            if !page.writable { return Err(()); }
            page.bytes = *bytes;
            Ok(())
        }
    }

    #[test]
    fn lazily_maps_guest_pages_and_syncs_cpu_writes_back_to_runtime_memory() {
        let mut code = [0u8; PAGE_SIZE as usize];
        // mov dword ptr [0x2000], 0x12345678
        code[..11].copy_from_slice(&[
            0xC7, 0x04, 0x25, 0x00, 0x20, 0x00, 0x00,
            0x78, 0x56, 0x34, 0x12,
        ]);
        let data = [0u8; PAGE_SIZE as usize];
        let mut memory = FixtureMemory {
            pages: std::collections::BTreeMap::from([
                (CODE, GuestPage {
                    bytes: code, readable: true, writable: false, executable: true,
                }),
                (0x2000, GuestPage {
                    bytes: data, readable: true, writable: true, executable: false,
                }),
            ]),
        };
        let mut cpu = X64Cpu::with_memory_provider(&mut memory).unwrap();
        cpu.run(CODE, CODE + 11, 0, 1).unwrap();
        drop(cpu);
        assert_eq!(
            u32::from_le_bytes(memory.pages.get(&0x2000).unwrap().bytes[..4].try_into().unwrap()),
            0x1234_5678
        );
    }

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


/// Architectural register snapshot for the translated AArch64 instruction stream.
/// Guest x64 GPRs RAX..R15 are carried in AArch64 X0..X15; X16 is reserved
/// as translator scratch and X30 is the bounded block-return link register.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AArch64Context {
    pub gpr: [u64; 16],
    pub pc: u64,
    pub lr: u64,
    pub nzcv: u64,
}

impl Default for AArch64Context {
    fn default() -> Self {
        Self { gpr: [0; 16], pc: 0, lr: 0, nzcv: 0 }
    }
}

const AARCH64_GPRS: [RegisterARM64; 16] = [
    RegisterARM64::X0, RegisterARM64::X1, RegisterARM64::X2, RegisterARM64::X3,
    RegisterARM64::X4, RegisterARM64::X5, RegisterARM64::X6, RegisterARM64::X7,
    RegisterARM64::X8, RegisterARM64::X9, RegisterARM64::X10, RegisterARM64::X11,
    RegisterARM64::X12, RegisterARM64::X13, RegisterARM64::X14, RegisterARM64::X15,
];

/// Isolated AArch64 execution engine for validated translator output.
/// Guest data addresses remain guest VAs and are resolved through the same
/// permission-checked provider used by the x64 CPU backend.
pub struct AArch64Cpu<'a> {
    engine: Unicorn<'a, ()>,
    memory_provider: Option<Rc<RefCell<&'a mut dyn GuestMemoryProvider>>>,
    mapped_pages: Rc<RefCell<Vec<(u64, bool)>>>,
}

impl AArch64Cpu<'static> {
    pub fn new() -> Result<Self, BackendError> {
        Ok(Self {
            engine: Unicorn::new(Arch::ARM64, Mode::LITTLE_ENDIAN)?,
            memory_provider: None,
            mapped_pages: Rc::new(RefCell::new(Vec::new())),
        })
    }
}

impl<'a> AArch64Cpu<'a> {
    /// Construct an AArch64 CPU with lazy, permission-checked guest memory.
    pub fn with_memory_provider(
        provider: &'a mut dyn GuestMemoryProvider,
    ) -> Result<Self, BackendError> {
        let mut engine = Unicorn::new(Arch::ARM64, Mode::LITTLE_ENDIAN)?;
        let provider = Rc::new(RefCell::new(provider));
        let mapped_pages = Rc::new(RefCell::new(Vec::new()));
        let provider_hook = Rc::clone(&provider);
        let pages_hook = Rc::clone(&mapped_pages);
        engine.add_mem_hook(HookType::MEM_INVALID, 1, 0,
            move |uc, mem_type, address, _size, _value| {
                let access = match mem_type {
                    MemType::READ_UNMAPPED => GuestAccessKind::Read,
                    MemType::WRITE_UNMAPPED => GuestAccessKind::Write,
                    MemType::FETCH_UNMAPPED => GuestAccessKind::Execute,
                    _ => return false,
                };
                let page_base = address & !(PAGE_SIZE - 1);
                let page = match provider_hook.borrow_mut().map_page(page_base, access) {
                    Ok(Some(page)) => page,
                    _ => return false,
                };
                if (page.writable && page.executable)
                    || (access == GuestAccessKind::Read && !page.readable)
                    || (access == GuestAccessKind::Write && !page.writable)
                    || (access == GuestAccessKind::Execute && !page.executable)
                {
                    return false;
                }
                let mut permissions = 0;
                if page.readable { permissions |= Prot::READ.0; }
                if page.writable { permissions |= Prot::WRITE.0; }
                if page.executable { permissions |= Prot::EXEC.0; }
                if uc.mem_map(page_base, PAGE_SIZE, Prot(permissions)).is_err()
                    || uc.mem_write(page_base, &page.bytes).is_err()
                {
                    return false;
                }
                pages_hook.borrow_mut().push((page_base, page.writable));
                true
            })?;
        Ok(Self {
            engine,
            memory_provider: Some(provider),
            mapped_pages,
        })
    }

    /// Map a page-aligned AArch64 code/data range with W^X enforcement.
    pub fn map_memory(
        &mut self,
        address: u64,
        size: u64,
        readable: bool,
        writable: bool,
        executable: bool,
    ) -> Result<(), BackendError> {
        if address == 0 || size == 0 || address % PAGE_SIZE != 0
            || size % PAGE_SIZE != 0 || address.checked_add(size).is_none()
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

    pub fn write_context(&mut self, context: &AArch64Context) -> Result<(), BackendError> {
        for (register, value) in AARCH64_GPRS.iter().zip(context.gpr.iter()) {
            self.engine.reg_write(*register, *value)?;
        }
        self.engine.reg_write(RegisterARM64::X30, context.lr)?;
        self.engine.reg_write(RegisterARM64::NZCV, context.nzcv)?;
        self.engine.reg_write(RegisterARM64::PC, context.pc)?;
        Ok(())
    }

    pub fn read_context(&self) -> Result<AArch64Context, BackendError> {
        let mut context = AArch64Context::default();
        for (index, register) in AARCH64_GPRS.iter().enumerate() {
            context.gpr[index] = self.engine.reg_read(*register)?;
        }
        context.lr = self.engine.reg_read(RegisterARM64::X30)?;
        context.nzcv = self.engine.reg_read(RegisterARM64::NZCV)?;
        context.pc = self.engine.reg_read(RegisterARM64::PC)?;
        Ok(context)
    }

    fn sync_writable_pages(&mut self) -> Result<(), BackendError> {
        let Some(provider) = self.memory_provider.as_ref().cloned() else {
            return Ok(());
        };
        let pages = self.mapped_pages.borrow().clone();
        for (page_base, writable) in pages {
            if !writable { continue; }
            let mut bytes = [0u8; PAGE_SIZE as usize];
            self.engine.mem_read(page_base, &mut bytes)?;
            provider.borrow_mut().write_page(page_base, &bytes)
                .map_err(|_| BackendError::MemoryProvider)?;
        }
        Ok(())
    }

    /// Execute a bounded AArch64 instruction range. The caller supplies an
    /// exclusive stop PC (normally the block's return sentinel).
    pub fn run(
        &mut self,
        begin: u64,
        until_address: u64,
        timeout_micros: u64,
        max_instructions: usize,
    ) -> Result<(), BackendError> {
        if begin == 0 || until_address <= begin || max_instructions == 0
            || begin % 4 != 0 || until_address % 4 != 0
        {
            return Err(BackendError::InvalidMemoryRange);
        }
        let execution = self.engine.emu_start(
            begin, until_address, timeout_micros, max_instructions,
        );
        let sync = self.sync_writable_pages();
        execution?;
        sync?;
        Ok(())
    }
}

#[cfg(test)]
mod aarch64_tests {
    use super::*;

    #[test]
    fn executes_aarch64_instructions_and_returns_translated_register_state() {
        let mut cpu = AArch64Cpu::new().unwrap();
        let code_base = 0x10_000;
        let stop_pc = code_base + 12;
        cpu.map_memory(code_base, PAGE_SIZE, true, false, true).unwrap();
        // mov x0, #40; add x0, x0, #2; ret
        let words = [0xD2800500u32, 0x91000800u32, 0xD65F03C0u32];
        let code: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
        cpu.write_memory(code_base, &code).unwrap();
        let mut context = AArch64Context::default();
        context.pc = code_base;
        context.lr = stop_pc;
        cpu.write_context(&context).unwrap();
        cpu.run(code_base, stop_pc, 0, 8).unwrap();
        let output = cpu.read_context().unwrap();
        assert_eq!(output.gpr[0], 42);
        assert_eq!(output.pc, stop_pc);
    }

    #[test]
    fn rejects_unaligned_or_unbounded_aarch64_execution_ranges() {
        let mut cpu = AArch64Cpu::new().unwrap();
        assert!(matches!(
            cpu.run(0x1001, 0x1008, 0, 4),
            Err(BackendError::InvalidMemoryRange)
        ));
        assert!(matches!(
            cpu.run(0x1000, 0x1008, 0, 0),
            Err(BackendError::InvalidMemoryRange)
        ));
    }
}
