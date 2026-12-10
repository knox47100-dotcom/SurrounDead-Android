# Technical feasibility — SurrounDead on Android

**Assessment date:** 2026-12-09  
**Target:** POCO C71, 3 GB physical RAM, Android 15 Go Edition  
**Target game:** SurrounDead Windows release; repository does not contain the game or its source.

## Executive decision

A native Android port is **not currently demonstrated and cannot be produced from this repository alone**. The current project is an Android Kotlin/Gradle bootstrap with JNI/C++ EGL/OpenGL ES and Vulkan capability probes; it still does not contain Unreal Engine or the game. A native Unreal Android package for this exact game requires an Android-capable Unreal project/build path for SurrounDead, including the game's game-specific code, plugins, middleware, configuration and legally usable assets. A Windows shipping executable is not converted into an Android game by changing its manifest, ABI filter or Gradle settings.

The most credible native route is cooperation/access from the game's developer or rights holder to an Android-capable UE 5.6 project and its required dependencies. Without that, the alternative research track is Windows compatibility/translation on Android; that is a separate experiment, not a native port, and has severe CPU, GPU, RAM and driver risks.

## Confirmed target-device facts

POCO's official specifications identify the POCO C71 as:
- UNISOC T7250 (also identified in some regional support material by platform code UMS9230E);
- 2 × Cortex-A75 up to 1.8 GHz plus 6 × Cortex-A55 up to 1.6 GHz;
- 64-bit CPU;
- Mali-G57 GPU;
- 3 GB or 4 GB LPDDR4X variants, with 64 GB or 128 GB eMMC 5.1 storage;
- Android 15 Go Edition;
- 1640 × 720 display.

Official sources:
- https://www.mi.com/global/product/poco-c71/specs/
- https://www.mi.com/latin-es/product/poco-c71/specs/
- https://www.mi.com/es/support/faq/details/KA-818281/

Memory expansion/"extended RAM" uses storage and is not equivalent to physical RAM. All planning must use the 3 GB physical configuration and leave headroom for Android Go, graphics drivers, system services and thermal constraints.

## Engine facts

The game's project documentation and public release information identify Unreal Engine 5.6 after the game's 0.8 engine update. Epic's UE 5.6 Android setup documentation lists this toolchain baseline:
- Android Studio Koala 2024.1.2;
- Android SDK/API 34;
- Android NDK r27c;
- Build-tools 34.0.0;
- OpenJDK 21.0.3;
- minimum install API 26.

Epic's listed Android GPU families include Mali T8xx, G68, G71, G72, G76, G77, G78 and G7xx families, as well as specified Adreno, PowerVR and Xclipse families. The POCO C71's Mali-G57 is **not explicitly named in that list**. Do not infer support from the similar-looking model names. Exact GPU driver/API capabilities remain an open device-specific gate.

Epic lists OpenGL ES 3.2 and Vulkan 1.1 (on Android 10+ with compatible drivers) as supported graphics APIs. This is engine-level support, not proof that this phone's driver exposes all required features.

Reference:
- https://dev.epicgames.com/documentation/unreal-engine/android-support-for-unreal-engine?lang=en-US

## Published PC baseline

The Steam store page currently lists SurrounDead's minimum PC requirements as Windows 10 64-bit, Intel i5, 8 GB RAM, 2 GB graphics memory and DirectX 12. These are PC requirements, not a direct Android requirement, but they show that the target phone has a very small memory and compute envelope compared with the supported PC baseline.

Reference:
- https://store.steampowered.com/app/1645820/SurrounDead/

## New compatibility evidence: SteamOS and Proton

SteamDB currently marks SurrounDead as Playable on SteamOS and recommends Proton 11.0-2. The same configuration page identifies the Windows install folder (`SurrounDead`), launch executable (`SurrounDead.exe`), and experimental `-force -d3d11` / `-force -vulkan` options. The depot contains the main x64 executable at `SurrounDead/Binaries/Win64/SurrounDead-Win64-Shipping.exe` and is about 1.87 GiB installed.

PanPlay 1.3.1 bundles Proton 11.0-2 arm64ec, so the Proton version is a useful match. SteamOS compatibility is still an x86-64 Linux / different GPU result; it does not prove the ARM64EC/FEX/PanVK stack will run the game on Mali-G57. The game depot also contains NVIDIA/DirectML/Streamline plugin binaries, which are another game-specific compatibility risk on Mali.

