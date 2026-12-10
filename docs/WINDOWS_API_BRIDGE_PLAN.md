# Windows API bridge plan — task 3

Date: 2026-12-10
Branch: work/pe-api-bridge-audit

## Purpose

Define the minimum honest engineering contract for replacing Windows imports used by the SurrounDead Windows x64 executable with Android-native services. This document is a plan and acceptance specification, not a claim that these bridges already exist.

## Evidence boundary

The POCO C71 inventory report identifies 38 imported Windows DLL dependencies, including KERNEL32, USER32, GDI32, ADVAPI32, SHELL32, OLE32/OLEAUT32, DXGI, DSOUND, WS2_32, WINMM, IPHLPAPI, SETUPAPI, DWMAPI, IMM32, UIAutomationCore, CRYPT32, WINHTTP, OPENGL32, MSVCP140, VCRUNTIME, UCRT, bcrypt and UxTheme. It does not provide the complete imported-symbol list or dynamic GetProcAddress/LoadLibrary targets.

The existing `api_requirements` module classifies imports by subsystem and labels whether a future bridge needs an Android primitive, a dedicated subsystem, or is currently unsupported. It does not implement any Windows API, produce function addresses, or resolve an IAT.

## Bridge architecture decision

Do not export fake Win32 function pointers or return success from placeholder functions. The bridge must be a versioned, explicit symbol registry:

1. Parse the actual normal and delay-load import symbols, preserving DLL, symbol/ordinal, IAT RVA and import kind.
2. For each symbol, record one of: implemented with tested semantics; intentionally unsupported and fatal if reached; optional and safely emulated with documented semantics.
3. Resolve only exact known symbols. Unknown names and ordinals fail closed with a diagnostic that names the DLL and symbol.
4. Keep guest Windows handles separate from Android file descriptors and native object pointers. Use typed handle tables and lifetime checks; never cast arbitrary guest integers into host pointers.
5. Preserve Windows calling convention and ABI at the generated-code boundary. A C/C++ wrapper alone is not sufficient until the x64-to-ARM64 call ABI is defined.
6. Implement synchronization, thread-local storage, callbacks, exception/unwind behavior and re-entrancy before allowing the game to create worker threads.
7. Keep graphics/audio/input as dedicated subsystem interfaces rather than treating them as ordinary system calls.

## Subsystem mapping and implementation order

| Windows dependency family | Android-side candidate | Main semantic hazards | Gate |
|---|---|---|---|
| KERNEL32 / KERNELBASE / NTDLL | Bionic + NDK, custom guest memory/handle/thread layer | Virtual memory protections, loader semantics, TLS, thread startup, wait objects, SEH/unwind | Blocked on guest ABI/runtime |
| MSVCP140 / VCRUNTIME / UCRT | compatible C/C++ runtime or narrow compatibility layer | C++ ABI, exception model, allocator ownership, locale, CRT startup | Blocked on matching runtime/ABI |
| USER32 / IMM32 / UIAutomationCore | Android Activity, input dispatcher, IME | message pump, window handles, focus, text composition, DPI | Requires game-window/input design |
| DXGI / GDI32 / DWMAPI / OPENGL32 | Vulkan 1.3 + Android surface; possibly ANGLE only if justified | swapchain, formats, synchronization, shader translation, resource lifetime | Blocked on renderer architecture |
| DSOUND / WINMM | AAudio or Oboe | mixing, device changes, latency, streaming callbacks | Requires audio backend |
| WS2_32 / WINHTTP / IPHLPAPI | POSIX sockets + Android network APIs | Winsock error codes, async I/O, DNS, HTTP/TLS behavior | Requires exact symbol inventory |
| ADVAPI32 / CRYPT32 / bcrypt | Android Keystore / BoringSSL / NDK crypto where semantically equivalent | Windows crypto provider and certificate semantics | Security review required |
| SHELL32 / OLE32 / OLEAUT32 | narrow per-symbol adapters only | COM object model, apartments, reference counts, shell integration | No generic replacement |
| SETUPAPI / UxTheme | explicit no-op only if proven nonessential; otherwise unsupported | device enumeration and theme queries | Reachability proof required |

