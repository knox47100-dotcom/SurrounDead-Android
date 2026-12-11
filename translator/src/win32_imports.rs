//! Explicit import allowlist for the Win32 bridge subset.
//!
//! Each supported import receives a guest-only thunk token. The dispatcher
//! intercepts that token and calls the corresponding checked Rust service;
//! these values are never cast to host function pointers. Unknown imports,
//! ordinals, API-set DLLs and forwarded exports fail closed.
use std::collections::{BTreeMap, BTreeSet};

use crate::import_plan::{import_key, ImportPlanError};
use crate::pe_image::{ImportedSymbol, PeImport};
use crate::win32_services::{ServiceError, Win32MemoryService, Win32MemoryServices};

pub const DEFAULT_GUEST_THUNK_BASE: u64 = 0xFFFF_0000_0000_1000;
pub const GUEST_THUNK_STRIDE: u64 = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Win32ImportError {
    Import(ImportPlanError),
    Service(ServiceError),
    InvalidThunkBase,
    AddressOverflow,
}

impl From<ImportPlanError> for Win32ImportError {
    fn from(value: ImportPlanError) -> Self { Self::Import(value) }
}
impl From<ServiceError> for Win32ImportError {
    fn from(value: ServiceError) -> Self { Self::Service(value) }
}

#[derive(Debug)]
pub struct Win32ImportRegistry {
    services: Win32MemoryServices,
    bindings: BTreeMap<String, u64>,
}

impl Win32ImportRegistry {
    pub fn build(imports: &[PeImport]) -> Result<Self, Win32ImportError> {
        Self::build_at(imports, DEFAULT_GUEST_THUNK_BASE)
    }

    pub fn build_at(imports: &[PeImport], thunk_base: u64) -> Result<Self, Win32ImportError> {
        if thunk_base == 0 || thunk_base % GUEST_THUNK_STRIDE != 0 {
            return Err(Win32ImportError::InvalidThunkBase);
        }
        let mut requested = BTreeMap::<String, Win32MemoryService>::new();
        for import in imports {
            let service = resolve_import(import).ok_or_else(|| {
                Win32ImportError::Import(ImportPlanError::Unresolved { key: import_key(import) })
            })?;
            requested.insert(import_key(import), service);
        }

        let mut services = Win32MemoryServices::new();
        let mut bindings = BTreeMap::new();
        for (index, (key, service)) in requested.into_iter().enumerate() {
            let offset = (index as u64).checked_mul(GUEST_THUNK_STRIDE)
                .ok_or(Win32ImportError::AddressOverflow)?;
            let address = thunk_base.checked_add(offset)
                .ok_or(Win32ImportError::AddressOverflow)?;
            services.register(address, service)?;
            bindings.insert(key, address);
        }
        Ok(Self { services, bindings })
    }

    /// Build only the imports covered by the checked Win32 service allowlist.
    /// Unrecognized imports are left for a guest DLL export registry to resolve.
    pub fn build_supported(imports: &[PeImport]) -> Result<Self, Win32ImportError> {
        Self::build_supported_at(imports, DEFAULT_GUEST_THUNK_BASE)
    }

    pub fn build_supported_at(imports: &[PeImport], thunk_base: u64) -> Result<Self, Win32ImportError> {
        if thunk_base == 0 || thunk_base % GUEST_THUNK_STRIDE != 0 {
            return Err(Win32ImportError::InvalidThunkBase);
        }
        let mut requested = BTreeMap::<String, Win32MemoryService>::new();
        for import in imports {
            if let Some(service) = resolve_import(import) {
                requested.insert(import_key(import), service);
            }
        }
        let mut services = Win32MemoryServices::new();
        let mut bindings = BTreeMap::new();
        for (index, (key, service)) in requested.into_iter().enumerate() {
            let offset = (index as u64).checked_mul(GUEST_THUNK_STRIDE)
                .ok_or(Win32ImportError::AddressOverflow)?;
            let address = thunk_base.checked_add(offset).ok_or(Win32ImportError::AddressOverflow)?;
            services.register(address, service)?;
            bindings.insert(key, address);
        }
        Ok(Self { services, bindings })
    }