References:
- https://steamdb.info/app/1645820/config/
- https://steamdb.info/depot/1645821/apps/
- https://steamdb.info/app/1645820/depots/

## Repository instrumentation added

The Android research app now probes the graphics stack through native EGL/OpenGL ES and Vulkan calls using the NDK. Its refresh action also captures OS-reported available RAM, low-RAM-device classification, Android thermal status and battery temperature; these are snapshots, not sustained-load measurements. It records EGL and GL vendor/renderer/version strings, GL/EGL extension lists, Vulkan loader version, enumerated physical-device names/vendor IDs, device API and raw driver versions, memory heaps, queue-family capabilities, selected hardware limits, device-extension lists, core shader-feature flags and ASTC/ETC2/BC3/BC7 texture-format support. The Android PackageManager feature flags remain as a second, independent capability signal. This is useful for identifying the actual Mali implementation and driver, but it does not prove UE 5.6 compatibility or game performance.

The CI build pins Android NDK r27c (27.2.12479018) and CMake 3.22.1 for the native probe. GitHub Actions run #133 succeeded for the v0.3.0 dashboard/icon revision. The resulting 1,828,028-byte ARM64 debug APK was inspected: it contains an ELF64 AArch64 `libdeviceprobe.so` linked against `libvulkan.so`, `libEGL.so` and `libGLESv3.so`; the APK archive integrity check passed. This verifies compilation and ARM64 packaging, not runtime behavior on the POCO C71. The app remains a research dashboard/diagnostic shell, not the game.

## Critical renderer-path distinction

Unreal Engine's Android Mobile Renderer is a separate rendering path with simplified/performance-oriented implementations of many desktop features. Epic documents Android Vulkan as a high-end renderer for specific GPU/device profiles; its desktop renderer on Android Vulkan is still marked Experimental. A PC game built around desktop rendering cannot be assumed to package unchanged and behave correctly on the Android Mobile Renderer. Game-specific materials, shaders, post-processing, lighting, plugins and platform code may require substantial adaptation. Reducing graphics settings alone does not perform that conversion.

References:
- https://dev.epicgames.com/documentation/unreal-engine/mobile-feature-levels-and-rendering-modes-in-unreal-engine?lang=en-US
- https://dev.epicgames.com/documentation/unreal-engine/using-the-android-vulkan-mobile-renderer-in-unreal-engine?lang=en-US
- https://dev.epicgames.com/documentation/unreal-engine/customizing-device-profiles-and-scalability-in-unreal-engine-projects-for-android

## Feasibility matrix

| Workstream | Current finding | Gate |
|---|---|---|
| Android shell | Kotlin app plus JNI/C++ Vulkan enumerator | Verify CI APK build and device report |
| ARM64 packaging | Gradle ABI filter is arm64-v8a | Verify produced APK metadata |
| UE 5.6 Android build | UE supports Android, but its mobile renderer differs from desktop; Android desktop renderer is Experimental | Requires project/source, renderer-path adaptation and compatible plugins |
| Mali-G57 graphics | Not explicitly named in Epic's supported GPU list; Arm documents Vulkan API support for Mali-G57 architecture | Inspect actual device Vulkan report and run UE device test |
| 3 GB physical RAM | Far below the game's published 8 GB PC minimum | Measure real Android runtime peak; no assumptions |
| Windows executable reuse | Not a native Android port | Separate compatibility-layer experiment |
| Game content/legal rights | Proprietary game absent from repo | Developer permission / authorized build inputs |

## Recommended architecture tracks

### Track A — native Android port (preferred if rights-holder cooperation is possible)
1. Obtain a legally authorized UE 5.6 project/build path for the title.
2. Inventory all plugins, middleware, platform SDKs, native libraries and Windows-only dependencies.
3. Build an untouched Android development package for ARM64 first.
4. Resolve compile/link/package blockers before visual optimization.
5. Profile memory, CPU, GPU, thermal behavior and loading peaks on representative devices.
6. Only then attempt a 3 GB configuration with reduced content budgets.

### PanPlay source baseline

