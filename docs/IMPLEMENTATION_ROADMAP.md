# Roadmap — dedicated SurrounDead Android APK

The product target is a single installable APK for the original PC game. The user does not want Winlator/PanPlay, a separate Windows launcher, or downloads from inside the app. Original PC game files must remain untouched. No developer contact is permitted.

## Phase 1 — verified foundation
- [x] Android Kotlin/NDK diagnostics shell exists (not the game).
- [x] Native Vulkan and EGL/OpenGL ES capability probes exist.
- [x] Read-only Unreal package inventory script exists.
- [x] Unit tests and GitHub Actions validation exist.
- [x] Release truth and legal boundaries are documented.
- [ ] Verify the latest diagnostics workflow build and artifact.

## Phase 2 — inspect the user's local game package
- [x] Detect packaged Windows executables and Pak/IoStore containers.
- [x] Detect Unreal project descriptors, plugin descriptors, Build.cs and Target.cs.
- [x] Detect source-code files and populated Source directories.
- [x] Ensure the inspector never modifies or extracts game files.
- [x] Run the inspector on the user's local game copy and review the report (user-provided report, 2026-12-10).
- [x] Identify the main executable architecture and statically imported DLL groups; runtime graphics backend and dynamic dependencies remain unresolved.

**Gate:** establish exactly what the user owns locally. A cooked Windows build is not an Android build target.

## Phase 3 — choose a technically honest execution model
Three routes must not be conflated:

### Route A: native Android port
Requires an Android-capable Unreal project/build path, game source, plugin/middleware support and Android-cooked content. None has been identified in the supplied Windows Shipping package. Do not claim this route is available unless evidence changes.

### Route B: self-contained compatibility package
Would keep the Windows x64 game binary and bundle a game-specific CPU/API translation stack inside one APK, with no external launcher or first-run downloads. This still contains a compatibility runtime internally; it is not a native ARM64 build. The user has rejected a generic Windows emulator, so do not proceed with this route or disguise it as native without explicit approval.

**Gate:** no game-specific launcher or packaging implementation until a valid execution model is established.

### Route C: game-specific static recompilation (new research path)

Research static recompilation as used by specific unofficial PC-to-Android ports: translate the game's x64 machine code into ARM64 and replace the Windows-facing APIs and graphics/audio/input boundaries with native implementations. This is not a generic emulator and is not a drop-in tool.

The Android inventory now reads PE metadata from up to two likely game executables, prioritizing names containing SurrounDead or Shipping. It reports machine type, PE32/PE32+, subsystem, sections and ordinary imported DLL names. This is a read-only first pass; it does not translate or execute code.

- [x] Run the PE inventory against the user's local SurrounDead folder.
- [x] Map the main EXE's normal imported DLL groups; dynamically loaded modules remain unresolved.
- [ ] Identify x64 code patterns and determine whether a static recompiler can handle the executable.
- [ ] Identify Windows API and Unreal runtime replacements required.
- [ ] Verify the actual UE5.6 graphics RHI and prove a D3D12/Vulkan path.
- [ ] Verify IoStore/Pak loading without bypassing DRM or modifying originals.
- [ ] Build a tiny ARM64 proof of concept before attempting the full game.

See [STATIC_RECOMPILATION_RESEARCH.md](STATIC_RECOMPILATION_RESEARCH.md).

## Phase 4 — proof of concept
Only after Phase 3 establishes a lawful and technically plausible path:
- load the actual game package without modifying the user's original files;
- prove CPU execution and Windows API dependencies;
- prove graphics backend compatibility with the Android GPU/driver;
- prove asset/container access without DRM circumvention;
- reach the game's title screen, then test actual gameplay;
- record crashes, logs, frame times, memory and thermal behavior.

A title screen alone is not a playable port.

## Phase 5 — single-APK product
After the proof of concept passes:
- package all permitted required runtime components in the APK;
- do not require first-run downloads or a separate launcher;
- implement touch controls, controller support, settings and safe local saves;
- keep game files user-provided and original files untouched;
- document package size and storage requirements.

## Phase 6 — POCO C71 optimization and release
- measure peak resident memory and allocation spikes;
- test graphics settings, resolution, shadows, effects and streaming;
- measure CPU/GPU frame times, frame pacing and thermal throttling;
- test long sessions, loading, save/load and crash recovery;
- verify sustained gameplay on the physical POCO C71.

The target device has 3 GB physical RAM, Unisoc T7250 and Mali-G57. This is a severe constraint; no performance promise is valid before real-device testing.

## Non-goals and safeguards
- No Winlator/PanPlay or separate user-facing Windows launcher.
- No first-run downloads of runtime components.
- No developer contact or external requests.
- No modification of original game files.
- No DRM circumvention or proprietary game assets committed to this repository.
- No diagnostics APK, menu, or renderer demo presented as the game.
- No merge to main without explicit approval.

## Latest measured input (2026-12-10)
The user's read-only report is recorded in [USER_PE_INVENTORY_2026-12-10.md](USER_PE_INVENTORY_2026-12-10.md). The main Shipping PE is AMD64 PE32+, with a 124,422,716-byte virtual .text section, approximately 512,585 .pdata function records, 2 TLS callbacks, 38 normally imported DLLs and 1,234,218 type-10 relocations. The report's .pdata count exceeds the research decoder's previous 500,000-function per-run cap; chunked analysis and exact processed/skipped accounting are now required before coverage claims.

## Current blocker
The known input is a packaged Unreal Engine 5.6 Windows x64 Shipping build. It is not an Android project and cannot be converted to ARM64 by wrapping the EXE/Pak files in an APK. A native Unreal project path is not established. Static recompilation is now a separate candidate path, but no SurrounDead-compatible recompiler or graphics/API proof has been demonstrated. A generic Windows compatibility launcher remains out of scope.


## Latest engineering correction — Android heap guidance (2026-12-10)

- Rust `MemorySnapshot` now includes an explicit `large_heap_enabled` input. The planner uses `large_app_memory_class_bytes` only when that flag is true; otherwise it uses the normal app memory class.
- This corrects the prior expression that always selected the normal class, regardless of large-heap configuration.
- The planner documentation now states that Android memory classes are Java-heap guidance, not hard limits for native process PSS or GPU memory. The calculated cap is an internal conservative budget, not an OS-enforced limit.
- Added a regression test for both configurations. The diagnostics app manifest does not opt into `android:largeHeap`; the normal class remains applicable there.
- Not yet compiled or executed. No game runtime, Pak index reader, renderer, or ARM64 translated executable is produced by this change.


## Latest engineering correction — Android heap guidance (2026-12-10)

- Rust `MemorySnapshot` now includes an explicit `large_heap_enabled` input. The planner uses `large_app_memory_class_bytes` only when that flag is true; otherwise it uses the normal app memory class.
- This corrects the prior expression that always selected the normal class, regardless of large-heap configuration.
- The planner documentation now states that Android memory classes are Java-heap guidance, not hard limits for native process PSS or GPU memory. The calculated cap is an internal conservative budget, not an OS-enforced limit.
- Added a regression test for both configurations. The diagnostics app manifest does not opt into `android:largeHeap`; the normal class remains applicable there.
- Not yet compiled or executed. No game runtime, Pak index reader, renderer, or ARM64 translated executable is produced by this change.
