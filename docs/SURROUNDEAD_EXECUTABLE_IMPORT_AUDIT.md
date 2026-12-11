# SurrounDead main executable import audit

## Input examined

- File: `SurrounDead-Win64-Shipping.exe`
- Format: PE32+ / AMD64 (`0x8664`)
- File size: 168,432,128 bytes (about 160.6 MiB)
- PE sections: 9
- Optional-header size: 240 bytes
- PE signature: valid

The analysis was performed from bounded file reads on the user's device. The executable itself is not checked into this repository.

## Normal import inventory

The executable's normal import directory contains 38 DLL names. The user's staged inspection identified:

- Windows core/UI: `KERNEL32.dll` (266 symbols), `USER32.dll` (145), `GDI32.dll` (34), `ADVAPI32.dll` (29), `SHELL32.dll` (5), `ole32.dll` (15), `OLEAUT32.dll` (5), `dwmapi.dll` (4), `UxTheme.dll` (1), `IMM32.dll` (12), `UIAutomationCore.DLL` (5), `SETUPAPI.dll` (7), and `api-ms-win-core-synch-l1-2-0.dll` (2).
- Graphics: `dxgi.dll` (2) and `OPENGL32.dll` (6).
- Audio: `DSOUND.dll` (6 ordinal imports) and `WINMM.dll` (3).
- Networking: `WS2_32.dll` (43) and `WINHTTP.dll` (2), plus `IPHLPAPI.DLL` (5).
- Security/crypto: `CRYPT32.dll` (12) and `bcrypt.dll` (1), plus crypto services in `ADVAPI32.dll`.
- C++ runtime: `MSVCP140.dll` (122 decorated C++ symbols), `VCRUNTIME140.dll` (27), and `VCRUNTIME140_1.dll` (1).
- Universal CRT API-set DLLs: heap (10), convert (18), math (56), string (39), stdio (48), utility (6), runtime (32), locale (3), environment (4), conio (1), filesystem (9), time (8), and multibyte (2).

The first staged command also identified all 38 DLL names. The later output is a partial symbol listing for selected libraries; it is not a complete export/ABI contract.

## Delay-load inventory

The delay-import directory names 14 libraries:

- `XINPUT1_4.dll`
- `libvorbis_64.dll`
- `libvorbisfile_64.dll`
- `d3d12.dll`
- `d3d11.dll`
- `GFSDK_Aftermath_Lib.x64.dll`
- `XAudio2_9Redist.dll`
- `steam_api64.dll`
- `DirectML.dll`
- `dbghelp.dll`
- `MFPlat.DLL`
- `SHLWAPI.dll`
- `MFReadWrite.dll`
- `MF.dll`

The device-side diagnostic script printed zero symbols for these delay-load records because it read the wrong descriptor field for the import-name table. **Those zeroes are not evidence of empty delay imports.** The repository's Rust delay-import parser remains the authoritative parser and must be exercised against the actual executable before this inventory is considered complete.

## Implementation added from the observed imports

The Win32 import bridge now recognizes the observed Universal CRT API-set contracts and VCRUNTIME DLL aliases for its implemented subset. The checked guest runtime now includes process-heap-backed `malloc`, `calloc`, `realloc`, and `free` services, plus bounded secure string copy/append and ASCII case-insensitive comparison services:

- `strcpy_s`, `wcscpy_s`, `strcat_s`
- `_stricmp`, `_wcsicmp`, `_strnicmp`
- `_strdup`/`strdup` and `_wcsdup`/`wcsdup`, allocated from the process guest heap
- XMM-register-aware scalar math subset: `sin/sinf`, `cos/cosf`, `sqrt/sqrtf`, `fabs/fabsf`, `log/logf`, `exp/expf`, `pow/powf`, `acos/acosf`, `asin/asinf`, `tan/tanf`, `atan/atanf`, `logb/logbf`, `modff`, and `_finite`

These are deliberately limited implementations, not a claim of complete MSVC/UCRT compatibility. Unsupported symbols still fail closed; do not silently bind unimplemented APIs to dummy stubs.

## Remaining Block 4 acceptance requirements

Block 4 is **not closed** by this audit. Closure still requires:

1. Run the repository parser against the actual game EXE and all game DLLs; report every normal and delay import by DLL, name/ordinal, and IAT slot.
2. Resolve the full dependency closure and prove every import either maps to a tested guest service or a loaded guest DLL export.
3. Complete the missing Windows file, synchronization, process/thread, registry, shell, COM, crypto, graphics-context and audio service coverage actually required by the executable.
4. Implement and test the MSVC C++ ABI/runtime and x64 exception/unwind/SEH behavior required by the real binary.
5. Exercise the loader, TLS/DllMain lifecycle, import dispatch, thread startup, and x64 execution together using the original executable and its shipped DLLs.
6. Pass host tests and Android ARM64 build/tests. A passing unit-test suite alone does not establish that the game boots or is playable.

The next stage can consume this audit directly; no further broad device-side diagnostic dump is needed unless a specific parser discrepancy is found.


## PE exception-directory integration added (2026-12-11)

The PE32+ mapper now reads data-directory index 3 (IMAGE_DIRECTORY_ENTRY_EXCEPTION), validates the directory bounds and 12-byte RUNTIME_FUNCTION table, rejects truncated/invalid/overlapping/out-of-image records, and exposes the validated entries as `PeImage.runtime_functions`. Synthetic tests cover a valid x64 runtime-function record and a malformed directory. This is metadata extraction and validation only: the mapper does not yet automatically register these records in the process unwind registry, and it does not provide full Windows SEH/C++ exception dispatch.

Code commit: `e50ed4747ff58dfff670da0d18243a044ce6a34b`. CI is running; do not mark this change validated until its workflows complete.


