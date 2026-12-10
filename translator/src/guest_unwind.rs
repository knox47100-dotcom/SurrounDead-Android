//! Guest-side registration and lookup of Windows x64 .pdata / UNWIND_INFO.
//!
//! This stores validated unwind metadata for a loaded guest image. It does not
//! execute prolog unwind operations, restore registers, dispatch SEH handlers,
//! or implement language-specific exception personalities.
use std::collections::BTreeMap;

use crate::{parse_runtime_function_table_report, RuntimeFunction};
use crate::unwind_info::{parse_unwind_info, UnwindError, UnwindInfo};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuestUnwindError {
    EmptyModule,
    DuplicateModule(u64),
    UnknownModule(u64),
    TruncatedTable,
    InvalidTable,
    OverlappingFunctions,
    FunctionOutsideImage,
    InvalidUnwindInfo { rva: u32, error: UnwindError },
    InvalidChainTarget { rva: u32 },
    AddressOverflow,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestUnwindFunction {
    pub function: RuntimeFunction,
    pub info: UnwindInfo,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestUnwindModule {
    pub module_id: u64,
    pub image_base: u64,
    pub image_size: usize,
    pub functions: Vec<GuestUnwindFunction>,
}

#[derive(Debug, Default)]
pub struct GuestUnwindRegistry {
    modules: BTreeMap<u64, GuestUnwindModule>,
}

impl GuestUnwindRegistry {
    pub fn new() -> Self { Self::default() }
    pub fn module_count(&self) -> usize { self.modules.len() }
    pub fn module(&self, module_id: u64) -> Option<&GuestUnwindModule> { self.modules.get(&module_id) }

    pub fn register_module(
        &mut self,
        module_id: u64,
        image_base: u64,
        image: &[u8],
        pdata: &[u8],
        max_functions: usize,
        max_unwind_codes: usize,
    ) -> Result<&GuestUnwindModule, GuestUnwindError> {
        if image.is_empty() || pdata.is_empty() { return Err(GuestUnwindError::EmptyModule); }
        if self.modules.contains_key(&module_id) { return Err(GuestUnwindError::DuplicateModule(module_id)); }
        image_base.checked_add(image.len() as u64).ok_or(GuestUnwindError::AddressOverflow)?;

        let report = parse_runtime_function_table_report(pdata, max_functions);
        if report.truncated || report.trailing_bytes != 0 { return Err(GuestUnwindError::TruncatedTable); }
        if report.invalid_records != 0 || report.records_examined != report.entries.len() {
            return Err(GuestUnwindError::InvalidTable);
        }
        if report.overlapping_records != 0 { return Err(GuestUnwindError::OverlappingFunctions); }

        let mut functions = Vec::with_capacity(report.entries.len());
        let mut previous_end = 0u32;
        for function in report.entries {
            if function.begin_rva < previous_end { return Err(GuestUnwindError::OverlappingFunctions); }
            if function.end_rva as u64 > image.len() as u64
                || function.unwind_info_rva as u64 >= image.len() as u64 {
                return Err(GuestUnwindError::FunctionOutsideImage);
            }
            let info = parse_unwind_info(image, function.unwind_info_rva as usize, max_unwind_codes)
                .map_err(|error| GuestUnwindError::InvalidUnwindInfo { rva: function.unwind_info_rva, error })?;
            previous_end = function.end_rva;
            functions.push(GuestUnwindFunction { function, info });
        }

        // Chained UNWIND_INFO must reference an exact registered runtime-function
        // record in this image; do not follow unchecked RVAs at exception time.
        for entry in &functions {
            if let Some(chain) = entry.info.chained_function {
                let found = functions.iter().any(|candidate| {
                    candidate.function.begin_rva == chain.begin_rva
                        && candidate.function.end_rva == chain.end_rva
                        && candidate.function.unwind_info_rva == chain.unwind_info_rva
                });
                if !found { return Err(GuestUnwindError::InvalidChainTarget { rva: chain.unwind_info_rva }); }
            }
        }

        let module = GuestUnwindModule { module_id, image_base, image_size: image.len(), functions };
        self.modules.insert(module_id, module);
        Ok(self.modules.get(&module_id).expect("module inserted"))
    }

    pub fn lookup(&self, instruction_pointer: u64) -> Option<(&GuestUnwindModule, &GuestUnwindFunction)> {
        for module in self.modules.values() {
            let Some(offset) = instruction_pointer.checked_sub(module.image_base) else { continue; };
            if offset >= module.image_size as u64 { continue; }
            let rva = u32::try_from(offset).ok()?;
            let index = module.functions.partition_point(|entry| entry.function.begin_rva <= rva);
            if index == 0 { continue; }
            let function = &module.functions[index - 1];
            if rva < function.function.end_rva { return Some((module, function)); }
        }
        None
    }

    pub fn unregister_module(&mut self, module_id: u64) -> Result<GuestUnwindModule, GuestUnwindError> {
        self.modules.remove(&module_id).ok_or(GuestUnwindError::UnknownModule(module_id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put_u32(bytes: &mut [u8], at: usize, value: u32) {
        bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }

    #[test]
    fn registers_validated_runtime_functions_and_looks_up_guest_ip() {
        let mut image = vec![0u8; 0x200];
        image[0x80..0x88].copy_from_slice(&[1, 1, 1, 0, 1, 0x30, 0, 0]);
        let mut pdata = vec![0u8; 12];
        put_u32(&mut pdata, 0, 0x20);
        put_u32(&mut pdata, 4, 0x60);
        put_u32(&mut pdata, 8, 0x80);
        let mut registry = GuestUnwindRegistry::new();
        let module = registry.register_module(4, 0x1400_0000, &image, &pdata, 16, 32).unwrap();
        assert_eq!(module.functions.len(), 1);
        let (found, function) = registry.lookup(0x1400_0030).unwrap();
        assert_eq!(found.module_id, 4);
        assert_eq!(function.function.begin_rva, 0x20);
        assert_eq!(registry.lookup(0x1400_0060), None);
    }

    #[test]
    fn rejects_overlapping_or_truncated_runtime_function_tables() {
        let image = vec![0u8; 0x200];
        let mut overlapping = vec![0u8; 24];
        put_u32(&mut overlapping, 0, 0x20);
        put_u32(&mut overlapping, 4, 0x60);
        put_u32(&mut overlapping, 8, 0x80);
        put_u32(&mut overlapping, 12, 0x40);
        put_u32(&mut overlapping, 16, 0x70);
        put_u32(&mut overlapping, 20, 0x90);
        let mut registry = GuestUnwindRegistry::new();
        assert_eq!(registry.register_module(1, 0x1000, &image, &overlapping, 8, 8), Err(GuestUnwindError::OverlappingFunctions));
        assert_eq!(registry.module_count(), 0);
        assert_eq!(registry.register_module(2, 0x1000, &image, &[1, 2, 3], 8, 8), Err(GuestUnwindError::TruncatedTable));
    }

    #[test]
    fn rejects_chained_unwind_records_that_do_not_resolve_inside_module() {
        let mut image = vec![0u8; 0x200];
        image[0x80..0x90].copy_from_slice(&[0x21, 1, 0, 0, 0x20, 0, 0, 0, 0x60, 0, 0, 0, 0x90, 0, 0, 0]);
        let mut pdata = vec![0u8; 12];
        put_u32(&mut pdata, 0, 0x20);
        put_u32(&mut pdata, 4, 0x60);
        put_u32(&mut pdata, 8, 0x80);
        let mut registry = GuestUnwindRegistry::new();
        assert!(matches!(registry.register_module(1, 0x1000, &image, &pdata, 8, 8), Err(GuestUnwindError::InvalidChainTarget { .. })));
    }
}
