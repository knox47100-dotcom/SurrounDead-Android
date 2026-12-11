# Static recompilation research — Windows x64 to Android ARM64

**Date:** 2026-12-10  
**Target game:** SurrounDead, packaged Unreal Engine 5.6 Windows x64 build  
**Target device:** POCO C71, ARM64 / Mali-G57 / 3 GB physical RAM

## Why this research was added

The requested product is one dedicated Android APK that runs the user's original SurrounDead installation without Winlator, PanPlay, a separate Windows launcher, or first-run downloads. The user cited ValDroid/Valheim as the model for a native ARM64 game runtime. ValDroid achieves this because Valheim's game logic is managed C# and can run under Unity's ARM64 Mono; SurrounDead is a native-code Unreal Engine 5.6 AMD64 executable, so its equivalent path would require game-specific static recompilation plus native UE/platform replacements.

Those examples must not be treated as one generic technique:

- The 2011 PC Skyrim Android project documents static recompilation of the x86 executable and selected DLLs to ARM64, replacement implementations for Windows-facing services, SDL2 for Android platform services, and a Direct3D 9-to-Vulkan path. It requires the user's own game data. See https://github.com/ttom795/Skyrim_Android.
- A separate Skyrim Special Edition project documents an x86-64-to-ARM64 static recompilation pipeline and a native Android runtime. See https://github.com/zwaetschge/skyrim-se64-android.
- The Dark Souls Remastered Android example found in public research is based on a Switch-game porting workflow, not proof that the Windows PC executable can be converted by the same process. See https://github.com/aiind/nx2android-android-port.

These projects establish that a native ARM64 port without a general Windows emulator is possible for some specific games. They do not establish that SurrounDead is already supported by any of those toolchains.

## Candidate execution model: game-specific static recompilation

This is now a first-class research path, distinct from:
1. a native Unreal Android build from the original game project; and
2. a bundled Windows compatibility runtime.

A static-recompilation port would need to:

1. Identify the exact Windows x64 executable, build identity, PE sections, imports, delay-load dependencies, and dynamically loaded modules.
2. Translate or lift the executable's x64 machine code into an ARM64-compatible representation.
3. Resolve x64 semantics that differ from ARM64, including flags, atomics, memory ordering, calling conventions, exception/unwind behavior, SIMD and thread behavior.
4. Replace required Windows API and runtime boundaries with native Android implementations or game-specific shims.
5. Recreate or adapt the graphics boundary. The Steam listing specifies DirectX 12 as a system requirement, but the actual RHI and feature usage of this specific build still need verification. A D3D12-to-Vulkan solution suitable for this UE5 build must be proven; a D3D9 solution from Skyrim cannot simply be reused.
6. Recreate required audio, input, file, threading, window, timing, controller, save and platform-service behavior.
7. Confirm Unreal Engine 5.6 runtime modules, plugins, middleware and dynamically loaded code are all covered.
8. Confirm the cooked Pak/IoStore content can be read by the adapted runtime without DRM circumvention or redistribution.
9. Package the translated ARM64 code and legally distributable support code into one APK. Keep the user's original PC installation read-only.
10. Test actual world loading and sustained gameplay on the target phone.

Static recompilation is not the same as placing an EXE in an APK. It is also not a guarantee of a small or fast project: a large UE5 executable can expose extensive runtime and engine dependencies.

## New read-only PE metadata probe

The Android diagnostics app now has an additional PeMetadataInspector component. When the user selects the extracted game directory, it attempts to read metadata from at most the first two .exe files:

- PE machine type (x86, x86-64, ARM64 or unknown), PE32 / PE32+ format and Windows subsystem;
- COFF/DLL characteristics, PE timestamp, ImageBase, SizeOfImage, SizeOfHeaders and entry-point RVA;
- section names, virtual addresses/sizes and raw file ranges;
- names of DLLs and imported symbol names from normal and delay-load import tables;
- approximate `.pdata` runtime-function entry count;
- bounded TLS callback count;
- base-relocation entry counts grouped by relocation type.

