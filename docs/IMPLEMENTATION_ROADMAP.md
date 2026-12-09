# Implementation roadmap

This roadmap is organized around meaningful engineering deliverables rather than cosmetic milestones.

## Phase 0 — product quality and UX definition
- [x] Define the premium beginner-first product experience and navigation.
- [x] Compare Winlator, GameHub, Mali-oriented Winlator forks and Mobox using public feature descriptions.
- [x] Define performance profiles, measurement rules and quality gates without inventing performance claims.
- Keep the UI specification separate from implemented features; do not label planned controls as functional.

**Exit criteria:** design and quality requirements documented in `docs/PRODUCT_EXPERIENCE.md` and `docs/PERFORMANCE_STRATEGY.md`.

## Phase 1 — repository and CI baseline
- Preserve the existing bootstrap.
- Make Android SDK setup explicit in CI.
- [x] Build a debug APK on GitHub Actions.
- [x] Retain the APK as a workflow artifact.
- Record that the artifact is only a bootstrap shell.

**Exit criteria:** met for the research/bootstrap APK (GitHub Actions runs #50 and #79 succeeded and uploaded the ARM64 artifact); no playable-game claim.

## Phase 2 — Android capability probe
- Add a native diagnostic screen that reports ABI, Android release/API, OS-reported memory, OpenGL ES feature flags and Vulkan feature flags.
- Add an NDK/JNI EGL/OpenGL ES probe for renderer/vendor/version/extensions and a Vulkan enumerator for physical-device name/vendor, API and driver versions, memory heaps, queue families, device limits, extension inventory, core shader features and ASTC/ETC2/BC texture-format support.
- Record device model, total/available memory and supported texture/compression extensions where accessible.
- Keep diagnostics read-only and avoid privileged access.
- Add a report export to app-private storage for future automated testing.

**Exit criteria:** reproducible capability report from ARM64 Android devices, including the physical Vulkan device when the driver is exposed. A report from a generic emulator is not proof of POCO C71 compatibility.

## Phase 3 — UE 5.6 compatibility gate
- Match Epic's UE 5.6 Android toolchain baseline (SDK 34, NDK r27c, Build-tools 34.0.0, OpenJDK 21.0.3). The diagnostic APK independently pins NDK r27c for its JNI probe.
- Determine whether Mali-G57 is supported by the engine's renderer/device profiles and whether the actual firmware driver exposes the required Vulkan/GLES features. Use the native probe's exact device, API, driver and extension report rather than model-name assumptions.
- Establish a minimal UE 5.6 Android test project from a legitimate engine installation.
- Do not import game files into the repository.

**Exit criteria:** a minimal UE 5.6 Android project launches on the target GPU, or a specific blocker is documented.

## Phase 4 — game-specific native port gate
- Obtain a legally authorized Android-capable SurrounDead UE project/build path.
- Inventory Windows-only plugins, middleware, third-party libraries, input, save, audio, networking and platform services.
- Audit the original game's renderer/features against UE's Android Mobile Renderer. Determine whether the game can use the mobile renderer or would depend on the Experimental Android Vulkan desktop renderer.
- Audit materials, shaders, post-processing, lighting and render features for mobile compatibility; low scalability settings alone do not convert desktop rendering to mobile.
- Build a minimal game-specific Android package before attempting optimization.

**Exit criteria:** authorized game-specific Android package boots to the title/menu screen.

If the rights-holder project/source is unavailable, this phase cannot be completed as a native port from the current repository.

## Phase 5 — low-memory optimization
Only after the game-specific package boots:
- test 720p and lower internal render scales;
- reduce shadow quality/distance and post-processing;
- use conservative texture sizes and supported compression formats;
- tune texture/mesh streaming pools and asynchronous loading;
- limit worker threads based on measured CPU/memory pressure;
- reduce foliage, draw distance, effects and NPC density only where game code/configuration permits;
- measure peak resident memory, GPU time, frame pacing, thermal throttling and crash rate.

**Exit criteria:** sustained repeatable gameplay session with measured memory and frame-time data. No target is declared achieved from editor settings alone.

## Phase 6 — fallback compatibility research
If native source/build access is unavailable, investigate a Windows compatibility stack on Android as a separate research branch. Verify driver support, CPU translation, DirectX translation, launcher/middleware behavior and memory pressure. This is not a native Android port and may prove unusable on the POCO C71.

## Phase 7 — product UI and runtime integration
- Build the navigation shell and design system from `docs/PRODUCT_EXPERIENCE.md`.
- Keep the device probe available under Diagnostics rather than making it the home screen.
- Implement game library/status, settings and profile storage before runtime-specific controls.
- Add real launch adapters only after a lawful native or compatibility runtime path is available.
- Make all UI controls truthful: unavailable runtime features must be disabled or explained.

**Exit criteria:** accessible Spanish-first UI, functional navigation/settings, and no placeholder action presented as working gameplay.

## Current priority

Phase 0 is documented. Continue improving the Android foundation and capability probe, build the beginner-first UI shell, and investigate the UE 5.6/Mali-G57 and Windows compatibility gates. The native game port remains blocked on authorized game-specific build inputs; the compatibility route remains unverified.
