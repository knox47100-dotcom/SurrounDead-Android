# SurrounDead Android — independent port research

**Product target:** a dedicated Android application for SurrounDead. The requested end product is not PanPlay, Winlator, Wine/Proton, or a generic Windows-game launcher.

## Current truth

There is **no playable SurrounDead Android port yet**. The Kotlin/NDK app in `android/` is a device-diagnostics shell. It does not execute the game. A previous PanPlay-based APK was a compatibility runtime and did not meet the requested product, so it is not the deliverable.

The user's original game files must remain untouched. This repository must not contain proprietary game binaries/assets, extracted game code, credentials, or modified copies of the user's installation. Do not contact the developer/rightsholder, send emails, or make external requests on the user's behalf.

## The technical boundary

SurrounDead is a packaged Windows Unreal Engine 5.6 game. Its shipping EXE and Pak/IoStore files are cooked runtime outputs, not an editable Unreal project. They do not provide the game's source code, Android target files, plugin source, middleware SDKs, or a native Android build pipeline.

A real native UE Android build cannot be produced by putting the Windows EXE/Pak files inside an APK, changing Gradle settings, or reducing graphics settings. Those steps do not translate Windows machine code into Android ARM64 code.

Because developer cooperation is outside this project's scope, the native-source route is currently unavailable. The remaining independent route would be a **clean-room reimplementation** of the engine-facing/gameplay systems using independently written code. That is not a quick port: it would require recreating rendering/world streaming, gameplay, AI, inventory, UI, audio, saving, input and other systems. Proprietary code/assets must not be extracted, copied or redistributed. The Windows installation can be used only as the user's own reference/testing input within applicable rights.

## Project rules

- Keep all original game files intact; perform read-only inspection only.
- Do not contact developers or rights holders.
- Do not deliver a generic Windows-game launcher as the requested port.
- Do not describe a diagnostic app, shell, renderer demo, or CI build as playable SurrounDead.
- Do not claim the game runs until it is demonstrated on a physical device.
- Keep research changes on the existing research branch; do not merge to `main` without explicit approval.

## What can be built independently

1. Read-only package inventory and compatibility reports.
2. An Android-native shell and device diagnostics, clearly labelled as such.
3. Independent renderer/input/performance prototypes with original test assets.
4. A clean-room implementation plan with separately implemented systems.
5. Automated tests and CI for all original code in this repository.

## Target device risk

The priority device is the POCO C71 with 3 GB physical RAM, Unisoc T7250 and Mali-G57. This is a severe performance and memory constraint for a UE5.6-scale open-world survival game. Android memory extension is not equivalent to physical RAM. No performance claim is valid until sustained real-device tests exist.

## Release gate

No APK may be called a SurrounDead port until it launches the game itself and demonstrates working gameplay, world loading, controls, audio, save/load, stability, memory use and sustained performance on the target device. A shell opening or successful CI build is not enough.
