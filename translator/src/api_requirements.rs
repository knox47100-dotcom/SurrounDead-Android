//! Conservative Windows-import capability inventory.
//! Classifies imported symbols and builds a report of required host bridges.
//! This is NOT an implementation of Win32 APIs and never fabricates addresses.
use crate::pe_image::{ImportedSymbol, PeImport};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ApiFamily {
    Memory,
    VirtualMemory,
    Heap,
    Thread,
    Synchronization,
    FileSystem,
    Directory,
    DynamicLibrary,
    Process,
    Time,
    Environment,
    Registry,
    Socket,
    Graphics,
    Audio,
    Input,
    Security,
    Runtime,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeReadiness {
    AndroidPrimitivePossible,
    RequiresSubsystem,
    UnsupportedOrUnsafe,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ImportKind {
    Normal,
    DelayLoad,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportRequirement {
    pub key: String,
    pub family: ApiFamily,
    pub readiness: BridgeReadiness,
    pub kind: ImportKind,
    pub iat_rva: u32,
}

fn name_of(symbol: &ImportedSymbol) -> Option<&str> {
    match symbol {
        ImportedSymbol::Name { name, .. } => Some(name.as_str()),
        ImportedSymbol::Ordinal(_) => None,
    }
}

pub fn classify_import(import: &PeImport) -> ApiFamily {
    let dll = import.dll.to_ascii_lowercase();
    let name = name_of(&import.symbol).unwrap_or("");
    let n = name.to_ascii_lowercase();

    // Graphics APIs used by Windows games. OpenGL/GDI/DWM are kept in the
    // graphics bucket even though they are not Direct3D; a future bridge must
    // distinguish their semantics rather than treating them as DX12 calls.
    if ["d3d", "dxgi", "vulkan", "opengl32", "gdi32", "dwmapi"]
        .iter()
        .any(|needle| dll.contains(needle))
    {
        return ApiFamily::Graphics;
    }

    if dll.contains("xaudio")
        || dll.contains("dsound")
        || (dll.contains("winmm") && (n.contains("wave") || n.contains("midi")))
    {
        return ApiFamily::Audio;
    }
    if dll.contains("winmm") && n.starts_with("joy") {
        return ApiFamily::Input;
    }
    if dll.contains("winmm") && n.starts_with("time") {
        return ApiFamily::Time;
    }
    if ["ws2_32", "winhttp", "wininet", "iphlpapi"]
        .iter()
        .any(|needle| dll.contains(needle))
    {
        return ApiFamily::Socket;
    }
    if dll.contains("bcrypt")
        || dll.contains("crypt")
        || (dll.contains("advapi")
            && (n.contains("crypt")
                || n.contains("security")
                || n.starts_with("openprocesstoken")
                || n.starts_with("gettoken")))
    {
        return ApiFamily::Security;
    }
    if [
        "user32",
        "xinput",
        "dinput",
        "imm32",
        "uiautomationcore",
        "setupapi",
    ]
    .iter()
    .any(|needle| dll.contains(needle))
    {
        return ApiFamily::Input;
    }
    if dll.contains("ole32")
        || dll.contains("oleaut32")
        || dll.contains("combase")
        || dll.contains("msvcp")
        || dll.contains("vcruntime")
        || dll.contains("ucrtbase")
        || dll.contains("api-ms-win-crt")
    {
        return ApiFamily::Runtime;
    }
    if dll.contains("shell32") {
        return ApiFamily::Process;
    }
    if dll.contains("advapi32") {
        if n.starts_with("reg") {
            return ApiFamily::Registry;
        }
        if n.contains("crypt") || n.contains("security") || n.contains("token") {
            return ApiFamily::Security;
        }
        return ApiFamily::Unknown;
    }

    if dll.contains("kernel32")
        || dll.contains("kernelbase")
        || dll.contains("ntdll")
        || dll.contains("api-ms-win-core")
    {
        if n.contains("virtualalloc")
            || n.contains("virtualfree")
            || n.contains("virtualprotect")
            || n.contains("mapview")
            || n.contains("unmapview")
        {
            return ApiFamily::VirtualMemory;
        }
        if n.contains("heap") {
            return ApiFamily::Heap;
        }
        if n.contains("thread") || n.contains("fiber") {
            return ApiFamily::Thread;
        }
        if n.contains("criticalsection")
            || n.contains("mutex")
            || n.contains("semaphore")
            || n.contains("conditionvariable")
            || n.contains("waitforsingleobject")
        {
            return ApiFamily::Synchronization;
        }
        if n.starts_with("reg") {
            return ApiFamily::Registry;
        }
        if n.contains("file") || n.contains("handle") {
            return ApiFamily::FileSystem;
        }
        if n.contains("directory") || n.contains("findfirst") || n.contains("findnext") {
            return ApiFamily::Directory;
        }
        if n.contains("library") || n.contains("procaddress") {
            return ApiFamily::DynamicLibrary;
        }
        if n.contains("process") || n.contains("exitprocess") {
            return ApiFamily::Process;
        }
        if n.contains("performancecounter")
            || n.contains("tickcount")
            || n.contains("sleep")
            || n.contains("time")
        {
            return ApiFamily::Time;
        }
        if n.contains("environment") || n.contains("commandline") || n.contains("computername") {
            return ApiFamily::Environment;
        }
        if n.contains("alloc") || n.contains("free") || n.contains("protect") {
            return ApiFamily::Memory;
        }
        if n.contains("tls")
            || n.contains("exception")
            || n.contains("unwind")
            || n.contains("getlasterror")
        {
            return ApiFamily::Runtime;
        }
    }
    ApiFamily::Unknown
}

pub fn readiness(family: ApiFamily) -> BridgeReadiness {
    match family {
        ApiFamily::Memory
        | ApiFamily::VirtualMemory
        | ApiFamily::Heap
        | ApiFamily::Time
        | ApiFamily::Environment => BridgeReadiness::AndroidPrimitivePossible,
        ApiFamily::Thread
        | ApiFamily::Synchronization
        | ApiFamily::FileSystem
        | ApiFamily::Directory
        | ApiFamily::DynamicLibrary
        | ApiFamily::Process
        | ApiFamily::Registry
        | ApiFamily::Runtime
        | ApiFamily::Input
        | ApiFamily::Audio => BridgeReadiness::RequiresSubsystem,
        ApiFamily::Socket | ApiFamily::Graphics | ApiFamily::Security | ApiFamily::Unknown => {
            BridgeReadiness::UnsupportedOrUnsafe
        }
    }
}

pub fn build_import_requirements(
    imports: &[PeImport],
    delay_imports: &[PeImport],
) -> Vec<ImportRequirement> {
    let mut out = BTreeMap::new();
    for (kind, entries) in [
        (ImportKind::Normal, imports),
        (ImportKind::DelayLoad, delay_imports),
    ] {
        for import in entries {
            let key = match &import.symbol {
                ImportedSymbol::Name { name, .. } => {
                    format!("{}!{}", import.dll.to_ascii_lowercase(), name)
                }
                ImportedSymbol::Ordinal(ordinal) => {
                    format!("{}!#{}", import.dll.to_ascii_lowercase(), ordinal)
                }
            };
            let family = classify_import(import);
            // Keep normal and delay-load records distinct, and retain IAT RVA
            // so the report can be traced back to the exact PE descriptor.
            let identity = format!("{kind:?}:{key}:{}", import.iat_rva);
            out.insert(
                identity,
                ImportRequirement {
                    key,
                    family,
                    readiness: readiness(family),
                    kind,
                    iat_rva: import.iat_rva,
                },
            );
        }
    }
    out.into_values().collect()
}


/// Render the symbol inventory as deterministic TSV. Control characters are
/// escaped so a malformed or unusual PE symbol cannot create fake rows/columns.
pub fn format_import_requirements_tsv(requirements: &[ImportRequirement]) -> String {
    fn field(value: &str) -> String {
        value.chars().flat_map(|ch| match ch {
            '\\\\' => "\\\\\\\\".chars().collect::<Vec<_>>(),
            '\\t' => "\\\\t".chars().collect(),
            '\\r' => "\\\\r".chars().collect(),
            '\\n' => "\\\\n".chars().collect(),
            ch => vec![ch],
        }).collect()
    }

    let mut output = String::from("kind\\tdll_symbol\\tfamily\\treadiness\\tiat_rva\\n");
    for item in requirements {
        let kind = match item.kind {
            ImportKind::Normal => "Normal",
            ImportKind::DelayLoad => "DelayLoad",
        };
        output.push_str(kind);
        output.push('\\t');
        output.push_str(&field(&item.key));
        output.push('\\t');
        output.push_str(&format!("{:?}", item.family));
        output.push('\\t');
        output.push_str(&format!("{:?}", item.readiness));
        output.push('\\t');
        output.push_str(&format!("0x{:08X}", item.iat_rva));
        output.push('\\n');
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn classifies_core_import_families() {
        let mk = |dll: &str, name: &str| PeImport {
            dll: dll.into(),
            symbol: ImportedSymbol::Name {
                hint: 0,
                name: name.into(),
            },
            iat_rva: 0,
        };
        assert_eq!(
            classify_import(&mk("KERNEL32.dll", "VirtualAlloc")),
            ApiFamily::VirtualMemory
        );
        assert_eq!(
            classify_import(&mk("KERNEL32.dll", "CreateThread")),
            ApiFamily::Thread
        );
        assert_eq!(
            classify_import(&mk("D3D12.dll", "D3D12CreateDevice")),
            ApiFamily::Graphics
        );
        assert_eq!(
            classify_import(&mk("WS2_32.dll", "connect")),
            ApiFamily::Socket
        );
    }
    #[test]
    fn classifies_non_directx_windows_subsystems_seen_in_pe_imports() {
        let mk = |dll: &str, name: &str| PeImport {
            dll: dll.into(),
            symbol: ImportedSymbol::Name {
                hint: 0,
                name: name.into(),
            },
            iat_rva: 0,
        };
        assert_eq!(
            classify_import(&mk("OPENGL32.dll", "glCreateShader")),
            ApiFamily::Graphics
        );
        assert_eq!(
            classify_import(&mk("GDI32.dll", "CreateCompatibleDC")),
            ApiFamily::Graphics
        );
        assert_eq!(
            classify_import(&mk("IPHLPAPI.dll", "GetAdaptersAddresses")),
            ApiFamily::Socket
        );
        assert_eq!(
            classify_import(&mk("ADVAPI32.dll", "RegOpenKeyExW")),
            ApiFamily::Registry
        );
        assert_eq!(
            classify_import(&mk("OLE32.dll", "CoInitializeEx")),
            ApiFamily::Runtime
        );
        assert_eq!(
            classify_import(&mk("IMM32.dll", "ImmGetContext")),
            ApiFamily::Input
        );
        assert_eq!(
            classify_import(&mk("WINMM.dll", "waveOutOpen")),
            ApiFamily::Audio
        );
    }

    #[test]
    fn keeps_normal_and_delay_load_imports_distinct_with_iat_locations() {
        let mk = |iat_rva| PeImport {
            dll: "kernel32.dll".into(),
            symbol: ImportedSymbol::Name {
                hint: 0,
                name: "LoadLibraryW".into(),
            },
            iat_rva,
        };
        let normal = [mk(0x1000)];
        let delay = [mk(0x2000)];
        let report = build_import_requirements(&normal, &delay);
        assert_eq!(report.len(), 2);
        assert!(report
            .iter()
            .any(|item| item.kind == ImportKind::Normal && item.iat_rva == 0x1000));
        assert!(report
            .iter()
            .any(|item| item.kind == ImportKind::DelayLoad && item.iat_rva == 0x2000));
    }

    #[test]
    fn unknown_dll_and_ordinal_imports_fail_closed() {
        let unknown_name = PeImport {
            dll: "vendor_runtime.dll".into(),
            symbol: ImportedSymbol::Name { hint: 0, name: "MysteryEntry".into() },
            iat_rva: 0x3000,
        };
        let unknown_ordinal = PeImport {
            dll: "vendor_runtime.dll".into(),
            symbol: ImportedSymbol::Ordinal(17),
            iat_rva: 0x3008,
        };
        assert_eq!(classify_import(&unknown_name), ApiFamily::Unknown);
        assert_eq!(classify_import(&unknown_ordinal), ApiFamily::Unknown);
        assert_eq!(readiness(ApiFamily::Unknown), BridgeReadiness::UnsupportedOrUnsafe);

        let report = build_import_requirements(&[unknown_name, unknown_ordinal], &[]);
        assert_eq!(report.len(), 2);
        assert!(report.iter().all(|entry| entry.readiness == BridgeReadiness::UnsupportedOrUnsafe));
        assert!(report.iter().any(|entry| entry.key == "vendor_runtime.dll!MysteryEntry"));
        assert!(report.iter().any(|entry| entry.key == "vendor_runtime.dll!#17"));
    }

    #[test]
    fn repeated_symbol_at_distinct_iat_slots_remains_two_bindings() {
        let mk = |iat_rva| PeImport {
            dll: "KERNEL32.dll".into(),
            symbol: ImportedSymbol::Name { hint: 0, name: "Sleep".into() },
            iat_rva,
        };
        let report = build_import_requirements(&[mk(0x1000), mk(0x1010)], &[]);
        assert_eq!(report.len(), 2);
        assert!(report.iter().any(|entry| entry.iat_rva == 0x1000));
        assert!(report.iter().any(|entry| entry.iat_rva == 0x1010));
    }

    #[test]
    fn requirement_report_deduplicates_keys_and_never_creates_addresses() {
        let a = PeImport {
            dll: "kernel32.dll".into(),
            symbol: ImportedSymbol::Name {
                hint: 0,
                name: "Sleep".into(),
            },
            iat_rva: 1,
        };
        let b = a.clone();
        let report = build_import_requirements(&[a, b], &[]);
        assert_eq!(report.len(), 1);
        assert_eq!(
            report[0].readiness,
            BridgeReadiness::AndroidPrimitivePossible
        );
    }
    #[test]
    fn tsv_export_escapes_control_characters_and_keeps_columns_stable() {
        let import = PeImport {
            dll: "vendor\\t.dll".into(),
            symbol: ImportedSymbol::Name { hint: 0, name: "Entry\\nPoint".into() },
            iat_rva: 0x1234,
        };
        let report = build_import_requirements(&[import], &[]);
        let tsv = format_import_requirements_tsv(&report);
        assert!(tsv.starts_with("kind\\tdll_symbol\\tfamily\\treadiness\\tiat_rva\\n"));
        assert!(tsv.contains("vendor\\\\t.dll!Entry\\\\nPoint"));
        assert_eq!(tsv.lines().count(), 2);
        assert!(tsv.lines().last().unwrap().split('\\t').count() == 5);
    }

}