It reads only bounded executable headers and import-name strings. The delay-load parser handles both RVA-based descriptors and the legacy VA-based form by checking the descriptor attribute bit and converting addresses relative to ImageBase. It does not execute, unpack, patch, hash, rename, delete or write to the game files. Some Android document providers expose non-seekable descriptors; in that case the probe reports a read failure rather than copying the executable elsewhere.

This is an initial dependency inventory only. PE import tables do not reveal every dynamically loaded module, function lookup, Unreal plugin or runtime dependency.

## Go / no-go gates

| Gate | Evidence required | Status |
|---|---|---|
| Exact PE architecture and imports | On-device report from the user's actual folder | Implemented in code; not yet run on the user's copy |
| Full executable/module dependency map | Static analysis of the EXE and relevant DLLs | Not started |
| x64-to-ARM64 translation coverage | A proven recompiler handling this executable's code patterns | Not established |
| Windows API replacement coverage | Import and runtime dependency audit | Not established |
| Unreal 5.6 graphics path | Actual RHI/shader/backend evidence and Vulkan prototype | Not established |
| Pak/IoStore loading | Read-only format compatibility test | Not established |
| APK size and offline operation | Complete integrated build, no first-run downloads | Not established |
| POCO C71 performance | Real-device gameplay, memory and thermal measurements | Not established |

## Important device constraint

The Steam minimum is 8 GB RAM and DirectX 12 on Windows. The target phone has 3 GB physical RAM and Mali-G57. This is a substantial gap, not an automatic impossibility proof. A real test must measure peak resident memory, shader compilation, GPU driver behavior, CPU frame time, thermal throttling and sustained playability.

## Legal and preservation boundaries

- Use only the user's own game installation as local input.
- Do not commit the EXE, DLLs, Pak/IoStore files, generated proprietary game code or assets to this repository.
- Do not circumvent DRM or encryption.
- Do not alter the original installation; any analysis or conversion must operate read-only or on a separate working copy.
- Do not contact the game developers or rights holders.
- Do not describe the diagnostics APK as a port.
- Do not claim a playable build until it has been tested on the actual target device.

## Current conclusion

Static recompilation is a technically relevant route that better matches the cited Skyrim-style ports than a general Windows emulator. The new PE probe is the first concrete step toward measuring the executable's actual architecture and imported dependencies.

No available evidence yet shows that SurrounDead's UE5.6 Windows x64 executable can be fully recompiled and run on ARM64 Android. The next decision must be based on the PE report and a game-specific proof of concept, not on assumptions from other games.


## External x64 recompiler candidate reviewed (not integrated)

A public Skyrim Special Edition Android project was inspected as a possible technical reference because it documents x86-64 to ARM64 recompilation and publishes its source under MIT. Its source contains:
- A PE32+ reader that inventories sections, imports, relocations, TLS and exception/unwind ranges.
- An x86-64 decoder and control-flow-graph discovery.
- A fail-closed AMD64-to-C translator for a bounded instruction subset.
- A Cranelift-based ARM64 JIT path.
- A substantial Android runtime and Skyrim-specific platform/game shims.

This is **not a turnkey general Windows x64-to-Android converter**. The reviewed AOT lifter explicitly rejects unsupported instruction/control-flow forms; the runtime, imported API implementations, graphics bridge, game data assumptions and many patches are tied to Skyrim SE's exact GOG executable build. The repository's own requirements also target a different game and substantially stronger Android hardware. Its code cannot simply be dropped into this project and expected to run Unreal Engine 5.6.

The MIT license permits reuse subject to preserving its notice, but any future reuse must separately audit all third-party components and their licenses. No SE64 source has been copied into this repository.

### Next proof gates after PE inventory

1. Get the actual SurrounDead Shipping EXE's PE report from the phone-side read-only inspector.
2. Establish whether the executable is AMD64 PE32+, and enumerate normal plus delay-load DLL dependencies.
3. Identify code-section sizes, .pdata coverage, relocations, TLS callbacks and dynamically loaded modules.
4. Compare the executable's x64 instruction/CFG requirements against a candidate translator using a fail-closed coverage report.
5. Only then prototype one bounded function on ARM64 and verify its output against the original x64 function on a separate test host.
6. Audit UE5.6 graphics, audio, threading, memory, file and IoStore boundaries before attempting a game boot.

