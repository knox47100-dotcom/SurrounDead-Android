# SurrounDead complete main-EXE import inventory review

## Scope and totals

Source: the user's `surroundead_imports_completos.txt`, generated from the original `SurrounDead-Win64-Shipping.exe` using pefile's normal and delay import directories.

- Normal imports: **996 symbols across 38 DLLs**.
- Delay imports: **112 symbols across 14 DLLs**.
- Total inventory: **1,108 import entries across 52 DLL records**.
- This is the main executable's import table only. It does not yet include imports from dependent game DLLs.

## Normal import counts

| DLL | Symbols |
|---|---:|
| KERNEL32.dll | 266 |
| USER32.dll | 145 |
| MSVCP140.dll | 122 |
| api-ms-win-crt-math-l1-1-0.dll | 56 |
| api-ms-win-crt-stdio-l1-1-0.dll | 48 |
| WS2_32.dll | 43 |
| api-ms-win-crt-string-l1-1-0.dll | 39 |
| GDI32.dll | 34 |
| api-ms-win-crt-runtime-l1-1-0.dll | 32 |
| ADVAPI32.dll | 29 |
| VCRUNTIME140.dll | 27 |
| api-ms-win-crt-convert-l1-1-0.dll | 18 |
| ole32.dll | 15 |
| IMM32.dll | 12 |
| CRYPT32.dll | 12 |
| api-ms-win-crt-heap-l1-1-0.dll | 10 |
| api-ms-win-crt-filesystem-l1-1-0.dll | 9 |
| api-ms-win-crt-time-l1-1-0.dll | 8 |
| SETUPAPI.dll | 7 |
| DSOUND.dll | 6 |
| OPENGL32.dll | 6 |
| api-ms-win-crt-utility-l1-1-0.dll | 6 |
| OLEAUT32.dll | 5 |
| SHELL32.dll | 5 |
| IPHLPAPI.DLL | 5 |
| UIAutomationCore.DLL | 5 |
| dwmapi.dll | 4 |
| api-ms-win-crt-locale-l1-1-0.dll | 3 |
| WINMM.dll | 3 |
| dxgi.dll | 2 |
| WINHTTP.dll | 2 |
| api-ms-win-core-synch-l1-2-0.dll | 2 |
| api-ms-win-crt-environment-l1-1-0.dll | 4 |
| api-ms-win-crt-conio-l1-1-0.dll | 1 |
| api-ms-win-crt-multibyte-l1-1-0.dll | 2 |
| VCRUNTIME140_1.dll | 1 |
| bcrypt.dll | 1 |
| UxTheme.dll | 1 |

## Delay-load counts

| DLL | Symbols |
|---|---:|
| GFSDK_Aftermath_Lib.x64.dll | 24 |
| dbghelp.dll | 19 |
| MFPlat.DLL | 15 |
| steam_api64.dll | 14 |
| libvorbis_64.dll | 10 |
| libvorbisfile_64.dll | 10 |
| MF.dll | 8 |
| d3d12.dll | 4 |
| XINPUT1_4.dll | 2 |
| SHLWAPI.dll | 2 |
| d3d11.dll | 1 |
| XAudio2_9Redist.dll | 1 |
| DirectML.dll | 1 |
| MFReadWrite.dll | 1 |

## Findings that affect Block 4

