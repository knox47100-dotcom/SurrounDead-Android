//! Conservative Windows-import capability inventory.
//! Classifies imported symbols and builds a report of required host bridges.
//! This is NOT an implementation of Win32 APIs and never fabricates addresses.
use crate::pe_image::{ImportedSymbol, PeImport};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ApiFamily {
    Memory, VirtualMemory, Heap, Thread, Synchronization, FileSystem,
    Directory, DynamicLibrary, Process, Time, Environment, Registry,
    Socket, Graphics, Audio, Input, Security, Runtime, Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeReadiness { AndroidPrimitivePossible, RequiresSubsystem, UnsupportedOrUnsafe }

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportRequirement {
    pub key: String,
    pub family: ApiFamily,
    pub readiness: BridgeReadiness,
}

fn name_of(symbol:&ImportedSymbol)->Option<&str>{
    match symbol { ImportedSymbol::Name{name,..}=>Some(name.as_str()), ImportedSymbol::Ordinal(_)=>None }
}

pub fn classify_import(import: &PeImport) -> ApiFamily {
    let dll = import.dll.to_ascii_lowercase();
    let name = name_of(&import.symbol).unwrap_or("");
    let n = name.to_ascii_lowercase();

    // Graphics APIs used by Windows games. OpenGL/GDI/DWM are kept in the
    // graphics bucket even though they are not Direct3D; a future bridge must
    // distinguish their semantics rather than treating them as DX12 calls.
    if ["d3d", "dxgi", "vulkan", "opengl32", "gdi32", "dwmapi"]
        .iter().any(|needle| dll.contains(needle))
    {
        return ApiFamily::Graphics;
    }

    if dll.contains("xaudio") || dll.contains("dsound")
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
        .iter().any(|needle| dll.contains(needle))
    {
        return ApiFamily::Socket;
    }
    if dll.contains("bcrypt") || dll.contains("crypt")
        || (dll.contains("advapi") && (n.contains("crypt") || n.contains("security")
            || n.starts_with("openprocesstoken") || n.starts_with("gettoken")))
    {
        return ApiFamily::Security;
    }
    if ["user32", "xinput", "dinput", "imm32", "uiautomationcore", "setupapi"]
        .iter().any(|needle| dll.contains(needle))
    {
        return ApiFamily::Input;
    }
    if dll.contains("ole32") || dll.contains("oleaut32") || dll.contains("combase")
        || dll.contains("msvcp") || dll.contains("vcruntime") || dll.contains("ucrtbase")
        || dll.contains("api-ms-win-crt")
    {
        return ApiFamily::Runtime;
    }
    if dll.contains("shell32") {
        return ApiFamily::Process;
    }

    if dll.contains("kernel32") || dll.contains("kernelbase") || dll.contains("ntdll")
        || dll.contains("api-ms-win-core")
    {
        if n.contains("virtualalloc") || n.contains("virtualfree") || n.contains("virtualprotect")
            || n.contains("mapview") || n.contains("unmapview")
        {
            return ApiFamily::VirtualMemory;
        }
        if n.contains("heap") { return ApiFamily::Heap; }
        if n.contains("thread") || n.contains("fiber") { return ApiFamily::Thread; }
        if n.contains("criticalsection") || n.contains("mutex") || n.contains("semaphore")
            || n.contains("conditionvariable") || n.contains("waitforsingleobject")
        {
            return ApiFamily::Synchronization;
        }
        if n.starts_with("reg") { return ApiFamily::Registry; }
        if n.contains("file") || n.contains("handle") { return ApiFamily::FileSystem; }
        if n.contains("directory") || n.contains("findfirst") || n.contains("findnext") {
            return ApiFamily::Directory;
        }
        if n.contains("library") || n.contains("procaddress") { return ApiFamily::DynamicLibrary; }
        if n.contains("process") || n.contains("exitprocess") { return ApiFamily::Process; }
        if n.contains("performancecounter") || n.contains("tickcount") || n.contains("sleep")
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
        if n.contains("tls") || n.contains("exception") || n.contains("unwind")
            || n.contains("getlasterror")
        {
            return ApiFamily::Runtime;
        }
    }
    ApiFamily::Unknown
}

pub fn readiness(family:ApiFamily)->BridgeReadiness {
    match family {
        ApiFamily::Memory|ApiFamily::VirtualMemory|ApiFamily::Heap|ApiFamily::Time|ApiFamily::Environment => BridgeReadiness::AndroidPrimitivePossible,
        ApiFamily::Thread|ApiFamily::Synchronization|ApiFamily::FileSystem|ApiFamily::Directory|ApiFamily::DynamicLibrary|ApiFamily::Process|ApiFamily::Registry|ApiFamily::Runtime|ApiFamily::Input|ApiFamily::Audio => BridgeReadiness::RequiresSubsystem,
        ApiFamily::Socket|ApiFamily::Graphics|ApiFamily::Security|ApiFamily::Unknown => BridgeReadiness::UnsupportedOrUnsafe,
    }
}

pub fn build_import_requirements(imports:&[PeImport])->Vec<ImportRequirement>{
    let mut out=BTreeMap::new();
    for import in imports {
        let key=match &import.symbol {
            ImportedSymbol::Name{name,..}=>format!("{}!{}",import.dll.to_ascii_lowercase(),name),
            ImportedSymbol::Ordinal(ord)=>format!("{}!#{}",import.dll.to_ascii_lowercase(),ord),
        };
        let family=classify_import(import);
        out.insert(key.clone(),ImportRequirement{key,family,readiness:readiness(family)});
    }
    out.into_values().collect()
}

#[cfg(test)]
mod tests{
 use super::*;
 #[test] fn classifies_core_import_families(){
  let mk=|dll:&str,name:&str|PeImport{dll:dll.into(),symbol:ImportedSymbol::Name{hint:0,name:name.into()},iat_rva:0};
  assert_eq!(classify_import(&mk("KERNEL32.dll","VirtualAlloc")),ApiFamily::VirtualMemory);
  assert_eq!(classify_import(&mk("KERNEL32.dll","CreateThread")),ApiFamily::Thread);
  assert_eq!(classify_import(&mk("D3D12.dll","D3D12CreateDevice")),ApiFamily::Graphics);
  assert_eq!(classify_import(&mk("WS2_32.dll","connect")),ApiFamily::Socket);
 }
 #[test]
 fn classifies_non_directx_windows_subsystems_seen_in_pe_imports() {
  let mk = |dll: &str, name: &str| PeImport {
   dll: dll.into(),
   symbol: ImportedSymbol::Name { hint: 0, name: name.into() },
   iat_rva: 0,
  };
  assert_eq!(classify_import(&mk("OPENGL32.dll", "glCreateShader")), ApiFamily::Graphics);
  assert_eq!(classify_import(&mk("GDI32.dll", "CreateCompatibleDC")), ApiFamily::Graphics);
  assert_eq!(classify_import(&mk("IPHLPAPI.dll", "GetAdaptersAddresses")), ApiFamily::Socket);
  assert_eq!(classify_import(&mk("ADVAPI32.dll", "RegOpenKeyExW")), ApiFamily::Registry);
  assert_eq!(classify_import(&mk("OLE32.dll", "CoInitializeEx")), ApiFamily::Runtime);
  assert_eq!(classify_import(&mk("IMM32.dll", "ImmGetContext")), ApiFamily::Input);
  assert_eq!(classify_import(&mk("WINMM.dll", "waveOutOpen")), ApiFamily::Audio);
 }

 #[test] fn requirement_report_deduplicates_keys_and_never_creates_addresses(){
  let a=PeImport{dll:"kernel32.dll".into(),symbol:ImportedSymbol::Name{hint:0,name:"Sleep".into()},iat_rva:1};
  let b=a.clone();
  let report=build_import_requirements(&[a,b]);
  assert_eq!(report.len(),1);
  assert_eq!(report[0].readiness,BridgeReadiness::AndroidPrimitivePossible);
 }
}
