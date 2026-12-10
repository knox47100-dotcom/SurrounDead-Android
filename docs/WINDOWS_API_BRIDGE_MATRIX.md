# Windows API bridge inventory

Status: static import classification only. This document does not claim that any Windows API is implemented on Android.

## Why this exists

The PE inventory found imports from multiple Windows subsystems. A CPU translator alone cannot run the executable: every imported symbol that is reached at runtime needs a correct implementation or a compatible system library, and calls must cross the Windows x64 ABI into Android's AAPCS64 ABI safely.

The Rust module `translator/src/api_requirements.rs` groups imports by subsystem and assigns a coarse readiness label. It never manufactures function addresses or resolves imports.

## Current families

| Family | Examples / DLL families | Current assessment |
|---|---|---|
| Graphics | D3D/DXGI, OpenGL32, GDI32, DWMAPI, Vulkan | Unsupported as a game renderer; requires API-specific translation and shader/resource work |
| Audio | XAudio, DirectSound, wave/midi imports from WinMM | Requires audio subsystem and device lifecycle |
| Input | User32, XInput, DirectInput, IMM32, UIAutomationCore, SetupAPI, WinMM joystick | Requires Android touch/controller/input mapping; UI automation is not a substitute |
| Network | WS2_32, WinHTTP, WinINet, IPHLPAPI | Requires socket/network semantics and policy integration |
| Security | BCrypt, Crypt32, security/token imports | Requires careful cryptographic and token semantics; never stub with success |
| Registry | Reg* imports from Advapi32 or core APIs | Requires a deliberate virtual registry or compatibility layer |
| Runtime / COM | OLE32, OLEAUT32, COMBase, MSVCP, VCRuntime, UCRT | Requires COM and compiler-runtime compatibility; names alone do not prove behavior |
| Virtual memory | VirtualAlloc/Free/Protect, map/unmap | Android primitives may help, but Windows reservation, commitment and protection semantics differ |
| Heap / memory | Heap*, allocation and protection primitives | Requires allocator semantics and ownership/lifetime correctness |
| Threads / synchronization | CreateThread, TLS, mutexes, critical sections, waits | Requires thread lifecycle, scheduling, synchronization and TLS correctness |
| File system / directory | CreateFile, ReadFile, WriteFile, FindFirst/Next, directory APIs | Requires Windows path, handle, sharing and error semantics over the external game folder |
| Dynamic libraries | LoadLibrary, GetProcAddress | Requires PE/DLL dependency loading and dynamic symbol resolution |
| Process / environment / time | Process, command line, environment, timers and counters | Requires process model and consistent clock/environment behavior |
| Unknown | Unclassified names or ordinals | Must remain unresolved until identified |

## Readiness labels

- `AndroidPrimitivePossible`: a low-level Android/Linux primitive may exist. This is not a working bridge and does not establish semantic equivalence.
- `RequiresSubsystem`: a larger compatibility subsystem is needed.
- `UnsupportedOrUnsafe`: do not bind automatically. It needs a dedicated design and validation.

## New classification coverage

The current static classifier explicitly recognizes OpenGL32, GDI32 and DWMAPI as graphics-related; IPHLPAPI as networking; Reg* imports as registry; OLE/COM and Microsoft C/C++ runtime DLLs as runtime; IMM32, UIAutomationCore and SetupAPI as input/device-related; and WinMM wave/midi, joystick and timing symbols separately.

## What remains unimplemented

- No real Windows API bridge functions are registered.
- No imported function address is fabricated.
- No Windows handle table, virtual registry, COM runtime, socket layer, input layer or audio layer exists.
- No ABI trampoline marshals floating-point/vector arguments, variadic calls, callbacks, exceptions or guest stack state.
- Static import classification does not discover every API loaded dynamically with LoadLibrary/GetProcAddress.
- Static imports do not prove which functions are reached during startup or gameplay.

## Next evidence required

1. Re-run the inspector on the actual Shipping executable and export the complete symbol-level report.
2. Preserve DLL + exact symbol/ordinal + import type (normal/delay) + IAT RVA.
3. Add dynamic-load discovery only through bounded static analysis first; do not execute the EXE.
4. Prioritize imports by exact symbol counts and call-site reachability evidence, not by generic Windows API lists.
5. Implement one narrowly scoped subsystem only after its semantics, callers and tests are specified.
6. Keep graphics and runtime execution blocked until CPU, ABI, memory, threading and API dependencies have independent proof-of-concept tests.

A complete Windows compatibility layer is a major runtime project. The present classifier is an inventory aid, not an emulator and not a playable port.

## Bounded dynamic-loader string probe

The Rust inspector now scans up to the first 32 MiB of the PE `.rdata` section for known loader/symbol-resolution names in ASCII and UTF-16LE: LoadLibraryA/W and Ex variants, GetProcAddress, GetModuleHandleA/W, LdrLoadDll, LdrGetProcedureAddress and AddDllDirectory. It reports section-relative offsets and caps matches per encoding.

This is only a static string hint. It can miss strings outside the scanned window or constructed at runtime, and it can report unused strings. It does not prove a call site, recover dynamically requested DLL names, resolve symbols, or execute code. A future step should correlate these hints with disassembly and import/call references before prioritizing any bridge.

## Normal vs delay-load imports

The import-readiness report now accepts both PE normal imports and delay-load imports separately. Each record retains its kind and IAT RVA, so a symbol imported lazily is not silently omitted from the bridge inventory or merged with a normal import at a different IAT slot. Exact duplicate records of the same kind and IAT slot are deduplicated.

This still covers only static PE import descriptors. It does not discover every runtime-generated DLL or symbol request.
