# Product experience and interface specification

**Project:** SurrounDead-Android  
**Target device:** POCO C71, Android 15, Mali-G57, 3 GB physical RAM  
**Status:** first native Android dashboard implemented; runtime and gameplay features remain unimplemented.

## Product promise

The product must launch and run the **original SurrounDead** locally on Android if a lawful and technically viable path is established. It must not replace the game with a remake, clone, streamed session, or unrelated launcher and call that a port.

The Android app should feel like a carefully designed handheld gaming product rather than a developer diagnostic utility. Its interface must remain understandable to a beginner and expose advanced controls only when useful.

## Competitor feature review

This comparison uses public feature descriptions, not independent performance tests. No competitor has been proven to run SurrounDead on the POCO C71.

| Project | Strong features documented publicly | Limitations / risks | Our design response |
|---|---|---|---|
| Winlator upstream | Wine + Box86/Box64; containers; per-game shortcuts; Box64 presets; graphics wrappers; gamepad support | Large technical surface; general-purpose rather than tuned for this specific Mali/game combination | Hide complexity behind guided setup, safe defaults and plain-language explanations |
| Winlator Mali 1.2.1 | BCn texture conversion/cache, FSR/SGSR/FXAA, ZeroFG, Mali telemetry, touch/gyro/gamepad/rumble, live control editor, community configs, save manager | 1.2.1 is marked final; DXML is a separate developing project; some graphics settings are driver-specific | Match the useful features, but use driver-aware profiles and never apply incompatible texture settings |
| PanPlay | Complete Android launcher/runtime base: Wine/Proton, FEX, DXVK, VKD3D, built-in X server, per-game render API, MangoHud and logs | C71 not in test list; legacy target SDK 28; bundled rootfs has mixed package licenses that need an audit | Evaluate as the runtime foundation instead of reinventing the Windows compatibility stack |
| FristOneRR PanVK | Mali-G57-focused Vulkan driver; D3D11/DXVK and D3D12/VKD3D paths; documented device compatibility and version matrix | Non-conformant Vulkan implementation; exact C71 firmware not listed; heavy D3D12 games can fail during load | Treat as a selectable runtime component with compatibility checks, version pinning and safe rollback |
| GameHub | Polished library experience; portrait browsing / landscape play; curated discovery; cloud and retro options; controller management | Combines cloud, retro and other workflows; cloud play is not local execution of this PC game | Keep local execution status explicit and make the home screen feel like a handheld game launcher |
| Mobox | Deep Wine/Box64 customization | Original repository archived; setup relies on Termux/Termux-X11 and manual commands | Provide beginner-first setup, logs, profiles and recovery without removing advanced options |

Sources:
- Winlator: https://github.com/brunodev85/winlator
- Winlator Mali: https://github.com/GunaCharanTeja/WinlatorMali
- PanPlay 1.3.1 source: https://github.com/zenithblue-oss/panvk-kbase-android/tree/main/apps/panvk-launcher
- PanPlay release: https://github.com/zenithblue-oss/panplay/releases/tag/panplay-v1.3.1
- PanVK: https://github.com/FristOneRR/FristOneRR-Panvk-Driver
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
- Import or select the user's legally owned SurrounDead installation folder using Android's Storage Access Framework; do not download or bundle the proprietary game.
- Remember the selected folder's read permission across launches, offer a one-tap rescan, and provide an explicit revoke/forget control. Clearly explain when Android permission has expired and folder selection is needed again.
- Auto-detect the known `SurrounDead.exe` launcher and main `SurrounDead-Win64-Shipping.exe` path; show the detected files and allow a safe rescan.
- Check available storage against the published game-install footprint and reserve space for shader/runtime caches before launch.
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
- Driver-specific BCn texture handling; PanVK and Vortek profiles must not share incompatible defaults.
- Optional frame generation only when supported, clearly labelled as interpolation rather than native game FPS.

### Controls
- Touch layout editor with draggable, resizable and opacity-adjustable controls.
- Separate layouts for first-person and third-person play if needed.
- Sensitivity, dead zones, camera speed and button size.
- Bluetooth / USB gamepad detection and button mapping, plus gyro and rumble where supported.
- Keyboard/mouse support where Android and the runtime allow it.
- Export/import of control layouts.

### Performance monitor
- FPS and frame-time graph when available.
- CPU/GPU load and clocks only if exposed by a trustworthy runtime/driver API.
- App memory, system available memory, thermal status and battery temperature.
- Session duration and crash/exit reason.
- Explain that battery temperature is not the same as GPU temperature.
- Distinguish native FPS from interpolated frames.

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
- An original vector survival-beacon / horizon launcher emblem is implemented as an Android adaptive icon, with a monochrome Android 13+ variant. It does not reuse the game's proprietary artwork or logo.
- The first native dashboard has Inicio, Planes and Diagnóstico sections. The Planes screen labels performance presets as planned, not active; it does not pretend to modify the game. PanPlay's per-game shortcut model is our functional benchmark: arguments, environment, architecture, resolution, driver, FEX preset, FPS cap, audio backend, render API and presentation path. Our SurrounDead-specific UI should expose these with beginner-friendly descriptions and safe presets.
- The current visual layer is a lightweight native Android UI. A future design-system review can consider Jetpack Compose + Material 3, but should not add heavy dependencies until the runtime path and memory budget are clearer.
- Use consistent icon geometry, accessible labels and text alongside important symbols.
- Avoid animated backgrounds, heavy blur and constant particle effects that waste battery or GPU time.
- Use scalable vector assets rather than large raster icon packs.

## Proposed implementation architecture

1. **Runtime foundation:** fork PanPlay 1.3.1 from the pinned PanVK monorepo source rather than launching it as a separate app. Its external shortcut intent is debug-build-only, so production integration should happen inside the source fork.
2. **Presentation layer:** redesign the Games tab as a SurrounDead-first home screen while preserving the proven Compose runtime screens for drivers, components, launch options and logs.
3. **Game profile:** create a dedicated SurrounDead shortcut template with the official launcher path, experimental D3D11 arguments, DXVK render API, PanVK driver, safe FEX preset and conservative FPS cap. All values remain editable and clearly marked as unverified until tested.
4. **Application layer:** keep PanPlay's per-game settings/shortcut repository and launch coordinator; add a beginner-friendly setup wizard and Spanish-first copy.
5. **Device capability service:** integrate the current JNI/EGL/Vulkan probe into the runtime's diagnostics area and use its real device/driver data to gate options.
6. **Telemetry:** retain PanPlay's local session performance recording and MangoHud; distinguish measured frame time, native FPS and interpolated frames.
7. **Input:** build on PanPlay's touch/controller configuration editor, then add a SurrounDead-specific layout.
8. **Configuration safety:** validate every option against the selected driver/runtime; hide or disable controls that cannot be applied.
9. **Legal/build:** pin all runtime components, keep a complete license inventory and replace the mixed-license rootfs before redistributing a full runtime APK.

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
