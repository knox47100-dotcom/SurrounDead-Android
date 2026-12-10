# Implementation roadmap

This roadmap is organized around meaningful engineering deliverables rather than cosmetic milestones.

## Phase 0 — product quality and UX definition
- [x] Define the premium beginner-first product experience and navigation.
- [x] Compare Winlator, GameHub, Mali-focused Winlator forks and Mobox using public feature descriptions.
- [x] Define performance profiles, measurement rules and quality gates without inventing performance claims.
- [x] Define the original adaptive launcher icon and visual direction.

**Exit criteria:** design and quality requirements documented in `docs/PRODUCT_EXPERIENCE.md` and `docs/PERFORMANCE_STRATEGY.md`.

## Phase 1 — repository and CI baseline
- Preserve the existing bootstrap.
- Make Android SDK setup explicit in CI.
- [x] Build a debug APK on GitHub Actions.
- [x] Retain the APK as a workflow artifact.
- Record that the artifact is only a bootstrap shell.

**Exit criteria:** met for the research/bootstrap APK; CI runs #50, #79 and #91 succeeded. Run #91 includes the first Spanish dashboard and diagnostics navigation, not the later adaptive-icon/profile-screen changes.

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
- [x] Establish SurrounDead's experimental D3D11 and Vulkan launch modes from public Steam metadata/developer troubleshooting.
- [x] Match the public POCO C71 Mali-G57 r49p1 record against public Mali-focused Vortek configuration notes.
- [x] Identify FristOneRR PanVK 3.7.0 as a Mali-G57 Valhall driver candidate and its FristOneRR Wrapper 3.1.0 + DXVK 2.7/3.x D3D11 path.
- [x] Record PanVK's limitations, supported-device list, BCn texture rule and memory-heap tuning notes.
- [x] Keep Vortek/WineD3D and the game's Vulkan RHI as separate fallback experiments.
- [ ] Verify runtime startup, exact firmware driver compatibility and actual GPU detection on the POCO C71.
- [ ] Verify SurrounDead reaches menu, loads a world and completes a sustained gameplay session.
- Keep this path separate from a native Android port and obey all third-party licenses.

**Exit criteria:** reproducible evidence for each compatibility stage, or a documented blocker. Public configuration notes alone do not count as a pass.

## Phase 7 — product UI and runtime integration
- [x] Implement first Spanish-first native dashboard with Inicio, Planes and Diagnóstico sections.
- [x] Add original adaptive launcher icon and monochrome variant.
- [x] Explain Safe/Smooth/Balanced/Quality profiles without presenting them as active game settings.
- [ ] Add persistent profile/settings storage and accessible appearance/language settings.
- [ ] Build touch layout editor and gamepad mapper.
- [ ] Add real launch adapters only after a lawful native or compatibility runtime path is available.
- Make all UI controls truthful: unavailable runtime features must be disabled or explained.

**Exit criteria:** accessible Spanish-first UI, functional settings and input mapping, and no placeholder action presented as working gameplay.

## Phase 8 — managed runtime architecture
- [x] Define the third-party runtime licensing/provenance requirements in `docs/LEGAL_BOUNDARIES.md`.
- [ ] Decide whether to use a documented installed-runtime integration or build a managed Wine/Box64/graphics stack.
- [ ] Pin runtime, driver, wrapper and DXVK versions; generate a dependency manifest and SBOM.
- [ ] Implement per-game container profiles, storage quotas, shader-cache management and recovery.
- [ ] Implement a truthful launch state machine: runtime missing, game files missing, renderer unavailable, booting, menu, world loaded, failed.
- Do not bundle community binaries until every dependency and distribution obligation is audited.

**Exit criteria:** reproducible, legally reviewed runtime build with safe update and recovery paths.

## Product reset — native Android port only (2026-12-10)

The requested product is a standalone Android port of the original SurrounDead, not a generic Windows-game launcher. The PanPlay/Wine/Proton/RootFS track is frozen as compatibility research and is not an acceptable final deliverable for this project. Do not direct the user to download or configure RootFS, Proton, Wine, Box64, DXVK or other Windows runtime components.

### Native-only milestones

1. [ ] **Rights-holder handoff:** obtain explicit authorization and an Android-capable Unreal Engine 5.6 project/build path for SurrounDead, including required game code, plugins, middleware, SDKs and content rights. The user's Windows game folder is not a substitute.
2. [ ] **Native Android baseline:** build an unmodified ARM64 Android development APK from the authorized project. No launcher wrapper or compatibility layer counts.
3. [ ] **Game-specific adaptation:** resolve UE Android renderer/device profile, shaders/materials, input, audio, save system, platform services and plugin dependencies.
4. [ ] **Dedicated product shell:** build a game-specific Android UI, icon, touch controls and settings around the native game package. Do not expose generic Windows-game import flows.
5. [ ] **Low-memory optimization:** profile real memory peaks, GPU/CPU frame times, loading, thermals and crashes. The POCO C71 3 GB variant is a high-risk target; no performance promise before tests.
6. [ ] **Authorized packaging:** include game content only under developer/rightsholder distribution terms; deliver a standalone APK with no user-managed runtime downloads.
7. [ ] **Device validation:** verify install, boot, menu, world load and sustained gameplay on the POCO C71; report each milestone separately.

**Hard blocker:** steps 2–7 cannot honestly be completed from the current Windows shipping files alone. Until step 1 is met, permitted progress is limited to the native app shell, UI/UX, device probes, engineering documentation and developer outreach. Do not describe a shell build as a game port.

## Current priority — native-only

1. Request an authorized Android project/build path from the SurrounDead rights holder using `docs/RIGHTS_HOLDER_REQUEST.md`.
2. Keep the native Android shell and POCO C71 device-probe work independent of proprietary game files.
3. Prepare an isolated UE 5.6 ARM64 Android build pipeline that can accept a rights-holder-approved project handoff; do not fabricate a game project or substitute a Windows executable.
4. Once authorized project access exists, inventory plugins/middleware and build an unmodified Android baseline before changing graphics or gameplay.
5. Keep PanPlay/Wine/Proton work frozen as historical compatibility research only. It is not the requested product and must not be the next user-facing setup path.

**Immediate dependency:** a developer/rightsholder response. The project cannot manufacture the missing Unreal project, proprietary game source, or distribution permission from the Windows installation folder.
