# 3 GB Android memory strategy

## Objective

Treat 3 GB physical RAM as the first target device class, not as a promise that the Windows minimum can simply be changed. The Windows Steam requirement describes the PC build; a native ARM64 port can have a different working set only after its runtime and assets are adapted.

## Initial profiling target

The diagnostics app now reports total/available system RAM, Android memory class, current process PSS, Java heap use and native heap allocation. These measurements are for the diagnostics process only; they are not measurements of SurrounDead.

For a first low-RAM playable profile, use an initial **process PSS target of at most 1,024 MiB** as an engineering goal, then measure whether this is feasible. This is not an Android-enforced cap and may need adjustment after real device profiling. Keep sufficient RAM available to Android, the graphics driver and background system services.

Suggested first-pass graphics budget:
- Start at 960x540 internal rendering; test 1280x720 only after stable results.
- Begin with a 64 MiB texture streaming pool if the eventual engine path exposes Unreal's texture streamer.
- Reduce world texture LODs toward 512-1024 px, with 256 px fallback for distant or low-priority assets if visual testing allows.
- Use ASTC only after verifying the target GPU/device supports the needed ASTC format. Do not assume it from the marketing GPU name.
- Disable or reduce expensive optional effects first: ray tracing, high-cost real-time global illumination, expensive shadows, motion blur, high post-processing and unnecessary shader permutations.
- Stream world regions and assets incrementally; unload distant assets and avoid keeping duplicate decoded copies.
- Avoid loading the entire map, all textures, all audio and all level data at startup.
- Bound caches, decompression queues, shader/pipeline caches and temporary allocations.
- Reuse buffers and objects; avoid large transient allocation spikes during world streaming and combat.

## Important constraints

Most Unreal settings above normally require project-level configuration, mobile device profiles, asset recooking or engine/runtime control. The repository currently has neither SurrounDead's Unreal source project nor a working Android renderer. These settings are design targets, not changes applied to the packaged Windows game.

Texture compression reduces memory only when the runtime can consume the compressed format directly; decompressing all textures to RGBA in RAM can erase the savings. Streaming reduces residency but can increase I/O and frame-time spikes if poorly scheduled. Resolution reduction helps render-target/GPU memory but does not solve large CPU-side world, physics, audio or asset allocations.

## Validation gates

A 3 GB claim is not accepted until the actual game reaches:
1. cold start and main menu;
2. load into a world;
3. continuous traversal across streamed areas;
4. combat, inventory and save/load;
5. at least 30 minutes of play without OOM/LMK termination;
6. repeated runs with background apps and low available RAM.

Capture PSS/RSS, native heap, graphics memory where measurable, peak allocation, frame-time percentiles, thermal status and Android exit reason. Use ApplicationExitInfo to identify low-memory termination on supported Android versions.

## Current status

The Kotlin MemoryBudgetPlanner is a read-only diagnostics helper. It reports current process memory and the provisional low-RAM target. It does not change memory limits or optimize the game because the native game runtime is not yet integrated.


## Graphics capability planner (research prototype)

`translator/src/graphics_profile.rs` now contains a pure, testable policy
planner that consumes a memory budget plus device capability values supplied
by a future Android Vulkan probe. It chooses a bounded internal render extent,
prefers ASTC LDR then ETC2 then RGBA8, caps the planned texture pool at half
the graphics budget (and 64 MiB), limits anisotropy, and enables dynamic
rendering only when the capability flag is reported.

For a 1920x1080 surface and a graphics budget below 24 MiB, its initial policy
selects approximately half resolution (960x536 after 8-pixel alignment).
These are policy outputs, not measurements or proof of stable frame rate.
The current module does not query Vulkan, create GPU resources, decode the
game's textures, translate DirectX 12, or display SurrounDead. The
`supports_bc_compression` field is recorded for future format-negotiation
work; the current fallback deliberately avoids BC formats.


## Android heap-guidance correction (2026-12-10)

The Rust resource planner now selects `largeMemoryClass` only when the Android app explicitly opts into `android:largeHeap`. Otherwise it uses the normal `memoryClass`. Both values are Java-heap guidance, not hard limits for native allocations, total process PSS, Vulkan allocations or driver memory. The resulting `process_cap_bytes` is therefore a conservative policy ceiling for internal budgeting only; it is not an OS-enforced process cap and must not be treated as a guarantee that a UE5.6 game fits. The diagnostics manifest does not currently request `largeHeap`, so the normal class is the applicable input for this app.

A regression test covers normal-vs-large-heap selection. This source change still requires a successful Cargo test run before it can be called verified.


## Device-limit edge-case correction (2026-12-10)

The graphics planner now aligns render extents downward to 8 pixels only when the extent is at least 8, and clamps the result to the reported device maximum. This prevents rounding a small valid Vulkan image limit upward beyond the device's maximum. A regression test covers a synthetic 7-pixel device limit. This remains a pure policy test until Cargo CI runs successfully.
