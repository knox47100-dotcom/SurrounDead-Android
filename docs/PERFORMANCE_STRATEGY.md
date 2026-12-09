# Performance and quality strategy

**Target:** POCO C71, UNISOC T7250, Mali-G57, Android 15, 3 GB physical RAM.  
**Status:** engineering strategy; no SurrounDead gameplay benchmark has been completed on this phone.

## First rule: optimize the actual bottleneck

A low resolution reduces the number of pixels the GPU draws. It does not automatically reduce world data, CPU-side objects, shader memory, audio, save data or all texture allocations. We must measure before choosing optimizations.

## Three separate execution routes

### Route A — authorized native Unreal Android build
This is the cleanest long-term Android experience if the game rights holder can provide a lawful Android-capable UE project/build path. It can use Android-native input, lifecycle, storage and rendering. It requires game-specific adaptation; a Windows executable cannot be converted by editing Gradle.

### Route B — local Windows compatibility (current first priority)
This preserves the Windows game build but adds CPU and graphics translation overhead. The POCO C71's public hardware record reports Mali-G57 driver r49p1. A public Winlator Mali fork documents Vortek configurations for Mali-G57 and/or Mali-G52 with 49.x drivers, including DXVK and WineD3D options. That gives us a concrete candidate path rather than a generic guess.

**Experiment order:**
1. SurrounDead experimental D3D11 + Vortek + DXVK.
2. D3D11 + Vortek + WineD3D Vulkan renderer.
3. D3D11 + Vortek + WineD3D OpenGL renderer.
4. SurrounDead `-force -vulkan` through Wine's Vulkan loader as a separate Unreal Vulkan RHI experiment.
5. Default D3D12 through VKD3D-Proton last.

The exact device firmware and game have not been tested. No successful SurrounDead/Mali-G57/POCO C71 run is verified. See `docs/MALI_G57_COMPATIBILITY_PATH.md`.

### Route C — research shell
This is the current Android app. It can report hardware and provide the future UI foundation, but it does not run the game. Keep its status honest.

## Optimization order

1. **Boot reliability:** stable launch, correct graphics backend, audio and input.
2. **Memory safety:** avoid out-of-memory termination; keep Android system headroom; cap caches and avoid duplicate asset copies.
3. **Frame pacing:** target stable frame times rather than a high but erratic FPS counter.
4. **GPU load:** lower internal resolution, shadows, foliage, post-processing, reflections and effects where the game/runtime allows it.
5. **CPU load:** avoid excessive worker threads, background scanning, unnecessary overlays and high object density where configurable.
6. **Storage/loading:** avoid repeated shader compilation; use bounded caches; stream data instead of loading everything at once where the runtime supports it.
7. **Thermals:** measure long sessions, not only a 30-second launch. Reduce sustained power draw if clocks throttle.
8. **Visual tuning:** raise individual settings only after stability is demonstrated.

## Profiles to design for

These are product presets to implement only when the active runtime can enforce the settings. They are not promises about achievable FPS.

| Profile | Purpose | Intended trade-off |
|---|---|---|
| Safe Start | First launch and recovery | Lowest practical resolution, conservative caches and optional effects off |
| Smooth | Prioritize stable frame pacing | Reduced resolution, shadows, foliage and post-processing |
| Balanced | Middle ground | Moderate resolution and selective effects |
| Quality | Best image the device can sustain | Higher render scale and selected visual effects |
| Custom | User control | Explicit per-setting control and reset option |

For a 3 GB phone, Safe Start and Smooth should be the default research profiles. Quality must never be the default simply because it looks better in a menu.

## Measurement plan

Every meaningful test should record:
- exact game build and launch arguments;
- compatibility runtime, Wine/Box64 version, graphics driver and wrapper;
- display and internal render resolution;
- whether the game reached menu, world, gameplay loop and save/load;
- average FPS plus 1% low when trustworthy, and frame-time distribution;
- app process PSS/RSS and system available RAM;
- thermal status over time and battery temperature snapshot;
- crashes, renderer resets, missing textures, audio and input failures;
- test duration and repeatability.

Do not compare FPS figures collected with different scenes, settings, drivers or runtime versions as if they were equivalent.

## Quality gates

- **Q0 Build:** CI produces a reproducible ARM64 APK.
- **Q1 UI:** navigation, accessibility, Spanish copy and all controls pass functional checks.
- **Q2 Runtime:** one supported local execution route starts the original game.
- **Q3 Renderer:** menus and world render without critical corruption.
- **Q4 Gameplay:** movement, camera, inventory, combat, loot and save/load work.
- **Q5 Stability:** repeated sustained sessions without OOM kills, persistent renderer reset or severe thermal throttling.
- **Q6 Optimization:** measured improvement against a recorded baseline, with no hidden regression.
- **Q7 Release:** legal review, licenses, crash reporting policy, icon, screenshots, localization and install/upgrade testing complete.

A pass at one level does not imply the next level passes.

## Competitor benchmark method

Compare only features and measurements that can be independently observed:
- beginner setup time and number of required manual configuration steps;
- number of supported input methods and ability to save per-game layouts;
- number of useful performance metrics;
- clarity of error messages and recovery;
- launch success, menu success and sustained gameplay for the same game/device;
- memory footprint and frame-time stability under the same scene/settings;
- app navigation responsiveness and accessibility.

Do not claim “faster than Winlator/GameHub” without a same-device, same-game, same-scene test. A better UI is achievable independently of raw game performance; actual FPS depends on the engine, game, runtime, driver and device.