The PE inspector reports PE headers, section metadata, normal and delay-load DLL imports with bounded symbol names, approximate .pdata entry count, bounded TLS callback count, and base-relocation entry counts by type. RVA conversion now also handles RVAs that point into the PE headers, not only section data. Its delay-load path distinguishes RVA-based and legacy VA-based descriptors/thunk entries as specified by Microsoft. This still does not detect every runtime-loaded DLL, every dynamically resolved function, or prove that any function can be recompiled.


## Graphics backend finding

Steam's published minimum lists DirectX 12, but that alone does not prove which Unreal RHI the shipped build selected at runtime or which shader formats are present in its cooked content. The actual executable and package must be inspected before choosing a graphics bridge.

Epic's current mobile documentation describes an Android Vulkan desktop renderer as experimental and requiring project-level build configuration. This is useful evidence that UE's desktop rendering path can be brought to Vulkan on Android in some projects, but it is not a drop-in conversion for an already packaged Windows game. The project configuration, shader permutations, engine build and source-side packaging controls are absent from the currently identified PC package. See:
- https://dev.epicgames.com/documentation/unreal-engine/using-the-desktop-renderer-on-mobile-in-unreal-engine
- https://dev.epicgames.com/documentation/unreal-engine/mobile-feature-levels-and-rendering-modes-in-unreal-engine

Accordingly, the graphics gate remains **not established**. A DX12-to-Vulkan translation layer or UE Android desktop renderer must not be selected on assumption alone.


## Target GPU compatibility check (Mali-G57)

The POCO C71 manufacturer specification identifies the Unisoc T7250 and Mali-G57 GPU. Epic's UE 5.6 Android support page lists Mali T8xx, G68, G71, G72, G76, G77, G78 and G7xx families, but does not explicitly list Mali-G57. A later UE 5.8 support page lists Mali G5x among compatible families, but that later list cannot be assumed to establish compatibility for this UE 5.6 packaged build.

Therefore, the target GPU is an additional unresolved compatibility risk. Vulkan being exposed by the phone's driver does not by itself mean the game's UE 5.6 renderer, cooked shaders or a PC desktop-renderer translation path will work on it. The native device probe must record actual Vulkan API version, extensions, formats, limits and device name, then a real renderer test is required.

References:
- POCO C71 manufacturer FAQ: https://www.mi.com/my/support/faq/details/KA-559836/
- Epic UE 5.6 Android support: https://dev.epicgames.com/documentation/en-us/unreal-engine/android-support-for-unreal-engine


## Executable-code decoder milestone

A separate Rust crate at `translator/` now uses `iced-x86` to open a local x64 PE image, select executable/text sections, linearly decode instruction bytes, and report mnemonic frequencies, invalid decode count and control-flow instruction count. The crate has four unit tests; its formatting check and tests passed in GitHub Actions. It does not emit ARM64 code.

The current linear sweep is deliberately only an inventory. It can decode embedded data as instructions and does not establish reachability. The next implementation gate is function-boundary and control-flow recovery: use x64 PE runtime-function metadata (where available), validate each range against executable sections, decode function-by-function, and record direct branch/call targets. Only after that can a small translation subset be designed around a defined x64 register, flags, stack and calling-convention model. Any unsupported instruction or unresolved control-flow edge must fail closed.


## Conservative control-flow graph milestone

The Rust inspector now also builds a bounded, conservative basic-block map for each function range recovered from `.pdata`. It records block start/end addresses, instruction counts, and direct-branch/fallthrough successors. The CLI reports aggregate block and edge counts alongside its instruction inventory.

This is an analysis milestone only:
- Direct relative calls and branches are represented when their targets fall inside the decoded function range.
- Conditional branches have both the taken edge and fallthrough edge where the next block exists.
- Returns and unconditional branches terminate fallthrough.
- Indirect calls/branches, jump tables, exception-driven control flow, tail-call inference, overlapping functions, and code-versus-data ambiguity are not resolved.
- The current block builder is not yet a verified translator input and must not be used to emit executable ARM64 code.

A focused unit test covers a conditional branch with two successors and a return terminator. CI must pass before this milestone is considered validated.

## Semantic inventory milestone (x64 memory and flags)

