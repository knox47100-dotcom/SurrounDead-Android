# SurrounDead-Android

Experimental Android ARM64 feasibility and device-probe project targeting the POCO C71.

> **Status: research/bootstrap only.** The Android research app builds in GitHub Actions. It does not yet run SurrounDead and is not a playable port.

## Goal

Investigate whether the original SurrounDead game can lawfully and technically run on Android ARM64, prioritizing the POCO C71 with 3 GB physical RAM. Reduced resolution and graphics quality are acceptable; replacing the original game with a clone is not the goal.

The repository preserves a native Android app and adds a device capability report, engineering assessments, a beginner-first interface and CI packaging. It does not contain Unreal Engine or the proprietary game.

## Important technical facts

- Public release information identifies SurrounDead as an Unreal Engine 5.6 title after its 0.8 engine update.
- POCO's official C71 specification lists UNISOC T7250, 64-bit CPU, Mali-G57 GPU, 3 GB/4 GB LPDDR4X configurations, and Android 15 Go Edition.
- A public POCO C71 Vulkan validation record identifies the stock Mali-G57 driver as r49p1. It is a baseline graphics validation, not a game benchmark.
- PanPlay 1.3.1 from `zenithblue-oss/panvk-kbase-android/apps/panvk-launcher` is the leading reusable Windows-compatibility runtime candidate: Wine/Proton, FEX, DXVK, VKD3D-Proton, built-in X server and PanVK. Its release reports Mali-G57 testing on a Lenovo tablet, not the exact POCO C71.
- FristOneRR PanVK 3.7.0 is an alternative Mali-G57 driver candidate; it documents DXVK 2.7–3.x with FristOneRR Wrapper 3.1.0 for Direct3D 11. The exact POCO C71 firmware is not on its supported-device list.
- A separate Winlator Mali fork documents Vortek configurations for Mali-G57 / driver 49.x with DXVK and WineD3D.
- Winlator Mali 1.2.1 is its final release; the developer says work has moved to DXML, a separate Mali-focused Direct3D project that is not yet a verified dependency for this project.
- Epic's UE 5.6 Android documentation lists SDK 34, NDK r27c, Build-tools 34.0.0 and OpenJDK 21.0.3 as its Android toolchain baseline.
- Epic's documented Android GPU family list does not explicitly name Mali-G57. Actual device-driver/API compatibility is an open gate.
- SteamDB marks SurrounDead as Playable on SteamOS and recommends Proton 11.0-2. PanPlay bundles Proton 11.0-2 arm64ec, a useful version match but not proof of ARM64/Mali compatibility. The Windows depot uses `SurrounDead.exe` and `SurrounDead/Binaries/Win64/SurrounDead-Win64-Shipping.exe`, and occupies about 1.87 GiB installed.
- Steam lists 8 GB RAM as SurrounDead's minimum PC memory requirement. This is not a direct Android requirement, but it is a serious warning for a 3 GB device.

## Repository contents

- `android/`: separate Kotlin ARM64 device-probe companion app (`org.surroundead.android.probe`) with JNI/C++ EGL/OpenGL ES and Vulkan capability reports.
- PanPlay runtime fork: CI checks out a pinned PanVK/PanPlay source revision, applies the SurrounDead package/icon/theme and first D3D11 profile, then builds a download-only alpha shell (`org.surroundead.android`).
- `.github/workflows/android.yml`: GitHub Actions build for the diagnostic APK plus a separate PanPlay 1.3.1 reference build. The branded PanPlay fork's component-bundled build succeeded in CI run #184. Its APK is 111.33 MB (SHA-256 `03bb918cc915558b587eb276452e15f91ebbd658799674f2f085588bddec66e6`) and includes the ARM64 PanVK driver plus eight verified runtime component archives. It applies the SurrounDead icon/theme, Spanish navigation and first D3D11/DXVK game profile. Rootfs and Proton remain on-demand downloads; the user must supply game files, and the APK has not been tested on the POCO C71.
- `docs/TECHNICAL_FEASIBILITY.md`: technical assessment and feasibility gates.
- `docs/DEVICE_PROFILE.md`: POCO C71 hardware facts and unknowns.
- `docs/LEGAL_BOUNDARIES.md`: project boundaries for proprietary game and engine material, plus runtime dependency licensing.
- `docs/IMPLEMENTATION_ROADMAP.md`: engineering phases and exit criteria.
- `docs/PRODUCT_EXPERIENCE.md`: beginner-first product experience, navigation, accessibility and competitor comparison.
- `docs/PERFORMANCE_STRATEGY.md`: low-memory optimization strategy, profiles, measurement plan and quality gates.
- `docs/COMPATIBILITY_TEST_MATRIX.md`: PanPlay runtime-base evaluation and PanVK, Vortek, DXVK, WineD3D, Vulkan and D3D12 test matrix.
- `docs/PORTING_PLAN.md`: original staged porting plan.
- `android/app/src/main/res/`: original adaptive launcher icon, monochrome variant and dark/amber theme.

## Build

GitHub Actions installs Android SDK platform 35 and Build-tools 35.0.0, uses Java 17 and Gradle 8.9, then builds:

```bash
gradle --no-daemon :android:app:assembleDebug
```

The workflow installs NDK r27c and CMake 3.22.1, then builds the JNI/C++ EGL/OpenGL ES and Vulkan probes for arm64-v8a. The workflow artifact is a diagnostic shell only, not a game package.

## Native port requirements

A native Android build of this exact game requires a lawful Android-capable project/build path for SurrounDead, plus compatible game code, plugins, middleware, platform services and assets. A Windows executable cannot be turned into a native Android port by changing its manifest or copying it into an APK.

If the original developer cannot provide an authorized Android-capable UE project/build path, Windows compatibility-layer research is a separate fallback experiment. SurrounDead exposes experimental `-force -d3d11` and `-force -vulkan` launch modes. The POCO C71's Mali-G57 r49p1 record and PanPlay's Mali-G57-tested PanVK runtime make D3D11 + DXVK the first experiment, with FristOneRR PanVK, Vortek/WineD3D and Unreal Vulkan as separate alternatives. None is confirmed to run this game on the C71, and the 3 GB RAM constraint remains severe.

## Milestones

1. **Bootstrap and CI:** reproducibly build and archive the Android research APK.
2. **Device probe:** collect Android API, ABI, memory and graphics feature information without privileged access.
3. **UE 5.6 gate:** validate toolchain and actual Mali-G57 driver compatibility with a minimal legitimate UE Android project.
4. **Game-specific gate:** obtain an authorized Android-capable SurrounDead project/build path and resolve dependencies.
5. **Compatibility fallback:** evaluate D3D11/PanVK/DXVK, Vortek/WineD3D and Unreal Vulkan on the target device.
6. **Optimization:** only after game startup, profile memory, rendering, CPU/GPU load and thermal behavior.
7. **Device validation:** record reproducible sustained gameplay tests.

Never describe a successful bootstrap build as a playable port.