These are candidate mappings, not drop-in equivalents. Android APIs do not automatically reproduce Windows behavior.

## Required implementation sequence

- **3A — Exact import census:** run the host inspector against the real Shipping EXE and export every normal/delay import (DLL, symbol/ordinal, IAT RVA). Include dynamically resolved symbols found by scanning strings and call sites, clearly marked as candidates until confirmed.
- **3B — Reachability and criticality:** identify which imported functions are called on startup, rendering, audio, input, filesystem, networking and shutdown paths. Imports alone do not prove use.
- **3C — ABI contract:** specify guest register mapping, stack alignment, shadow space, volatile/nonvolatile registers, flags, return values, callbacks, exception propagation and ARM64 call thunks.
- **3D — Handle and memory model:** define guest address space, page permissions, allocation/free, file/socket/thread/event handles, TLS and safe lifetime rules.
- **3E — Minimal vertical slice:** implement only the exact startup/file/time/memory functions required to reach one deterministic engine initialization milestone. Unknown or unsupported imports must stop with a clear diagnostic.
- **3F — Platform subsystems:** only after the CPU/runtime proof, add graphics, audio, input and networking one at a time with real-device tests.

## Acceptance criteria

Task 3 is not complete until all of the following are true:

- A machine-readable complete import inventory exists for the actual executable, including delay imports.
- Every imported symbol has an explicit implementation state and owner subsystem.
- The resolver refuses unknown imports and has tests for name, ordinal, delay-load and missing-symbol cases.
- The x64-to-ARM64 call ABI is documented and validated by cross-architecture test fixtures.
- A real startup path reaches a deterministic milestone without fake success returns.
- Android device tests prove handle lifetime, memory protection, TLS and thread behavior.

## Current status

- [x] Subsystem classification model exists in `translator/src/api_requirements.rs`.
- [x] PE mapper inventories normal and delay-load imports and preserves IAT RVAs.
- [x] Focused CLI mode emits a tab-separated per-symbol import census without executing the PE.
- [x] Shared TSV formatter escapes backslashes, tabs, carriage returns and newlines in imported identifiers so unusual PE names cannot corrupt row/column boundaries; regression test added.
- [x] Android folder inspector now includes normal/delay import kind and each symbol's IAT RVA in a bounded TSV report.
- [x] Inspector can print a deterministic per-symbol TSV census (normal/delay kind, DLL!symbol-or-ordinal, family, readiness, IAT RVA); synthetic tests cover unknown imports and repeated symbols at distinct IAT slots. The CLI now also has a focused `imports-tsv <Shipping.exe>` mode, so the import census can be captured without the full instruction report. The Android on-device PE inspector now also emits a bounded TSV section (up to 20,000 records) with import kind, DLL, symbol/ordinal and IAT RVA. This lets the existing phone-side report capture the exact imports without copying the proprietary EXE elsewhere. The new Kotlin path is awaiting CI and a fresh on-device report.
- [ ] Dynamic import/GetProcAddress target inventory confirmed from the actual Shipping EXE (bounded .rdata strings are only candidates, not call-site proof).
- [ ] Guest ABI and call-thunk implementation.
- [ ] Real Windows API replacements.
- [ ] Startup vertical-slice execution on Android.

**Current decision:** task 3A has a repeatable source-level report path, but the actual game-specific census remains pending until the inspector is run against the proprietary EXE. Task 3B onward is not complete. The ABI helper currently models integer argument locations and guest stack bookkeeping only; it is not a callable cross-architecture thunk. The absence of a working x64 guest execution runtime blocks real Win32 replacements and a startup slice. Do not mark task 3 complete or build speculative wrappers.