The host-side inspector now supplements mnemonic/control-flow totals with a bounded semantic pass using iced-x86 InstructionInfoFactory and decoded instruction metadata. It counts:
- valid decoded instructions;
- instructions with memory operands and total memory operands;
- RIP-relative memory operands, which matter when relocating x64 code;
- instructions that read or write RFLAGS.

This is still static analysis only. It does not translate instructions, prove that a function is reachable, resolve indirect calls/jump tables, model Windows exception handling, or establish ABI correctness. RIP-relative counts are not a relocation implementation. The function-table path remains bounded to at most 500,000 .pdata entries and 128 MiB of code bytes per section; the current game report's approximately 512,585 .pdata records therefore exceed the present per-run function cap and require a later chunked analysis pass before claiming complete coverage.

### Translation gate

No instruction should be emitted as ARM64 merely because it decodes. A future translator must separately validate operand widths, partial-register behavior, flags, memory ordering, atomic operations, exceptions, stack/unwind semantics, and all branch targets. The semantic inventory is intended to quantify those dependencies before any machine-code generation is attempted.

## Comparative port research — corrected examples (2026-12-10)

The user's Dark Souls comparison is valid evidence that game-specific native Android ports can be built, but the implementation details matter:

- **Bonfire (DS1 / DS2 Scholar)** uses the Xbox 360 releases. Its README states that the games' PowerPC executables are statically recompiled to C++23 and built for ARM64 on ReXGlue; its graphics path is Vulkan. It is not a Windows x64 Unreal executable port. The repository also documents Mali support and brings-your-own-disc packaging. Source: https://github.com/dfdx047/Bonfire
- **dsr-native (Dark Souls Remastered)** uses the Nintendo Switch release and runs its original ARM64 exefs/main code on ARM64 Android. That is a much easier CPU-architecture match than SurrounDead's AMD64 Windows PE. Its README recommends more than 6 GB RAM and describes Mali support as less mature than Snapdragon/Adreno. Source: https://github.com/kvse/dsr-native
- **Skyrim-style PC ports** are the more relevant analogy for SurrounDead because they start from PC x86/x64 binaries and require game-specific recompilation plus platform/API replacements. The existing research above already identifies public Skyrim x64-to-ARM64 work as a reference, but not as a drop-in engine.

### Engineering consequence

Do not copy a Switch/Xbox port's assumptions into this project. SurrounDead requires a PC-AMD64-specific path:

1. Decode and recover the actual executable's reachable AMD64 functions, including indirect control flow and dynamically generated code risks.
2. Generate ARM64 code for the game's real instruction mix, preserving Windows x64 ABI, flags, SIMD, atomics, unwind and TLS semantics.
3. Supply game-specific replacements for imported and dynamically resolved Windows APIs.
4. Recreate the UE 5.6 graphics/audio/input/platform boundary and load the existing cooked content from external storage.
5. Prove one real engine function and one graphics/frame path on ARM64 before scaling translation to the whole executable.

The current translator prototype does not meet step 1 or 2: its README lists a deliberately tiny accepted instruction subset and explicitly rejects SIMD, atomics, exceptions, calls and most addressing modes. Therefore, do not claim that a generic static-recompiler pipeline or a working APK exists yet.

### Device and APK-size reality

The reference DS Remastered port recommends over 6 GB RAM; that is not proof of SurrounDead's minimum, but it highlights how risky the 3 GB POCO C71 target is. Keep the user's 200 MB APK ceiling as a packaging target for the loader/runtime only; game data remains external. The ceiling is not yet verified because the complete runtime and native libraries have not been built.

### Immediate next proof, not another diagnostic APK

The next useful deliverable must be a reproducible host-side coverage report for the actual user-supplied Shipping EXE: total executable ranges, pdata-covered functions, accepted/rejected translator functions by reason, and unresolved imports. This can decide whether the current translator can be extended or whether a different lifting/codegen backend is required. It is not a playable build and must not be labelled as one.


## Task 2 — executable compatibility audit result (2026-12-10)

**Scope:** this closes the static compatibility/feasibility audit of the actual Windows Shipping executable using the user's on-device report. It does not claim that the executable has been translated or that an ARM64 runtime exists.

