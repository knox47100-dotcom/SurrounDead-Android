> **SUPERSEDED — 2026-12-10:** This Box64/Wine Windows-compatibility route is not the requested product architecture. The user explicitly requires a native ARM64 Android game runtime, not a Winlator-like Windows execution environment. Keep this file only as historical research; do not make Box64/Wine the main project path or claim it satisfies the requirement.

# Internal Windows x64 runtime — architecture decision record

**Date:** 2026-12-10  
**Status:** architecture selected for investigation; no runtime implementation or game launch is claimed.

## Product constraint

Deliver one dedicated Android APK for the user's own SurrounDead installation. The APK may contain a game-specific compatibility runtime internally, but must not expose a generic desktop/container launcher or require the user to install another app. The original game folder remains external and read-only. No proprietary game binaries/assets are copied into this repository.

## Decision: investigate an embedded compatibility stack, not a hand-written Win32 clone

The current custom PE mapper and small x64-to-AArch64 instruction encoder are not a viable route to a complete Unreal Engine 5.6 runtime. The next credible route to evaluate is:

1. **Android ARM64 host app** — owns the activity, SAF permission, surface, lifecycle, touch/controller input, audio output and process supervision.
2. **Android/Bionic compatibility environment (preferred candidate)** — investigate a Wine x86-64 build linked directly against Android Bionic, avoiding a full glibc rootfs if it proves stable. Keep any compatibility files private to the app; no second user-facing launcher.
3. **Box64 Android ARM64** — translates x86-64 Linux user-space code to ARM64. It does not by itself execute a Windows PE executable.
4. **Wine x86-64 for Bionic** — provides the Windows API/loader environment and runs the game's Windows PE modules through Box64. A PE image mapper in this repository is not a replacement for Wine. A separate glibc/proot route remains fallback only if Bionic Wine cannot meet the needed APIs.
5. **Graphics translation** — if the game actually requires D3D12, evaluate VKD3D-Proton (D3D12-to-Vulkan); DXVK alone is for D3D9/10/11 and is not a D3D12 substitute. The exact Unreal RHI and cooked shader formats must be verified first.
6. **Audio/input/window integration** — route Wine/guest audio and input to Android-native backends; preserve focus, lifecycle, controller and touch behavior.
7. **Unreal/game compatibility** — verify the actual UE 5.6 startup path, required Windows APIs, runtime-loaded DLLs, shader model, middleware, save paths and Pak/IoStore access. Do not invent fake-success API stubs.

This architecture is conceptually similar to the component combination used by Android Windows-compatibility projects, but the intended product remains a dedicated SurrounDead app with no generic desktop/container UI.

## Why the previous custom loader is not enough

The current Rust code can inspect/map PE sections, plan relocations/import bindings, and encode a very small x64 instruction subset. It lacks a complete x64 CPU translator/JIT, Windows process/loader semantics, callable Win32 APIs, full ABI/SIMD/atomics, TLS, exception/unwind handling, dynamic DLL loading and Unreal platform integration. The Android native PE preparation screen only copies PE sections into a buffer and stops before execution. It must not be presented as a runtime.

## Hard feasibility gates — stop if any fail

### R0 — legal and source provenance
- Audit licenses/notices for every bundled component and transitive dependency.
- Do not redistribute Wine/Box64/VKD3D or other binaries until license and packaging obligations are reviewed.
- Do not include game EXE/DLL/PAK files or extracted proprietary assets in the APK/repository.

### R1 — Android host feasibility
- Demonstrate a minimal ARM64 native app can start and supervise the required userspace processes on Android 15 without root.
- Validate executable-memory, process, filesystem, signal, socket and shared-memory constraints under Android SELinux.
- Do not assume a conventional Linux desktop rootfs can be copied into an APK and run unchanged on Android.

### R2 — CPU + Windows loader
- Build a reproducible ARM64-hosted Box64/Wine runtime.
- Run a tiny self-authored x86-64 Windows test executable through the integrated APK.
- Prove DLL loading, threads, TLS, exceptions, memory protection, callbacks, file I/O and shutdown.
- Only then attempt the proprietary game executable.

### R3 — graphics
- Obtain actual game RHI and shader-format evidence from the user's existing installation without modifying it.
- Prove D3D12 feature coverage through the selected VKD3D/Vulkan path on Mali-G57, including required Vulkan extensions/features and shader model.
- If the path requires unsupported driver features or unavailable shader formats, mark the game path no-go rather than silently substituting a renderer.

### R4 — Unreal vertical slice
- Launch the real game to its first stable title/menu screen.
- Demonstrate working input, audio, file access, Pak/IoStore reads, shader compilation/cache and clean shutdown.
- Capture logs and memory/CPU/GPU measurements.

### R5 — POCO C71 viability
- The target has 2,788 MB physical RAM and Android reports low-memory state. The Windows game's published minimum is 8 GB RAM.
- Measure peak process PSS, native allocations, graphics memory, frame pacing, thermals and sustained stability. Do not assume storage-backed memory extension is equivalent to RAM.
- If the runtime cannot keep enough headroom for the game, stop rather than label a crash-prone demo playable.

## Packaging constraints

The earlier under-300-MB APK target is provisional and may conflict with bundling a Windows compatibility stack. First measure the minimum legally distributable runtime footprint. Keep the user's large game assets external; do not redownload them. No first-run network downloads are part of the desired product.

## Immediate engineering sequence

