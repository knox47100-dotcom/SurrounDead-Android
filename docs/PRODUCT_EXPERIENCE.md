# Product experience and interface specification

**Project:** SurrounDead-Android  
**Target device:** POCO C71, Android 15, Mali-G57, 3 GB physical RAM  
**Status:** first native Android dashboard implemented; runtime and gameplay features remain unimplemented.

## Product promise

The product must launch and run the **original SurrounDead** locally on Android if a lawful and technically viable path is established. It must not replace the game with a remake, clone, streamed session, or unrelated launcher and call that a port.

The Android app should feel like a carefully designed handheld gaming product rather than a developer diagnostic utility. Its interface must remain understandable to a beginner and expose advanced controls only when useful.

## Lessons from existing Android PC-game solutions

This comparison uses current public feature descriptions and repository documentation, not independent performance tests. No competitor has been proven to run SurrounDead on the POCO C71.

| Product | Public strengths | Limits / risks | Design response |
|---|---|---|---|
| Winlator upstream / WB64 | Wine + Box86/Box64; per-game shortcuts/settings; Box64 presets; graphics wrappers; Vortek experimental path; DXVK/VKD3D; frame-rate and display settings in some builds | Large configuration surface; published minimum GPU targets focus on Adreno; performance varies by device and game | Keep expert runtime controls behind guided presets; detect GPU family and never expose unsupported driver choices as recommended |
| Winlator Mali forks | Vortek, WineD3D and DXVK recipes for Mali families; driver-specific workarounds | Community builds differ and may be signed separately; configs are not proof of compatibility for a particular game or firmware | Store isolated profiles, explain every change and retain a safe reset |
| GameHub | Polished library experience; portrait browsing / landscape play; curated discovery; cloud and retro library options; controller management | Combines cloud, retro and other workflows; cloud play is not the same as local execution of this PC game | Clearly label local compatibility and keep the original-game execution path separate |
| Mobox | Deep customization and Wine/Box64 ecosystem | Original repository is archived; setup relies on Termux/Termux-X11 and manual commands | Provide a beginner-first setup and diagnostics without hiding advanced options |

Sources:
- Winlator: https://github.com/brunodev85/winlator
- Winlator WB64: https://github.com/winebox64/winlator
- Winlator Mali: https://github.com/celeste411/winlator_mali
- GameHub listing: https://play.google.com/store/apps/details?id=com.xiaoji.egggame
- Original Mobox archive: https://github.com/olegos2/mobox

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

## Visual identity and current implementation

- Landscape-first play experience; portrait-first browsing and setup.
- Dark, restrained survival-game visual language with warm amber highlights and clear neutral surfaces.
- An original vector survival-beacon / horizon launcher emblem is now implemented as an Android adaptive icon, with a monochrome Android 13+ variant. It does not reuse the game's proprietary artwork or logo.
- The first native dashboard now has Inicio, Planes and Diagnóstico sections. The Planes screen labels performance presets as planned, not active; it does not pretend to modify the game.
- The current visual layer is a lightweight native Android UI. A future design-system review can consider Jetpack Compose + Material 3, but should not add heavy dependencies until the runtime path and memory budget are clearer.
- Use consistent icon geometry, accessible labels and text alongside important symbols.
- Avoid animated backgrounds, heavy blur and constant particle effects that waste battery or GPU time.
- Use scalable vector assets rather than large raster icon packs.

## Proposed implementation architecture

1. **Presentation layer:** native Android UI with reusable cards, status chips, sliders and dialogs.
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

The app currently has a research dashboard, performance-profile explainer and hardware diagnostics. It does not yet include a working game library, runtime integration, touch editor, gamepad mapper, active graphics controls, performance overlay or playable SurrounDead. This document distinguishes the design target from implemented features.
