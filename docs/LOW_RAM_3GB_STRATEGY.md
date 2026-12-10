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
