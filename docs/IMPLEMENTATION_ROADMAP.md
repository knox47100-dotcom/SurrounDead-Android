# Roadmap — independent Android port research

This roadmap follows the user's explicit direction: work independently, do not contact the developers, preserve original game files, and do not substitute a generic Windows compatibility launcher for the requested dedicated Android port.

## Phase 1 — verified repository foundation

- [x] Android Kotlin/NDK diagnostics shell exists.
- [x] Native Vulkan and EGL/OpenGL ES capability probes exist.
- [x] Read-only Unreal package inventory script exists.
- [x] Unit tests and GitHub Actions validation exist.
- [x] Project scope and release truth are documented.

## Phase 2 — verify the input package structure

- [x] Detect packaged Windows executables and Pak/IoStore containers.
- [x] Detect Unreal project descriptors, plugin descriptors, Build.cs and Target.cs files.
- [x] Detect source-code files and populated Source directories.
- [x] Ensure the inspector never modifies or extracts game files.
- [ ] Run the inspector against the user's local game copy and review the resulting report. This is a read-only check; original files remain untouched.

**Gate:** determine whether the user possesses only a cooked Windows build or also a legitimate project/source tree. A cooked build alone is not an Android build target.

## Phase 3 — Android-native engineering baseline

- [ ] Build and validate the diagnostics APK on the physical POCO C71.
- [ ] Capture exact Vulkan physical-device, driver, extension and texture-format capabilities.
- [ ] Capture EGL/GLES renderer and extension details.
- [ ] Measure memory and thermal behavior under original, lightweight 3D test workloads.
- [ ] Build a minimal original-code Android Vulkan renderer test using non-proprietary test assets.
- [ ] Add touch input, controller input and frame-time instrumentation to that test.

**Gate:** establish what the device can actually render and sustain. A successful renderer test does not mean SurrounDead runs.

## Phase 4 — clean-room game implementation feasibility

Because developer source handoff/contact is not part of this project, the only independent native path is to implement new systems from scratch. This must not copy proprietary code or extract/repackage proprietary assets.

Required research/prototype areas:
1. Android ARM64 application and asset pipeline.
2. Original-code 3D renderer and world/terrain streaming.
3. Character movement, camera and collision.
4. Inventory, items, crafting and interaction.
5. NPC/zombie AI and combat.
6. UI, audio, save/load and settings.
7. Performance/memory streaming for 3 GB devices.

Each system must have a separately scoped prototype and acceptance test. A visual demo is not the full game.

**Gate:** do not claim compatibility with the original SurrounDead until the original gameplay/content is actually running through a lawful, technically valid path. A clean-room survival-game prototype is not the original game.

## Phase 5 — target-device optimization

Only after a real game-capable build exists:
- measure peak resident memory and allocation spikes;
- test texture and geometry streaming;
- tune render resolution, shadows, post-processing and foliage;
- measure GPU/CPU frame times and frame pacing;
- test heat, throttling, save/load and long sessions;
- test crash recovery and data integrity.

## Explicit non-goals

- No PanPlay, Winlator, Wine, Proton, Box64, DXVK or generic Windows launcher as the final product.
- No developer contact, emails, or external requests.
- No modification of the user's original game directory.
- No proprietary asset/code extraction or redistribution.
- No claim that the current diagnostics APK is a game port.
- No merge to `main` without explicit approval.

## Current blocker

The current Windows game folder is a packaged Windows build, not an Android-capable Unreal project. The user does not want developer cooperation or a Windows compatibility runtime. Therefore there is no quick technical conversion path from the available files to a native APK. Independent clean-room implementation is a substantial rebuild, not a one-click port.

The immediate engineering work is to validate the package inventory, complete Android GPU/device testing, and prototype original Android-native rendering/gameplay systems. The project must report honestly if the original game cannot be reproduced from the available lawful inputs.
