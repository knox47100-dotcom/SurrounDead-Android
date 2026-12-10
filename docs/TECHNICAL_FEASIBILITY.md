# Technical feasibility — SurrounDead on Android

**Assessment date:** 2026-12-10  
**Target:** POCO C71, 3 GB physical RAM, Android 15 Go Edition  
**Repository contents:** Android diagnostics shell and read-only Unreal package inspector; no game source or game assets.

## Executive finding

There is no playable native Android port in this repository. The existing Android app is a Kotlin/NDK diagnostics shell. The original SurrounDead Windows installation is a packaged Unreal Engine 5.6 build, not an Android project.

The user has explicitly ruled out developer contact/cooperation and does not want PanPlay, Winlator, Wine/Proton or a generic Windows-game launcher as the product. Those directions are therefore out of scope.

A packaged Windows EXE and Pak/IoStore data cannot be converted into native ARM64 Android code by wrapping them in an APK. A genuine Unreal Android build normally needs an Android-capable Unreal project/build path, game-specific code, plugins, middleware and Android-cooked content. These inputs are not present in the Windows shipping package.

A newly researched independent route is game-specific static recompilation: translating the actual x64 executable to ARM64 and replacing the Windows/graphics/audio/input interfaces with native code. Unofficial Skyrim projects demonstrate this technique for specific game builds, including an x86-64 example, but no evidence yet proves it can handle SurrounDead's UE5.6 executable. See STATIC_RECOMPILATION_RESEARCH.md. This route is not a generic Windows emulator, but it is still a large reverse-engineering and compatibility engineering effort.

## Device constraints

The target POCO C71 has a Unisoc T7250, Mali-G57, Android 15 Go Edition and a 3 GB physical RAM configuration. The target's actual driver/API capabilities and sustained thermal/memory behavior must be measured on-device. Storage-backed memory expansion is not equivalent to physical RAM.

A UE5.6-scale open-world survival game is a severe memory/performance target for this device. No playable performance claim is justified without a real-device test.

## Current repository instrumentation

The Android diagnostics app reports device identity, OS version, available/total memory, low-RAM classification, thermal status, battery temperature and native graphics capabilities where available. Its NDK probe enumerates Vulkan devices and EGL/OpenGL ES renderer details. This is diagnostic instrumentation, not a game engine.

The read-only Unreal package inspector identifies:
- `.uproject` and `.uplugin` descriptors;
- `Build.cs` and `Target.cs` build scripts;
- source-code files and populated `Source` directories;
- Windows executables and Unreal Pak/IoStore containers;
- loose Unreal asset files and Android shared libraries.

The inspector does not extract, modify, rename or delete files. Its output can help establish whether a local folder contains project/source indicators or only a packaged Windows build. It cannot recover a missing project or prove that proprietary assets are usable on Android.

## Feasibility matrix

| Workstream | Status | Meaning |
|---|---|---|
| Android diagnostics shell | Implemented | Not a playable game |
| Native Vulkan/EGL probe | Implemented in repository | Needs physical-device verification |
| Unreal package inventory | Implemented with tests | Read-only structural classification |
| Native UE5.6 Android build of original game | Blocked | Project/source/build inputs absent |
| Generic Windows compatibility runtime | Explicitly out of scope | Not the requested product |
| Game-specific x64-to-ARM64 static recompilation | Initial PE metadata probe implemented | No SurrounDead-specific translation or API coverage proven |\n| Clean-room Android game systems | Not yet implemented | Large independent engineering effort |
| POCO C71 sustained gameplay | Unknown | No valid gameplay build to test |

## Next engineering gates

1. Run the read-only inspector on the user's local copy to determine exactly which files and structures exist.
2. Validate the Android diagnostics APK on the physical POCO C71 and capture actual Vulkan/GLES driver data.
3. Run the in-app PE metadata inventory and identify the exact main executable, machine type and imported DLLs.\n4. Evaluate a game-specific static recompiler and map the Windows/Unreal runtime dependencies.\n5. Build an original-code Vulkan renderer test with non-proprietary assets.
4. Prototype streaming, collision, movement and touch controls as independent Android-native modules.
5. Measure memory, CPU/GPU frame time and thermal behavior before expanding scope.
6. Keep any clean-room prototype clearly distinguished from the original SurrounDead game.

## Release criteria

No APK may be called a SurrounDead port until it demonstrates the original game's actual gameplay, world loading, controls, audio, saving, stability, memory use and sustained performance on the target device. A branded shell, graphics demo or successful CI run is not sufficient.
