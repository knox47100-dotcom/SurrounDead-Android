# SurrounDead-Android

Experimental Android ARM64 compatibility/port research project.

> **Status: bootstrap only. This repository does not contain SurrounDead's source code, game assets, or a playable port.** The Android project currently validates the build pipeline and provides a clean foundation for future lawful interoperability work.

## Goal

Investigate whether the Windows Unreal Engine 5.6 release can be adapted to Android ARM64, with a low-memory target profile (including 3 GB RAM devices). A successful Android build is not guaranteed: the original game is proprietary and its source code is not available here.

## Current technical facts

- SurrounDead is an Unreal Engine game.
- The 0.8 update moved the game from UE 5.3 to UE 5.6.
- This repository must not contain proprietary game binaries, extracted assets, or copyrighted source.
- A native Android shell is **not** the game port. Actual runtime integration requires a lawful, technically viable engine/build path.

## Repository layout

- `android/`: minimal Android ARM64 bootstrap app used to validate Android packaging and CI.
- `.github/workflows/android.yml`: reproducible GitHub Actions build.
- `docs/PORTING_PLAN.md`: staged feasibility and engineering plan.

## Build

The CI workflow builds the Android debug APK using Gradle and Android SDK on GitHub-hosted runners. No third-party APK or local Android app is required to build this bootstrap.

## Milestones

1. **Bootstrap:** Android project and CI build.
2. **Compatibility research:** establish the exact game build/engine constraints using lawful metadata and developer-provided materials.
3. **Runtime feasibility:** determine whether an Android-compatible UE runtime/build can exist for this title.
4. **Optimization:** only after runtime feasibility, profile memory, asset streaming, rendering and CPU/GPU load.
5. **Device validation:** test on representative ARM64 hardware.

## Important

Do not describe CI success as a playable game port. Do not redistribute the game or its assets. Any future implementation must respect the game's license, applicable law, and Unreal Engine licensing.
