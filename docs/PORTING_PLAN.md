# Porting plan

## Stage 0 — repository bootstrap
- [x] Android Gradle project
- [x] ARM64-only package configuration
- [x] CI workflow
- [ ] Confirm first CI APK build

## Stage 1 — technical feasibility
- Identify the exact game release and Unreal Engine version from public metadata or files lawfully supplied by the owner.
- Determine whether a supported Android target build/runtime exists for this exact game.
- Separate engine capability from game-specific code, plugins, middleware, and platform dependencies.
- Do not assume that changing an APK manifest or copying Windows binaries creates an Android port.

## Stage 2 — runtime path
Proceed only if there is a lawful and technically sound path to an Android-compatible runtime. The original game's proprietary source/assets are not included in this repository.

## Stage 3 — low-memory engineering
After a runtime exists, measure rather than guess:
- peak resident memory and allocation spikes;
- texture and mesh streaming budgets;
- shader/pipeline compilation;
- CPU worker-thread count;
- GPU feature support and render resolution;
- loading-screen and world-transition peaks.

A 3 GB RAM target requires testing on-device; CI build success does not prove runtime compatibility.

## Stage 4 — validation
Record device model, Android version, ABI, GPU, memory use, frame pacing, crashes, and reproducible test conditions for each build.