1. Freeze the custom PE execution path as research-only; retain useful parsers/tests.
2. Audit upstream Box64, Wine and VKD3D build requirements and licenses for ARM64/Android integration.
3. Create a reproducible native dependency build in CI, starting with one component at a time; do not bundle unverified prebuilt binaries.
4. Build an internal runtime smoke test with a self-authored Windows x64 program (window, thread, file read, audio test, shutdown) before opening SurrounDead.
5. Test Vulkan/D3D12 capability on the Mali-G57 separately.
6. Integrate the game only after CPU, Win32 and graphics gates pass.

## References reviewed

- Box64 Wine guidance: https://github.com/ptitSeb/box64/blob/main/docs/WINE.md
- Box64 source: https://github.com/ptitSeb/box64
- Wine compatibility-layer overview: https://www.winehq.org/
- Winlator component overview (reference only; not a dependency or user-facing app): https://www.winlator.org/
- VKD3D-Proton: https://github.com/HansKristian-Work/vkd3d-proton
- DXVK: https://github.com/doitsujin/dxvk

## Current conclusion

This is the only currently identified practical route worth a bounded proof-of-concept investigation with the supplied Windows-only game package. It is not yet implemented. No engine, Windows API runtime, D3D12 renderer or playable SurrounDead APK is claimed by this document.

## Box64 Android build proof started

Upstream Box64's current CMake project explicitly exposes an Android target and an ARM64 dynamic recompiler configuration. Its own Wine guide confirms the architectural boundary: x86-64 Wine runs Windows x64 applications, while Box64 translates the x86-64 Linux Wine process; Box64 is not itself a Windows PE loader.

A pinned-source CI workflow has now been added at `.github/workflows/box64-android.yml`:
- Upstream Box64 commit: `f95d1e60230879be8e02d018d09b8f169208ff2e`.
- Target: Android `arm64-v8a`, API 26+, NDK 27.2.12479018.
- Intended output: ARM64 Box64 executable plus its MIT license and exact source commit.
- Run: https://github.com/knox47100-dotcom/SurrounDead-Android/actions/runs/48642733704

**Current status at this update:** the workflow has passed runner setup and is installing Android NDK/CMake. Box64 has not yet compiled; no artifact or device execution is claimed. Even a successful Box64 build is only the CPU translation component. Wine, a compatible userspace, D3D12/Vulkan, and Unreal/game integration remain outstanding.


## New runtime build work — 2026-12-10

### Box64 Android build

The first Box64 CI attempt reached compilation but failed in upstream `threads.c`: Android Bionic does not expose four pthread attribute/protocol calls in the generic branch (`pthread_attr_getinheritsched`, `pthread_attr_setinheritsched`, `pthread_mutexattr_getprotocol`, `pthread_mutexattr_setprotocol`). The build configuration was corrected to enable upstream's `TERMUX=ON` Android compatibility branch while retaining `ANDROID=ON`. A second pinned build is running:

- Corrected Box64 run: https://github.com/knox47100-dotcom/SurrounDead-Android/actions/runs/48643134965
- Corrected source configuration: `-DANDROID=ON -DTERMUX=ON -DARM64=ON`.
- Status at this update: NDK and CMake installed, source fetched, configuration passed, compilation running. No Box64 artifact is yet verified.

### Wine x86_64 for Android Bionic

A reproducible CI pipeline was added at `.github/workflows/wine-android.yml`. It builds an Android/Bionic x86_64 Wine runtime using the pinned CachyOS Wine tree and the published GameNative-derived Android patch/build recipe, including userspace ntsync. It checks for the x86_64 Wine loader and Unix DLLs, verifies the Android linker dependency, packages the Wine runtime with source provenance and notices, and uploads it as a temporary CI artifact.

- Wine build run: https://github.com/knox47100-dotcom/SurrounDead-Android/actions/runs/48643285388
- Pinned CachyOS Wine: `2ce6b44caa66a56ec99c7826ae564c088abc1b9f`.
- Pinned Android Wine recipe: `b59978fbf2254d62449034732dc8788af67c1464`.
- Pinned userspace ntsync: `7ce6435e5979b1cb5341aa4b299f31e8937fe121`.
- Status at this update: runner preparation is running; compilation has not started and no artifact exists.

The upstream Android Wine recipe reports a device test on one high-end Snapdragon device, but explicitly says other games, devices, audio and graphics remain untested. This is a build recipe, not proof that it works on the POCO C71 or with SurrounDead. Wine's own license is LGPL-2.1-or-later; the full notices and source provenance must travel with any package.

### Mali graphics candidate

A current community PanVK driver project lists Mali-G57/Valhall support and documents a D3D12 path using vkd3d-proton with its wrapper. This is a candidate for a later device-specific test, not a verified result for this phone. The exact Mali-G57 variant, kernel kbase interface, Vulkan extensions/features and actual SurrounDead RHI/shader format must be measured on-device before selecting it. References:
- https://github.com/FristOneRR/FristOneRR-Panvk-Driver
- https://github.com/leegao/compat_layer

### Next proof required (still blocking a playable APK)

1. Finish both CI builds and verify the uploaded artifacts and hashes.
2. Integrate Box64 and Bionic Wine into the existing dedicated Android host app's private runtime storage, with SAF access to the user's existing game folder.
3. Add a self-authored Windows x64 smoke executable and prove it launches through the APK; verify process creation, loader, DLL imports, TLS, threads, file I/O and clean shutdown.
4. Add a graphics probe using the device's real Vulkan driver and vkd3d-proton; record D3D12 feature results.
5. Inspect the user's existing game folder for the actual RHI/shader metadata, then attempt the title-screen vertical slice only if the previous gates pass.

No step above is complete merely because its CI workflow was added. No playable game APK is claimed.
