# Porting plan

## Project objective

Run the **original SurrounDead game** on Android ARM64, with reduced graphics acceptable, targeting the POCO C71 3 GB physical RAM configuration. A clone or unrelated survival game is not the objective.

## Stage 0 — repository bootstrap and instrumentation
- [x] Android Gradle project
- [x] ARM64-only package configuration
- [x] Kotlin Android activity
- [x] CI workflow
- [x] Initial memory/Gradle configuration
- [x] Device capability probe screen (Android release/API, ABI, OS-reported memory, OpenGL ES feature flag, Vulkan feature flags)
- [ ] Confirm successful CI APK build and artifact on the current work branch
- [ ] Verify APK package metadata

The bootstrap APK is not the game and does not include Unreal Engine.

## Stage 1 — target hardware and engine compatibility
- [x] Document official POCO C71 specifications
- [x] Document UE 5.6 Android toolchain baseline
- [x] Identify Mali-G57 support as an unresolved compatibility gate
- [ ] Verify Vulkan/OpenGL ES driver capabilities on the actual device
- [ ] Build and launch a minimal legitimate UE 5.6 Android test project on compatible hardware
- [ ] Establish actual memory headroom and thermal behavior

POCO's published device configuration includes UNISOC T7250, ARM64, Mali-G57, 3 GB/4 GB RAM and Android 15 Go Edition. Epic's UE 5.6 Android compatibility list does not explicitly name Mali-G57. Do not infer support.

## Stage 2 — lawful game-specific build path
- Identify the exact SurrounDead build and UE version using public metadata or materials supplied/authorized by the rights holder.
- Obtain an Android-capable UE project/build path for the game from the rights holder, if available.
- Inventory game-specific plugins, middleware, native libraries, Windows-only dependencies, input, save, audio, networking and platform services.
- Do not assume that the Windows shipping executable or its packaged assets can be converted into an Android app.
- Do not put proprietary game source, binaries or assets in this repository.

**Gate:** if no lawful Android-capable project/build path is available, a native port cannot proceed from this repository alone.

## Stage 3 — Android runtime integration
Proceed only after Stage 2 passes:
- Build the untouched game for Android ARM64.
- Resolve compile, link, packaging and startup failures.
- Verify title/menu boot before attempting broad optimization.
- Separate engine/platform failures from game-specific plugin failures.

## Stage 4 — low-memory optimization
After the game boots:
- measure peak resident memory and allocation spikes;
- reduce render resolution and test scalable resolution;
- reduce shadow quality/distance and post-processing;
- reduce texture sizes and use supported texture compression;
- tune texture/mesh streaming pools and async loading;
- tune worker-thread count based on measurements;
- reduce foliage, draw distance, effects and NPC density only where supported by the original project's configuration/code;
- measure frame pacing, GPU time, CPU load, storage I/O and sustained thermal behavior.

Memory extension backed by storage is not physical RAM and must not be counted as equivalent capacity.

## Stage 5 — device validation
Record device model, Android version, ABI, GPU/driver/API capabilities, memory peaks, frame pacing, thermal state, crashes and reproducible test conditions. A title-screen launch is not proof of sustained playability.

## Fallback research — Windows compatibility on Android
If native project access is unavailable, investigate Windows compatibility/translation layers as a separate track. Assess ARM CPU translation, DirectX-to-Vulkan translation, Vulkan driver support, game launcher/middleware, memory pressure and sustained performance. This is not a native port and may prove impractical.

## Legal and distribution constraints
Respect SurrounDead's game license, applicable law and Unreal Engine licensing. No redistribution of proprietary executables, assets or modified packages without authorization. See [LEGAL_BOUNDARIES.md](LEGAL_BOUNDARIES.md).

## Current truth
This repository remains a research/bootstrap project. No playable Android port or verified APK is claimed until CI and real-device tests establish it.


## Latest implementation update — version-aware Pak footer parser (2026-12-10)

- Implemented bounded version-aware footer parsing in Rust and Kotlin for known Pak versions 1–11.
- Corrected the previous parser's layout assumption: versions 4–7 serialize encryption metadata before the magic; version 7+ includes a key GUID; version 8 has two known footer sizes; version 9 includes a frozen-index flag; versions 8+ serialize compression method names.
- Both parsers validate known version/layout combinations, canonical flags, checked index ranges, printable ASCII method names and zero padding. Unknown versions fail closed.
- Added synthetic Rust and Kotlin tests for versions 3, 6, 7, both version-8 layouts, 9, 10 and 11, and malformed bounds/flags/name padding.
- Added docs/PAK_FORMAT_NOTES.md and docs/BUILD_AND_VALIDATION_CHECKLIST.md.
- **Not verified:** no Rust/Kotlin tests have executed on the current branch because current GitHub push and pull-request jobs still terminate before assigning a runner (runner_id 0, zero steps, no logs). No Android APK was produced by these runs.
- **Still blocked:** no real game Pak file has been read successfully. The exact game Pak version, encryption state, compression methods and index format remain unknown. Do not implement or claim a Pak index parser until the actual footer output is verified.
- Next sequence: obtain a successful current-branch build; run the Android inspector on both real Pak files; compare Rust/Kotlin output; then implement only the confirmed index layout.