### Facts established from the user's actual package report

- Main executable: PE32+ Windows GUI, AMD64/x86-64; it is not an ARM64 Android binary.
- Reported SizeOfImage: 172,445,696 bytes.
- Reported .text virtual size: 124,422,716 bytes (about 118.6 MiB).
- Reported .pdata size: 6,151,020 bytes, with approximately 512,585 runtime-function records.
- Two TLS callbacks are present.
- Approximately 1.23 million DIR64 base-relocation entries are present.
- The report identifies 38 imported Windows DLL dependencies, including DXGI, DSOUND, WS2_32, WINMM, KERNEL32, USER32, GDI32, ADVAPI32, SHELL32, OLE32/OLEAUT32, IPHLPAPI, SETUPAPI, DWMAPI, IMM32, UIAutomationCore, CRYPT32, WINHTTP, OPENGL32, MSVCP140, VCRUNTIME, UCRT, bcrypt, UxTheme and other runtime/system libraries.
- The package contains Windows DLL/EXE files but no Android ARM64 .so runtime libraries and no Unreal project/source tree (.uproject, .uplugin, Source, Build.cs or Target.cs).

### What the repository's current analyzer can and cannot do

- pe_image::map_pe64_image can validate/map PE32+ sections into an RVA-indexed analysis buffer, apply supported base relocations (including DIR64), and enumerate normal/delay imports. It does not bind imports to Android functions or execute the mapped image.
- The host inspector inventories .pdata functions, decodes x64 instructions, builds a preliminary basic-block graph, counts memory/RIP-relative/flags usage and attempts the deliberately bounded ARM64 translator on each bounded function.
- The translator currently accepts only a small subset: selected register/immediate/memory MOV forms, LEA forms, NOP/RET, selected register logical operations (AND/OR/XOR), TEST, register ADD/SUB/CMP, and direct in-function JMP/Jcc forms whose conditions and ranges are supported. It rejects unsupported operand forms, most SIMD/vector operations, atomics, indirect calls/jumps, external branch targets, most memory addressing forms, Windows ABI transitions, and many other x64 instructions. This is a research subset, not a whole-program recompiler.
- The executable report says the current code-size and function-count limits (128 MiB per code section and 600,000 .pdata records) are nominally large enough for the supplied approximate .text and .pdata sizes. That only means the analyzer's limits need not truncate this target by size; it does not establish successful decode or translation coverage.
- The exact accepted-function percentage, instruction mix, SIMD/atomic prevalence, unresolved import-symbol count and reachable-code coverage remain **unmeasured**. The user supplied a device inventory summary, not the complete host-inspector translation-coverage report, and the proprietary EXE is not present in this public repository. We will not fabricate those numbers or upload the executable to the repo.

### Compatibility decision

**NO-GO for direct execution of the Windows EXE on ARM64 with the current translator.** The executable is AMD64 Windows code, the translator is only a small fail-closed subset, and required Windows services, TLS callbacks, unwind/exception handling, dynamic module loading, graphics/audio APIs and Unreal runtime dependencies are not implemented. There is no Android-native game runtime to receive translated code.

The audit itself is complete: it establishes the architecture mismatch, the scale of the binary, the major dependency families and why the current code cannot run it. The implementation gate is not passed. To change this decision, a future proof must produce a complete function-level translation coverage report from the actual EXE and then demonstrate a real engine function executing under a correct ARM64 ABI/runtime; a static inventory alone cannot do that.

### Task 2 exit criteria

- [x] Confirm exact executable architecture and PE format from the actual device report.
- [x] Record code image, .text, .pdata, TLS callback and relocation scale.
- [x] Record imported Windows dependency families and absence of Android game libraries/source.
- [x] Compare those facts against the current translator and PE-loader capabilities.
- [x] Make an explicit go/no-go decision without inventing a coverage percentage.
- [ ] Full per-function translation acceptance report from the proprietary EXE (not available in this session).
- [ ] Execute translated game code with correct ABI, TLS, unwind and API runtime (not implemented).

**Result:** Task 2's compatibility audit is complete with a NO-GO for the current direct x64-to-ARM64 execution path. This does not make the game playable and does not close the separate runtime implementation tasks.