The leading runtime candidate is **PanPlay 1.3.1** from the `apps/panvk-launcher` directory in `zenithblue-oss/panvk-kbase-android`. Its source includes Wine/Proton, FEX, DXVK, VKD3D-Proton, a built-in X server, PanVK and the per-game graphics API / MangoHud / logging UI. The release reports Mali-G57 testing on Lenovo TB336FU; that is same GPU family, not the POCO C71.

Important source/build facts:
- Source is pinned in our CI reference job to commit `cf70e02b918e1864cbcd746a7fefa57b96c673ce`.
- Its build uses Gradle 9.5.0, Android Gradle Plugin 9.3.2, compileSdk 36 and NDK 29.0.14206865.
- It intentionally uses targetSdk 28 because newer target SDK W^X restrictions block execution of Wine binaries from app-private storage. This is a sideload-oriented runtime, not a normal Play Store target.
- The PanVK binary is pinned by SHA-256 and is downloaded separately by CI.
- Our CI run #146 successfully built a **download-only reference APK** with `-PbundleComponents=false`. The APK is 90,257,760 bytes and contains the ARM64 PanVK driver library (`libvulkan_panfrost.so`, about 34.85 MB) plus the PanPlay app/native shell. It deliberately omits the Wine/Proton/FEX/DXVK/VKD3D/rootfs component bundles and is not ready to run games. This proves the PanPlay source and PanVK packaging can be built in our CI, not that SurrounDead runs on the C71.
- The standalone `zenithblue-oss/panplay` repository contains an older source snapshot; use the current `apps/panvk-launcher` source in the PanVK monorepo when evaluating v1.3.1.

The PanPlay runtime is a strong base candidate, but exact C71 firmware support, memory viability, full component provenance and distribution terms must be verified before we adopt or redistribute it. PanPlay documents a shortcut-launch intent that is ignored unless its app is debuggable; that is not a stable production API. The likely integration path is a source fork of the PanPlay app, with this repository's device probe incorporated into its diagnostics.

References:
- https://github.com/zenithblue-oss/panvk-kbase-android/tree/main/apps/panvk-launcher
- https://github.com/zenithblue-oss/panplay/releases/tag/panplay-v1.3.1
- https://github.com/zenithblue-oss/panvk-kbase-android/releases/tag/panvk-kbase-v26.3.1

### Track B — Windows compatibility experiment (fallback, not a native port)
1. Use a legally owned Windows game installation inside a Windows compatibility container; do not package game files in this repository.
2. Evaluate **PanPlay v1.3.1** as the leading runtime foundation instead of implementing Wine/Proton, FEX, the X server, DXVK and Vulkan integration from scratch. PanPlay already provides per-game render API selection, Direct3D feature-level tests, MangoHud and session logs. Its release reports Mali-G57 testing on a Lenovo TB336FU, but not the POCO C71.
3. The PanPlay release bundles PanVK 26.3.1 and uses Wine/Proton + FEX + DXVK/VKD3D. The separate FristOneRR PanVK 3.7.0 + Wrapper 3.1.0 path is another candidate for Mali-G57 D3D11. The POCO C71's stock r49p1 driver has a public Vulkan validation record, but that record contains no game benchmark.
4. Start with the game's experimental DirectX 11 mode (`-force -d3d11`) and DXVK. Test PanPlay's detected/selected API, GPU identity and D3D11 feature levels. Keep the game's `-force -vulkan` mode as a separate Unreal Vulkan RHI experiment; test D3D12/VKD3D last.
5. Treat a boot-to-menu result as an experiment only; assess world loading, save/load, controls, audio, stability and sustained gameplay separately.
6. Do not redistribute game binaries or modified proprietary files.

#### Specific risk for SurrounDead
The Steam store lists DirectX 12 in the game's minimum PC requirements, but SteamDB also records experimental DirectX 11 and Vulkan launch options. This gives the compatibility research two alternatives worth testing before giving up on the Windows path. It does **not** prove that the installed build works with those modes under Wine/Android.

Winlator uses Wine with Box86/Box64 to run Windows applications on Android. Community-maintained Mali variants describe Vortek/PanVK paths and some Mali-G57 support for D3D9–D3D11 translation, but reports are inconsistent; some builds explicitly warn that Direct3D 12/VKD3D titles do not work on their Mali configurations. A Mali-G57-specific community fork is not proof that this UE 5.6 game will run.