    pub fn bindings(&self) -> &BTreeMap<String, u64> { &self.bindings }
    pub fn services(&self) -> &Win32MemoryServices { &self.services }
    pub fn contains(&self, thunk: u64) -> bool { self.services.contains(thunk) }
}

/// Deterministic, non-binding audit of the bridge allowlist. It deliberately
/// reports unsupported imports instead of manufacturing a thunk or silently
/// treating an absent API as implemented.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ImportSupportAudit {
    pub supported: Vec<String>,
    pub unsupported: Vec<String>,
}

impl ImportSupportAudit {
    pub fn is_complete(&self) -> bool {
        self.unsupported.is_empty()
    }

    pub fn total_unique(&self) -> usize {
        self.supported.len() + self.unsupported.len()
    }
}

pub fn audit_import_support(imports: &[PeImport]) -> ImportSupportAudit {
    let mut supported = BTreeSet::new();
    let mut unsupported = BTreeSet::new();
    for import in imports {
        let key = import_key(import);
        if resolve_import(import).is_some() {
            supported.insert(key);
        } else {
            unsupported.insert(key);
        }
    }
    ImportSupportAudit {
        supported: supported.into_iter().collect(),
        unsupported: unsupported.into_iter().collect(),
    }
}

/// Audit the complete static import surface of a PE image, including
/// delay-load imports. Delay-load symbols are not treated as optional: they
/// still require a real export/service before the corresponding call occurs.
pub fn audit_image_import_support(
    normal_imports: &[PeImport],
    delay_imports: &[PeImport],
) -> ImportSupportAudit {
    let combined: Vec<PeImport> = normal_imports.iter()
        .chain(delay_imports.iter()).cloned().collect();
    audit_import_support(&combined)
}

