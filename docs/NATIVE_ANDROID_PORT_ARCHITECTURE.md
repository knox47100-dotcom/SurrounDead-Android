# Native Android port architecture for SurrounDead

**Date:** 2026-12-10  
**Status:** selected target architecture; feasibility is blocked by missing game source / Android build inputs. No native runtime or playable APK is claimed.

## 1. Non-negotiable product requirement

Build one dedicated Android APK for the original SurrounDead game. The game must execute on an ARM64 Android-native engine/runtime. Do not make Winlator, Wine, Box64, a Linux desktop, or a generic Windows emulator the user-facing or core execution path. The user selects their existing game-data folder through Android SAF; original files remain external and read-only. The app has its own SurrounDead interface, controls and lifecycle.

## 2. What ValDroid actually does — and what it does not do

ValDroid is a useful architecture reference, but it is not a generic engine that can load any Windows game:
- It uses the Linux build of Valheim, not the Windows executable.
- Its native mode uses a Unity Android player matching the game's Unity version, an ARM64 Unity Mono runtime, and an integration bridge (il2mono) to load the game's managed C# code and game data.
- It does not translate arbitrary Windows PE executables into native Android games. Its old Box64 mode is a separate fallback, not the native mode.

Reference: https://github.com/udarmolota/ValDroid

## 3. Why SurrounDead is materially harder

The inspected SurrounDead package is a Windows-only Unreal Engine 5 game:
- The supplied folder contains a Windows x64 PE executable, Windows DLLs and Unreal Pak data.
- The supplied inventory found no .uproject, Unreal Source tree, Build.cs, Target.cs, Android .so libraries, or Android-cooked game build.
- The Windows executable contains a large native x64 code image and UE runtime dependencies. This is not a managed C# game assembly that can be loaded into ARM64 Mono.
- Unreal Pak files are cooked game content, not the game engine or its native gameplay code. Putting Windows Paks into an Android APK does not make them Android-compatible.

The user inventory is the evidence for the local folder; no original assets are copied into this repository.

## 4. Native architecture target

Preferred route, if the required source inputs become available:

1. **Android ARM64 application shell:** Kotlin/Java activity, SAF folder permission, lifecycle, touch/gamepad input, audio focus and app-private storage.
2. **Unreal Engine Android runtime:** use a matching Unreal Engine 5 branch/version with Android ARM64 support, Vulkan renderer and Android platform layer. This is a native engine build, not a Windows compatibility layer.
3. **Game module:** compile the actual SurrounDead native game code for arm64-v8a. Required C++ modules, plugins and third-party libraries must have Android-compatible sources/builds.
4. **Android asset cook:** assets must be cooked for Android/ARM64 and the selected mobile RHI/texture formats. Existing Windows Pak files can only be reused if a format/content audit proves each required asset is platform-independent and compatible; platform-specific shaders and binaries must be rebuilt.
5. **Game integration:** connect the native game runtime to Android lifecycle, input, audio, filesystem/save paths, networking and permissions.
6. **POCO C71 optimization:** profile memory, CPU/GPU load, shader variants, texture formats, render scale, thermal throttling and frame pacing before declaring playability.

## 5. Feasibility gates — in order

### N0 — Obtain a native-buildable game target (hard blocker)
At least one must be available:
- the legitimate SurrounDead Unreal project and source code, including the exact engine branch and required plugin sources; or
- an official/authorized Android or ARM64 build target; or
- a separately proven native recompilation/reimplementation project that recreates the required game logic without relying on the Windows executable.

A Windows EXE + PAK alone does not satisfy N0. If none of these inputs exist, a faithful native port cannot be completed merely by writing an Android launcher or embedding the Unreal engine.

### N1 — Engine compatibility
Build a minimal ARM64 Android Unreal app with the exact engine branch and verify Vulkan surface, input, audio, filesystem, lifecycle and clean shutdown on Android 15.

### N2 — Game-code compatibility
Compile and link the actual game modules and plugins for Android ARM64. Resolve every unsupported Windows-only dependency with a real Android implementation. No fake stubs.

### N3 — Asset compatibility
Prove that the existing game data can be read and that Android-specific shaders, textures, materials and cooked assets are available. Re-cook from source where needed; never claim a Windows Pak is automatically portable.

### N4 — First real game scene
Boot the actual SurrounDead game to a stable menu and then a playable scene, with working input, audio, save/load and shutdown.

### N5 — POCO C71 viability
The supplied device report shows approximately 2.8 GB total RAM and Android low-memory state. The game's published Windows minimum is 8 GB. This is a major risk. Measure peak PSS, native allocations, GPU memory, frame pacing, thermals and sustained gameplay. Do not promise that it will run.

## 6. Routes explicitly not selected

- **Box64 + Wine + VKD3D:** Windows compatibility/emulation route; does not meet the user's native-engine requirement. Preserve previous work as historical research only.
- **Handwritten PE loader / partial x64 translator:** insufficient to execute UE5 or its Windows platform services; research only.
- **Generic Unreal engine APK with the Windows Pak copied in:** invalid; engine binaries, game code and cooked assets are platform/version-specific.
- **A new game clone in another engine:** not the original SurrounDead and therefore outside scope.

## 7. Immediate engineering work

1. Freeze the Box64/Wine workflows as non-target experiments; do not spend further project effort compiling that stack for the requested deliverable.
2. Audit the existing repository for any already available game source, native modules, Android build outputs or authorized source references. Current inventory says none were found.
3. Establish the exact SurrounDead UE version/branch and the actual Windows build's RHI/shader requirements from local metadata and public official information.
4. Investigate whether any legitimate source/build inputs exist. Do not invent a native Android target from the Windows EXE.
5. If N0 cannot be satisfied, report the blocker clearly rather than generating another diagnostic APK or falsely claiming a port.

## 8. Definition of done

The project is not complete until the dedicated APK itself starts the native ARM64 SurrounDead game, reaches gameplay, accepts touch/gamepad input, outputs audio, reads the selected game data, saves/loads, and runs stably on the POCO C71. A launcher, diagnostic screen, engine demo, or successful CI compile alone is not a playable port.