The Windows compatibility path therefore has several simultaneous risks:
- x86_64 CPU translation on the T7250;
- D3D11/Vulkan translation and Mali driver compatibility;
- whether the game's experimental Vulkan RHI works through Wine's Vulkan loader;
- UE 5.6 desktop renderer requirements;
- only 3 GB physical RAM versus the game's published 8 GB PC minimum;
- sustained heat and memory pressure.

No reliable public test confirming SurrounDead running in PanPlay/Winlator on Mali-G57 was found. SteamOS Proton Playable status and the matching Proton 11.0-2 version improve the Windows compatibility rationale, but do not validate ARM64/FEX or Mali graphics. PanPlay's built-in PanVK tests on another Mali-G57 device and its D3D11 feature-level tests make it the strongest reusable runtime foundation found so far. The POCO C71's exact firmware, PanVK kbase compatibility and 3 GB memory budget remain unverified. Test D3D11 + DXVK first, the game's Vulkan RHI separately, and D3D12 last. This is not a promised workaround.

References:
- https://store.steampowered.com/app/1645820/SurrounDead/
- https://steamdb.info/app/1645820/config/
- https://steamcommunity.com/app/1645820/discussions/1/506208224013197978/
- https://www.winlator.org/
- https://github.com/zenithblue-oss/panplay
- https://github.com/zenithblue-oss/panplay/releases/tag/panplay-v1.3.1
- https://github.com/FristOneRR/FristOneRR-Panvk-Driver
- https://github.com/GunaCharanTeja/WinlatorMali
- https://fauxvkdb.canonspike.com/report/3820
- https://dxvk.dev/android/

### Track C — Android bootstrap and instrumentation (current repository scope)
Continue improving the clean Android shell, CI, device capability reporting and test harness while Tracks A/B are investigated. Do not label this work as a playable port.

## Hard stop conditions

Stop claiming native-port progress if:
- no legally authorized Android-capable UE project/build path exists;
- essential game plugins or middleware are Windows-only and have no replacement;
- Mali-G57 driver/API support blocks the renderer;
- measured memory peaks exceed practical device headroom and cannot be reduced;
- CPU/GPU performance or sustained thermals prevent playable frame pacing.

A hard stop on this device does not invalidate the research; it produces a documented feasibility result.

### SurrounDead-branded PanPlay fork build

CI run #174 successfully applied the SurrounDead identity and first game-profile patch to the pinned PanPlay source and built the alpha APK. The inspected APK is 90,242,233 bytes, SHA-256 `cf47b2049b641a5c9c2edc260902975c217acf329734c4bfec5afe8b92d05497`. Its binary Android manifest identifies package `org.surroundead.android`; it includes AArch64 `libpanvklauncher.so`, `libwinlator.so` and the 34.85 MB AArch64 PanVK driver. The APK archive integrity test passed.

The fork applies the survival-beacon launcher icon, dark/amber Material 3 palette, Spanish navigation labels and a SurrounDead game-import profile that pre-fills `-force -d3d11`, 30 FPS and 1280×720, with DXVK selected for the initial test. The profile is explicitly labelled unverified. This build still uses `-PbundleComponents=false`, so it does not include FEX, DXVK, VKD3D, audio or rootfs runtime bundles; it is an interface/runtime shell, not a playable SurrounDead APK.

### Component-bundled runtime fork build

CI run #184 successfully built and inspected the SurrounDead-branded PanPlay fork with eight runtime component archives included. The APK is 111,334,853 bytes, SHA-256 `03bb918cc915558b587eb276452e15f91ebbd658799674f2f085588bddec66e6`. Its binary manifest identifies package `org.surroundead.android`; it contains eight `.wcp` archives (FEX 2609.1, DXVK 3.1.1-5, VKD3D-Proton 3.0.1, Box64 0.4.5, PulseAudio 17.0, ALSA 1.2.16.1, Mesa-Zink 26.2.4 and MangoHud 0.8.4), `components-NOTICE.txt`, and the AArch64 PanVK driver. APK archive integrity passed. The rootfs and Proton archives are not bundled and remain downloads from their upstream catalog URLs.

This is the first component-complete compatibility-runtime shell, not yet a ready-to-play SurrounDead build: rootfs and Proton still need to be installed, the user must supply their own game files, and the runtime has not been tested on the physical POCO C71.