fn resolve_import(import: &PeImport) -> Option<Win32MemoryService> {
    let ImportedSymbol::Name { name, .. } = &import.symbol else { return None };
    let dll = import.dll.to_ascii_lowercase();
    let name = name.as_str();

    if dll == "ntdll.dll" {
        return match name {
            "RtlLookupFunctionEntry" => Some(Win32MemoryService::RtlLookupFunctionEntry),
            "RtlVirtualUnwind" => Some(Win32MemoryService::RtlVirtualUnwind),
            "RtlCompareMemory" => Some(Win32MemoryService::RtlCompareMemory),
            "RtlCopyMemory" => Some(Win32MemoryService::RtlCopyMemory),
            "RtlMoveMemory" => Some(Win32MemoryService::RtlMoveMemory),
            "RtlZeroMemory" => Some(Win32MemoryService::RtlZeroMemory),
            "RtlFillMemory" => Some(Win32MemoryService::RtlFillMemory),
            _ => None,
        };
    }

    let is_kernel = matches!(dll.as_str(), "kernel32.dll" | "kernelbase.dll");
    if is_kernel {
        return Some(match name {
            "VirtualAlloc" => Win32MemoryService::VirtualAlloc,
            "VirtualFree" => Win32MemoryService::VirtualFree,
            "VirtualProtect" => Win32MemoryService::VirtualProtect,
            "VirtualQuery" => Win32MemoryService::VirtualQuery,
            "GetSystemInfo" => Win32MemoryService::GetSystemInfo,
            "GetNativeSystemInfo" => Win32MemoryService::GetNativeSystemInfo,
            "GetLastError" => Win32MemoryService::GetLastError,
            "SetLastError" => Win32MemoryService::SetLastError,
            "GetCurrentProcessId" => Win32MemoryService::GetCurrentProcessId,
            "GetCurrentThreadId" => Win32MemoryService::GetCurrentThreadId,
            "GetCurrentProcess" => Win32MemoryService::GetCurrentProcess,
            "GetCurrentThread" => Win32MemoryService::GetCurrentThread,
            "GetProcessHeap" => Win32MemoryService::GetProcessHeap,
            "HeapCreate" => Win32MemoryService::HeapCreate,
            "HeapDestroy" => Win32MemoryService::HeapDestroy,
            "HeapAlloc" => Win32MemoryService::HeapAlloc,
            "HeapFree" => Win32MemoryService::HeapFree,
            "HeapReAlloc" => Win32MemoryService::HeapReAlloc,
            "HeapSize" => Win32MemoryService::HeapSize,
            "GetModuleHandleA" => Win32MemoryService::GetModuleHandleA,
            "GetModuleHandleW" => Win32MemoryService::GetModuleHandleW,
            "GetProcAddress" => Win32MemoryService::GetProcAddress,
            _ => return None,
        });
    }

    // The real SurrounDead image imports the Universal CRT through API-set
    // contract DLLs (api-ms-win-crt-*) and imports low-level memory routines
    // from VCRUNTIME140. These contracts must resolve to the same checked
    // guest CRT services as ucrtbase/msvcrt; treating them as unrelated DLLs
    // would reject otherwise-supported imports before execution.
    let is_crt = matches!(
        dll.as_str(),
        "ucrtbase.dll"
            | "msvcrt.dll"
            | "vcruntime140.dll"
            | "vcruntime140_1.dll"
            | "api-ms-win-crt-string-l1-1-0.dll"
            | "api-ms-win-crt-heap-l1-1-0.dll"
            | "api-ms-win-crt-convert-l1-1-0.dll"
            | "api-ms-win-crt-math-l1-1-0.dll"
            | "api-ms-win-crt-stdio-l1-1-0.dll"
            | "api-ms-win-crt-utility-l1-1-0.dll"
            | "api-ms-win-crt-runtime-l1-1-0.dll"
            | "api-ms-win-crt-locale-l1-1-0.dll"
            | "api-ms-win-crt-environment-l1-1-0.dll"
            | "api-ms-win-crt-conio-l1-1-0.dll"
            | "api-ms-win-crt-filesystem-l1-1-0.dll"
            | "api-ms-win-crt-time-l1-1-0.dll"
            | "api-ms-win-crt-multibyte-l1-1-0.dll"
    );
    if is_crt {
        return Some(match name {
            "memcpy" => Win32MemoryService::Memcpy,
            "memmove" => Win32MemoryService::Memmove,
            "memset" => Win32MemoryService::Memset,
            "memcmp" => Win32MemoryService::Memcmp,
            "memchr" => Win32MemoryService::Memchr,
            "strlen" => Win32MemoryService::Strlen,
            "strnlen" => Win32MemoryService::Strnlen,
            "strcmp" => Win32MemoryService::Strcmp,
            "strncmp" => Win32MemoryService::Strncmp,
            "wcslen" => Win32MemoryService::Wcslen,
            "wcsnlen" => Win32MemoryService::Wcsnlen,
            "wcscmp" => Win32MemoryService::Wcscmp,
            "wcsncmp" => Win32MemoryService::Wcsncmp,
            "malloc" => Win32MemoryService::CrtMalloc,
            "calloc" => Win32MemoryService::CrtCalloc,
            "realloc" => Win32MemoryService::CrtRealloc,
            "free" => Win32MemoryService::CrtFree,
            "_strdup" | "strdup" => Win32MemoryService::CrtStrdup,
            "_wcsdup" | "wcsdup" => Win32MemoryService::CrtWcsdup,
            "strcpy_s" => Win32MemoryService::CrtStrcpyS,
            "wcscpy_s" => Win32MemoryService::CrtWcscpyS,
            "strcat_s" => Win32MemoryService::CrtStrcatS,
            "wcscat_s" => Win32MemoryService::CrtWcscatS,
            "strncpy" => Win32MemoryService::CrtStrncpy,
            "wcsncpy" => Win32MemoryService::CrtWcsncpy,
            "strncpy_s" => Win32MemoryService::CrtStrncpyS,
            "strncat" => Win32MemoryService::CrtStrncat,
            "strcspn" => Win32MemoryService::CrtStrcspn,
            "strspn" => Win32MemoryService::CrtStrspn,
            "strpbrk" => Win32MemoryService::CrtStrpbrk,
            "strstr" => Win32MemoryService::CrtStrstr,
            "strchr" => Win32MemoryService::CrtStrchr,
            "strrchr" => Win32MemoryService::CrtStrrchr,
            "wcsstr" => Win32MemoryService::CrtWcsstr,
            "wcschr" => Win32MemoryService::CrtWcschr,
            "wcsrchr" => Win32MemoryService::CrtWcsrchr,
            "isspace" => Win32MemoryService::CrtIsspace,
            "isupper" => Win32MemoryService::CrtIsupper,
            "isxdigit" => Win32MemoryService::CrtIsxdigit,
            "iscntrl" => Win32MemoryService::CrtIscntrl,
            "isalnum" => Win32MemoryService::CrtIsalnum,
            "isdigit" => Win32MemoryService::CrtIsdigit,
            "isalpha" => Win32MemoryService::CrtIsalpha,
            "isprint" => Win32MemoryService::CrtIsprint,
            "iswupper" => Win32MemoryService::CrtIswupper,
            "iswlower" => Win32MemoryService::CrtIswlower,
            "iswalnum" => Win32MemoryService::CrtIswalnum,
            "iswalpha" => Win32MemoryService::CrtIswalpha,
            "iswspace" => Win32MemoryService::CrtIswspace,
            "iswxdigit" => Win32MemoryService::CrtIswxdigit,
            "iswdigit" => Win32MemoryService::CrtIswdigit,
            "toupper" => Win32MemoryService::CrtToupper,
            "_wcsnicmp" => Win32MemoryService::CrtWcsnicmp,
            "_stricmp" => Win32MemoryService::CrtStricmp,
            "_wcsicmp" => Win32MemoryService::CrtWcsicmp,
            "_strnicmp" => Win32MemoryService::CrtStrnicmp,
            "sin" => Win32MemoryService::CrtSin,
            "sinf" => Win32MemoryService::CrtSinf,
            "cos" => Win32MemoryService::CrtCos,
            "cosf" => Win32MemoryService::CrtCosf,
            "sqrt" => Win32MemoryService::CrtSqrt,
            "sqrtf" => Win32MemoryService::CrtSqrtf,
            "fabs" => Win32MemoryService::CrtFabs,
            "fabsf" => Win32MemoryService::CrtFabsf,
            "log" => Win32MemoryService::CrtLog,
            "logf" => Win32MemoryService::CrtLogf,
            "exp" => Win32MemoryService::CrtExp,
            "expf" => Win32MemoryService::CrtExpf,
            "pow" => Win32MemoryService::CrtPow,
            "powf" => Win32MemoryService::CrtPowf,
            "_finite" => Win32MemoryService::CrtFinite,
            "acos" => Win32MemoryService::CrtAcos,
            "acosf" => Win32MemoryService::CrtAcosf,
            "asin" => Win32MemoryService::CrtAsin,
            "asinf" => Win32MemoryService::CrtAsinf,
            "tan" => Win32MemoryService::CrtTan,
            "tanf" => Win32MemoryService::CrtTanf,
            "atan" => Win32MemoryService::CrtAtan,
            "atanf" => Win32MemoryService::CrtAtanf,
            "logb" => Win32MemoryService::CrtLogb,
            "logbf" => Win32MemoryService::CrtLogbf,
            "modff" => Win32MemoryService::CrtModff,
            "ceil" => Win32MemoryService::CrtCeil,
            "ceilf" => Win32MemoryService::CrtCeilf,
            "floor" => Win32MemoryService::CrtFloor,
            "floorf" => Win32MemoryService::CrtFloorf,
            "trunc" => Win32MemoryService::CrtTrunc,
            "truncf" => Win32MemoryService::CrtTruncf,
            "round" => Win32MemoryService::CrtRound,
            "roundf" => Win32MemoryService::CrtRoundf,
            "log2" => Win32MemoryService::CrtLog2,
            "log2f" => Win32MemoryService::CrtLog2f,
            "log10" => Win32MemoryService::CrtLog10,
            "log10f" => Win32MemoryService::CrtLog10f,
            "sinhf" => Win32MemoryService::CrtSinhf,
            "tanhf" => Win32MemoryService::CrtTanhf,
            "atan2" => Win32MemoryService::CrtAtan2,
            "atan2f" => Win32MemoryService::CrtAtan2f,
            "fmod" => Win32MemoryService::CrtFmod,
            "fmodf" => Win32MemoryService::CrtFmodf,
            "copysignf" => Win32MemoryService::CrtCopysignf,
            "hypot" => Win32MemoryService::CrtHypot,
            "ldexp" => Win32MemoryService::CrtLdexp,
            "lroundf" => Win32MemoryService::CrtLroundf,
            _ => return None,
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(dll: &str, name: &str, slot: u32) -> PeImport {
        PeImport {
            dll: dll.into(),
            symbol: ImportedSymbol::Name { hint: 0, name: name.into() },
            iat_rva: slot,
        }
    }

    #[test]
    fn image_import_audit_includes_delay_load_dependencies() {
        let normal = [named("kernel32.dll", "VirtualAlloc", 0x100)];
        let delay = [
            named("XINPUT1_4.dll", "XInputGetState", 0x200),
            named("libvorbis_64.dll", "ov_open", 0x208),
        ];
        let audit = audit_image_import_support(&normal, &delay);
        assert_eq!(audit.total_unique(), 3);
        assert_eq!(audit.supported, vec!["kernel32.dll!VirtualAlloc"]);
        assert_eq!(audit.unsupported, vec![
            "libvorbis_64.dll!ov_open",
            "xinput1_4.dll!XInputGetState",
        ]);
    }

    #[test]
    fn import_support_audit_reports_unimplemented_exception_runtime_without_stubs() {
        let imports = [
            named("ntdll.dll", "RtlVirtualUnwind", 0x100),
            named("vcruntime140.dll", "__CxxFrameHandler4", 0x108),
            named("vcruntime140.dll", "_CxxThrowException", 0x110),
            named("ntdll.dll", "__C_specific_handler", 0x118),
            named("NTDLL.dll", "RtlVirtualUnwind", 0x120),
        ];
        let audit = audit_import_support(&imports);
        assert_eq!(audit.total_unique(), 4);
        assert_eq!(audit.supported, vec!["ntdll.dll!RtlVirtualUnwind"]);
        assert_eq!(audit.unsupported, vec![
            "ntdll.dll!__C_specific_handler",
            "vcruntime140.dll!__CxxFrameHandler4",
            "vcruntime140.dll!_CxxThrowException",
        ]);
        assert!(!audit.is_complete());
        // The strict registry constructor still refuses an unsupported symbol.
        assert!(Win32ImportRegistry::build(&imports).is_err());
    }

    #[test]
    fn builds_deterministic_guest_thunks_for_supported_kernel_and_crt_imports() {
        let imports = vec![
            named("KERNEL32.dll", "VirtualAlloc", 0x100),
            named("ucrtbase.dll", "memcpy", 0x108),
            named("KERNELBASE.dll", "GetLastError", 0x110),
        ];
        let a = Win32ImportRegistry::build(&imports).unwrap();
        let b = Win32ImportRegistry::build(&imports).unwrap();
        assert_eq!(a.bindings(), b.bindings());
        assert_eq!(a.bindings().len(), 3);
        assert!(a.bindings().contains_key("kernel32.dll!VirtualAlloc"));
        assert!(a.bindings().contains_key("ucrtbase.dll!memcpy"));
        assert!(a.bindings().contains_key("kernelbase.dll!GetLastError"));
        assert_eq!(a.bindings().values().copied().collect::<BTreeSet<_>>().len(), 3);
        for thunk in a.bindings().values() { assert!(a.contains(*thunk)); }
    }

    #[test]
    fn resolves_bounded_crt_string_and_memory_imports() {
        let imports = [
            named("ucrtbase.dll", "memcmp", 0x100),
            named("ucrtbase.dll", "memchr", 0x104),
            named("ucrtbase.dll", "strnlen", 0x106),
            named("msvcrt.dll", "strlen", 0x108),
            named("ucrtbase.dll", "strcmp", 0x110),
            named("ucrtbase.dll", "strncmp", 0x118),
            named("ucrtbase.dll", "wcslen", 0x120),
            named("ucrtbase.dll", "wcscmp", 0x128),
            named("ucrtbase.dll", "wcsnlen", 0x130),
            named("ucrtbase.dll", "wcsncmp", 0x138),
            named("ntdll.dll", "RtlLookupFunctionEntry", 0x138),
            named("ntdll.dll", "RtlVirtualUnwind", 0x13c),
            named("ntdll.dll", "RtlCompareMemory", 0x140),
            named("ntdll.dll", "RtlCopyMemory", 0x148),
            named("ntdll.dll", "RtlMoveMemory", 0x150),
            named("ntdll.dll", "RtlZeroMemory", 0x158),
            named("ntdll.dll", "RtlFillMemory", 0x160),
        ];
        let registry = Win32ImportRegistry::build(&imports).unwrap();
        assert_eq!(registry.bindings().len(), imports.len());
        for import in imports {
            assert!(registry.contains(*registry.bindings().get(&import_key(&import)).unwrap()));
        }
    }

    #[test]
    fn module_thunk_windows_merge_without_cross_module_aliasing() {
        let first = Win32ImportRegistry::build_supported_at(
            &[named("kernel32.dll", "GetLastError", 0x100)],
            DEFAULT_GUEST_THUNK_BASE,
        ).unwrap();
        let second_base = DEFAULT_GUEST_THUNK_BASE + 0x1000_0000;
        let second = Win32ImportRegistry::build_supported_at(
            &[named("kernel32.dll", "GetLastError", 0x100)],
            second_base,
        ).unwrap();
        let first_thunk = *first.bindings().values().next().unwrap();
        let second_thunk = *second.bindings().values().next().unwrap();
        assert_ne!(first_thunk, second_thunk);
        let mut process_services = Win32MemoryServices::new();
        process_services.merge_from(first.services()).unwrap();
        process_services.merge_from(second.services()).unwrap();
        assert!(process_services.contains(first_thunk));
        assert!(process_services.contains(second_thunk));
        assert_eq!(
            process_services.merge_from(first.services()),
            Err(ServiceError::DuplicateBridgeAddress),
        );
    }

    #[test]
    fn resolves_surroundead_universal_crt_api_set_and_vcruntime_contracts() {
        let imports = [
            named("api-ms-win-crt-string-l1-1-0.dll", "strcmp", 0x100),
            named("api-ms-win-crt-string-l1-1-0.dll", "wcsncmp", 0x108),
            named("vcruntime140.dll", "memcpy", 0x110),
            named("vcruntime140.dll", "memchr", 0x118),
            named("api-ms-win-crt-runtime-l1-1-0.dll", "memset", 0x120),
            named("api-ms-win-crt-heap-l1-1-0.dll", "malloc", 0x128),
            named("api-ms-win-crt-heap-l1-1-0.dll", "calloc", 0x130),
            named("api-ms-win-crt-heap-l1-1-0.dll", "realloc", 0x138),
            named("api-ms-win-crt-heap-l1-1-0.dll", "free", 0x140),
            named("api-ms-win-crt-string-l1-1-0.dll", "_strdup", 0x144),
            named("api-ms-win-crt-string-l1-1-0.dll", "_wcsdup", 0x146),
            named("api-ms-win-crt-string-l1-1-0.dll", "strcpy_s", 0x148),
            named("api-ms-win-crt-string-l1-1-0.dll", "wcscpy_s", 0x150),
            named("api-ms-win-crt-string-l1-1-0.dll", "strcat_s", 0x158),
            named("api-ms-win-crt-string-l1-1-0.dll", "wcscat_s", 0x15c),
            named("api-ms-win-crt-string-l1-1-0.dll", "strncpy", 0x15e),
            named("api-ms-win-crt-string-l1-1-0.dll", "wcsncpy", 0x162),
            named("api-ms-win-crt-string-l1-1-0.dll", "strncpy_s", 0x166),
            named("api-ms-win-crt-string-l1-1-0.dll", "strncat", 0x16a),
            named("api-ms-win-crt-string-l1-1-0.dll", "strcspn", 0x16c),
            named("api-ms-win-crt-string-l1-1-0.dll", "strspn", 0x16e),
            named("api-ms-win-crt-string-l1-1-0.dll", "strpbrk", 0x172),
            named("api-ms-win-crt-string-l1-1-0.dll", "_wcsnicmp", 0x174),
            named("api-ms-win-crt-string-l1-1-0.dll", "_stricmp", 0x160),
            named("api-ms-win-crt-string-l1-1-0.dll", "_wcsicmp", 0x168),
            named("api-ms-win-crt-string-l1-1-0.dll", "_strnicmp", 0x170),
            named("api-ms-win-crt-math-l1-1-0.dll", "sin", 0x178),
            named("api-ms-win-crt-math-l1-1-0.dll", "cosf", 0x180),
            named("api-ms-win-crt-math-l1-1-0.dll", "pow", 0x188),
            named("api-ms-win-crt-math-l1-1-0.dll", "_finite", 0x190),
            named("api-ms-win-crt-math-l1-1-0.dll", "acos", 0x198),
            named("api-ms-win-crt-math-l1-1-0.dll", "asinf", 0x1a0),
            named("api-ms-win-crt-math-l1-1-0.dll", "logbf", 0x1a8),
            named("api-ms-win-crt-math-l1-1-0.dll", "modff", 0x1b0),
            named("api-ms-win-crt-math-l1-1-0.dll", "ceil", 0x1b8),
            named("api-ms-win-crt-math-l1-1-0.dll", "ceilf", 0x1c0),
            named("api-ms-win-crt-math-l1-1-0.dll", "floor", 0x1c8),
            named("api-ms-win-crt-math-l1-1-0.dll", "floorf", 0x1d0),
            named("api-ms-win-crt-math-l1-1-0.dll", "trunc", 0x1d8),
            named("api-ms-win-crt-math-l1-1-0.dll", "truncf", 0x1e0),
            named("api-ms-win-crt-math-l1-1-0.dll", "round", 0x1e8),
            named("api-ms-win-crt-math-l1-1-0.dll", "roundf", 0x1f0),
            named("api-ms-win-crt-math-l1-1-0.dll", "log2", 0x1f8),
            named("api-ms-win-crt-math-l1-1-0.dll", "log2f", 0x200),
            named("api-ms-win-crt-math-l1-1-0.dll", "log10", 0x208),
            named("api-ms-win-crt-math-l1-1-0.dll", "log10f", 0x210),
            named("api-ms-win-crt-math-l1-1-0.dll", "sinhf", 0x218),
            named("api-ms-win-crt-math-l1-1-0.dll", "tanhf", 0x220),
            named("api-ms-win-crt-math-l1-1-0.dll", "atan2", 0x228),
            named("api-ms-win-crt-math-l1-1-0.dll", "atan2f", 0x230),
            named("api-ms-win-crt-math-l1-1-0.dll", "fmod", 0x238),
            named("api-ms-win-crt-math-l1-1-0.dll", "fmodf", 0x240),
            named("api-ms-win-crt-math-l1-1-0.dll", "copysignf", 0x248),
            named("api-ms-win-crt-math-l1-1-0.dll", "hypot", 0x250),
            named("api-ms-win-crt-math-l1-1-0.dll", "ldexp", 0x258),
            named("api-ms-win-crt-math-l1-1-0.dll", "lroundf", 0x260),
        ];
        let registry = Win32ImportRegistry::build(&imports).unwrap();
        assert_eq!(registry.bindings().len(), imports.len());
        for import in imports {
            assert!(registry.contains(*registry.bindings().get(&import_key(&import)).unwrap()));
        }
    }

    #[test]
    fn resolves_vcruntime_narrow_and_wide_search_imports() {
        let imports = [
            named("VCRUNTIME140.dll", "strstr", 0x100),
            named("VCRUNTIME140.dll", "strchr", 0x108),
            named("VCRUNTIME140.dll", "strrchr", 0x110),
            named("VCRUNTIME140.dll", "wcsstr", 0x118),
            named("VCRUNTIME140.dll", "wcschr", 0x120),
            named("VCRUNTIME140.dll", "wcsrchr", 0x128),
        ];
        let registry = Win32ImportRegistry::build(&imports).unwrap();
        assert_eq!(registry.bindings().len(), imports.len());
        for import in imports {
            assert!(registry.contains(*registry.bindings().get(&import_key(&import)).unwrap()));
        }
    }

    #[test]
    fn resolves_observed_crt_character_classification_imports() {
        let imports = [
            named("api-ms-win-crt-string-l1-1-0.dll", "isspace", 0x100),
            named("api-ms-win-crt-string-l1-1-0.dll", "isupper", 0x108),
            named("api-ms-win-crt-string-l1-1-0.dll", "isxdigit", 0x110),
            named("api-ms-win-crt-string-l1-1-0.dll", "iscntrl", 0x118),
            named("api-ms-win-crt-string-l1-1-0.dll", "isalnum", 0x120),
            named("api-ms-win-crt-string-l1-1-0.dll", "isdigit", 0x128),
            named("api-ms-win-crt-string-l1-1-0.dll", "isalpha", 0x130),
            named("api-ms-win-crt-string-l1-1-0.dll", "isprint", 0x138),
            named("api-ms-win-crt-string-l1-1-0.dll", "toupper", 0x140),
            named("api-ms-win-crt-string-l1-1-0.dll", "iswupper", 0x148),
            named("api-ms-win-crt-string-l1-1-0.dll", "iswlower", 0x150),
            named("api-ms-win-crt-string-l1-1-0.dll", "iswalnum", 0x158),
            named("api-ms-win-crt-string-l1-1-0.dll", "iswalpha", 0x160),
            named("api-ms-win-crt-string-l1-1-0.dll", "iswspace", 0x168),
            named("api-ms-win-crt-string-l1-1-0.dll", "iswxdigit", 0x170),
            named("api-ms-win-crt-string-l1-1-0.dll", "iswdigit", 0x178),
        ];
        let registry = Win32ImportRegistry::build(&imports).unwrap();
        assert_eq!(registry.bindings().len(), imports.len());
    }

    #[test]
    fn fails_closed_for_unknown_dll_symbol_and_ordinal() {
        assert!(matches!(
            Win32ImportRegistry::build(&[named("kernel32.dll", "CreateFileW", 0x100)]),
            Err(Win32ImportError::Import(ImportPlanError::Unresolved { .. }))
        ));
        assert!(matches!(
            Win32ImportRegistry::build(&[named("api-ms-win-core-file-l1-1-0.dll", "CreateFileW", 0x100)]),
            Err(Win32ImportError::Import(ImportPlanError::Unresolved { .. }))
        ));
        let ordinal = PeImport { dll: "kernel32.dll".into(), symbol: ImportedSymbol::Ordinal(1), iat_rva: 0x100 };
        assert!(matches!(
            Win32ImportRegistry::build(&[ordinal]),
            Err(Win32ImportError::Import(ImportPlanError::Unresolved { .. }))
        ));
    }

    #[test]
    fn rejects_invalid_and_overflowing_thunk_ranges() {
        let import = named("kernel32.dll", "VirtualAlloc", 0x100);
        assert!(matches!(Win32ImportRegistry::build_at(&[import.clone()], 0), Err(Win32ImportError::InvalidThunkBase)));
        assert!(matches!(Win32ImportRegistry::build_at(&[import], u64::MAX - 7), Err(Win32ImportError::InvalidThunkBase)));
    }
}
