# Project scope — SurrounDead Android

## User-approved target

Build an unofficial Android application dedicated to SurrounDead, with the goal of running the game natively on Android. The Windows game installation remains the user's own input and must never be edited, overwritten, patched in place, or redistributed by this repository.

The work must be performed on copies or generated build outputs. No developer contact, email, account action, or external request is part of this project.

## Explicit non-goals

- Do not deliver Winlator, PanPlay, Wine/Proton, FEX, or another generic Windows-game launcher as if it were the requested port.
- Do not replace the target with a generic compatibility front-end.
- Do not modify the user's original game directory.
- Do not package proprietary game files, executable binaries, or extracted assets in this repository.
- Do not claim that a diagnostic APK, launcher shell, graphics probe, or successful CI build is a playable game port.
- Do not merge the research branch into `main` without the user's explicit approval.

## Technical boundary

A packaged Windows Unreal Engine installation (Shipping executable plus Pak/IoStore content) is not an Unreal project and is not a native Android build target. Gradle, an Android manifest, ARM64 packaging, or a graphics wrapper cannot convert the Windows executable into Android machine code.

A conventional native Unreal Android build needs the title's Android-capable UE project/build inputs: game-specific code or an authorized build path, compatible plugins and middleware, Android platform configuration, and assets cooked for the Android target. The Windows package alone does not supply those inputs.

If those project/build inputs are unavailable, a source-free recreation would be a separate and very large engineering project: the runtime, rendering, world streaming, gameplay, AI, inventory, UI, audio, save system, networking, and asset pipeline would need to be rebuilt and validated. It must not be described as a simple recompilation.

## Work allowed without touching the original game

1. Improve read-only package inventory and Android device diagnostics.
2. Build and test isolated Android-native proof-of-concept code that does not contain proprietary game content.
3. Record exact technical blockers and distinguish verified facts from hypotheses.
4. Keep generated files, reports, and test copies separate from the user's original installation.

## Release gate

No APK is to be labelled a SurrounDead port until it demonstrably launches the game itself and passes real-device tests for world loading, controls, audio, saving, stability, memory use, and sustained performance. A successful build or a launcher opening is not sufficient.