1. The import resolver in `translator/src/win32_imports.rs` currently has a deliberately small allowlist: a subset of KERNEL32/KERNELBASE, a subset of UCRT/VCRUNTIME aliases, and selected NTDLL memory routines. It does **not** cover the bulk of the 266 KERNEL32 imports, the 145 USER32 imports, or the 122 decorated MSVCP140 imports.
2. The KERNEL32 list includes file/path APIs, process and thread creation/control, synchronization, TLS/FLS, resources, locale, console, pipes, virtual memory, and unwind/exception routines. These must be implemented by semantic groups with ABI-accurate tests, not by success-returning stubs.
3. The MSVCP140 symbols are decorated C++ ABI exports/imports, mainly iostream/streambuf/locale/facet, mutex/condition-variable/thread, exception and error helpers. Treating them as plain C functions is invalid. A compatible subset must preserve object layout, calling convention, virtual dispatch and exception behavior.
4. The EXE directly imports `RtlVirtualUnwind`, `RtlLookupFunctionEntry`, `__C_specific_handler`, `__CxxFrameHandler3`, `__CxxFrameHandler4`, `_CxxThrowException`, and related runtime helpers. x64 unwind metadata and SEH/C++ exception handling are therefore first-class Block 4 requirements.
5. The delay table is material: XInput, Vorbis/VorbisFile, D3D11/12, XAudio2, Steam, DirectML, NVIDIA Aftermath, DbgHelp and Media Foundation are explicitly named. Delay-load resolution and failure policy must be tested; a DLL name in the table does not prove the library is present or required on the Android path.
6. Several imports are by ordinal (including DSOUND and some delay-loaded libraries). The resolver must preserve ordinal identity and only bind an ordinal when its exact ABI/export is known.
7. A main-EXE inventory is not the full dependency closure. The same extraction must later be run over the shipped DLLs that the loader actually loads.

## Recommended implementation order

1. **Parser and resolver correctness:** run the Rust PE parser on this exact EXE; compare every normal/delay descriptor, symbol name or ordinal, hint, and IAT slot with this inventory. Keep unsupported imports fail-closed.
2. **x64 runtime correctness:** implement and test PE exception directory parsing, `RtlLookupFunctionEntry`, `RtlVirtualUnwind`, context capture, language-specific handlers, and the required C++ exception ABI.
3. **Foundational KERNEL32 groups:** file/path + handles; synchronization; thread/TLS/FLS; process/module/resource; locale/time/environment; console/pipe; remaining memory APIs. Tests must verify guest memory effects, handles, error codes and concurrency semantics.
4. **MSVCP140/UCRT:** implement the exact imported decorated symbols in dependency order, backed by explicit ABI/object-layout tests. Do not treat all 122 as interchangeable stream calls.
5. **USER32/GDI32/window integration:** map the window/message/input/display surface onto Android's native activity/input lifecycle where feasible; classify desktop-only calls and establish which are reached at startup.
6. **External delay-loaded libraries:** resolve only the libraries required on the Android path. Prioritize Vorbis/audio, XInput/input mapping, Steam behavior, and the selected graphics backend; defer crash-dump/telemetry/media components only after proving they are optional.
7. **Full dependency closure and integrated run:** enumerate imports of every loaded game DLL, run loader + TLS/DllMain + import dispatch + threads + x64 execution against the real binaries, then Android ARM64 build and device validation.

## Acceptance status

Block 4 remains **open**. The inventory provides the exact main-EXE names and counts, but does not prove that all imports are implemented, that every delay-loaded library is available, or that the original executable can execute. Closure requires the integrated tests and Android validation above.


## Resolver coverage snapshot (source audit, 2026-12-11)

The complete 1,216-line user inventory was compared against the current `resolve_import` allowlist in `translator/src/win32_imports.rs`:

- Normal imports in the inventory: **996**.
- Exact named imports currently matched by the allowlist: **69**.
  - `KERNEL32.dll`: 18
  - `VCRUNTIME140.dll`: 5
  - UCRT heap API set: 4
  - UCRT math API set: 24
  - UCRT string API set: 18
- Normal imports not matched by the current allowlist: **927**. This is a resolver coverage count, not a claim that all 927 must be implemented as Win32 services: some may be resolved from guest DLL exports, while others may be desktop-only or optional. Each must be classified with dependency and call-path evidence.
- Delay imports: **112** across 14 DLLs. They are not included in the 69 normal-import matches and still require exact delay-load resolver coverage and runtime reachability classification.

The largest immediate gaps are the remaining KERNEL32 (248), USER32 (145), MSVCP140 (122), CRT stdio (48), WS2_32 (43), GDI32 (34), CRT runtime (32), ADVAPI32 (29), VCRUNTIME140 remaining (22), CRT convert (18), and CRT string remaining (21). No blanket success stubs are acceptable.

