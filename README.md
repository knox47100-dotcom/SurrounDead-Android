# SurrounDead Android — dedicated port project

**Goal:** run the original SurrounDead PC game from one dedicated Android APK on the POCO C71. The requested product is not Winlator, PanPlay, a generic Windows launcher, or a replacement game.

## Current verified state

There is **no playable Android port yet**. The repository contains an Android/NDK bootstrap and inspection utilities, plus a Rust x64 analysis/translation research crate. These are foundations, not a game runtime.

The supplied game package is a Windows x86-64 Unreal Engine Shipping build. The available inventory did not include an Unreal project/source tree, Android game libraries, or Android-cooked assets. A normal native Unreal Android rebuild therefore is not currently available from the supplied files.

The Rust translator is experimental and supports only a small subset of x64 instructions. The project still lacks the executable loader and dispatcher, complete CPU translation, Windows process/thread and API compatibility, DLL loading, Unreal asset mounting/streaming, graphics backend, audio/input integration, and game startup. No gameplay, save/load, FPS, memory, or thermal behavior has been demonstrated on the POCO C71.

## Fixed user requirements

- Original SurrounDead only; no clone or substitute.
- One dedicated Android APK; no Winlator/Wine/Box64-based launcher.
- Keep the existing game folder on-device; do not make the user download the large archives again.
- Keep original game files read-only and out of this repository.
- **Do not create or request installation of any more diagnostic APKs.** The user has explicitly rejected them. Existing inspection code may be tested through repository tests and CI, but it must not be repackaged as another diagnostic app.
- Target device: POCO C71, Android 15, ARM64, Unisoc T7250, Mali-G57, approximately 2.8 GB physical RAM. Do not promise performance before measuring a working build.
- Keep changes on `work/pe-api-bridge-audit`; do not merge into `main` without explicit approval.
- Do not describe a shell, inspector, renderer sample, or CI artifact as a playable port.

## Technical paths

1. **Native Unreal Android build:** requires the actual Unreal project/source, required plugins, and Android-cooked assets. Those inputs have not been found in the supplied package.
2. **Game-specific x64-to-ARM64 runtime:** would require a reliable translator/dispatcher plus the Windows and Unreal platform services used by this exact build. This is a large, unproven engineering path; the existing prototype is nowhere near sufficient.
3. **Generic Windows compatibility layer:** not the requested architecture and must not be substituted silently.

The architecture and limitations must be stated accurately. Renaming files, putting the Windows EXE in an APK, or changing Gradle settings does not make x64 Windows code executable on ARM64 Android.

## Repository map

- `android/`: Android bootstrap, Storage Access Framework folder access, device/package inspection and tests.
- `translator/`: Rust PE/instruction analysis, experimental x64-to-AArch64 translation helpers, guest-memory and ABI-planning foundations.
- `docs/MASTER_PROJECT_MAP.md`: authoritative implementation inventory, blockers and engineering gates.
- `docs/STATIC_RECOMPILATION_RESEARCH.md`: analysis of the game-specific translation route.
- `docs/BUILD_AND_VALIDATION_CHECKLIST.md`: repository build/test evidence and release gates.

## Release criteria

A build may be called a SurrounDead port only after the original game launches and demonstrates world loading, playable controls, rendering, audio, save/load, stability, and sustained performance on the target device. Until then, report exact implemented code and test evidence without claiming completion.

## Immediate engineering priority

Continue from the existing code on the current research branch. Prioritize a real executable/runtime milestone and automated host/ARM64 tests. Do not spend effort on another diagnostic APK, a new launcher, repeated device surveys, or another generic roadmap.
