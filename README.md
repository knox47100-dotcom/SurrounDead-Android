# SurrounDead Android — native-port track

**Product decision (2026-12-10): native Android port only.**

The intended deliverable is a standalone Android APK dedicated to the original SurrounDead: branded for this game, with the game integrated into the package, no user-managed Windows environment, no Wine/Proton/RootFS downloads, and no generic Windows-game launcher as the product.

## Current truth

**There is not yet a SurrounDead Android port.** The previously built PanPlay-based APK is a Windows compatibility launcher and does not meet the product requirement. It is now a frozen research artifact, not the target product. Do not ask users to install RootFS, Proton, or other Windows runtime components as a step toward the requested native port.

The separate Kotlin/NDK device-probe app is also only a diagnostic tool. Neither APK contains the game.

## Native-port blocker

SurrounDead is a proprietary Unreal Engine 5.6 game. The Windows game folder and its shipping EXE are packaged outputs, not the Unreal project/source. They do not provide the game source, platform build files, plugin source, middleware SDKs, or the authorized ability to create a native Android build.

A genuine native port requires an Android-capable UE 5.6 project/build path from the developer/rightsholder, plus permission to build and distribute the required game content. A Windows executable cannot be transformed into a native Android game by wrapping it in an APK, changing its manifest, or lowering graphics settings.

**The next critical dependency is developer/rightsholder cooperation.** Until that is obtained, work may continue on a standalone Android shell, UI/UX, device capability tests, and a documented porting plan, but no build may be labelled a playable port.

## Product acceptance criteria

The final deliverable must meet all of these:
- One dedicated SurrounDead Android app, not a general Windows-game launcher.
- Game-specific home screen, artwork/branding, settings and touch controls.
- Original SurrounDead gameplay and content, not a clone or remake.
- No separately installed Wine, Proton, RootFS, Box64, DXVK or user-downloaded runtime components.
- No streaming requirement; execution is local on the device.
- Game assets/content included only through an authorized build/distribution path.
- Builds and startup claims backed by CI/device test evidence.
- POCO C71 is the priority target, but 3 GB physical RAM is a serious feasibility risk; do not promise compatibility before measurement.

## Repository tracks

- `android/`: native Android capability-probe / shell work. This is not the game.
- PanPlay compatibility fork: retained only for research history; not the requested product and not the native-port delivery path.
- `docs/TECHNICAL_FEASIBILITY.md`: engineering gates and device constraints.
- `docs/LEGAL_BOUNDARIES.md`: proprietary game and third-party licensing boundaries.
- `docs/IMPLEMENTATION_ROADMAP.md`: native-only milestones and hard blockers.

## What is needed to cross the blocker

1. Obtain explicit authorization and an Android-capable UE 5.6 project/build handoff from the SurrounDead developer/rightsholder.
2. Verify that the handoff includes required game code, plugins, middleware and build dependencies.
3. Build an unmodified ARM64 Android development package from that project.
4. Resolve Android renderer, shader, input, audio, save and platform-service issues.
5. Profile and optimize for low-memory devices, then test on the POCO C71.
6. Package the original game into the dedicated APK only under the rights-holder's distribution terms.

No game binaries, proprietary assets, extracted code, or credentials belong in this repository.
