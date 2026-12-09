# Product experience and interface specification

**Project:** SurrounDead-Android  
**Target device:** POCO C71, Android 15, Mali-G57, 3 GB physical RAM  
**Status:** design specification; not yet implemented as a playable launcher or game port.

## Product promise

The product must launch and run the **original SurrounDead** locally on Android if a lawful and technically viable path is established. It must not replace the game with a remake, clone, streamed session, or unrelated launcher and call that a port.

The Android app should feel like a carefully designed handheld gaming product rather than a developer diagnostic utility. Its interface must remain understandable to a beginner and expose advanced controls only when useful.

## Lessons from existing Android PC-game solutions

This comparison uses public feature descriptions, not independent performance tests. No competitor has been proven to run SurrounDead on the POCO C71.

| Product | Public strengths | Limitations relevant to this project | Design response |
|---|---|---|---|
| Winlator | Established Wine + Box86/Box64 workflow, per-container settings, graphics wrappers, controller and keyboard/mouse mapping, resolution controls | Setup can be technical; broad PC compatibility does not imply Mali-G57 performance or this game's compatibility | Keep advanced engine/runtime details behind plain-language presets and explain every option |
| GameHub | Polished handheld-style library, portrait browsing / landscape play, controller management and cloud/retro features | Its published listing combines several different play methods; cloud play is not the same as running this game locally | Make local execution status explicit; never confuse streaming with local gameplay |
| Winlator Mali forks | Mali-oriented driver choices, texture-format emulation, overlays and control tooling in some community builds | Community forks and driver combinations vary; no verified SurrounDead-on-POCO result | Detect capabilities and select only validated settings; never silently install or replace graphics drivers |
| Mobox | Deep tuning and flexible Wine/Box64 stack | More command-line/configuration complexity; original project is archived according to public reporting | Prefer a guided interface, saved per-game profiles and safe reset/recovery |

References:
- https://winlator.com/
- https://play.google.com/store/apps/details?id=com.xiaoji.egggame
- https://github.com/GunaCharanTeja/WinlatorMali
- https://github.com/celeste411/winlator_mali
- https://github.com/LukasKurzy/mobox

## Product principles

1. **Original game first:** no substitute game or fake play button.
2. **Local means local:** label local compatibility execution separately from cloud streaming.
3. **Truthful compatibility:** show tested status and evidence level; never invent an FPS estimate or compatibility badge.
4. **Beginner-first:** every technical setting gets a short explanation and a safe default.
5. **Advanced when needed:** expert options remain available in an Advanced section, not dumped onto the home screen.
6. **Per-game profiles:** settings are saved for SurrounDead, not applied globally without explanation.
7. **Recovery:** provide reset-to-recommended, safe-start mode, logs and clear error explanations.
8. **Privacy:** diagnostic reports remain local unless the user explicitly exports or shares them.
9. **Accessibility:** readable typography, high contrast, scalable text, large touch targets, color-independent status labels and controller support.
10. **Performance honesty:** show frame-time stability, memory pressure and thermal state where measurable; do not advertise frame generation as real game performance.

## Proposed navigation

### Home
- SurrounDead game artwork/title area using only properly licensed artwork or user-provided local artwork.
- One primary action whose label reflects reality: “Continue”, “Launch original game”, or “Compatibility not ready”.
- A clear status line: Native Android, Local Windows compatibility, or Not available.
- Last-used profile and a compact device health summary.
- No fake progress bars or invented compatibility percentages.

### Play setup
- Launch method selector only for methods actually implemented and verified.
- Recommended profile selected by the app, with an explanation of why.
- Safe-start toggle that uses conservative resolution and disables optional enhancements.
- A pre-launch checklist for storage, available memory and runtime availability.

### Graphics
- Resolution / render scale.
- FPS cap (only if the active runtime exposes a real limiter).
- Texture quality and texture cache budget.
- Shadows, foliage, view distance, effects and post-processing (only where the game/runtime can control them).
- Upscaling selection only when supported by the active path.
- Each control shows a simple explanation and estimated direction of impact, not an invented numerical FPS gain.

### Controls
- Touch layout editor with draggable, resizable and opacity-adjustable controls.
- Separate layouts for first-person and third-person play if needed.
- Sensitivity, dead zones, camera speed and button size.
- Bluetooth / USB gamepad detection and button mapping.
- Keyboard/mouse support where Android and the runtime allow it.
- Export/import of control layouts.

### Performance monitor
- FPS and frame-time graph when available.
- CPU/GPU load and clocks only if exposed by a trustworthy API.
- App memory, system available memory, thermal status and battery temperature.
- Session duration and crash/exit reason.
- Explain that battery temperature is not the same as GPU temperature.

### Compatibility and diagnostics
- Current runtime, graphics driver and wrapper versions.
- Game launch mode: Vulkan, DirectX 11, DirectX 12, or native Android, only if implemented.
- Readable compatibility log with “what happened / what it means / what the app can try”.
- Copy/export report action.
- No automatic upload.

### Settings
- Appearance: dark/light/system.
- Language: Spanish first, then English.
- Haptics and sound.
- Storage locations and cleanup tools.
- Privacy and diagnostic export.
- About, licenses and version information.

## Visual identity

- Landscape-first play experience; portrait-first browsing and setup.
- Dark, restrained survival-game visual language with warm amber highlights and clear neutral surfaces.
- Use the original game's name accurately; avoid copying Steam artwork or logos without permission.
- Create an original vector app icon: a distinctive survival beacon / horizon motif, readable at small launcher sizes. Keep the icon simple enough to survive Android adaptive-icon masking.
- Consistent icon family, stroke weight and semantic meaning. Pair icons with text labels for critical actions.
- Subtle transitions only; avoid animated backgrounds, heavy blur and constant particle effects that waste battery or GPU time.
- Use scalable vector assets rather than large raster icon packs.

## Proposed implementation architecture

1. **Presentation layer:** native Android UI (Jetpack Compose + Material 3 is the preferred direction after dependency/build review), with a small design system and reusable cards, status chips, sliders and dialogs.
2. **Application layer:** settings/profile repository, launch coordinator, capability service, diagnostics/export service and input-layout manager.
3. **Runtime adapters:** separate interfaces for a future authorized native UE build and a Windows compatibility runtime. Do not mix their settings or claim they are interchangeable.
4. **Device capability service:** consume the existing JNI/EGL/Vulkan probe, cache a versioned device report and expose only verified capabilities to the UI.
5. **Telemetry:** local-only session metrics with explicit export; no background collection or network dependency for play.
6. **Configuration safety:** validate values against the selected runtime; hide or disable controls that cannot be applied.

## Definition of a premium-quality release

A release is not “finished” because it looks attractive. It must pass all applicable gates:

- Original game launches by a supported local method.
- No proprietary game files are bundled in this repository or APK.
- App survives cold start, resume, orientation change and low-memory conditions.
- All visible controls have real effects or are clearly marked unavailable.
- Touch controls are usable one-handed where gameplay allows, with landscape gameplay layout.
- Gamepad mapping is consistent and configurable.
- UI text is readable at the POCO C71's 720p display resolution.
- No severe UI jank while navigating settings.
- Diagnostics explain errors in ordinary Spanish.
- Performance claims are backed by repeatable device measurements.
- App icon, splash screen, screenshots, translations and license notices are complete.

## What is not implemented yet

This repository currently contains a diagnostic Android shell and engineering documentation. It does not yet contain the proposed game library UI, launcher, runtime integration, touch editor, gamepad mapper, graphics controls, performance overlay, or playable game. This document is the target design, not a claim that those features already exist.