## Latest validation for the bounded UCRT string extension

The code extension for `wcscat_s`, `strncpy`, `wcsncpy`, and `strncpy_s` was tested on commit `f832f841f335f32525324c10e4c9cc027a68c5ea`:

- x64 instruction inspector run `48814223799`: **success**, 366 tests passed, 0 failed.
- Android JNI run `48814223875`: **success**, Rust translator tests and Android JNI library build passed.
- Native port research run `48814223746`: **success**, Android ARM64 compilation and host translator tests passed; Unreal package inspector check passed.

These are host/CI compilation and unit-test results. They do not constitute a real game EXE boot, full dependency closure, graphics/audio integration, or device playability.


### Resolver snapshot after additional CRT string services

After adding `strncat`, `strcspn`, `strspn`, `strpbrk`, and `_wcsnicmp`, the source allowlist contains five more exact mappings from the main EXE's import list. The prior snapshot (69 matched / 927 unmatched) is superseded by **74 matched / 922 unmatched normal imports**. The new total is a static name-to-service match only; CI for the newest commit `006d658092fc1a62a5cfe0fa22d4f5dc192ac81a` is pending (Android/JNI run `48815686875`, with x64/native runs for the immediately preceding code revision queued). The 112 delay imports remain separately unresolved/classification-pending.


### Resolver snapshot after VCRUNTIME search and CRT character classification

The allowlist now has additional explicit services for six VCRUNTIME string search exports (`strstr`, `strchr`, `strrchr`, `wcsstr`, `wcschr`, `wcsrchr`) and sixteen CRT character classification/case-conversion exports (`isspace`, `isupper`, `isxdigit`, `iscntrl`, `isalnum`, `isdigit`, `isalpha`, `isprint`, `toupper`, `iswupper`, `iswlower`, `iswalnum`, `iswalpha`, `iswspace`, `iswxdigit`, `iswdigit`).

Static name-to-service comparison against the 996 normal imports therefore increases from 74 to **96 matched / 900 unmatched**. The added narrow ctype behavior is ASCII/C-locale oriented; wide classification uses Rust Unicode character predicates and is not a full Windows locale implementation. These are explicit known limitations, not drop-in UCRT equivalence. The newest CI runs for commit `238b56c3d131a44b8bcf82041ee26dd396735a90` are pending: x64 `48817008642`, Android/JNI `48817008636`, native ARM64 `48817008668`.


### Resolver snapshot after expanded CRT math bridge

A further batch adds 22 explicit math services for the exact normal-import names in the executable inventory: `ceil/ceilf`, `floor/floorf`, `trunc/truncf`, `round/roundf`, `log2/log2f`, `log10/log10f`, `sinhf`, `tanhf`, `atan2/atan2f`, `fmod/fmodf`, `copysignf`, `hypot`, `ldexp`, and `lroundf`. The implementations use the Windows x64 floating-point argument/return registers; `ldexp` reads its integer exponent from the second integer argument register, and `lroundf` returns its integer result in RAX.

The static resolver count consequently moves from **96/996 to 118/996 matched**, leaving **878/996 unmatched** by the current Win32 allowlist. This is not a requirement to write 878 generic stubs: guest DLL export resolution and runtime reachability must be assessed before each import is assigned to a native bridge. The **112 delay imports remain a separate inventory** and are not included in the 118 normal-import matches.

CI for the math batch is running on commit `7656d2044399b937e1f78cae3f0b7913c975a169`; do not treat this source change as validated until Android/JNI, x64 inspector, and native ARM64 workflows finish successfully. No real-game boot or playable APK is implied.


### CI update for the expanded math batch

The resolver regression test now includes all 22 added math imports. On the follow-up test commit `d587f2d74edaa7b8e1511d1dff054ed1ae4d3c78`, the x64 instruction inspector workflow completed successfully. The Unreal package inspector job also completed successfully. Android/JNI translator tests and native ARM64 compilation/tests were still running at the latest status check; their result is not yet known.