## Dependency-closure unwind registration

The transactional module-set loader now pre-maps each supplied PE during its preflight pass, reuses that mapped image for TLS-template extraction, and registers every nonempty validated x64 runtime-function table in a process-set-owned GuestUnwindRegistry before any module pages are committed. The registry is returned in LoadedGuestModuleSet.unwind_registry. This prevents a module set from reaching its mapped state with malformed .pdata/.xdata metadata and makes the validated unwind index available to the next execution integration step.

This was initially only metadata registration. Later commits connected RtlLookupFunctionEntry and added a partial RtlVirtualUnwind guest ABI bridge with Windows x64 CONTEXT serialization. This still is not complete exception support: language-handler execution, ContextPointers/HistoryTable, exact prologue/epilogue behavior, SEH dispatch, and the MSVC C++ exception personality remain unimplemented. CI for code commit e4f332799d0bc92bfa40603683be12f021bbc447 must pass before treating the change as validated.


## Runtime unwind supervisor API (2026-12-11)

The validated guest unwind registry now exposes an RtlLookupFunctionEntry-style lookup returning a copied RUNTIME_FUNCTION and guest image base, plus a supervisor-side RtlVirtualUnwind-style operation that restores supported integer and nonvolatile XMM state transactionally and reports the registered language-handler metadata. The guest execution layer exposes unwind_guest_thread_with_registry so the process-owned registry returned by dependency loading can be consumed by the execution supervisor. Subsequent commits connected RtlLookupFunctionEntry to its imported-call ABI and implemented a partial RtlVirtualUnwind ABI bridge over the Windows x64 CONTEXT layout. Handler execution is not implemented; ContextPointers and HistoryTable are ignored; prologue/epilogue edge behavior is not fully modeled; and SEH / MSVC C++ personality dispatch remain unimplemented.

The change is covered by tests for function lookup, XMM restoration, handler metadata, and execution-layer consumption. Code commits: 7cad5c7f4a1e4231989df0f355774d90d1e08355 and 122f67f43acd6342320268bc6c84039db0c1d781.


## RtlVirtualUnwind imported ABI bridge (2026-12-11)

The ntdll import resolver now recognizes RtlVirtualUnwind. Its service bridge consumes the Windows x64 register/stack argument layout, validates ImageBase and the guest RUNTIME_FUNCTION pointer against the registered unwind table, reads and writes the SDK x64 CONTEXT layout, restores the supported integer/XMM state, and writes the establisher frame. This is a partial ABI connection, not complete Windows unwinding: ContextPointers and HistoryTable are not processed, exact epilogue/prologue corner cases are not covered, and returned language-handler addresses are not dispatched. The new focused ABI regression test and the translator/Android CI are required to pass before validation.


### Unwind follow-up: handler data, frame base and epilogues (2026-12-11)

The unwind parser now retains the language-handler-data RVA after the handler pointer, and the registry exposes its guest address for a future dispatcher context. SAVE_NONVOL and SAVE_XMM128 restores now use the fixed frame base when a frame register is active, and establisher-frame calculation observes when UWOP_SET_FPREG has executed. RtlVirtualUnwind suppresses language handlers inside the prologue and simulates common x64 epilogue suffixes (ADD/LEA RSP, POP, RET/RET n, direct/register/memory JMP); unsupported cases fail closed. This remains partial: ContextPointers, complete version-2 epilogue scopes, full SEH dispatch and MSVC C++ exception handling are not implemented. The latest changes still require passing CI.


## MSVC x64 SEH metadata follow-up (2026-12-11)

The guest unwind module now has a bounded parser for the x64 MSVC scope-table records referenced by `__C_specific_handler` language-handler data. It validates the count, byte bounds, protected RVA ranges, filter funclet addresses and continuation targets against the owning `RUNTIME_FUNCTION`, and distinguishes filter funclets from termination/finally funclets. Catch-all behavior is determined by a filter's runtime return value and is not inferred from the table. This makes the metadata inspectable without trusting arbitrary RVAs.

This does **not** implement `__C_specific_handler`: there is no exception search/dispatch state machine, guest funclet invocation, filter result handling, continuation, or unwind pass. The import must remain unresolved rather than being mapped to a no-op. C++ `__CxxFrameHandler3/4` and `_CxxThrowException` remain unsupported. The translator's ARM64 output is still not the execution path used by the process dispatcher; current process startup uses the bounded interpreter subset, while the isolated Unicorn x64 experiment is not an Android ARM64 execution integration. Therefore no original EXE/DLL execution claim is made.


## Import support audit API (2026-12-11)

`audit_import_support` now reports deterministic, deduplicated supported and unsupported import keys without creating thunks. `audit_image_import_support` combines normal and delay-load import lists, so delay-loaded DLLs are included in the dependency audit rather than being treated as implicitly optional. The strict `Win32ImportRegistry::build` path remains fail-closed for any unsupported symbol. This report is an allowlist comparison only; it does not resolve forwarded exports, API-set contracts not explicitly mapped, or the transitive imports of guest DLLs. The original EXE and shipped DLLs still need to be parsed together to establish the actual runtime closure.

### PE-loader audit entry point (2026-12-11)

The guest PE loader now exposes `audit_pe_image_import_support(&PeImage)`, returning the normal-import count, delay-import count, and the combined built-in Win32 allowlist report. This connects the import audit to the parsed PE image model without mapping pages, rewriting IAT entries, or manufacturing thunks. Unsupported entries may still be resolved by a separately registered guest DLL export; the report intentionally describes only built-in bridge coverage. A parser-level regression test verifies both import tables are included and that the source IAT bytes remain unchanged. This is not yet an audit of the original SurrounDead executable and its full shipped-DLL dependency graph.
