# SurrounDead Shipping PE inventory — user device report

**Captured:** 2026-12-10  
**Input:** user-provided read-only inventory from the original local game folder  
**Target:** POCO C71, Android 15, ARM64, Mali-G57, 2,788 MiB physical RAM  
**Preservation:** metadata only; no game binaries or proprietary assets stored here.

## Package classification
- 272 documents examined, 66 folders, 0 read errors.
- Packaged Windows build present; Unreal project descriptor, plugin descriptor, Build.cs, Target.cs and Source directory absent.
- Android native .so absent; two .pak files; no IoStore containers detected.
- 30 DLLs and 8 EXEs in the scanned package.

This is a packaged Windows distribution, not an Android-ready Unreal project.

## Main Shipping executable
SurrounDead-Win64-Shipping.exe:

| Field | Reported value |
|---|---:|
| Format / machine | PE32+ / AMD64 |
| SizeOfImage | 172,445,696 bytes |
| Entry point RVA | 0x7556410 |
| Executable .text virtual size | 124,422,716 bytes |
| .pdata virtual size | 6,151,020 bytes |
| Approximate .pdata function records | 512,585 |
| TLS callbacks | 2 |
| Normal imported DLLs | 38 |
| Delay-load imports | 0 reported |
| Base relocations | 1,234,218 type-10; 2,502 type-0 |

The smaller SurrounDead.exe is AMD64 PE32+, but its 200,704-byte image and six imports identify it as a small bootstrap/launcher candidate, not the main game image.

## Dependency groups exposed by imports
- Graphics/window: DXGI, USER32, GDI32 and OPENGL32/WGL entry points.
- Audio: DSOUND and WINMM.
- Networking: WS2_32 and IPHLPAPI.
- Windows process/runtime: KERNEL32, synchronization, virtual memory, process/thread and file APIs.
- C++ runtime: MSVCP140, VCRUNTIME140 and VCRUNTIME140_1.
- Platform/security/UI services: ADVAPI32, SHELL32, OLE32/OLEAUT32, CRYPT32, WINHTTP, IMM32, UIAutomationCore, DWMAPI, SETUPAPI, UxTheme, bcrypt and API-set CRT libraries.

Import-table presence does not prove every imported API is used on the gameplay path. The table also does not reveal all runtime-loaded modules or functions resolved through GetProcAddress.

## Engineering consequences
1. The .pdata table exceeds the research tool's previous 500,000-function per-run cap by 12,585 records. Analysis must be chunked or the cap safely raised; silent truncation invalidates coverage claims.
2. The .text section is about 118.6 MiB, while the full image is about 164.4 MiB. This is far beyond the current translator's tiny accepted instruction subset.
3. A complete AMD64 execution path must account for Windows x64 ABI, RFLAGS, SIMD, atomics, exceptions/unwind, TLS, indirect control flow and dynamically resolved APIs. Current prototype coverage is insufficient.
4. WGL/OpenGL32 imports do not establish the Unreal runtime's selected RHI. DXGI imports do not prove the exact Direct3D feature set. Runtime/log/config/shader evidence is still required.
5. Android Vulkan 1.3 and Mali-G57 do not supply a D3D12-to-Vulkan bridge or UE 5.6 cooked Android shaders.
6. The 3 GB device profile is a severe constraint. Stable gameplay or 30 FPS cannot be claimed without a real renderer and on-device profiling.

## Immediate implementation order
- [ ] Update PE analysis to process all 512,585 .pdata records in bounded chunks and report exact processed/skipped counts.
- [ ] Add an import classification report with unresolved API-set/runtime dependencies explicitly listed.
- [ ] Extend the decoder to produce a fail-closed per-function coverage summary; linear-sweep decoding is not proof of reachable code.
- [ ] Add explicit counters for SIMD, atomics, indirect branches/calls, RIP-relative operands, flags, exception/unwind and unsupported instruction families.
- [ ] Build a tiny ARM64 execution test harness for isolated, verified functions before attempting whole-image translation.
- [ ] Separately establish Unreal RHI, cooked shader formats, audio backend and Pak reader compatibility.

## Current honest status
This inventory is a meaningful input to engineering, but it is not evidence that the executable can already run on ARM64. No playable APK is produced by this report. Original game files remain user-owned and unmodified.