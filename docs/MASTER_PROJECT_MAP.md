# SurrounDead Android — master project map and single roadmap

> This is the project's source of truth for scope, repository layout, current implementation, blockers and the order of work. Update this document whenever a milestone changes. Do not start a new subsystem just because it is interesting: follow the gates below.
>
> **Anti-duplication log:** read [WORK_LOG.md](WORK_LOG.md) before continuing; it records completed changes, CI evidence, explicit non-repeat items and the single next task.

## 1. Product definition — do not change scope

The target is the **original SurrounDead PC game** running from a dedicated Android APK on the POCO C71.

- One installable Android APK, target package size under **300 MB**.
- The user's existing extracted game files stay in a separate normal folder on the device; do not bundle or redownload them.
- The APK must request access to that folder and read the files from it.
- No Winlator, no generic emulator, no external Windows launcher, no clone or replacement game.
- Do not call a diagnostic shell, demo, inspector or research prototype a playable port.
- Keep the original game files read-only.
- Keep all research on `work/pe-api-bridge-audit`; do not merge into `main` without explicit approval.

**Important architecture distinction:** the requested user experience is a single dedicated APK. A native Android/ARM64 game build and an internal game-specific Windows compatibility runtime are technically different implementations. The latter is not to be slipped in under the name “native port”; it would require an explicit architecture decision. The current repository has not proven either path.

## 2. Target device facts already supplied

POCO C71 / Xiaomi `25028PC03G`, codename `serenity`:
- Android 15, API 35.
- ABIs: arm64-v8a, armeabi-v7a, armeabi.
- Physical RAM reported: 2,788 MB; available at diagnostic capture: 1,308 MB.
- Android low-RAM state: true.
- App memory class: 128 MB; large memory class: 256 MB. These are Android app heap guidance values, **not** a hard cap on total native process memory.
- OpenGL ES 3.2; Vulkan 1.3.278.
- GPU: ARM Mali-G57; ASTC LDR/HDR and ETC2 reported; BC3/DXT5 and BC7 not supported.
- Vulkan device-local heap reported around 2,768 MiB; this is not equivalent to free physical RAM.

Device feasibility remains a major risk: the Windows Steam minimum lists 8 GB RAM and DirectX 12. A lower-memory Android port might differ, but only a working runtime and real profiling could establish that. Do not promise 30 FPS or playability on this device.

## 3. What the supplied Windows game folder showed

The user's inventory report:
- 272 documents inspected, 66 folders, no read errors.
- No `.uproject`, `.uplugin`, `Build.cs`, `Target.cs` or `Source/` project tree.
- Windows `.exe`, `.pak` and Windows `.dll` files found; no Android `.so` libraries and no IoStore container identified in that inventory.
- Main Shipping executable is x86-64 PE32+, with a large code image, Windows imports, exception metadata, TLS callbacks and base relocations.
- Imports include Windows system libraries and graphics/audio/network/system APIs. Static imports do not reveal every dynamically loaded dependency.
- The report included two Pak files. Their actual index format, encryption state, compression methods and contents have **not** yet been parsed by this repository.

Interpretation: these are packaged Windows runtime outputs, not an editable Unreal project or Android-cooked build. Renaming files or placing them in an APK cannot convert x86-64 Windows code into ARM64 Android code.

## 4. Repository map

Paths below are in this repository, on the research branch unless stated otherwise.

### Android application / device inspection
- `android/app/src/main/AndroidManifest.xml` — Android application manifest.
- `android/app/src/main/java/org/surroundead/android/MainActivity.kt` — current Android activity and folder-selection flow.
- `android/app/src/main/java/org/surroundead/android/GamePackageInspector.kt` — read-only game-folder inventory, bounded executable metadata inspection and automatic footer probing for up to eight discovered Pak files.
- `android/app/src/main/java/org/surroundead/android/PakFooterProbe.kt` — Android-side read-only common Pak footer probe; reads at most the last 1 MiB through positional SAF descriptor reads and reports footer/index metadata only.
- `android/app/src/test/java/org/surroundead/android/PakFooterProbeTest.kt` — JUnit tests for valid footer parsing, encrypted-index flag, malformed bounds and truncated input.
- `android/app/src/test/java/org/surroundead/android/GameFolderPathTest.kt` — pure JUnit tests for nested SAF paths, root path, traversal rejection, NUL rejection, oversized segments and bounded positional-read range validation.
- `android/app/src/main/java/org/surroundead/android/GameFolderAccess.kt` — Storage Access Framework (SAF) access helper. Remembers a granted folder URI, lists directory entries, validates relative paths, opens selected files read-only and now supports bounded positional reads up to 1 MiB via `Os.pread` (requires a seekable provider descriptor).
- `android/app/src/main/cpp/device_probe.cpp` — native device capability probe, including Vulkan capability reporting.
- Other Kotlin/Gradle files under `android/` — bootstrap app and diagnostic build configuration.

### x64 analysis / translation research
- `translator/Cargo.toml` — Rust research crate.
- `translator/src/main.rs` — executable/instruction inspection and bounded translation prototype.
- `translator/src/lib.rs` — exported research modules.
- `translator/src/guest_memory.rs` — checked guest virtual address space with bounded mapping, overlap/overflow checks, read/write permissions, W^X rejection, little-endian scalar access and bounded UTF-16LE string reads. This is backing storage for future bridges, not a CPU or dispatcher.
- `translator/src/abi_marshalling.rs` — checked scalar/pointer argument packet builder from Windows x64 RCX/RDX/R8/R9 and stack arguments into AAPCS64 X0-X7 plus host-stack spill values. It does not make native calls and does not yet support floating-point/vector or aggregate ABI classes.
- `translator/src/tls_runtime.rs` — bounded static TLS layout planner; not an operating-system TLS implementation.
- `translator/src/resource_budget.rs` — pure resource-budget planner; does not allocate or enforce real memory limits.
- `translator/src/graphics_profile.rs` — pure graphics-policy planner; does not create a renderer or query the GPU itself.
- Other files under `translator/src/` — instruction decoding, PE/TLS/metadata helpers and tests.

### Project documentation and automation
- `README.md` — short project overview and current truth.
- `docs/PORTING_PLAN.md` — staged technical porting plan.
- `docs/LOW_RAM_3GB_STRATEGY.md` — memory and graphics targets for the 3 GB class.
- `docs/STATIC_RECOMPILATION_RESEARCH.md` — x64 static-recompilation research notes.
- `docs/LEGAL_BOUNDARIES.md` — distribution and rights boundaries.
- `.github/workflows/` — Android and native research CI workflows.

## Recent bounded translator increment

The function-level x64-to-AArch64 subset now includes `MOVSXD r64, r/m32`: register sources lower to AArch64 `SXTW`, and a bounded base-plus-positive-displacement memory source lowers to `LDRSW`. Tests cover sign extension, extended registers, the memory load encoding, and fail-closed rejection of indexed/negative-displacement forms. This is a narrow instruction-coverage increment only; it does not change runtime readiness or playable-port status. CI validation is required before treating the change as verified.

## Latest Block 4 increment — real executable import audit and CRT services

The main Shipping executable was inspected on-device in bounded reads: PE32+ AMD64, 168,432,128 bytes, 9 sections, and 38 normal import DLL names. The staged report identified 266 KERNEL32 imports, 145 USER32 imports, 122 MSVCP140 imports, 27 VCRUNTIME140 imports, one VCRUNTIME140_1 import, plus graphics/audio/network/system/CRT dependencies. Fourteen delay-load DLL names were found; the device-side script used the wrong delay-descriptor field for function enumeration, so its zero counts are invalid and must not be treated as empty imports. See [SURROUNDEAD_EXECUTABLE_IMPORT_AUDIT.md](SURROUNDEAD_EXECUTABLE_IMPORT_AUDIT.md).

New checked guest services now cover process-heap-backed UCRT `malloc`, `calloc`, `realloc`, `free`, `_strdup`/`_wcsdup`, secure bounded `strcpy_s`, `wcscpy_s`, `strcat_s`, ASCII case-insensitive `_stricmp`, `_wcsicmp`, `_strnicmp`, and an XMM-aware scalar math subset (`sin/cos/sqrt/fabs/log/exp/pow/acos/asin/tan/atan`, f32/f64 variants, `logb/logbf`, `modff`, `_finite`). The API-set CRT contracts and VCRUNTIME aliases route only these implemented symbols; unsupported symbols remain fail-closed. Unit tests were added. A prior revision passed 362 Rust tests, but subsequent strdup/math revisions had a fixture-only test failure and their corrected CI is queued; do not mark the latest increment verified yet.

**Block 4 remains open.** The audit does not implement the 122 MSVC C++ decorated exports/imports, full Windows file/process/thread/synchronization/registry/COM/graphics/audio APIs, MSVC exception/SEH runtime, complete real dependency closure, or end-to-end execution of the actual game EXE/DLLs. No game boot or playable APK has been demonstrated.

## 5. Implementation status — distinguish real code from plans

### Implemented foundations (not a game runtime)
- Android Gradle/NDK bootstrap and CI definitions.
- Device capability and process-memory diagnostic reporting.
- Read-only game-folder selection/inventory using SAF.
- Persisted SAF folder permission and safe relative-path checks. Relative path validation and bounded read-range validation are extracted into pure helpers and covered by ten JUnit cases; provider-backed listing/open/read behavior still requires Android build/device verification.
- Read-only file-descriptor opening and bounded positional byte reads (maximum 1 MiB per call) for files in the selected folder; this code has not yet been verified by a successful Android build.
- Bounded PE metadata inspection: executable headers/sections, imports, selected exception/TLS/relocation metadata.
- Rust x64 instruction analysis and a **small** set of translation experiments, including selected MOV-immediate and TEST register forms.
- A bounded Unreal Pak common-footer probe in `translator/src/pak_probe.rs`, with synthetic tests for magic, version, index bounds, SHA-1 field and encrypted-index flag.
- An Android-side Pak footer probe in `PakFooterProbe.kt`, wired into the game-folder inventory so discovered `.pak` files are automatically examined read-only (up to eight files; final 1 MiB only).
- JUnit coverage for the Kotlin footer parser, with the parser's pure byte-array routine exposed internally for tests. Additional tests now reject negative file sizes and tail windows outside the declared file. These tests have not yet run in CI.
- Unit tests for research helpers and planners.
- Pure planning modules for TLS layout, graphics policy and memory/resource budgets.

### Not implemented — do not imply otherwise
- No Unreal Engine source project or Android-capable SurrounDead build.
- No complete x64-to-ARM64 translator or executable loader.
- No Windows process/thread model, full Win32 API bridge, dynamic TLS, exception/unwind runtime or complete DLL loader.
- No DirectX 12-to-Vulkan renderer, shader translation, graphics pipeline or frame loop.
- No audio/input/controller implementation for the game.
- No Unreal Pak index parser, decryption, decompression, virtual filesystem or asset streaming. The new footer probes only inspect the common footer prefix.
- No game startup, world loading, gameplay, save/load or UI integration.
- No measured game PSS, FPS, thermal results or successful on-device gameplay.
- Gate A now has successful CI validation on commit d286ae94f22aca25d4f01e465e3270114d856b45: Rust formatting/tests, ARM64 target compilation, Python tests and Android diagnostics APK packaging all passed. The uploaded artifact is a diagnostics app, not the game.

## 6. Clean remaining roadmap — completed foundations removed

This is the active remaining-work list. A prototype, parser, planning module or isolated test does not count as a completed runtime subsystem. Keep the original target: one dedicated Android APK reads the user's existing external game folder; no Winlator, no bundled duplicate game data, no diagnostic APK.

### Already implemented foundations — do not repeat as standalone tasks

- Recursive module discovery now accepts caller-supplied per-file, aggregate raw-byte and module-count budgets through `GuestModuleDiscoveryLimits`; the compatibility API retains conservative research defaults. Synthetic rejection tests assert that invalid or over-budget closures do not modify guest memory. This is still an abstract provider, not SAF integration.

- PE32+ metadata mapping, base-relocation processing for supported relocation types, normal/delay import enumeration and import classification. This is not a complete executable loader or runtime relocation/TLS implementation.
- TLS directory/callback metadata, bounded TLS template planning, and a guest static-TLS manager that allocates independent initialized blocks per module/thread, writes the image TLS index, and releases blocks on detach. Windows TEB/TLS-vector access, callback invocation/scheduling, loader notifications and complete thread lifecycle integration remain incomplete.
- Guest virtual memory, sparse guest pages, bounded VirtualAlloc/VirtualFree/VirtualProtect/VirtualQuery services.
- Guest heap manager and bounded Heap* services.
- Basic guest stack/thread context, per-thread LastError and process/thread identity shims.
- Integer-only ABI argument-location planning and a small checked guest-call bridge.
- Experimental x64-to-ARM64 instruction subset and dispatcher. It is not a complete CPU or dynamic recompiler.
- Android SAF folder selection and bounded positional read helpers.
- Unreal Pak footer-layout probes and synthetic tests. Real game-Pak index parsing, VFS and asset streaming are not complete.
- Android ARM64 Rust compilation is exercised in CI. The Android activity now owns a persistent opaque Rust runtime session for the mapped root PE image through explicit JNI create/load/destroy calls; this retains GuestMemory after preflight returns but still loads only the root image. It is not yet the full runtime integrated into the Android app.

### Block 4 — executable loader, CPU execution and Windows runtime

- A guest-memory PE image mapping boundary now maps checked image pages with section-derived permissions and rollback; it is not yet a complete EXE/DLL loader.
- Complete PE image loading for the game's real EXE and required DLLs.
- Resolve imported and delay-loaded functions to implemented guest services; report unsupported imports explicitly.
- Complete relocation edge cases and validate the loader against the user's actual executable and dependent DLLs.
- Extend x64 instruction execution, code-cache/linking, control-flow and Windows x64 ABI behavior as required by actual traces.
- Complete guest thread creation/scheduling, synchronization, TLS lifecycle, file/loader services and x64 unwind/exception handling required by the game.
- Keep unsupported instructions/APIs fail-closed; never silently emulate incorrectly.
- Current first increment: bounded CRT `memchr` and `strnlen` services plus import bindings. Their CI is pending and their presence does not prove the game imports them.

### Block 5 — read the original game data without copying it

- Expand x64 instruction coverage based on the real executable's code and runtime traces, including memory operands, calls/returns, indirect branches, flags, SIMD and atomics as required.
- Implement executable code cache/linking and safe translation of control-flow targets.
- Complete Windows x64 ABI behavior, stack alignment, shadow space, nonvolatile registers and return-value handling.
- Implement actual guest thread creation, scheduling, synchronization primitives, TLS lifecycle and required process/thread APIs.
- Add file I/O and loader services required by the real import/dynamic-load trace.
- Keep unsupported instructions/APIs fail-closed; never silently emulate incorrectly.

### Block 5 — read the original game data without copying it

- Validate SAF permissions and positional reads against both real Pak files.
- Parse the exact real Pak index formats, encryption metadata and compression methods.
- Implement bounded index/directory parsing, supported decompression and integrity checks.
- Expose a read-only virtual filesystem backed by the user's external game folder; stream assets rather than extracting the whole game.
- Determine whether the game needs any additional containers or codecs. No key or codec support is assumed without evidence.

### Block 6 — graphics, audio and input replacement

- Establish the actual graphics API and feature requirements from the game's runtime imports and shader/assets.
- Build a game-specific graphics backend for Android Vulkan (or another verified supported path), including resource binding, memory, barriers, synchronization, shader translation and presentation.
- Add audio output/mixing, input mapping and Android lifecycle integration.
- This is a major subsystem, not a small DirectX wrapper. Do not count device Vulkan availability as proof that the game's DX12 renderer is supported.

### Block 7 — integrate the runtime into the Android APK

- Connect the native ARM64 runtime, translator, loader, guest services, Pak VFS and graphics/audio/input backend to the Android app.
- Make the APK request persistent access to the user's existing game folder and pass safe file handles/reads to the runtime.
- Keep game files external and read-only; do not bundle or duplicate them.
- Implement launch/error reporting and app pause/resume handling.
- CI must compile and test sources without producing diagnostic APKs. A release APK is built only when there is a real integrated game runtime to test.

### Block 8 — prove the original game runs, then optimize

- First proof: the actual SurrounDead executable runs guest code on ARM64 and reaches a real startup path.
- Next proof: original game reaches its own menu, then loads a world.
- Then validate controls, audio, inventory, combat, saving/loading and repeated sessions.
- Profile memory, frame time, GPU use, storage stalls and thermals on the POCO C71. Its roughly 2.8 GB physical RAM versus the game's reported 8 GB PC minimum is a serious feasibility risk; do not promise playability or a frame rate before measurements.
- Tune streaming, caches, texture formats/residency and rendering quality based on measured results.

### Release condition

Only call this a port when the dedicated APK reads the user's external original game files and the original SurrounDead reaches playable gameplay on the target Android device. The current repository is still an experimental compatibility-runtime foundation; no game startup or playable APK has been demonstrated.

## 7. Immediate next task

Blocks 1–3 are closed for their documented synthetic/runtime foundations. Block 4 is active. Its first increment adds bounded CRT `memchr` and `strnlen` dispatch/import support; CI for commits `c887224280b5769ac14dc60d08d2aa2e196cf6dd`, `3a469f02473a3951174db089ceb595335bcf951f` and `ed4419bc4f0790d1f69ffe9c487a1343c9541d68` must pass before this increment is marked verified. Next, compare the real EXE/DLL import inventory from the user's supplied game files against the allowlist, then implement the highest-priority missing APIs with bounded semantics and tests. Do not infer the actual import set from generic Windows knowledge. The remaining sequence is Block 5 (Pak/VFS), Block 6 (graphics/audio/input), Block 7 (Android APK integration), and Block 8 (real-device game proof and optimization).

## 8. Fixed project rules / update protocol

- This document is the master map. Update its status and “Immediate next task” after each meaningful commit.
- Keep `README.md` short and link here.
- Keep detailed implementation notes in the relevant technical document; link them here.
- Every new module must state: what it does, what it does not do, tests, and next dependency.
- Do not create duplicate diagnostic APK branches or switch to unrelated games.
- Do not claim success from code existing alone; record build/test results.
- Never say “you can play” until the release gate is actually passed.
- No user-side downloads, purchases, paid services or additional device data are assumed.


## 9. Latest continuation — parser hardening

- Commit `3ae212f13919da451ee4ba9280512400cc6f18fa`: Kotlin Pak footer parsing now rejects negative file sizes, negative tail offsets, offsets beyond EOF, and byte windows extending beyond the declared file size before scanning for footer magic.
- Commit `a9257ba9f87c3219f8e7fc9151d8a9c5da1acc45`: added JUnit cases for invalid tail windows and negative file size.
- This closes a bounds-validation gap in the pure parser. It does **not** establish that the actual game Pak files use this footer layout, and it does not parse or mount their indexes.
- CI/build status remains unverified. Newer PR checks (runs `48608078426` and `48608078089`) also failed before reporting any steps; their job-step lists are empty, so there is still no compiler/test diagnostic. The next engineering step remains to obtain an actual runner execution, compile and execute the tests, then run the probe against the real Pak files.


## 10. Latest continuation — SAF path validation

- Commit `82017fa60f6ed859ed244def3cb890edf74c42c2`: extracted relative SAF path validation into `validatedRelativeSegments`, keeping the existing traversal, NUL and 255-character checks centralized before provider access.
- Commit `24023d62dbc8fb815e0f403fc066a9c08f11c0c3`: added six JUnit cases covering normalized nested paths, root path, parent/current-directory traversal, NUL and oversized segments.
- These are source changes only. They have not yet been compiled or run; the Android app remains a diagnostics/probe shell, not a playable game port.
- Next: inspect CI execution for the new branch tip; if a runner executes, fix concrete build/test failures before expanding SAF integration.


## 11. Latest continuation — bounded SAF read validation

- Commit `4689ad305478140346afbaa8f0831b0cb60afa36`: extracted positional-read validation so negative offsets, reads above the 1 MiB limit and `Long` overflow are rejected before allocating a buffer or opening a descriptor.
- Commit `18c24d004f964f6151fc3612e062f4175b0de2bf`: expanded `GameFolderPathTest.kt` to ten JUnit cases, including zero-length and max-bound reads, negative offsets, oversized reads and overflow.
- CI on the earlier test commit `24023d62dbc8fb815e0f403fc066a9c08f11c0c3` started and failed immediately with zero reported steps; log retrieval returned no stored log blob. This still gives no source-level compiler diagnosis. The new read-range tests have not run.
- Next: restore a usable CI runner or local reproducible Android/Rust build, then test SAF descriptor reads against real game PAK files before implementing any Pak index parser.


## 12. Latest continuation — Pak footer test hardening

- Commit `b90480fa9e8f5cd7e30de0736a1a4c7c7ea69727`: corrected KDoc placement in `GameFolderAccess.kt`; the class documentation now describes the class rather than accidentally attaching to the read-range helper.
- Commit `aa45b01fb99da859ea10875d7d89821c35151a06`: expanded Kotlin Pak footer tests to cover negative declared size, tail windows outside the declared file, false magic with an impossible index range, and index arithmetic overflow.
- Re-ran the latest failed Android workflow once. GitHub reports failed jobs with `steps: null` and no downloadable log, so no compiler/test command was reached. This is an execution/runner visibility blocker, not evidence that source compilation passed or failed.
- The app is still explicitly the diagnostics/probe shell. No playable APK or actual Unreal Pak mounting exists.
- Immediate next gate: get a functioning CI/local build, run Rust and Android unit tests, then validate the common footer against the user's actual PAK metadata before attempting index parsing.



## 13. Latest continuation — GitHub Actions failure triage

- Inspected the actual workflow files on `work/pe-api-bridge-audit`: `.github/workflows/android.yml`, `native-port-checks.yml` and `x64-decoder.yml`. All three exist, are syntactically structured as ordinary GitHub Actions workflows, use `ubuntu-latest`, and define explicit build/test steps.
- Queried the latest failed jobs: Android run `48609627884` (job `149378079022`), decoder run `48609606497` (job `149378003613`), plus native/Android jobs `149378007067`, `149378002439` and `149378003134`. Each returned `steps: null`; no step began.
- The run metadata shows the Android run started at `17:53:31Z` and was marked failed at `17:53:34Z`. The decoder run likewise completed in roughly three seconds. This is not consistent with a normal Rust/Gradle compile failure, which would have executed steps and produced step-level results.
- Requested job logs for the Android and decoder jobs; GitHub returned `404 BlobNotFound`, confirming there is no downloadable job log stored for those attempts.
- Confirmed the Android and decoder workflows themselves are in state `active`. The repository Actions permissions endpoint was not available through the current GitHub read interface, so repository billing/quota, policy restrictions, and runner-service state cannot be distinguished from this evidence.
- **Conclusion:** do not edit Kotlin/Rust source or rewrite workflow commands to guess at a fix. No code-level error has been exposed. The blocker is GitHub Actions job startup/log availability. A repository owner must inspect the Actions page for account billing/minutes, repository Actions policy, runner availability, and any banner/error shown before job steps. Then dispatch one workflow manually. If it still fails before its first step, preserve the exact GitHub UI error; if it starts, use the actual failing step log to fix source/configuration.
- No APK artifact was produced by these failed runs. The app remains a diagnostics shell, not a playable SurrounDead port.
- Next development gate remains Gate A: obtain one real runner execution, pass Rust tests and Android build, and only then advance the real-Pak verification work. Do not merge PR #2.


- Follow-up retry: re-ran failed jobs for Android workflow run `48609627884` using GitHub Actions write access. GitHub accepted the retry and advanced it to attempt 2; at the last check it was still `queued`, with no new step results yet. Monitor this same run before concluding the runner is permanently unavailable.


- Deeper metadata from the retry (attempt 2): GitHub's raw job record shows `runner_id: 0`, empty `runner_name`, empty `steps: []`, and a two-second job lifetime. The check-run record has one annotation but no title, summary or text in the supported response. This is stronger evidence that no hosted runner was assigned; it is not a Gradle, Kotlin or Rust compilation failure.
- The retry did not fix the startup issue. Do not keep rerunning blindly. The available GitHub connection cannot read repository Actions administration/billing settings or the annotation endpoint, so it cannot apply the missing account/repository-level fix from this session.


- Historical control comparison: the same Android workflow on the same repository completed successfully earlier on 2026-12-10. Run `48566562887` on branch `research/ue56-android-feasibility` used runner `1000001143`, executed 13 steps and uploaded the diagnostics artifact; run `48565809646` likewise used runner `1000001113` and passed 13 steps. Current failing attempt 2 on `work/pe-api-bridge-audit` has `runner_id: 0` and zero steps. Therefore the workflow definition and repository's ability to build this diagnostics APK have previously worked; the present failure is specifically runner assignment/startup at the time/branch of these new runs. It still does not identify whether GitHub service, quota, policy, or branch context caused the assignment failure.


## 14. Latest continuation — corrected Unreal Pak footer layouts

- Commit b5ad6c5fae340453958237bb817ec5db399503d4: replaced the old 45-byte common-prefix assumption in Rust with known versioned footer candidates (v1–11).
- Commit 58cddbe78e8467cdc474ddf13386582ed93f31f3: mirrored the version-aware footer parser in Kotlin and expanded the human-readable report.
- Commit 026d8ba9906b5859f0ca5a746b699d5af3f31155: added Kotlin synthetic coverage for legacy flag placement, v7 GUID, both v8 sizes, v9 frozen flag, v10/v11, bounds, unknown versions and malformed compression-name padding.
- Commit f44daaa56000860e64fa6c87d64018a4d5a05202: tightened portable Rust expressions in the parser.
- Commit b1fa8c6ac2d3b4be8524e334293ab07e47ec892c: added docs/PAK_FORMAT_NOTES.md with the format matrix and source references.
- Commit 784b7e7e1830529e0d5dc15972d1a2baae18e7a9: added docs/BUILD_AND_VALIDATION_CHECKLIST.md.
- Current branch Actions runs still fail before runner assignment. Latest sampled jobs show runner_id 0, zero steps and no job logs. No compile/test result is available.
- No real game Pak footer has been inspected. No Pak index parser, decryption, decompression or virtual filesystem is implemented.
- Next: successful build/test execution, then real-Pak footer verification. Keep Gates D–H blocked until earlier evidence exists.


## 15. Latest continuation — remembered-folder lifecycle (2026-12-10)

- Commit 08a229d29171b703125f0eb65e5e97b362587ad5 adds an explicit `GameFolderAccess.forget(context)` path. It releases the app's persisted read permission when possible and removes the stored SAF tree URI. If Android/provider already revoked access, the cleanup still removes the stale preference.
- Commit d713788b54a2d1ed7007f0d46d53d3a5d8539639 exposes the remembered tree URI internally for the UI's rescan action.
- Commit 5a94b1845fcafce965c35d5442a408e86ee861ea adds two controls to Diagnostics: rescan the previously selected folder without opening the picker again, and revoke/forget the saved folder permission.
- These changes preserve read-only access to game data. They do not copy, modify, execute or extract the user's files.
- Current Android push runs 48612484397 and 48612503001 still fail before runner assignment. Both jobs report runner_id 0, empty runner name and zero steps. This is not a Kotlin compile result; current branch remains unverified.
- Next: restore actual build execution, then test SAF persistence, rescan, permission revocation, short reads and provider errors on Android. Do not start a Pak index parser until real footer reports are available.


## 16. Latest continuation — SAF lifecycle and truthful inventory limits (2026-12-10)

- `GameFolderAccess.forget(context)` now revokes the persisted read grant where possible and removes the saved tree URI. It tolerates an already-revoked provider permission.
- The diagnostics screen now offers one-tap rescan of the remembered folder and an explicit "Desvincular carpeta guardada" action. The rescan reuses the persisted SAF URI and runs through the existing background scan executor.
- `GamePackageInspector` now reports when traversal hits its 40,000-document cap or maximum folder depth, so a partial scan is not silently presented as complete.
- `docs/BUILD_AND_VALIDATION_CHECKLIST.md`, `docs/IMPLEMENTATION_ROADMAP.md` and `docs/PRODUCT_EXPERIENCE.md` now include the saved-folder lifecycle behavior and required device checks.
- Changes are source-only. Android/Rust compilation and on-device behavior remain unverified.
- Latest sampled Actions jobs (runs 48612484397 and 48612503001) each failed within about two seconds with runner_id 0, empty runner name and zero steps. No Kotlin/Gradle task started.
- Next: restore a real CI runner; compile/test the current branch; install the diagnostics APK; test persisted permission, rescan, revoke, provider short reads and traversal-limit warnings. Only after Gate A/B/C pass can the real Pak index format be selected.


- CI recheck after the inventory-limit change: Android run 48612650945, native-port run 48612650703 and decoder run 48612650853 all completed as failures before runner assignment. Every sampled job reports runner_id 0, empty runner name and zero steps. No current-branch compile or test result exists.


## 17. Latest continuation — scan-status UI correction (2026-12-10)

- Commit 29ab0dd9985aa3e93dbaf50a25dec83035402b25 fixes the folder-scan progress message in `MainActivity`: the status text now contains real line breaks instead of displaying literal `\\n` characters.
- This is a UI correctness fix only. It does not change file access, Pak parsing, execution, graphics, or gameplay.
- No build/test result is claimed for this commit. A push-run lookup did not return a workflow run for this SHA, so CI remains unverified rather than passed.
- The existing SAF path tests intentionally allow leading/trailing/repeated slash normalization; traversal segments, NUL and overlong segments remain rejected. This behavior is retained.
- Next: continue Gate A/B/C in order. Do not claim the scan UI or current branch is build-verified until an actual runner/build succeeds. No playable APK exists.


## 18. Latest continuation — Windows import classification expansion (2026-12-10)

- Commit 9f37fecb6a8ed6014988180d18b790b340e6c0cf expands `translator/src/api_requirements.rs` to recognize Windows imports from OpenGL32, GDI32, DWMAPI, IPHLPAPI, OLE/COM, Microsoft C/C++ runtime DLLs, IMM32, UIAutomationCore, SetupAPI, WinMM joystick and timing functions, and Advapi32 Reg* symbols.
- Added unit coverage for representative OpenGL, GDI, IPHLPAPI, registry, COM, IMM32 and WinMM imports.
- Commit d80819cdbf6fe2f57a6dc1b2874d3acc41100ddc adds `docs/WINDOWS_API_BRIDGE_MATRIX.md`, defining what the static API families mean, why each needs a subsystem, and what remains absent.
- This improves the import inventory only. No Windows API function is implemented or bound; dynamic LoadLibrary/GetProcAddress use is not fully discovered; the x64-to-ARM64 ABI bridge remains a description/prototype, not a callable trampoline.
- CI/build remains unverified until a workflow actually starts a runner and executes tests. Do not infer compile success from a GitHub source commit.
- Next sequence: validate CI; run the inspector on the actual Shipping EXE and capture exact symbol-level import data; then deepen static dynamic-load discovery and select one bounded subsystem for a tested proof of concept. Graphics/runtime execution remain blocked.


## 19. Latest continuation — static dynamic-loader hints (2026-12-10)

- Commit aa5c8c84f6787ed3e1029db9f822bb3b792c1867 adds `translator/src/dynamic_load_probe.rs`, a bounded static scanner for known Windows dynamic-loader API-name strings in ASCII and UTF-16LE.
- Commit 351335e637fd42ff9f7490f6ecc0078fe4f334d4 registers the module.
- Commit 19d6ed94da6e0652b5f8188f4fad88a55dfa978c integrates the scan into the PE inspector. It examines at most the first 32 MiB of `.rdata`, reports section-relative offsets and caps hits per encoding.
- Commit 63d1822c95fa8975da70047d1859ad4ac269cf30 documents the limits in `docs/WINDOWS_API_BRIDGE_MATRIX.md`.
- Synthetic unit tests cover ASCII, UTF-16LE, case-insensitive matching, empty input and hit limits. They have not been executed in CI because the current Actions jobs still fail before any runner is assigned.
- A matching string is not proof of a call site or runtime use; strings can be unused, constructed dynamically, or outside the scanned 32 MiB window. No dynamic DLL resolution is implemented.
- Next: inspect the latest Actions jobs; if still pre-runner, preserve the evidence and do not retry blindly. Then obtain a successful host build/test and run this scanner on the actual Shipping executable. Continue correlating loader hints with disassembly and exact imported symbols before implementing any API bridge.


## 20. Latest continuation — CI recheck after API/dynamic-loader work (2026-12-10)

- Latest code/document commits: API-family classification `9f37fecb6a8ed6014988180d18b790b340e6c0cf`; API matrix `d80819cdbf6fe2f57a6dc1b2874d3acc41100ddc`; dynamic string scanner `aa5c8c84f6787ed3e1029db9f822bb3b792c1867`; module registration `351335e637fd42ff9f7490f6ecc0078fe4f334d4`; CLI integration `19d6ed94da6e0652b5f8188f4fad88a55dfa978c`; documentation `63d1822c95fa8975da70047d1859ad4ac269cf30`; validation checklist `b65a2a16d711cbb20ceabcb68b9bfdcb0ccdb78a`.
- Newest CI runs 48613948860 (Android push), 48613942233 (native PR), 48613942220 (decoder PR), 48613942219 (Android PR), 48613964482 (Android PR), 48613964429 (native PR) and 48613964348 (decoder PR) failed before the first step.
- Raw job records still show runner_id 0, empty runner_name and zero steps. No Gradle, Cargo, Python or compiler command ran. This is not evidence of source compilation failure or success.
- The CI startup blocker remains outside the code paths available to this session; repository owner must inspect Actions UI/account/policy/runner service state.
- Next: obtain a real host test/build run. If runner access remains blocked, do not pretend validation passed. Independently, run the static inspector against the actual Shipping EXE and both actual Pak files only when their existing files are available to the running diagnostic app; the present session cannot read the user's phone storage directly.


## 21. Latest continuation — delay-load import audit coverage (2026-12-10)

- Commit a1daba9cba0ffca0aa868f9861be5557b85cc44b changes import requirements to retain import kind (`Normal` or `DelayLoad`) and IAT RVA. Exact duplicate records are deduplicated by kind, symbol and IAT location.
- Commit 86ee2997468fd4e72de2f116e5c9f74e18164af6 updates the CLI to include both normal and delay-load import tables in the bridge-readiness report and print counts by import kind.
- Commit 1b10a9eb2886d89bccca4493f55b8b0bec0c16a3 documents the expanded coverage.
- Added synthetic test coverage that keeps the same symbol in a normal import and a delay-load import distinct when their IAT RVAs differ.
- Not yet compiled or executed: CI continues to fail before runner assignment. The report still cannot discover every DLL/symbol requested dynamically at runtime.
- Next: wait for a real CI execution; then run the PE inspector against the original Shipping executable and verify normal imports, delay-load imports and static loader-name hints together. No API bridge implementation is implied.


## 22. Latest continuation — CI status after delay-load audit (2026-12-10)

- Runs 48614175252 (Android push), 48614152119 (native push), 48614168051 (native PR), 48614168008 (decoder PR), and 48614168036 (Android PR) failed before the first workflow step.
- Raw job records continue to show `runner_id: 0`, empty runner name and zero steps. No source compile/test logs exist; the latest code remains unverified.
- Commit edbf447f6c262f4a88ca77217b1531d3ff04d837 records this evidence in the build checklist.
- Do not continue blind reruns. The account/repository owner must inspect the GitHub Actions UI for runner provisioning, account quota/billing, policy or service errors. This session cannot change those administrative settings.
- Current active branch remains `work/pe-api-bridge-audit`; PR #2 remains draft and must not be merged or marked ready.


## 23. Latest continuation — README and final CI recheck (2026-12-10)

- Commit a8868b778813240e1bbbcdde3acb8b2fa72352be updates the README with the expanded normal/delay import audit and bounded dynamic-loader string scan, including their limits.
- Android push run 48614326634 for that commit failed at job startup: raw metadata reports runner_id 0, empty runner name and zero steps. No build or test command ran.
- PR #2 remains open, draft, and unmerged. It must stay draft until real CI and review are available.
- The new static audit code is source-only and unverified. No actual Shipping EXE scan has been run by this session, no real Pak footer has been verified, and no virtual filesystem or executable runtime exists.
- This is the current hard stop for code-level validation: the next required action is owner-side GitHub Actions runner/account troubleshooting, then a successful host test/build. In parallel, the only game-specific evidence still missing is the actual local EXE/PAK report produced by the diagnostics app; this session cannot directly read the user's phone storage.


## 24. Latest continuation — Android heap-guidance selection corrected (2026-12-10)

- Commit 1a495793e8ff6c3b97c0065e100dedce7ea182b updates `translator/src/resource_budget.rs`: `MemorySnapshot` carries an explicit `large_heap_enabled` flag, and the policy selects the large app heap guidance only when enabled. Otherwise it uses the normal app memory class.
- This fixes a redundant prior expression that always reduced to the normal class, even when large heap was intended.
- Added regression coverage for normal and large-heap configurations.
- Clarified that Android memory classes guide the Java heap; they are not hard ceilings on native process PSS, Vulkan allocations, or driver memory. `process_cap_bytes` is an internal heuristic budget, not an OS-enforced process limit.
- The current Android manifest does not opt into `android:largeHeap`, so its applicable input remains the normal class.
- The change is source-only and unverified until Cargo tests/build execute on a real runner. No playable APK or game runtime exists.
- Next: restore actual CI execution; then continue with SAF device tests and real Pak footer verification. Do not implement the Pak index based on synthetic footer fixtures alone.


## 24. Latest continuation — Android heap-guidance selection corrected (2026-12-10)

- Commit 1a495793e8ff6c3b97c0065e100dedce7ea182b updates `translator/src/resource_budget.rs`: `MemorySnapshot` carries an explicit `large_heap_enabled` flag, and the policy selects the large app heap guidance only when enabled. Otherwise it uses the normal app memory class.
- This fixes a redundant prior expression that always reduced to the normal class, even when large heap was intended.
- Added regression coverage for normal and large-heap configurations.
- Clarified that Android memory classes guide the Java heap; they are not hard ceilings on native process PSS, Vulkan allocations, or driver memory. `process_cap_bytes` is an internal heuristic budget, not an OS-enforced process limit.
- The current Android manifest does not opt into `android:largeHeap`, so its applicable input remains the normal class.
- The change is source-only and unverified until Cargo tests/build execute on a real runner. No playable APK or game runtime exists.
- Next: restore actual CI execution; then continue with SAF device tests and real Pak footer verification. Do not implement the Pak index based on synthetic footer fixtures alone.


## 25. Latest continuation — exact heap-budget regression expectations (2026-12-10)

- Follow-up commit 32476ea23829746a46afc08d82f562db81c58f56 corrects the new test's expected values to compare exact byte arithmetic. The policy multiplies the byte count by 7,000 basis points before integer division; comparing against rounded whole-MiB values would have made a valid implementation fail.
- A repository source check found no additional `MemorySnapshot` construction sites in `translator/src/lib.rs`; the visible struct literals are in the resource planner's own tests. Full repository compilation is still required to prove there are no other call sites.
- No build or test has been claimed. The branch needs an actual Cargo test run and Android build before this change is considered verified.


## 26. Latest continuation — complete test fixture update (2026-12-10)

- Commit 4b7fb894d93c10f3329e3086ca1f32f7efef4905 adds the explicit `large_heap_enabled: false` value to the remaining inconsistent-measurement test fixture after source review found that initializer had not been updated with the new struct field.
- All visible `MemorySnapshot` literals in `resource_budget.rs` now provide the new flag. This is a source inspection, not a substitute for `cargo test`; repository-wide compile validation remains pending.


## 27. Latest continuation — Pak footer EOF validation hardening (2026-12-10)

- Commit bc49c1cde0f0e66f7fd26c88d507fd4d912c527c changes the Rust footer probe to consider only the candidate layout whose serialized footer ends exactly at physical EOF. A footer-like sequence embedded earlier in the final 1 MiB is no longer accepted.
- Commits 588480683f6884c049c4aeb3ce293bc00257c2f7 and 73987c8820bdc896ac17ef9fb02ef815bc8c77ad apply the same EOF rule to the Android/Kotlin parser.
- Commit 63cba763b9cdc74e857a1baa4b6d75ee7ebb7ef4 adds a Kotlin regression test for a valid-looking footer followed by trailing bytes; the Rust parser change adds the matching regression test.
- Commit ba0f5e314f1871911fa3e7739ee6e90198260c1a documents the rule and validation status in `docs/PAK_FORMAT_NOTES.md`.
- The change is source-level only. Rust and Android tests have not been executed, and no real game PAK has been parsed. Gate A remains blocked on an actual runner/build; Gate C remains blocked on a successful app run against the two real PAK files.
- Next: inspect current branch/CI state, verify parser source structure, then resume Gate A without blind workflow reruns. Do not start Pak index parsing until real footer metadata is confirmed.


## 28. Latest continuation — parser source review and CI recheck (2026-12-10)

- Commit b01721aad67ccf575762547e28c9961fb8fc54a5 normalizes the Kotlin parser control flow after the EOF-only candidate change; commit a9563ecab332d77d0786f9d1efcad0a0125e0a0c simplifies the equivalent Rust control flow. Source braces were checked for balance and the Kotlin parser was reread after editing.
- Current branch tip at this check: `a9563ecab332d77d0786f9d1efcad0a0125e0a0c`.
- Latest Android push run 48620267705 and native push run 48620267729 failed with no job logs or step summaries. The three PR checks for the same tip (48620274095, 48620274194, 48620274340) also failed with `logs_url: null` and `steps: null`. This does not identify a source compiler error and does not verify compilation.
- Do not run more blind retries. Gate A remains blocked by Actions execution/runner provisioning; no diagnostics APK or game APK was built in this continuation.
- PR #2 remains draft and unmerged. Keep it that way.
- Next: wait for a real Actions runner execution or use an available reproducible host build environment; only after a successful Cargo and Android build should Gate B/C validation continue. Real game Pak files still have not been parsed.


## 29. Latest continuation — memory and graphics planner edge cases (2026-12-10)

- Commit 5dd4220362083fe7f34a2cb9907b32700bbdf39a hardens `translator/src/graphics_profile.rs`: render extents are aligned downward where possible and clamped to the Vulkan-reported maximum. Added a regression test with a synthetic 7-pixel maximum to ensure the alignment step cannot exceed the device limit.
- Commit fe57156236bf16e0ba1eda6da397fa39dc81a839 hardens `translator/src/resource_budget.rs`: validation now checks the selected heap-guidance class. An explicitly enabled largeHeap profile can use a valid large class even if the normal class field is zero; normal app mode still requires the normal class. Added a regression test. This does not enable largeHeap in the Android manifest.
- Updated `docs/LOW_RAM_3GB_STRATEGY.md` and `docs/BUILD_AND_VALIDATION_CHECKLIST.md` with the policy and verification status.
- These are source-level corrections only. Cargo formatting/tests and Android builds have not run successfully; no playable APK exists. Continue with static review and wait for a runner that actually executes steps; do not interpret runner-start failures as compiler diagnostics.


## 30. Latest continuation — inventory truncation reporting fix (2026-12-10)

- Commit f59e81bf1d080454f5e5e6399ada3654710bb247 fixes a boundary condition in `GamePackageInspector`: if the 40,000-document limit is reached while the current directory cursor still has another row, the report now marks the inventory incomplete even when the breadth-first directory queue is empty. Previously that final-directory case could be silently reported as complete.
- This is a source-level correctness fix. Android unit/build validation has not run because recent Actions jobs still fail before steps; no APK artifact is claimed.


## 31. Latest validation attempt — current CI still cannot start jobs (2026-12-10)

- Current branch head before this map update: `138bd46a10c11568fc840497f641a1811761534f`.
- Android push run `48620754902` for that head completed as failure, but the job metadata has `logs_url: null` and `steps: null`. This is consistent with the previously observed pre-step startup failure; no Gradle command ran and no APK was produced.
- The new Kotlin inventory-limit correction in commit `f59e81bf1d080454f5e5e6399ada3654710bb247` was reviewed in source. It now notices a further row in the current directory before stopping at the 40,000-document limit, so a final directory cannot be silently truncated merely because the BFS queue is empty.
- The Rust PAK regression test helper and new trailing-bytes test were reviewed in source. This is not a substitute for executing the test suite.
- Environment check: the available local shell has Git but no `cargo`, `rustc`, or `rustfmt`; therefore no local substitute build/test can be run here. Do not claim the Rust formatting or tests pass.
- Next action remains to obtain an actual CI runner or a machine with Rust/Android build toolchains. Source work can continue, but Gate A is still blocked and there is no playable APK.


## 32. First-beta readiness review — 2026-12-10

- Added `docs/FIRST_BETA_READINESS.md` (commit `36d30f10ecf333d7e6d8c7b98a6b1c5574575e16`) defining the real first-beta acceptance criteria and separating a genuine Android Unreal build from a game-specific Windows compatibility runtime.
- Rechecked current branch tip `984980a19d3dba4ac67e40fd0be52afc91663e28` and PR #2. Latest inspected native CI run `48620830599` failed before exposing logs or steps. Jobs `149418316529` and `149418317949` both have `logs_url: null` and `steps: null`; no compiler command is evidenced as having run.
- Local environment still has no Cargo/Rust toolchain, rustfmt or Gradle. Consequently this continuation cannot truthfully resolve or verify compiler errors; none are exposed by the failed runner startup.
- Static source review reconfirmed the core Unreal blocker: no Unreal project/source or Android-cooked game binaries were present in the supplied inventory. Current repository code is research/diagnostics and does not implement a runtime, renderer, full translator, Pak VFS or game startup.
- No speculative code edits were made merely to create an appearance of progress. No APK was built. PR #2 remains draft/unmerged.
- Immediate priority: restore an Actions runner that executes steps, obtain actual Rust/Android test output, and verify both real Pak files. A playable beta additionally requires a viable Android Unreal source build path or a proven game-specific compatibility runtime; see `docs/FIRST_BETA_READINESS.md`.


## 33. SAF folder access hardening — task 1 (2026-12-10)

- `GameFolderAccess.resolveDocumentId()` no longer stops at the first child with a matching display name. It collects exact matches and rejects duplicate names as ambiguous, preventing an arbitrary same-name document from being opened.
- Added the pure `DocumentCandidate` / `selectUniqueDocumentCandidate()` resolver and tests for unique, missing and duplicate matches.
- `contains()` now converts only `FileNotFoundException` to false. Permission, provider and I/O failures propagate so callers can distinguish operational failures from absent files.
- The existing path contract is intentionally preserved: leading, trailing and repeated separators are normalized; empty path means the selected root; traversal, NUL and overlong segments are rejected. This avoids changing behavior that existing tests explicitly require.
- Updated `docs/BUILD_AND_VALIDATION_CHECKLIST.md`. Source changes are committed, but Android unit tests, compilation and real SAF-provider behavior are not yet verified. CI startup failures still prevent claiming a passing build.
- Task 1 source changes are complete. Next in the agreed order is task 2: restore actual build/test execution and resolve any compiler/test failures exposed by a runner. No Pak/runtime/graphics work was started in this task.


## 34. Build recovery task 2 — blocked outside source execution (2026-12-10)

- Reviewed all three workflow definitions and Android Gradle configuration on the active branch. The workflows request GitHub-hosted `ubuntu-latest` runners and contain explicit build/test steps; no source-level configuration change is justified by the observed failure.
- For task-1 head `78e5d6311d9a44d307650eae67e0e332d618bebf`, push Android run `48622043069` and PR runs `48622053173` (Android), `48622053383` (native/Python) and `48622053392` (x64 decoder) all failed before step execution. All sampled jobs have `runner_id: 0`, empty runner names and no steps. Downloading the Android job log returns 404 BlobNotFound.
- Therefore no Kotlin, Rust, Python, Gradle, formatting, test or APK build command executed. This is not a compiler error and cannot be repaired by guessing at source changes.
- Task 2 is investigated but remains blocked pending owner-side GitHub Actions runner/account/policy troubleshooting. The owner must inspect the failed-run details, repository Settings → Actions → General, hosted-runner availability and account billing/Actions spending limits. If the failure is GitHub service-side, wait for recovery. Then rerun workflows only after the underlying runner issue is addressed.
- No workflow YAML was changed, no build is marked passed, no diagnostics APK was produced, and task 3 must not begin until Gate A has real test/build output.


## 35. Build recovery task 2 — CI restored and Gate A passed (2026-12-10)

- Repository visibility was changed to public by the owner. Hosted GitHub Actions runners then started normally; the earlier zero-runner / zero-step failures stopped.
- Actual compiler/test failures were fixed using the runner logs: UNWIND_INFO extra-slot width, ADVAPI32 Registry/Security classification, AArch64 terminal-branch/test fixtures, Rust formatting and Android Vulkan feature-query linking.
- Validated commit: d286ae94f22aca25d4f01e465e3270114d856b45.
- x64 formatting + Cargo tests: run 48631763119 — success, 126 tests passed.
- Native/Python checks: run 48631762918 — ARM64 Rust target check passed, host Cargo tests passed (126 tests), Python compile passed and 5 Python tests passed.
- Android diagnostics build: run 48631762904 — Gradle assembleDebug succeeded, APK existence check passed, artifact uploaded.
- Artifact: surroundead-android-diagnostics-only-not-the-game, ID 16447433023, ZIP 1,160,943 bytes. SHA-256: 542a4a9d248691175cde0c5152f7b9e708b1b0c3fad03aeae6bfa994b6e102c6. Download: https://github.com/knox47100-dotcom/SurrounDead-Android/actions/runs/48631762904/artifacts/16447433023.
- **Task 2 and Gate A are complete** for the validated commit. The APK is only the diagnostics shell; it is not a game build and cannot launch SurrounDead.
- Next in the agreed order is task 3: run the diagnostics app on the POCO C71, verify persisted SAF access and bounded reads against the existing game folder, then capture real metadata for both Pak files. Gate B/C remain unverified until the actual Android device and game files are exercised.
- PR #2 remains draft and unmerged. Keep all work on work/pe-api-bridge-audit; do not merge without explicit approval.


## 36. Task 3 preparation — on-device SAF and real Pak validation (2026-12-10)

- Reviewed the current Android implementation: `GamePackageInspector.inspect()` discovers Pak files in the SAF-selected tree (up to eight) and calls `PakFooterProbe.inspect()` for each discovered Pak. The probe performs a bounded positional read of the final 1 MiB, requires the recognized footer to end at physical EOF, and reports footer/index metadata only.
- Added `docs/DEVICE_PAK_VALIDATION.md` with exact POCO C71 installation, folder-selection, persistence, report-capture and Gate B/C acceptance steps.
- Updated `docs/BUILD_AND_VALIDATION_CHECKLIST.md` to distinguish the automated green Gate A from the still-pending physical-device Gate B and real-file footer Gate C.
- Existing validated source build: commit d286ae94f22aca25d4f01e465e3270114d856b45; Android diagnostics artifact from run 48631762904, artifact ID 16447433023. The artifact is diagnostics-only, not a game APK.
- **Current task 3 status: prepared, not yet device-verified.** This session cannot install or operate an app on the user's physical phone or inspect its private SAF storage. No real Pak footer output has been observed, so no actual game Pak version/layout is claimed.
- The user must run the diagnostics app on the POCO C71 and provide only the PAK FOOTER report section (and any provider error). Keep all original game files local; never upload them or extracted assets to this public repo.
- After real footer metadata is reviewed, the next engineering step can be scoped against the actual version/layout. Do not parse the index, decrypt, extract, mount a VFS, or claim game startup based on footer metadata alone.


## 37. Actual POCO C71 Pak report and primary-index stage (2026-12-10)

- User supplied the real on-device inventory: 272 documents, 66 folders, zero read errors; both actual Pak files were found and recognized as v11.
- Main `SurrounDead-Windows.pak`: size 1,614,785,687; index offset 1,612,702,484; index size 679,834; footer offset 1,614,785,466; encrypted=false; all-zero key GUID; Oodle declared.
- `CrashReportClient.pak`: size 6,610,107; index offset 6,493,832; index size 24,793; footer offset 6,609,886; encrypted=false; all-zero key GUID; Zlib declared.
- Real footer gate passed. SAF folder listing and PAK tail reads succeeded. Persisted permission across a full process restart was not separately evidenced.
- Format research identifies v11 as the UE4.25+ primary index layout, not the older flat index. References reviewed: UEViewer Pak structures and reader, and the empirical go-unrealpak v11 format specification. The latter documents primary index, secondary indexes, encoded entry records and full directory structure.
- Added `PakPrimaryIndexProbe.kt`, a read-only primary-header parser limited to 1 MiB. It checks the footer SHA-1, parses mount point, entry count, path-hash seed, optional path-hash/full-directory descriptors, encoded-entry byte length and non-encoded-file count; exact consumption is required. It does not decode entry records or secondary indexes.
- Integrated this report into the existing diagnostics app. Added synthetic Kotlin tests for success and malformed conditions. Android workflow now runs Android unit tests before assembling.
- **Task 4 status: source implementation added; CI validation and a fresh on-device report are pending.** No real primary index SHA-1 match is claimed until the new APK is run against both files.
- Keep the repo branch `work/pe-api-bridge-audit`; PR #2 remains draft/unmerged. The artifact remains diagnostics-only, not a game.


## 38. Task 2 — Windows x64 / ARM64 executable compatibility audit (2026-12-10)

The actual on-device report has been compared against the current PE loader, x64 inspector and ARM64 translation prototype.

**Observed executable facts:** AMD64 PE32+ Windows GUI; SizeOfImage 172,445,696 bytes; .text 124,422,716 bytes; .pdata 6,151,020 bytes / approximately 512,585 function records; two TLS callbacks; approximately 1.23 million DIR64 relocations; 38 Windows DLL dependencies. The import set includes Windows graphics/audio, windowing, networking, system, cryptography and MSVC/UCRT runtime libraries. The supplied folder has no Unreal source project and no Android game .so libraries.

**Current code capability:** the Rust PE mapper can map PE sections for analysis, apply supported relocations and enumerate imports, but it does not bind imports or execute the PE. The x64-to-AArch64 translator accepts only a small fail-closed subset of scalar instructions and simple in-function branches. It is not a full recompiler. Windows API bridges, full x64 ABI, SIMD, atomics, indirect control flow, dynamic TLS, exception/unwind runtime, Unreal platform services and the game renderer are not implemented.

**Important measurement boundary:** the known .text and .pdata sizes are within the inspector's configured 128 MiB code-section and 600,000-function caps. However, the actual accepted-function percentage and instruction-level coverage have not been measured because the proprietary EXE is only on the user's phone and the supplied report did not include the inspector's full translation-coverage output. No percentage is inferred from the metadata.

**Task 2 outcome: compatibility audit COMPLETE; execution feasibility NO-GO with current implementation.** This is an honest technical decision, not a claim that the game has been ported. Direct execution of the Windows EXE cannot proceed until a complete translation backend and Windows/Unreal runtime exist. A future reconsideration requires actual function-level coverage data and a demonstrated ARM64 engine-function proof.

Task 3 must not be described as a simple API-wrapper exercise: it depends on a viable execution architecture and must be scoped against the exact imported symbols and runtime-loaded dependencies. The no-diagnostics-APK policy remains in force; CI runs tests only.


## 39. Task 3 — Windows API bridge scope (2026-12-10)

- Added `docs/WINDOWS_API_BRIDGE_PLAN.md` defining the required exact-symbol census, dynamic import inventory, guest ABI, handle/memory model, subsystem mapping, implementation order and acceptance tests.
- The current PE mapper already preserves normal/delay-load imports and IAT RVAs; `api_requirements.rs` classifies symbols by subsystem. Neither module implements Win32 APIs or resolves imports to callable Android functions.
- No fake-success stubs will be added. A bridge must preserve Windows semantics and fail closed for unknown imports.
- Task 3 is **scoped, not implemented**. Exact imported symbols and dynamic API targets from the proprietary executable are not yet available; more importantly, a guest x64-to-ARM64 ABI/runtime is still missing.
- Keep graphics, audio, input and networking behind dedicated subsystem interfaces. Do not start broad wrappers before a minimal real startup path and ABI proof exist.


## 40. Continuation — task 3 import census and eight-gate status (2026-12-10)

### Task 3 progress
- Commit 2353f9afbe7e814c80cb2892ac8ea054314fbc58 added a per-symbol TSV inventory to the full PE report.
- Commit 6aa6b625f7b82d084ea77179ee4cf4d928163208 corrected TSV separators. All three CI workflows completed successfully for that commit.
- Commit 47e28ccfc9165621da82dadbf838fec9ca33cf8f added fail-closed tests for unknown DLL/name and ordinal imports, plus repeated symbols at distinct IAT slots.
- Commit 3bc3e7e0035fb0a412f50af1efe602db2b0cb688 added a focused `imports-tsv <Shipping.exe>` command. It emits deterministic normal/delay import records without the full instruction report.
- Commit 726ae48442b72615736e257a51fb72f00d5e8c4a updated the bridge plan to record the new report path and its limitations. The x64 and native CI workflows completed successfully for this source state; Android CI was still running at the time of this note.
- The actual Shipping EXE has not been run through the new command in this session. The full game-specific import census and dynamic call-site reachability remain pending.
- Existing ABI work remains descriptive only: integer argument locations and guest stack frame bookkeeping. There is no callable x64-to-ARM64 thunk, complete FP/vector ABI, register/flags preservation engine, callback bridge or exception propagation.
- The x64 workflow's formatter previously attempted to push formatting commits from concurrent jobs and lost a race with branch updates. Commit 25356d50e6a6b795e62167cb2a9c932d6c774493 removes that self-committing step; CI now formats only its temporary checkout before running tests. This avoids CI writing commits into the active branch.

### Eight-gate status — source readiness versus real acceptance

| Gate | Current status | Remaining proof/blocker |
|---|---|---|
| A — Foundation/build | **Passed on validated commit d286ae94f22aca25d4f01e465e3270114d856b45** | Re-run full checks after later source changes; no game build implied. |
| B — External folder access | **Implemented foundation; device acceptance pending** | Verify permission persistence after restart, missing/short reads, non-seekable SAF providers and permission revocation on the POCO C71. |
| C — Pak format | **Real v11 footer metadata confirmed by user report; primary-index parser added** | Run the new primary and directory-index probes against both real PAKs and confirm SHA-1/structure results. |
| D — Read-only Pak VFS | **Partial parser groundwork only** | Validate actual index layout first; then decode encoded entries, validate file ranges, add bounded supported decompression and stream selected assets. No mounted VFS yet. |
| E — Execution architecture | **NO-GO with current implementation** | No source/Android-cooked build; x64 translation coverage and engine-function proof absent; no complete DX12-to-Vulkan renderer. |
| F — Runtime integration | **Blocked / not started as a real runtime** | Requires Gate E proof; loader primitives, TLS/stack planners and import planning do not make a Windows process executable. |
| G — Low-memory gameplay | **Planning only** | Requires original game to boot and world/gameplay/save-load to work before meaningful profiling. |
| H — Release APK | **Not started** | Requires real game startup and repeatable gameplay on POCO C71; no playable APK exists. |

Do not assign an overall percentage to A–H by counting files or planned modules. Gates E–H depend on real execution evidence, not documentation volume. Keep the branch draft/unmerged and do not produce a diagnostics APK under the current no-artifact policy.


## 41. Task 3A — on-device import census completed in source (2026-12-10)

- Commit 2d51b58ca9a1a706b97ae93b9eb2a0b4d31da495 extends the Android PE metadata inspector's import records with the corresponding IAT RVA for both normal and delay-load imports.
- Commit 9851cf6c4329647a5b8ffdbb24cb98b1e3db7def adds a bounded TSV section to the existing phone-side inventory report: kind, DLL, symbol/ordinal and IAT RVA, capped at 20,000 records with an explicit truncation warning.
- Commit 86130e0bc697c9865c99355a42cf12093d93d232 ensures unresolved/bound IAT name entries remain typed records instead of mixing raw strings with parsed symbols.
- The focused host-side `imports-tsv` command remains available as a second path. Neither path executes or modifies the original executable.
- CI for the Android-side Kotlin change is running at this note; no compile/test pass is claimed until the workflow completes. A new report from the actual POCO C71 is still required to observe the exact 38-DLL symbol inventory and its IAT RVAs.
- This advances Task 3A source support. It does not complete Task 3: dynamic lookup reachability, full ABI thunks, real Win32 implementations and startup execution remain blocked by the missing x64 guest runtime and Gate E NO-GO.

## 42. Embedded Windows runtime architecture decision (2026-12-10)

- Added `docs/INTERNAL_WINDOWS_RUNTIME_ARCHITECTURE.md` to define the next viable proof-of-concept route: ARM64 Android host + private Linux userspace + Box64 + Wine x86-64 + a verified D3D12-to-Vulkan path if the game actually requires D3D12.
- Important correction: **Box64 alone does not run Windows PE executables.** It translates Linux x86-64 user-space code; Wine supplies Windows loader/API behavior. The current custom PE mapper and small instruction encoder are not substitutes for either.
- The intended user experience remains one dedicated APK; the compatibility stack would be internal and game-specific, with no generic desktop/container UI and no separate launcher.
- Unreal-facing work is not a handful of fake API stubs. It requires proving the Windows loader/runtime, UE platform dependencies, actual RHI/shader formats, audio/input, Pak/IoStore and save behavior.
- Mali-G57 support for the required D3D12/Vulkan feature set is **unproven**. The 2.8 GB low-memory target versus the game's published 8 GB Windows minimum remains a severe feasibility risk.
- The earlier under-300-MB APK target is provisional because bundling a lawful Windows compatibility stack may exceed it.
- **Architecture selected for investigation only. No Box64/Wine/VKD3D runtime has been integrated, no Windows x64 smoke test runs in the APK, and no SurrounDead launch is claimed.**
- Next real gates: (R1) Android 15 process/userspace feasibility; (R2) self-authored Windows x64 smoke program through Box64+Wine inside the APK; (R3) D3D12/Vulkan feature proof on Mali-G57; (R4) actual Unreal title-screen launch; (R5) measured low-RAM stability. Stop or revise the route if a gate fails.

## 43. Product architecture correction — native Android engine required (2026-12-10)

- The user clarified that the target is **not** a Winlator-like Windows compatibility environment. The required deliverable is one dedicated APK with a native ARM64 Android game runtime/engine.
- Added `docs/NATIVE_ANDROID_PORT_ARCHITECTURE.md` as the new architecture source of truth. It explains the ValDroid comparison accurately and defines gates N0–N5.
- ValDroid's native route is not a universal Windows-game engine: it uses Valheim's Linux build, a matching Unity Android player, ARM64 Unity Mono and a managed-code bridge. SurrounDead is an Unreal Engine 5 Windows x64 native-code game; its inspected folder contains Windows EXE/DLL/Pak files but no Unreal project/source tree or Android game binaries.
- This difference is decisive: the current Windows EXE + PAK inventory is insufficient to produce a faithful native UE5 Android build. A real native build requires the game project/source and Android-compatible modules/plugins, or an independently proven authorized native recompilation/reimplementation path. Paks alone are content, not game code or an Android engine.
- Marked `docs/INTERNAL_WINDOWS_RUNTIME_ARCHITECTURE.md` as **SUPERSEDED**. Box64/Wine work is historical research only and must not be presented as the requested engine. The latest Box64 Android compile attempt failed; the Wine Bionic build was still running at the time of this update. Neither is part of the selected product path.
- No playable APK, native Unreal runtime, or successful SurrounDead launch is claimed.
- Next: audit the repository and available official/source inputs for a legitimate native-buildable game target (Gate N0), then establish exact UE version/RHI requirements. Do not create another diagnostic APK or continue the Windows compatibility stack as the main route.

## 44. ValDroid comparison and active no-source route (2026-12-10)

- Verified the upstream ValDroid project description: its native mode uses a matching Unity Android player and ARM64 Unity Mono to run Valheim's managed C# game code. It uses Valheim's Linux build, not the Windows EXE. Its Box64 engine is a separate fallback. Source: https://github.com/udarmolota/ValDroid.
- SurrounDead differs fundamentally: the supplied game is an Unreal Engine 5.6 Shipping build with a native AMD64 PE executable (SizeOfImage 172,445,696 bytes, `.text` 124,422,716 bytes, approximately 512,585 `.pdata` function records), not a managed C# game assembly.
- Therefore, ValDroid's Unity/Mono runtime cannot be reused as SurrounDead's game engine. The comparable no-emulator path would be **game-specific static recompilation**: translate SurrounDead's own AMD64 code into ARM64 and implement the required Unreal/Windows-facing services natively. This is an engineering hypothesis, not a demonstrated capability.
- Current package inventory: 272 documents / 66 folders scanned, no Unreal project descriptor, plugin descriptor, Build.cs, Target.cs, populated Source tree, Android `.so`, or IoStore containers; 2 Pak files, 8 EXEs, 30 DLLs. The PC Shipping package alone cannot be rebuilt as a normal UE Android project.
- The existing `translator/` code has PE mapping/relocation/import inventory and a tiny fail-closed ARM64 encoder subset. It is not a complete recompiler, ABI runtime, UE runtime, renderer, or playable port. The user's actual EXE is not in this repository, so no game-specific coverage percentage has been measured yet.
- Updated `docs/NATIVE_ANDROID_PORT_ARCHITECTURE.md`, `docs/STATIC_RECOMPILATION_RESEARCH.md`, `docs/TECHNICAL_FEASIBILITY.md` and `README.md` to make this distinction explicit and choose static recompilation as the active no-source research candidate.
- Confirmed latest CI on commit `7a12c4fcd8d66011743c7c23e0baf4f5c177a9b9`: `x64 instruction inspector checks`, `Native port research checks`, and `Experimental Android startup APK` all passed. These are code/diagnostic-shell checks only, not a playable game test.
- Box64/Wine workflows remain frozen as manual historical experiments. No Windows compatibility stack is being selected as the requested engine.
- Next five engineering gates: (1) raise translator analysis to full per-function/CFG coverage and prove its report against the actual EXE; (2) implement x64 architectural state/flags/SIMD/atomics and a sound ARM64 code-generation backend; (3) implement PE relocation, imports, TLS, unwind and Windows x64 ABI/runtime glue for translated code; (4) map Unreal Engine 5.6 runtime modules, dynamically loaded APIs, Pak/IoStore and graphics/audio/input requirements; (5) produce a native ARM64 proof that executes a real translated game function and then a controlled game subsystem. No APK packaging before these pass.


## 45. Durable continuation record (2026-12-10)

- Added `docs/WORK_LOG.md` as the chronological anti-duplication record. It captures fixed user requirements, existing foundations that must not be rebuilt, explicit abandoned/rejected paths, exact MOVSXD and CI commits, observed workflow run IDs/results, and the update protocol for every future continuation.
- CI evidence for `994ea413a826757d2817d12be85bd675c223aa22` was rechecked: Android/translator push run `48651365294` passed including Rust tests and Android unit tests; x64 inspector run `48651378867` passed; native research run `48651378696` passed including ARM64 compilation and Python inspector tests.
- The Android workflow ran unit tests and did not package/upload an APK. No diagnostic APK was created.
- Next task is explicitly constrained in `WORK_LOG.md`: audit current instruction coverage, then implement one additional high-frequency x64 instruction with bounded forms, tests, and host/ARM64 CI. Do not duplicate already implemented modules.


## 46. Bounded CDQE translator increment (2026-12-10)

- Commit `014bbe6897e54229e8ae51ed6caf4fbf58c938a4` adds x64 `CDQE` (`48 98`) to the function-level translator, lowering the implicit EAX-to-RAX sign extension to AArch64 `SXTW X0, W0` using the established register map.
- Tests assert exact output words and instruction count. `CWDE` and `CDQ` are explicitly tested as unsupported, preserving fail-closed behavior.
- The translator README and durable `WORK_LOG.md` now record this increment. CI has not yet been checked for this new commit; treat it as unverified until all relevant jobs finish.
- This is one instruction-level improvement, not a general x64 execution engine. The next task is selected only after CI and a review of existing instruction-frequency/unsupported-opcode evidence; no duplicate subsystem work.


### CDQE CI checkpoint

- For code commit `014bbe6897e54229e8ae51ed6caf4fbf58c938a4`, push native research run `48651921833` and PR native research run `48651930993` passed, including ARM64 Rust compilation and host translator tests. Push x64 run `48651921856` and PR x64 run `48651930819` passed.
- Android source-test runs `48651921653` and `48651930876` were still installing Android SDK platform/build tools at the last check; Kotlin unit tests had not started. Keep this explicitly pending until rechecked.
- Detailed evidence is in [WORK_LOG.md](WORK_LOG.md). No APK packaging occurred.


## 47. Register PUSH/POP lowering (2026-12-10)

- Commit `08af53523d1cc05c5b66af707d1f0ebfd42d755b` adds bounded register-only 64-bit x64 `PUSH` and `POP` lowering using X4 as guest RSP. It handles the x86 special cases PUSH RSP and POP RSP and rejects immediate/16-bit forms.
- Exact instruction-word tests cover normal and RSP-special-case behavior. The README and [WORK_LOG.md](WORK_LOG.md) record the scope.
- Critical unresolved precondition: X4 must be a host-addressable pointer to mapped guest stack memory. The guest-memory allocator/translator integration is not implemented or proven by this patch. CI has not yet reported for this commit.
- Next work must resolve/prove guest stack address mapping and execute translated output in a controlled ARM64 harness before broadening stack instruction support.


## 48. Guest-to-host address mapping boundary (2026-12-10)

- Review found that direct PUSH/POP lowering from commit `08af53523d1cc05c5b66af707d1f0ebfd42d755b` would dereference guest RSP as a host pointer, contradicting the integer-only `GuestMemory` design. The unsupported lowering and tests were withdrawn in `ce7b6d88cf8c8e952cbbd4c4bd48c6efabdc45e7`; PUSH/POP must not be listed as supported.
- Commit `427316d785aa4d9d8b797d8d578db0948bf2f26d` adds checked guest-VA ↔ host-address calculations on `RuntimeRegion`, including range/overflow tests. It is a mapping primitive, not a complete guest-memory bridge or executable stack implementation.
- CI was not yet visible for this commit when recorded. Detailed rationale and test scope are in [WORK_LOG.md](WORK_LOG.md).
- Next: separate guest architectural RSP from the host backing address in runtime state and define safe load/store dispatch. Directly treating RSP as a host pointer is prohibited.


## 49. x64 architectural flags model (2026-12-10)

- Added `translator/src/x64_flags.rs`, exposed by `lib.rs`. It models RFLAGS status bits and implements width-checked ADD, SUB/CMP, logical-result updates, and all 16 x86 condition predicates (including parity). Tests cover carry/borrow, signed overflow, auxiliary carry, parity, IF/DF preservation, and reserved bit 1.
- Commits: `d4ad5e4a717db039a47d22b4fe2006f5bc8b2e48`, `c5da54e3f38cfd1873097f49f276f6c895e5092d`, `4c51980df5a3ae20ce002ab318eac2dd90066c14` (test correction).
- This is not yet integrated with a CPU interpreter, the translated branch emitter, or a dispatcher. Treat it as a reusable semantic primitive, not executable engine support. CI for these latest flags changes was not yet visible.
- Guest address bridge CI for `427316d785aa4d9d8b797d8d578db0948bf2f26d`: x64 inspector push run `48652614160` passed; native ARM64 compile + host tests passed in push run `48652614297` and PR run `48652626705`. Android Kotlin unit-test runs `48652614047` and `48652626515` remained pending SDK installation at last inspection.
- Next: connect existing thread context to a small dispatcher/interpreter boundary without confusing guest virtual addresses and host pointers. Detailed test evidence and the withdrawn PUSH/POP attempt are in [WORK_LOG.md](WORK_LOG.md).


## 50. Guest-thread arithmetic state integration (2026-12-10)

- Commit `e96e5e44fc6fd02c1491ff1fbd0caa8ed4fddfca` connects `x64_flags.rs` with `GuestThreadContext`: condition evaluation uses stored RFLAGS; bounded ADD/SUB update an architectural GPR slot and RFLAGS; 8/16-bit writes preserve upper bits, 32-bit writes zero-extend, 64-bit writes replace the register. Invalid indices/widths are rejected without state mutation.
- Tests cover width semantics, flag conditions and error non-mutation. This is not yet an instruction decoder/dispatch loop, a memory operand interpreter, or a full CPU executor.
- CI for this newest commit was not visible at the time of writing. See [WORK_LOG.md](WORK_LOG.md) for exact prior workflow states.
- Next: define an explicit interpreter-step boundary from decoded operands into these state helpers and checked guest memory. Do not use host pointers as guest virtual addresses.


### CI checkpoint — guest memory and arithmetic state

- Guest mapping commit `427316d785aa4d9d8b797d8d578db0948bf2f26d`: x64 inspector passed; native ARM64 compilation and host tests passed on push and PR. Android unit tests remained in progress.
- Thread-context state commit `e96e5e44fc6fd02c1491ff1fbd0caa8ed4fddfca`: push and PR x64 inspector checks passed. Push native ARM64 compilation and host tests passed; PR ARM64 compile passed and host tests were still running. Android source tests were still in setup at last check.
- Exact run IDs and limitations are in [WORK_LOG.md](WORK_LOG.md). No APK packaging occurred.


## 51. First bounded x64 interpreter step (2026-12-10)

- Added `translator/src/interpreter.rs` and exported it from `lib.rs`. `interpreter::step` decodes and executes one instruction against `GuestThreadContext`.
- Supported subset is limited to NOP, register-register MOV/ADD/SUB/CMP/AND/OR/XOR/TEST (32/64-bit), CDQE, register MOVSXD, direct JMP and all 16 direct Jcc predicates. The interpreter uses the new architectural RFLAGS model and returns an explicit outside-code transfer outcome for a future dispatcher.
- Memory operands, immediates, PUSH/POP, CALL/RET, SIMD, atomics, indirect flow, exceptions and OS services remain unsupported and fail closed. This is a first interpreter step, not a complete x64 CPU/runtime.
- Commits: `05086231cc5d5056f42bd25f8264ca5dc32a20e0`, `df98085a9156cab1117af2f2de26684bdd404439`. Tests are recorded in [WORK_LOG.md](WORK_LOG.md). CI for this newest change is pending.
- Next: implement bounded memory operands through checked guest-memory access APIs, then revisit stack/call/return only after dispatcher semantics exist.


## 52. Checked guest-memory MOV in interpreter (2026-12-10)

- Added `interpreter::step_with_memory`, supporting MOV between 32/64-bit GPRs and guest memory through the permission-checked `GuestMemory` API. Effective-address subset: base register, optional scaled index, signed displacement, and RIP-relative addressing. Segment overrides and absolute/no-base addressing are rejected.
- Tests cover load/store, indexed and RIP-relative addressing, read-only and unmapped memory, and context non-mutation on faults. Guest virtual addresses are not used as raw host pointers.
- Commits: `45c69893efd68a7491b99a1228bc25a4e49a25f7`, `80ed4516de55f2de2eb76737e655c55da1c461db`, `eec6ae3414417ac6c17c022392f5507a8b8eca02`. CI pending for this increment.
- Next: validate this path, then extend supported widths/operations and add stack/call-return through checked guest memory and explicit dispatcher state.


### Interpreter CI correction

- Initial checked-memory interpreter build failed because its error enum derived Copy while wrapping non-Copy GuestMemoryError. Fixed in `1534e2c55db797f3d4ec5b19df4416f4086d8291`; x64 inspector push run `48653579396` passed formatting/decoder tests.
- Full host, Android ARM64 and Android unit checks were triggered again on `a62c8bbf8d009dbf9b595335fd86b71f615163cf` and were still pending at last inspection. Exact run IDs and remaining warning are recorded in [WORK_LOG.md](WORK_LOG.md).


## 53. Guest stack and direct CALL/RET interpreter support (2026-12-10)

- GuestStack now supports exact-byte push and checked RSP updates. GuestThreadContext writes to RSP synchronize its GuestStack state.
- The bounded interpreter now handles direct relative CALL and near RET via checked GuestMemory: CALL stores next RIP at the decremented guest RSP; RET reads the return address and advances RSP. Memory errors and RSP mismatch are rejected without mutating the thread context. External targets are surfaced for a future dispatcher.
- Tests cover internal call/return, external return handoff, stack memory permissions, RSP mismatch and synchronization. Indirect calls, RET imm16, native API dispatch and complete Windows call ABI remain unsupported.
- Commits: `2848a0a0e0a94f6ce1e967f7d0c2178b55a48486`, `8117ec0f289bd6b6c6c2b733a8c568bae7990d30`, `828f4236663517c321020e188b0236a4b866653f`, `a00af7e701c0f8ebe3f7ee443d6920e81297449a`. CI is pending; see [WORK_LOG.md](WORK_LOG.md).


### CALL/RET validation correction

- First CALL/RET compile failed on a stale helper name in SUB; corrected in `9e304d9d1a13298816ab5639e786acc40ab45719`.
- Next host test run passed ARM64 compilation and 166 tests, with one failure caused by the new stack test fixture starting outside its declared stack range. Fixed fixture in `546d236811307abb235de9ba2fda94e23e8584fe`. Full checks must be rerun before this milestone is validated; details in [WORK_LOG.md](WORK_LOG.md).


### CALL/RET and memory arithmetic validation status

- CALL/RET implementation after the stack-test fixture correction passed native ARM64 compilation and all host translator tests in push run `48654211333`; x64 inspector passed in `48654211352`. Android unit tests were still pending SDK setup.
- A subsequent increment adds checked memory arithmetic/logical operations and LOCK rejection; its CI runs `48654495841`, `48654495798`, `48654495726` were still in progress at last check. Detailed scope and status are in [WORK_LOG.md](WORK_LOG.md).


### Checked memory arithmetic CI result

- Commit `6e11402c63bd4bba43a4b7020c95c015378f7dc8`: x64 inspector run `48654495798` passed; native ARM64 compilation and host translator tests passed in `48654495726`. Android/Kotlin unit tests were still pending SDK installation in `48654495841`.
- This validates only the bounded checked-memory arithmetic/logical subset. Remaining CPU gaps are listed in [WORK_LOG.md](WORK_LOG.md).


## 54. Interpreter stack and immediate operand coverage (2026-12-10)

- Added checked register PUSH/POP using GuestMemory and exact GuestStack updates, including x86 PUSH RSP pre-decrement value and POP RSP replacement semantics. Memory faults and invalid stack values fail closed.
- Added immediate register MOV, ADD/SUB, CMP and AND/OR/XOR/TEST forms for supported 32/64-bit operands. CI caught an ordering bug where generic MOV dispatch intercepted MOVABS; fixed by handling immediate operands in the unified MOV match in `1ee8046f551951ef1a352138db7c5e7ac1f1028f`.
- The failing CI on `29e4e0b809852c20402fd852c2f2533df22bb7ae` had 171 passing tests and one MOVABS test failure. Re-run after the fix is required; see [WORK_LOG.md](WORK_LOG.md).
- The next task after verification is a bounded interpreter dispatcher over registered guest code ranges and explicit external import handoff. Windows API bridges and Unreal startup remain unimplemented.


## 55. Bounded guest interpreter dispatcher (2026-12-10)

- Added `dispatcher.rs` with `GuestProgram`, a registry of non-overlapping guest x64 code regions. It runs interpreter steps, follows branches into other registered regions, reports external targets for later services, and enforces an instruction budget.
- Tests cover cross-region JMP, CALL/RET, external target handoff, loop budget exhaustion and invalid region maps.
- This is an interpreter dispatcher, not execution of cached ARM64 translated code; external targets are not invoked. The native translated-code dispatcher and Windows API bridge remain missing.
- Commits: `75e1b731a0d85d7a5b6a565d80a3bed0a5111185`, `702255df3cd7f61bc35a95433953a1a6bdbd995b`. CI pending; see [WORK_LOG.md](WORK_LOG.md).


## 56. Indirect calls and first Win32 memory-service bridge (2026-12-10)

- Interpreter now distinguishes external CALL targets from external branches and supports indirect CALL/JMP via GPR or checked guest memory. This is needed for import-table call patterns.
- Added `win32_services.rs` with a registry for selected memory APIs: memcpy, memmove, memset, RtlCopyMemory, RtlMoveMemory, RtlZeroMemory and RtlFillMemory. Calls use Windows x64 integer argument registers, validate the return address/stack, use GuestMemory permissions and cap operations at 16 MiB. No arbitrary host function pointer invocation is used.
- `GuestProgram::run_with_services` can route an external indirect CALL target to a registered service, execute it and resume at the guest return address. This is a narrow initial bridge, not a complete Win32 API implementation.
- Commits: `4c9256b357ceb610ee39b06e21409b3423f9bbf7`, `d2350e1f5b63a60e9358a09b4ba34916a67a3493`, `30fde7fb37cc31f8261243adf6f1c8292aafe81c`, `9cf45b07ddbce05c3659886494bb7ef2fadb6c6c`, `f89a68a192a0df872dc62fa7fa519db0ec071e8c`, `bd89d1302ef27b225a26e0df1ddc0e3507332384`. CI pending.
- Next: validate, then implement virtual-memory/heap services; many other Windows and Unreal subsystems remain blockers.


### Win32 memory-service validation correction

- Service bridge initially failed to compile because its error enum derived Copy over GuestMemoryError; corrected by removing Copy. Four later tests exposed incorrect test fixtures with RSP at 0x8000 instead of the already-pushed return slot 0x7ff8. Fixtures corrected in `736e831b99bb19dde0d3d30957c54b10d6556198`.
- Full CI is running on `b73e7de7d5444f302662f308e333a70a4002452c`: native `48656043560`, x64 `48656043548`, Android `48656043537`. Details in [WORK_LOG.md](WORK_LOG.md).


## 57. Guest virtual memory allocator foundation (2026-12-10)

- Added `guest_virtual_memory.rs`: guest VA allocations round to 4 KiB pages and 64 KiB base granularity, skip already mapped regions, enforce a bounded user VA range, support exact-base release, and allow protection changes only for complete allocations. GuestMemory retains W^X enforcement.
- Tests cover page rounding, collision handling, unmap, alignment, size validation and protection policy.
- Not yet connected to Win32 VirtualAlloc/VirtualFree/VirtualProtect or the Unreal loader. CI pending. See [WORK_LOG.md](WORK_LOG.md).


### Win32 memory-service CI result

- Commit `b73e7de7d5444f302662f308e333a70a4002452c` passed native ARM64 compilation and host tests (`48656043560`), x64 inspector checks (`48656043548`), and Android unit tests (`48656043537`). This validates the bounded memory-service bridge, not the complete Win32 API surface.
- Guest virtual allocator code added afterward is still awaiting CI. See [WORK_LOG.md](WORK_LOG.md).


## 58. VirtualAlloc/VirtualFree/VirtualProtect bridge subset (2026-12-10)

- Added GuestMemory permission preflight and integrated GuestVirtualMemory with the checked Win32 service registry.
- Implemented VirtualAlloc for combined MEM_RESERVE|MEM_COMMIT, VirtualFree for MEM_RELEASE/size=0, and VirtualProtect for complete allocations only. Page protections map to GuestMemory permissions; W+X and unsupported flags are rejected. Dispatcher now has a run mode that supplies the guest VM manager to imported calls.
- Tests cover allocation, protection and old-protection output, free/unmap, unsupported W+X/flags, and an IAT-style indirect call into VirtualAlloc. Latest CI pending; detailed commits and limits in [WORK_LOG.md](WORK_LOG.md).
- Still missing: MEM_RESERVE-only/partial commit, partial-page protection, heap APIs, last-error semantics, file/process/thread/synchronization APIs, and Unreal-specific services.


### Virtual memory service CI correction

- The first VirtualAlloc/Free/Protect integration failed ARM64 compile due to a missing `GuestMemoryAccess` import. Fixed in `35156873a177d8910cda91942aa0b83032239bd9`; full latest checks are running on `85265ee9438c359698b5a3c1b1156c3d64f49f50`.
- Exact failure and run IDs are in [WORK_LOG.md](WORK_LOG.md).


### Virtual-memory service CI result

- Revision `85265ee9438c359698b5a3c1b1156c3d64f49f50` passed native ARM64 compilation and host translator tests (`48656786084`) and x64 inspector checks (`48656785988`). Android unit tests were still pending Gradle setup in `48656786028`.


## 59. Per-thread Win32 state service subset (2026-12-10)

- GuestThreadContext now carries LastError, ProcessId and ThreadId.
- Win32 service registry now includes GetLastError/SetLastError, GetCurrentProcessId/GetCurrentThreadId, and pseudo-handle GetCurrentProcess/GetCurrentThread.
- This does not implement real host threads, process objects or synchronization. CI is pending on `dff6c8b`; see [WORK_LOG.md](WORK_LOG.md).


### Guest thread metadata migration correction

- Adding per-thread LastError/ProcessId/ThreadId exposed one additional test initializer in `abi_marshalling.rs`; corrected in `69d5593b34682be854b4c5c116c32799f10b8350`. Re-run CI before validating this increment.


### Per-thread Win32 state CI result

- Revision `fbdae2af5d2961993af723e44f98e7a1f702ee9e` passed host translator tests and Android ARM64 compilation in native run `48657371681`. The missing ABI-test initializer was corrected first. Android/Kotlin tests were not part of this run.


## 60. Sparse guest memory backing (2026-12-10)

- GuestMemory now uses lazily allocated 4 KiB pages; unwritten pages read as zero. Large virtual regions no longer allocate a host Vec equal to the reservation size.
- VirtualAlloc service requests are now capped at 1 GiB per allocation; copy/fill APIs remain capped at 16 MiB. Added a 64 MiB sparse reservation test.
- This reduces eager memory use but does not change physical RAM limits or provide aggregate memory pressure management. CI pending. See [WORK_LOG.md](WORK_LOG.md).


### Sparse memory and VirtualProtect transaction

- GuestMemory uses lazy 4 KiB pages, allowing zero-filled 1 GiB virtual reservations without eagerly allocating 1 GiB of host backing. VirtualAlloc and VirtualProtect are capped at 1 GiB per allocation; copy/fill remains capped at 16 MiB.
- VirtualProtect now writes the previous protection value through a preflighted transactional operation, including when the output pointer aliases the target allocation.
- Latest host/ARM64 CI pending. Exact commits and test scope in [WORK_LOG.md](WORK_LOG.md).


## 61. Guest heap manager and Windows Heap* services (2026-12-10)

- Added a guest heap manager backed by sparse GuestVirtualMemory arenas: 16-byte alignment, first-fit allocation, free-block coalescing, arena growth, zero-memory allocation, reallocation and stable process heap. Each heap is capped at 256 MiB; process heap cannot be destroyed.
- Added GetProcessHeap, HeapCreate, HeapDestroy, HeapAlloc, HeapFree, HeapReAlloc and HeapSize bridge handlers. Dispatcher now supports a runtime bundle containing guest VM and heap managers.
- An end-to-end dispatcher test performs two indirect import calls (GetProcessHeap then HeapAlloc) and writes to the returned guest block. CI pending; see [WORK_LOG.md](WORK_LOG.md).
- Remaining gaps: HeapCompact/HeapValidate/HeapLock/HeapUnlock, true process/thread synchronization, allocator exception semantics, heap serialization and full Windows API coverage.


### Heap service sequence coverage

- Added a direct bridge-call test for HeapAlloc, HeapSize, HeapReAlloc, HeapFree and HeapDestroy, including byte preservation across reallocation. The dispatcher integration test covers GetProcessHeap then HeapAlloc. Latest test run pending.


## 62. VirtualQuery guest memory information (2026-12-10)

- Added allocation lookup by any interior guest address and preserved both initial allocation protection and current protection.
- Added a VirtualQuery bridge handler for the x64 48-byte MEMORY_BASIC_INFORMATION structure. It reports committed/private guest allocations and returns zero for unknown addresses or a buffer shorter than 48 bytes.
- Tests cover an interior address, original versus current protection, region size and invalid query cases. Native host tests, ARM64 compilation, package-inspector tests, x64 decoder checks and Android/Kotlin unit tests passed on the corrected commit. See [WORK_LOG.md](WORK_LOG.md).


## 63. Windows guest system information (2026-12-10)

- Added a bounded GetSystemInfo bridge handler that writes the x64 48-byte SYSTEM_INFO structure into guest memory and reports AMD64 guest architecture, 4 KiB pages and 64 KiB allocation granularity.
- Added a service-call test verifying guest architecture and key system fields. This deliberately reports the guest ABI rather than the ARM64 host.
- CI for this increment pending. This is a conservative compatibility profile, not full Windows host discovery. See [WORK_LOG.md](WORK_LOG.md).


## 64. Native system-information alias (2026-12-10)

- Added `GetNativeSystemInfo` to the same checked service implementation as `GetSystemInfo`; both return the same 48-byte AMD64 guest structure because this runtime's guest process is x64.
- Extended tests to verify byte-identical output and independent guest-call return flow. The preceding `GetSystemInfo` commit passed native, ARM64 compile, x64-inspector and Android unit workflows; this alias increment is awaiting CI.
- This is one more narrow Win32 compatibility surface, not a complete API layer or evidence that the game starts. See [WORK_LOG.md](WORK_LOG.md).


## 65. Guest TLS CI correction (2026-12-10)

- CI exposed an error-precedence bug in the TLS manager's capacity-boundary test: unknown module IDs were masked by the global attachment-capacity error. Validation now checks module identity first.
- The correction is committed as `e952cd3fbb2706c700b7dae0beff3a0fd6d8978d`; the rerun must pass before this TLS foundation is treated as validated. It remains incomplete Windows TLS: TEB/TLS vector integration, callback invocation, and loader/thread notifications are still outstanding.
- No stage was marked complete, and no APK was produced. See [WORK_LOG.md](WORK_LOG.md).


## 66. Strict guest Win32 import allowlist (2026-12-10)

- Added an explicit import allowlist for the implemented Kernel32/KernelBase services and a small UCRT/MSVCRT memory-routine subset. Supported names map to deterministic guest thunk tokens intercepted by the dispatcher.
- Unknown DLLs/symbols, API-set names, forwarded exports and ordinal imports fail closed; no guessed addresses or host function-pointer casts are used.
- This is a bounded import-resolution foundation, not a complete Windows DLL loader. It has not been compared against the user's actual executable import table and is not yet a complete PE-load-to-entry-point pipeline. CI pending; see [WORK_LOG.md](WORK_LOG.md).


## 67. PE mapping with strict Win32 imports (2026-12-10)

- Added an integrated loader entry point that resolves normal and delay imports through the explicit supported-API allowlist, patches guest IAT slots with intercepted thunk tokens, and only then maps the PE image into guest memory.
- The service registry is returned with the loaded image and must remain alive while guest code can call those thunks. Unsupported imports fail before any guest page is mapped.
- Tests cover successful IAT binding and fail-closed behavior for an unsupported import. This still does not load arbitrary Windows DLLs, execute TLS callbacks, establish a TEB, register runtime unwind data, or start the EXE. CI pending; actual SurrounDead import coverage is unknown. See [WORK_LOG.md](WORK_LOG.md).


## 68. Guest TEB, TLS-vector wiring, and unwind metadata registry (2026-12-10)

- Implemented a bounded guest-memory TEB representation with per-thread TLS vector, process/thread identity, stack bounds and LastErrorValue. Added explicit synchronization helpers with interpreter thread state.
- Wired module static-TLS block attach/detach into the TEB TLS vector, including rollback when a module index exceeds the configured vector.
- Added a per-module x64 unwind metadata registry that validates runtime-function tables, UNWIND_INFO and chained-record references and supports guest-IP lookup.
- Not complete Windows semantics: no GS-base setup/GS-relative instruction execution, no TLS callback execution, no SEH dispatch, no actual stack unwind/register restoration, and no language-specific exception handling. CI previously caught and led to correction of a Copy-derive compile error; the corrected TEB/unwind build is pending. No APK.


## 69. Coordinated guest TEB/TLS teardown (2026-12-10)

- Added orderly teardown for a guest thread: prevalidate TEB/vector and attached TLS mappings, clear every module TLS vector entry, release each module's TLS block, then unmap the TEB and vector.
- CI passed Android ARM64 compilation, host translator tests and package-inspector tests on source revision `a7fc71277690` (run `48668325370`). This validates the TEB/TLS-vector and unwind registry foundations, but not the newer coordinated teardown commit; that commit's CI is still running.
- TLS callbacks are not yet executed, GS-base/GS-relative execution is absent, and unwind metadata is registered/looked up but not applied to unwind a stack or dispatch exceptions. No APK.


## 70. Checked integer x64 frame unwind (2026-12-10)

- Added transactional one-frame unwind for supported integer Windows x64 operations: PUSH_NONVOL, ALLOC_LARGE/SMALL, SET_FPREG and SAVE_NONVOL/FAR. It restores checked nonvolatile GPRs, updates guest RSP within stack bounds and returns to the caller address read from guest memory.
- Unsupported XMM/machine-frame operations, chained unwind execution, SEH handler dispatch and language-specific exception personalities fail closed or remain unimplemented. The unwind registry is therefore not a complete Windows exception runtime.
- Added success and no-mutation-on-failure tests; latest CI pending. No APK.


## 71. Unwind test-fixture correction and frame-register validation (2026-12-10)

- Corrected the synthetic unwind test so the saved nonvolatile register and caller return address are mapped inside the guest stack memory; the previous fixture wrote at the exclusive end of its mapped region and failed with `UnmappedAddress`.
- `UWOP_SET_FPREG` now validates the frame register against the Windows x64 nonvolatile GPR set before reading it. This prevents invalid volatile/RSP frame-register values from changing guest RSP.
- CI was rerun by the branch workflow after this commit. Until that run passes, the change is not marked validated.
- Stage 1 remains OPEN: TLS callbacks are only returned as work items, GS-base/GS-relative execution is absent, DLL loading and export forwarding are not implemented, and unwind chaining/XMM/machine-frame/SEH language handlers remain unsupported. No APK or real SurrounDead launch.


## 72. GS-relative guest access and TLS callback dispatch (2026-12-10)

- Added an interpreter entry point that accepts an explicit guest GS base and applies it to GS-prefixed memory operands. Non-GS segment overrides remain rejected; GS access without a supplied base fails closed. Includes absolute GS-relative memory tests.
- `GuestTebManager::gs_base(thread_id)` now exposes the guest TEB base for that explicit interpreter entry point. This is guest-address emulation only: no host GS register installation or scheduler context switch exists.
- Added a guest TLS callback invocation path in `GuestProgram`: Windows x64 arguments are marshalled as RCX=module base, RDX=reason, R8=reserved; it reserves the 32-byte shadow area and return slot, uses a guest sentinel return address, executes through the existing bounded dispatcher, and restores the caller's architectural context after a normal return. A callback that does not return to the sentinel fails closed. Synthetic tests cover normal RET and non-returning budget exhaustion.
- Callback invocation is now possible only for callback code already registered in `GuestProgram` and only within the currently implemented interpreter instruction subset. It is not yet a complete loader-managed process/thread attach-detach lifecycle, does not handle callback failures/SEH, and does not prove compatibility with the game's TLS callbacks.
- Latest Android test run: Rust translator suite reported 243 passed, 0 failed; Kotlin unit-test compilation could not resolve JUnit because Maven Central returned HTTP 429. New GS/TLS-callback changes require a fresh CI run before validation.
- Stage 1 remains OPEN: no full DLL/export/forwarder/API-set loader, no host GS integration, no complete x64 SEH/language handler or chained/XMM/machine-frame unwind, and no real game executable validation. No APK or game launch.


## 73. Callback dispatcher wiring and GS call-site integration (2026-12-10)

- Completed the explicit `gs_base` parameter plumbing through every interpreter memory-operand path; the earlier CI compile identified remaining call sites that had not been updated. All memory instructions now pass the same per-step GS base argument.
- Connected `GuestProgram::run_tls_callback` inside the dispatcher (rather than leaving only test references). It sets Windows x64 callback arguments, reserves 32-byte shadow space and return slot, detects a guest sentinel return, restores caller context, and preserves LastError. This is a bounded callback invocation facility, not yet automatic loader/thread lifecycle orchestration.
- The initial CI run caught two integration defects (missing GS argument at several interpreter call sites and callback method insertion at the wrong location). Both were corrected in the latest source commits; the new revision still needs a fresh CI result.
- Stage 1 remains open and is not represented as 100%: DLL export/forwarder resolution, API-set mapping, loader lifecycle, host GS context switching, full unwind/SEH and real game validation are not implemented.


## Stage 1 status update — 2026-12-10

Implemented since the prior map: bounded guest TEB/TLS-vector lifecycle; explicit guest GS-relative memory access through an injected GS base; TLS callback invocation through the dispatcher using Windows x64 argument registers, shadow space and sentinel return; DllMain invocation with BOOL capture; PE export name/ordinal/forwarder parsing; guest DLL export registry with bounded forwarder resolution; mixed import binding (Win32 service thunks plus registered guest DLL exports); partial integer/XMM/machine-frame unwind support; language-handler metadata lookup.

Validation: latest completed native host translator test + Android ARM64 compile run passed at source revision `9f21d2b5d3d06789fadc2ded0c1335a9772dfa76`; x64 instruction inspector passed. A newer run for the latest DllMain registry bridge is queued/in progress. Android Gradle unit tests have separately encountered Maven Central HTTP 429 while resolving JUnit; do not treat that as a code failure or as a pass.

Stage 1 remains OPEN, not 100%: no complete dependency search/load graph, API-set schema resolution, LoadLibrary/GetProcAddress runtime services, complete DllMain/TLS process/thread lifecycle with Windows-correct ordering and rollback, host GS-base context switching, chained unwind execution, full SEH/VEH/language-specific exception dispatch, or real SurrounDead executable/DLL validation. The current import and unwind paths are bounded prototypes. No playable game launch or APK.


## Stage 1 continued work — 2026-12-10 (latest)

Additional implemented foundations: PE TLS directory index-9 parsing is connected to `GuestTlsManager::register_pe_file_module`; a synthetic PE test validates TLS index write, initial data/zero-fill allocation and callback relocation. Guest DLL metadata now supports export names, ordinals, forwarders, bounded forwarder recursion, normal+delay IAT binding, module-handle lookup, GetProcAddress-style guest-memory string/ordinal decoding, and DllMain entrypoint invocation. Guest TLS callbacks and DllMain can execute through the dispatcher with the guest TEB base as GS plus the available Win32 service/VM/heap runtime. Unwind support now includes integer frames, XMM6-XMM15 saves, machine frames, language-handler metadata lookup and bounded multi-frame walking.

Validation at source revision `1b0e9260bd766084c7c55e376aea93868a6fc2b0`: Android ARM64 Rust compile passed; host translator tests passed; x64 instruction inspector tests passed; package inspector tests passed. Android Gradle unit tests are still running and have previously been blocked by Maven Central HTTP 429. A newer run is needed for changes after this revision.

Still not complete: full dependency DLL search/load graph, API-set schema resolution, dynamic LoadLibrary/GetProcAddress as callable Win32 services, automatic Windows-correct process/thread DLL/TLS lifecycle and rollback, host GS context switching, chained unwind execution, complete SEH/VEH/language-specific exception dispatch, broad Win32 API coverage, and validation against the actual SurrounDead EXE/DLLs. Stage 1 remains OPEN. No game launch or APK.


## Latest Stage 1 increment — API-set contract parsing (2026-12-10)

- Added `translator/src/api_set_v6.rs`: bounded Windows API-set namespace v6 parser with validated namespace/table ranges, capped counts, UTF-16LE validation, contract normalization, importer-alias selection and default host fallback.
- Synthetic parser tests cover host selection and malformed schema inputs. CI for revision `14ef6ce7966436b15a960f548ca1d4ef9f926bfa` is pending; do not count this increment as validated until the run completes.
- This is not API-set runtime integration: the schema is not yet acquired from the guest PEB, v4/v5 are unsupported, PE import and forwarder resolution do not consult this map, and selected host DLLs are not loaded automatically.
- Stage 1 remains OPEN. The next work stays within Stage 1: connect API-set contract resolution to the guest DLL dependency loader, then continue the callable dynamic loader services and Windows-correct module lifecycle. No game launch or APK.



## Stage 1 increment — API-set import bridge (2026-12-10)

The v6 API-set parser is now connected to PE import resolution: `GuestDllRegistry::resolve_imports_with_api_set` maps API-set contract DLL names to the correct importer-specific/default host DLL before resolving exports. This works only for modules already registered in the guest DLL registry. The namespace is still caller-supplied rather than read from the guest PEB; forwarder strings are not API-set-aware; dependency search/loading and callable dynamic loader APIs remain absent. A fresh CI run is required after these source changes. Stage 1 remains OPEN; no game execution or APK.


## Stage 1 increment — PEB-backed API-set resolution (2026-12-10)

The guest runtime now has a bounded minimal x64 PEB mapping with the API-set namespace pointer at PEB offset 0x68. It maps the supplied API-set v6 schema read-only, reads the pointer and size back from guest memory, and parses the namespace through that guest pointer. The TEB now exposes the PEB pointer at offset 0x60. DLL export resolution can use the PEB-backed namespace, including API-set contracts inside forwarded exports. Synthetic tests cover these paths. This is not a complete Windows PEB/Ldr implementation and does not dynamically load DLLs or provide callable LoadLibrary/GetProcAddress yet. Stage 1 remains OPEN; no game launch/APK.


## Stage 1 increment — process PEB attachment to thread TEB (2026-12-10)

`GuestPebManager::attach_thread` now links an already-created process PEB into a guest thread's TEB at the Windows x64 PEB pointer offset (0x60). Together with the PEB's API_SET_MAP pointer at 0x68, this creates a testable guest-memory chain for API-set lookup. This remains a minimal synthetic process-environment model, not Windows process creation or a complete loader. Validation is pending for the latest source revision; Stage 1 remains OPEN.


## Latest Stage 1 validation checkpoint — 2026-12-10

The latest API-set v6 / PEB / TEB source revision (`31082810d071649deea24f7ccb563d91aee961f6`) passed the completed CI checks: Android ARM64 Rust compilation, native translator tests, x64 instruction inspector tests, package inspector tests, and Android Gradle unit tests (runs `48673865614`, `48673865564`, and `48673865497`). These are source and synthetic/unit validations only; they do not execute SurrounDead.

**Stage 1 is still OPEN.** Remaining work includes automatic dependency DLL search/load and transactional rollback; callable LoadLibrary/GetProcAddress services; Windows-correct process/thread TLS and DllMain lifecycle ordering; host GS context switching; chained unwind execution; complete SEH/VEH/language-handler dispatch; and broad required Win32 API coverage. Validation against the actual SurrounDead EXE and dependent DLLs is currently blocked because those original binaries are not present in the repository or this execution environment. Do not call the stage complete or advance to Stage 2 on the basis of synthetic tests. No playable APK or game launch exists.


## Stage 1 closure requirements consolidated — 2026-12-10

See [STAGE1_CLOSURE_GATE.md](STAGE1_CLOSURE_GATE.md) for the seven mandatory gates and acceptance tests. This document is a specification, not a claim of implementation. Current code has bounded PE/registry, PEB/TEB/TLS and unwind foundations, but does not yet provide a recursive transactional DLL loader, callable dynamic loader APIs, automatic lifecycle orchestration, automatic GS context switching, chained unwind execution, SEH/VEH dispatch, or validation against the original game binaries. Stage 1 remains OPEN and Stage 2 remains blocked.



## Stage 1 implementation increment — two-phase guest module-set loader (2026-12-10; CI pending)

A new `guest_module_set_loader` coordinates a pre-discovered dependency closure. It pre-registers exports for every supplied PE before binding imports and mapping images in dependency-first order, so known cyclic DLL references can be resolved. It validates root/image inputs and duplicate bases before memory mutation, and rolls back already mapped images if a later module fails. PE files without an export directory now receive an empty export table rather than being rejected.

This is a source-level coordinator, not a complete Windows loader. It still requires the caller to provide the dependency graph, PE bytes and guest base assignments; it does not search Windows DLL paths, fetch files from SAF itself, invoke TLS callbacks or DllMain, expose callable LoadLibrary/FreeLibrary thunks, start the process, switch GS automatically, or execute the game. Four preflight tests cover early rejection without memory mutation; they do not test real PE images. CI run `48677712000` was in progress at the last observation. **Stage 1 remains OPEN; no SurrounDead launch or playable APK has been achieved.** See the exact commit and test record in [WORK_LOG.md](WORK_LOG.md).



## Android game-folder ingestion and PE dependency preflight (2026-12-10/11)

The Android home action now invokes a read-only SAF-backed scanner that recursively finds PE32+ AMD64 EXE/DLL files, parses bounded normal and RVA-based delay-import tables, and reports the executable's reachable DLL closure, duplicate basenames, malformed modules, and dependencies absent from the selected game folder. This is an inventory/preflight connection only. It does not load or execute guest modules, implement missing Windows APIs, start threads, translate the complete x64 ISA, mount Pak content, or render the game. See [WORK_LOG.md](WORK_LOG.md) for commits and current validation status.



## Rust translator / Android JNI connection (2026-12-11; CI pending)

The Rust crate now exports a bounded C ABI for x64 instruction inventory and is configured as an Android ARM64 static library. Android CMake builds that library with the NDK clang linker and links it into the JNI shared library. The native device report invokes a small decoder smoke sequence to verify the link. CI was updated to build the JNI library without packaging an APK. This verifies only a narrow decoder call path; it does not make the interpreter a complete x64 CPU or execute the game. See [WORK_LOG.md](WORK_LOG.md) for exact commits and CI status.



## Guest module address planner and automatic module-set load

The Rust module-set loader now includes deterministic preferred-base/fallback address planning and an auto-load entry point that uses the plan to map a supplied dependency closure. The planner prevents overlap and aligns PE image reservations to 64 KiB. Synthetic tests cover collisions and map/unmap lifecycle; CI for the corrected tests is pending. This still requires the caller to provide the graph and PE bytes, and it is not a process launcher or game executor.


## SAF-to-JNI-to-Rust PE loader connection (2026-12-11; CI pending)

The Android runtime-preflight action now passes the discovered root executable's existing read-only SAF file descriptor through JNI into the Rust PE loader. The Rust static library exposes an opaque guest-memory handle and a bounded PE-load C ABI. The JNI bridge reads at most 256 MiB, invokes the Rust loader's relocation, page-protection, and explicit Win32 import-binding path, then reports the mapped guest image metadata. Synthetic FFI tests cover an import-free PE32+ image and invalid input. The C ABI does not expose guest virtual addresses as host pointers.

This is the first actual SAF → JNI → Rust PE-loader call path; it replaces the earlier C++ section-copy simulation. The handle is currently destroyed at the end of the probe, so this does not yet retain the image for the dispatcher. Only the root executable is loaded; recursive DLL retrieval from SAF, process startup, TLS/DllMain attach, guest instruction execution, Unreal services, Pak/VFS, graphics/audio/input, and game startup remain unimplemented. CI for the integrated source was pending at the last check. Stage 1 remains OPEN; no playable APK or gameplay has been demonstrated. See WORK_LOG.md section 120 for commits and exact CI run IDs.


### CI evidence update — SAF/JNI/Rust loader bridge (2026-12-11)

The source revision through commit 77c59bdc2846ebd5d42075d3c7d9d20512243703 passed the x64 inspector, native research (including Android ARM64 Rust compile), and Android/translator workflows. The JNI shared library build and Android unit tests passed on that revision. The subsequent MainActivity SAF-descriptor integration commit 1ed06c5931a16d31eede446ce2c5aa2c0fa51480 also passed its JNI/Kotlin build step; its Android unit tests were still running at the last check. These are CI validations only; no game binary was available for runtime validation and no APK was packaged.


## Translator increment — x64 NOT register form (2026-12-11)

The bounded function translator now supports register-only x64 NOT for 32-bit and 64-bit GPRs using AArch64 ORN. This preserves flags because ORN does not update NZCV, matching x86 NOT's flag-preservation semantics. Memory forms and unsupported widths remain rejected. Exact encoding/rejection tests were added. CI for source commit ee18e732b87ff4fb94e89247adf61e018c0d981a is queued (run 48689527041), not yet validated. This is an isolated translator increment only; Stage 1 remains open and no game launch/APK is claimed.


## CI confirmation — x64 NOT register translation (2026-12-11)

Commit ee18e732b87ff4fb94e89247adf61e018c0d981a passed native ARM64 compilation, host translator tests and Unreal package-inspector tests (run 48689527041). Android/JNI source build, Rust translator tests and Android unit tests also passed (run 48689581876). No APK was packaged and no game startup was tested. The register-only NOT lowering is therefore validated as an isolated source/test increment only.


## x64 NEG flags helper (2026-12-11)

Added X64Flags::neg for 8/16/32/64-bit operands. It computes the result and x86-defined CF/AF/OF/ZF/SF/PF while preserving unrelated RFLAGS bits. Regression tests cover zero, nonzero, signed minimum, truncation, wraparound and invalid widths. Commit 5cd0bd199aa0240da5219030485f1fabb2a39150 has no observed CI run yet. The helper is not yet connected to interpreter/translator execution, so do not count NEG as executable guest instruction support.


## Interpreter integration — x64 NEG (2026-12-11)

The checked guest interpreter now handles x64 NEG for GPR and memory operands using the shared x64 flag semantics helper. It applies architectural register-width behavior and checked guest-memory writes; memory faults leave guest flags/RIP unchanged. Tests cover register and memory forms, signed-minimum overflow, zero, upper-bit preservation, and write-fault rollback. Commit 8e87e57e685cd1bddc3b975b5edc9d9191c6a7a4; CI was not yet visible at documentation time. This does not make the interpreter a complete CPU or permit SurrounDead startup. Stage 1 remains OPEN.


## NEG follow-up — low-byte register views (2026-12-11)

CI for the first interpreter NEG integration found that AL was not represented in the common register-view layer. The NEG register/memory tests otherwise passed; the host suite reported 316 passed and one failed. Commit 948386f50ba80dd7899237362e0ecf50f94ac466 adds low-byte GPR aliases (including R8L–R15L) and width-8 reads/writes. High-byte legacy aliases remain unsupported. CI runs 48704742197 and 48704742212 were in progress at the time of this update. This is not a full byte-register or x64 implementation.


## Integration checkpoint — persistent runtime boundary (2026-12-11)

The NEG/low-byte register correction at 948386f50ba80dd7899237362e0ecf50f94ac466 passed all three push workflows (native research 48704742197, x64 inspector 48704742325, Android/translator 48704742212). The current Android JNI handle still owns GuestMemory plus individually loaded root PE images; it does not yet own the dependency-closure LoadedGuestModuleSet, GuestProgram, GuestThreadContext/stack, GuestTebManager, or Win32 service managers as a single process session. The SAF bridge supplies only the root executable descriptor. This is the next architectural integration boundary, not a reason to jump directly to the PE entry point. Stage 1 remains OPEN and there is no playable APK or verified game launch.


## Transactional module-set bridge (2026-12-11)

The persistent Rust handle now has a separate retained `module_sets` collection and a bounded C ABI that accepts a caller-supplied EXE/DLL inventory, builds the PE dependency graph, plans addresses and maps the complete supplied closure through the existing rollback-capable loader. It reports module/cycle/missing-external counts and the root entry point but deliberately does not run TLS, DllMain, or the process entry point. C++ JNI now exposes the same operation for names + file descriptors + sizes, and Kotlin declares the native method. Remaining Android gap: SAF must recursively discover and supply the module inventory and invoke the new JNI method. CI is pending after the initial compile failure was corrected. This still is not a runnable game process.


## Android SAF module-closure handoff (2026-12-11)

The existing `RuntimePreflight.scan` dependency closure is now the source for a new MainActivity path: open each reachable PE file read-only through SAF, enforce a 256-module / 256-MiB aggregate input cap, and call `nativeLoadModuleSet` with names, descriptors and sizes. JNI reads the files and invokes Rust's transactional module-set C ABI. All descriptors are closed in `finally`. The older single-root-PE load path is superseded in this preparation flow. Android/JNI CI is pending for the latest C++/Kotlin changes. The mapped set is retained in the runtime, but no process entry point or Unreal code is run.


### Runtime integration checkpoint — 2026-12-11

The Android SAF → JNI → Rust transactional dependency-closure path is implemented. Android CI run `48705694134` completed successfully, including the JNI library build linked with the Rust runtime and Android unit tests. The docs-only follow-up run `48705726151` also passed. Commit `f33e63ce41cf8ae359822cd22a54e32437513a12` adds a regression test for exclusive load modes; this exact commit still needs a fresh CI pass.

The runtime now rejects mixed standalone/module-set loads and duplicate module-set loads in a single guest address space. This prevents overlapping/ambiguous session state. The loaded dependency closure and DLL registry remain owned by the runtime handle.

**Not yet integrated:** loaded PE executable sections are not yet converted into a dispatcher GuestProgram; there is no complete process-session owner for PEB/TEB/TLS, thread stack/context and Win32 services; TLS callbacks, DllMain and the EXE entry point remain intentionally uncalled. Therefore this is a validated source/JNI loading milestone, not a runnable Windows process and not a playable SurrounDead port. APK packaging and device launch remain future gates.

**Next engineering task:** derive executable-only code regions from validated PE section metadata and map them into the dispatcher without copying data sections as code. Add fixture tests for section permissions, bounds and entry-point containment before wiring process initialization.


### Executable code-map integration checkpoint — 2026-12-11

A bounded dispatcher code map can now be derived from already mapped PE images. It includes only read+execute and non-writable regions, validates mapped-region ownership/ranges, checks that nonzero entry points reside in executable code, and enforces a 128 MiB aggregate copy budget. Header/data regions are excluded. The persistent module-set runtime retains this map together with its DLL registry and guest memory; a failed map build rolls back the module set.

This is a code-map integration milestone only. The interpreter remains a limited x64 subset. The session still lacks a fully initialized Windows process environment and scheduler. PEB/TEB population, dynamic TLS lifecycle, callbacks, DllMain, exception startup path and the EXE entry point remain gated; no game code is being started. The code map duplicates executable bytes, so actual memory feasibility must be profiled against the device before increasing its cap.

Commits: `5807553` (mapped region size API), `6379851` (validated executable-only GuestProgram builder), `114d1ce` (persistent module-set session owns the map). CI for `114d1ce` is pending. Next block: process/thread bootstrap composition—bounded guest stack reservation, TEB/PEB structures and per-thread TLS vector wiring—without invoking guest startup callbacks until all required invariants and import services are implemented.


### Coordinated process bootstrap checkpoint — 2026-12-11

Added `translator/src/guest_process.rs` and exported it from the crate. It composes the existing PEB/API-set mapping, TEB/TLS-vector creation, explicit guest stack mapping and x64 thread context into a single fail-closed bootstrap API. It also coordinates thread teardown and prevents destroying a process PEB while guest threads remain. Four tests cover composition, rollback, teardown ordering and invalid stack input.

This is not a Windows process scheduler or executable startup: it is not yet owned by the persistent C ABI/JNI runtime, does not register TLS metadata from the loaded module set, and does not invoke TLS callbacks, DllMain or the EXE entry point. CI for this increment is pending. Next: bridge validated TLS metadata and module identities from the transactional PE loader into the process coordinator, preserving rollback.


The coordinator now also accepts an already validated `TlsThreadTemplate` for a mapped PE image and attaches its initialized block to a selected thread's TEB TLS vector. A synthetic integration test checks the image TLS-index slot, vector pointer, initialized bytes and full thread cleanup. Automatic extraction/registration from the module-set loader is still not wired, and callbacks remain disabled.


### PE module-set TLS metadata checkpoint — 2026-12-11

The transactional module-set loader now retains validated static TLS templates per module, including relocated raw bytes, zero-fill, index-slot RVA, callback addresses and deterministic module IDs. It validates all templates before mapping any image, preserving no-partial-map behavior on malformed TLS metadata. The process coordinator can register a retained module's template against its mapped base. This bridge is not yet invoked by the C ABI session and does not execute TLS callbacks or DllMain.


### Transactional static TLS batch bridge

The process coordinator can now register the retained static-TLS templates for an entire loaded module set through one prevalidated batch. The batch checks all module identities, capacity, template sizes and writable/readable image index slots before mutation, and restores prior slot values if a later write fails. The coordinator reports how many modules were registered. This remains an API-level bridge: the persistent C ABI/JNI handle does not yet own or invoke the process coordinator, and TLS callbacks/DllMain/EXE startup remain disabled. CI for the latest bridge commit has not yet returned a workflow run; do not count it as validated.


### Persistent C ABI process bootstrap milestone

The persistent native runtime handle now owns a process coordinator and exposes an explicit bootstrap C ABI. Given a caller-provided valid Windows API-set namespace, PEB/API-set guest addresses, stack bounds and a loaded executable module set, it can construct the guest process PEB, initial TEB/TLS vector, stack and thread context; it then batch-registers retained static TLS templates and attaches those TLS blocks to the initial thread. This is only structural bootstrap. No TLS callbacks, DllMain or EXE entry point are run. The JNI/Kotlin layer does not call this function yet, and Android still needs a real API-set namespace source. The first test run found a Result-vs-Option mismatch in two rollback assertions; commit 987f9b1 corrects it, and fresh CI is required. No APK or playable port exists yet.


### Android process-bootstrap JNI bridge (2026-12-11)

The persistent C ABI process bootstrap is now exposed to Android through JNI and a Kotlin SAF picker. The picker accepts a caller-supplied raw binary `ApiSetNamespace` dump, applies a 16-byte–16-MiB size bound, and passes the descriptor to native code. JNI invokes the Rust bootstrap with bounded guest PEB/API-set/stack addresses and reports the resulting PEB, TEB, TLS vector and static-TLS counts. Failed one-shot bootstrap attempts close the runtime session so the UI cannot accidentally reuse it.

The input is deliberately not guessed: `apisetschema.dll` is not accepted as though it were the in-memory PEB namespace blob. A compatible namespace dump from a Windows environment is still required. Thus the Android source bridge is implemented, but end-to-end bootstrap with real namespace data remains unverified. No guest callbacks, DllMain, EXE entry point or game code are invoked. No APK has been packaged. New JNI/Kotlin changes are awaiting fresh CI.


### SAF/API-set validation hardening (2026-12-11)

The Android SAF bridge reads API-set data through a bounded input stream (maximum 16 MiB), then passes a byte array through JNI. This avoids assuming document-provider descriptors are seekable. A new non-mutating Rust C ABI validator checks the supported API-set v6 namespace before process creation. Invalid or unsupported files return `API_SET_INVALID` without consuming the one-shot process bootstrap or destroying the already loaded PE module set; a different file can be selected without reloading the modules. The Rust validator has valid/malformed/null-input tests. Fresh Android/JNI, Rust, and APK-assembly CI is pending.


## 2026-12-11 implementation checkpoint — LEA and Android bootstrap validation

- Guest interpreter commit `29d3f40021874dfb5ec543605bf5dc51bd40eb41` adds bounded 32/64-bit `LEA` execution: base/index/scale/displacement and RIP-relative forms; no guest-memory read is performed. Segment overrides and unsupported destination forms fail closed. Tests cover effective-address semantics, 32-bit zero extension, flags preservation and rejection without partial mutation.
- LEA CI runs `48709872737` (Android/translator), `48709872745` (x64 inspector), and `48709872758` (native research) were still running/queued when this checkpoint was written. Do not mark the change verified until they finish.
- Earlier bootstrap/JNI CI runs `48709660880` and `48709656454` had progressed through SDK setup; one was linking the JNI library and the other was running Android unit tests. APK assembly and artifact upload had not completed at the last poll.
- The JNI/API-set integration remains only a bootstrap attempt. A real compatible API-set namespace dump is still an external prerequisite; the test fixture is not usable game input.
- No TLS callbacks, DLL attach callbacks, EXE entry point, complete Windows API surface, DirectX/Vulkan renderer, Unreal Pak VFS, audio/input integration or actual game launch are implemented. There is no demonstrated playable APK.

- Verification update: for LEA commit `29d3f40021874dfb5ec543605bf5dc51bd40eb41`, run `48709872745` passed the x64 decoder tests; run `48709872758` passed ARM64 Rust compilation, host translator tests and package-inspector tests. Android source/JNI/Kotlin run `48709872737` was still in SDK setup at the latest poll. Do not call the complete Android integration validated yet.

- Earlier API-set/JNI commit `874323ac86c0ca1c6ba41ab3ac8ab82ce5fe81a7` now has a successful Android pipeline run `48709656454`: JNI library linked, Kotlin unit tests passed, debug diagnostic APK assembled and uploaded. Artifact `surroundead-android-diagnostic-apk` (ID `16484454432`, 2,136,494 bytes; expires 2026-12-25). It is not a playable game build. The later LEA commit's Android pipeline remains pending.


## Step 1 — x64 interpreter coverage expansion (2026-12-11)

The bounded interpreter now includes SHL, SHR and SAR for 8/16/32/64-bit GPR and checked guest-memory operands, with immediate or CL counts, width-aware count masking, x86-defined flag updates, and rollback-safe memory writes. Sixteen-bit GPR aliases and 16-bit memory widths were added. Commits: `17e627b7888963b3cbcae7e0b8d6a78ba01beee8`, `594d2e8fe798557a57649b39bd9342a4eed65d3d`.

**Step 1 is still OPEN.** SIMD/XMM register state and instruction support, atomic/LOCK behavior, architectural exception delivery/SEH, broader instruction families and full execution integration are not implemented. This increment is not a complete x64 CPU and does not imply game compatibility. CI must pass for the new commits before this slice is marked verified.


### Atomic instruction checkpoint — Step 1 (2026-12-11)

The interpreter now supports XCHG and CMPXCHG on the implemented register/memory widths, and a restricted LOCK prefix on supported memory RMW instructions (ADD/SUB/AND/OR/XOR/XCHG/CMPXCHG). Register state is staged before commit; memory writes are checked before flags/RIP/register state is committed. Commit pair: `b4f3719804d47ebeeb9b490877bd7ea157431a47`, `7c15cab94d0c0c5e4be5d0f12d43e0f12725a601`.

The current interpreter is single-threaded. Its mutable-memory access gives serialized behavior in this path only; a parallel guest scheduler requires a proper shared atomic backend. CI for the first atomic commit is pending. Step 1 remains open: SIMD state/instructions and architectural exception delivery/SEH are absent, along with broader ISA coverage.


### CPU backend feasibility gate — Step 1

A research checkpoint identified Unicorn Engine as a potential complete x86-64 CPU core for an ARM64 Android host: upstream advertises x86-64 guest support, Android platform support, and NDK builds including `arm64-v8a`. Its upstream license is GPLv2, while this repository currently uses MIT. Unicorn is only a CPU emulator; Windows userland APIs, DLL lifecycle, process services and game integration would still remain outside the CPU core. Do not integrate it or change project licensing without explicit owner approval. Upstream references are recorded in WORK_LOG.md. Step 1 remains open; the custom interpreter is still a limited subset.



## CPU backend decision and implementation checkpoint (2026-12-11)

The approved direction is **Unicorn as an isolated x86-64 CPU backend; the existing project runtime remains the Windows/PE/Unreal compatibility layer**. A separate crate now exists at `cpu/unicorn-backend/`, pinned to `unicorn-engine 2.1.5` with x86-only features. It exposes checked guest-memory mapping, GPR/RIP access and instruction-count-limited execution. Synthetic tests cover a short MOV/ADD program and reject W+X mappings and unbounded instruction requests. A dedicated host CI workflow was added.

This component is explicitly separate from the main MIT translator/runtime and carries GPL-2.0-only metadata. The main repository license has not been changed. The crate is not yet linked into the Android application, and separation into a crate is not by itself a legal determination that an eventual combined APK/shared library has no GPL obligations. Any packaging/distribution integration remains gated on a license/provenance review.

**Not yet verified:** the new host CI run has not yet been inspected; Android ARM64 cross-compilation has not been established; no adapter synchronizes Unicorn CPU state with the existing guest memory/thread structures; Windows syscalls, exceptions/SEH, DLL lifecycle, graphics/audio/input and Unreal services remain outside the CPU core. Step 1 remains OPEN, and no game execution is claimed.


Validation: host CI run `48711745347` passed for the isolated backend's compile and three synthetic tests. An Android ARM64 cross-compilation job was added afterward, but no run result is available yet. No Android JNI/runtime linkage or guest memory/thread state synchronization exists at this checkpoint. Step 1 remains OPEN.

## Latest verified checkpoint — 2026-12-11

**Block 2 complete at the bounded runtime/lifecycle layer.** The C ABI process bootstrap now integrates ordered TLS block attachment, TLS callback dispatch, and dependency-first DLL_PROCESS_ATTACH through `GuestDllLifecycle`; rollback is retained on attach failure. The EXE's AddressOfEntryPoint is deliberately not called using the DllMain ABI. A regression test covers this distinction.

Verified source commits: `e497b4df7901f0453aff3be5f14dd88a8ec2ce75` (lifecycle regression test) and `ea362737be4b98283cf2c6fc0518c122674b64b1` (CI policy). Push checks passed: Android JNI build + translator/Android unit tests `48794050649`; native Android ARM64 compile + host/Python tests `48794039975`; x64 formatting/decoder tests `48794039947`.

The Android CI workflow now builds/tests the JNI library and runs Android unit tests without assembling or uploading any APK. **No diagnostic APK is produced.**

**Still not complete:** the actual SurrounDead executable entry point has not been dispatched; real game TLS callbacks/DllMain have not been validated against the user's PE files; unsupported Win32 imports/instructions remain; there is no renderer, Pak VFS, audio/input integration or playable APK. Next engineering block is controlled EXE entry-point execution with a correct Windows x64 startup frame and explicit fail-closed handling. This checkpoint does not establish game playability or POCO C71 performance.


## 2026-12-11 — Block 3 continuation status

The process-start path now has a bounded EXE entry dispatcher and explicit Android JNI start/resume calls. A review then found that DLL/TLS initialization accepted any external dispatch stop as successful. Commits 939f09666e4e8f4359686f113f7776e9714ce58f and 7b870f1fb69bacf55a1ee772acba305f39b87659 correct this: only the private return sentinel is accepted; unresolved external targets fail closed, and a TLS attach failure releases the attached TLS block. A regression test covers accepted sentinel versus rejected unresolved target.

This hardening is source-complete but awaits CI. Block 3 remains open. Next: add a synthetic end-to-end retained-runtime test covering module-set load, process bootstrap, ordered DLL/TLS attach and EXE entry dispatch. Do not move to Block 4 until the Block 3 integration test and required host/Android CI gates pass. Passing CI still does not mean SurrounDead itself is playable.


### Block 3 — synthetic C-ABI start/resume integration test added (CI pending)

The retained-runtime regression test now loads a synthetic EXE, performs process bootstrap, starts the entry point with a one-instruction budget, resumes the initial thread to execute RET, checks the private return sentinel and final stack pointer, then verifies the entry cannot be started or resumed again. Commits: a24142eb888cf6da7da42d0c8d763ba9e776b083, 9c9c5a98c64669cc17c2292cbc7ff47f1590a2e8, 20a9ef1b9dd0f3287d5abbbf6b0b9c4098cce3d6. This test is source-only and is not yet CI-validated. Next task: inspect the workflow results for the latest source, fix actual failures, and add negative coverage for unresolved imports in DLL/TLS callbacks. Block 3 remains open.


## Bloque 3 — cierre verificado (2026-12-11)

Bloque 3 queda cerrado para el runtime sintético de proceso: dispatcher de entry point EXE con marco x64 acotado, start/resume a través del handle persistente, lifecycle TLS/DLL con validación fail-closed y prueba C-ABI end-to-end sobre un PE sintético.

CI del commit de código `9f58551fae84726ffe91ad37019d8d98d3a9ce09`: x64 decoder/formatting run `48799782059` PASS; Android JNI + translator/Android unit tests run `48799782090` PASS; Android ARM64 compile + host tests job `150034408847` en run `48799782034` PASS; Unreal package inspector job `150034409340` en run `48799782034` PASS.

Este cierre **no** acredita arranque del juego, compatibilidad completa de Windows/Unreal, rendimiento en POCO C71 ni APK jugable. No se empaquetó APK. Continúan pendientes los servicios Win32/Unreal que requiera el juego, el sistema completo de archivos Pak/VFS, renderizado, audio, entrada y pruebas con los binarios originales.

**Siguiente: Bloque 4 — auditoría priorizada de imports y servicios reales requeridos por el ejecutable y sus DLL, seguida de implementación comprobable; mantener el fallo cerrado para APIs aún no implementadas.**


### Bloque 4 — estado actual

Se añadieron servicios CRT acotados `memchr` y `strnlen`, con bindings de imports y pruebas. `memchr` lee incrementalmente y se detiene en la primera coincidencia, sin exigir que la cola completa esté mapeada. Commits: `c887224280b5769ac14dc60d08d2aa2e196cf6dd`, `3a469f02473a3951174db089ceb595335bcf951f`, `23397ebe3018bd302ec1a039a26475bd8d19bf01`, `755b42d268c1d85ff082e1ca0d370c92bc56450e`. CI del código más reciente aún pendiente (runs `48801499039`, `48801499074`, `48801499230`). Existe referencia a 38 dependencias Windows en el inventario, pero no se han recuperado nombres exactos de las funciones importadas; no atribuir estos dos servicios al import table real del juego.


## Bloque 4 — ampliación agrupada (2026-12-11)

Se incorporaron wcsnlen y wcsncmp para cadenas UTF-16LE acotadas, además de RtlCompareMemory con comparación incremental de prefijo. Se añadieron bindings UCRT/MSVCRT/NTDLL y pruebas sintéticas. Commits: 9e2dabf89f86c39b3547485fca9a18cbf75862b2, b65b9d5b609de37a8c3830bbfa437c66a239bc9e y 4fb1a67889a8ca2afe9be22e8e48a667621f5f1a.

CI de las ampliaciones está pendiente/en ejecución. No marcar como verificado hasta completar Rust, ARM64 y Android/JNI. Estas APIs son cobertura genérica; no se ha demostrado que estén en los imports del juego. El inventario disponible menciona 38 dependencias Windows, pero no contiene los nombres exactos de las funciones importadas.


## Bloque 4 — consolidación y criterio de cierre (2026-12-11)

Se añadieron servicios CRT acotados (`memchr`, `strnlen`, `wcsnlen`, `wcsncmp`) y NTDLL RTL (`RtlCompareMemory`, `RtlCopyMemory`, `RtlMoveMemory`, `RtlZeroMemory`, `RtlFillMemory`) con bindings y pruebas sintéticas. No son imports confirmados de SurrounDead.

CI observado para el conjunto RTL: x64 decoder `48803117914` PASS; backend Unicorn aislado host + Android ARM64 `48803150079` PASS; inspector Unreal `48803150068` PASS. Android/JNI `48803150152` y el job de compilación/pruebas native translator del run `48803150068` seguían en ejecución en el último sondeo. Unicorn permanece aislado y no enlazado al APK por su licencia GPL-2.0-only.

**Bloque 4 no está cerrado.** Faltan loader PE completo EXE/DLL, CPU x64 suficiente para el ejecutable real, modelo de threads/scheduling/sincronización Windows, servicios de archivos y loader que requieran los imports reales, unwind/SEH y validación con los binarios originales. El inventario actual solo documenta 38 dependencias DLL sin nombres exactos de funciones importadas; los binarios originales o un informe PE detallado no están disponibles entre los archivos accesibles de esta sesión. No implementar APIs arbitrarias ni marcar el bloque terminado sin esa evidencia.


## Bloque 4 — rollback transaccional del conjunto PE (2026-12-11)

Se corrigió una ruta de fallo en `load_dependency_closure`: si la fusión de la tabla de thunks de un módulo con el dispatcher Win32 del proceso falla después de mapearlo, ahora se desmonta también ese módulo recién cargado y luego los módulos anteriores, en orden inverso. Antes, el error de `merge_from` podía salir con `?` y dejar mappings vivos aunque la operación global hubiera fallado. Si cualquier desmontaje falla, se devuelve `RollbackFailed` en vez de ocultar el fallo original. Commit: `b104155888cc52aadb91f208b82fdec0cbecd239`. CI del nuevo commit pendiente de comprobación. Este endurecimiento no equivale a loader completo ni a compatibilidad del ejecutable real.


## Bloque 4 — UCRT string imports del inventario real (2026-12-11)

El inventario completo del EXE principal está ahora disponible en `surroundead_imports_completos.txt`. Se ampliaron los servicios CRT acotados con `wcscat_s`, `strncpy`, `wcsncpy` y `strncpy_s`, incluyendo bindings explícitos y prueba sintética de dispatch para las operaciones de copia/append. Commits: `f22d4f4`, `2fe4850`, `9a7a32a`, `832bfb7`, `f832f84`.

La CI del commit `f832f84` (Android/JNI `48814223875`, x64 inspector `48814223799`, native research `48814223746`) aún debe concluir. Esta ampliación cubre cuatro símbolos CRT observados; no cierra el grupo UCRT ni el Bloque 4. El inventario deja claro que siguen pendientes numerosos imports KERNEL32/USER32/MSVCP140, excepciones x64, dependencias delay-load y la ejecución integrada del EXE original.


## Bloque 4 — servicios VCRUNTIME/CRT adicionales (2026-12-11)

Se añadieron búsqueda de cadenas narrow/wide (`strstr`, `strchr`, `strrchr`, `wcsstr`, `wcschr`, `wcsrchr`) y 16 servicios CRT de clasificación de caracteres/cambio de mayúsculas, con pruebas sintéticas y allowlist explícito. Las funciones narrow son ASCII y las wide Unicode; todavía no equivalen a los locales UCRT de Windows.

Cobertura estática actual: 96 de 996 imports normales enlazados por el puente, 900 fuera del allowlist; 112 imports diferidos pendientes de clasificación/resolución. CI del commit `238b56c3` pendiente (x64 `48817008642`, Android/JNI `48817008636`, ARM64/native `48817008668`). Bloque 4 continúa abierto.


## Cierre del Bloque 4 — estado consolidado al 11-12-2026

El Bloque 4 sigue ABIERTO. Se ha avanzado el puente CRT del EXE principal hasta 118/996 importaciones normales reconocidas por el allowlist estático; 878 siguen fuera de ese allowlist y 112 imports delay-load se clasifican por separado. Este contador no equivale a dependencias de ejecución pendientes: una importación puede resolverse mediante export de DLL invitada, una implementación Win32 nativa o quedar fuera del camino Android solo después de probar que es opcional. No se deben crear stubs para inflar el contador.

Trabajo nuevo: el mapper PE expone el directorio de excepciones x64 como RUNTIME_FUNCTION validado; el cargador transaccional de dependencias registra .pdata/.xdata en GuestUnwindRegistry antes de mapear módulos. Commits: e50ed4747ff58dfff670da0d18243a044ce6a34b y e4f332799d0bc92bfa40603683be12f021bbc447. CI de e4f3327 está en ejecución al actualizar esta sección.

Para cerrar Bloque 4 aún se exige: (1) conectar el registro de unwind con la ejecución y llamadas RtlLookupFunctionEntry/RtlVirtualUnwind, SEH y excepciones MSVC; (2) cerrar la dependencia real del EXE y de las DLL incluidas, incluyendo imports normales y delay-load por resolución comprobada; (3) implementar los servicios Win32 realmente alcanzables en arranque/juego, especialmente archivos/handles, hilos/sincronización, memoria y runtime MSVC/UCRT; (4) ejecutar el EXE original con sus DLL en el runtime ARM64 integrado, depurar los fallos y repetir; (5) pasar CI host, Android/JNI y ARM64; y (6) demostrar arranque estable del juego con la ruta de datos original. Las ventanas/UI Win32 que no tengan equivalente Android deben quedar adaptadas al ciclo de vida Android o justificadas como no alcanzables.

No se declara Bloque 4 terminado por tener el parser o el registro de metadatos: todavía no hay ejecución real del EXE ni APK jugable. El Bloque 5 (Pak/VFS) empieza después del cierre verificado del Bloque 4, según el orden del proyecto.


## Block 5 parallel work — IoStore foundation (2026-12-11)

The user authorized starting Block 5 while Block 4 continues separately. The Rust module `translator/src/iostore_toc.rs` parses only the fixed 144-byte IoStore `.utoc` header, with bounded validation of magic/version/flags/counts/sizes and a minimum fixed-body-size calculation. It is registered in `translator/src/lib.rs`. Six synthetic unit tests were added. Commits: `0e4b34039d193c4d9d3b1150879c407e77f5e639` (parser), `006412b89921ed10090f8f7c5c34b2e720851407` (module registration), `f2f0eec733524d83492f920668ec7db97d64d12c` (work log). CI has not yet reported runs for this change, so the code is **unverified**. This does not establish that SurrounDead contains IoStore files; the existing inventory previously reported no `.utoc` container. No TOC body, directory index, chunk payload, decryption, decompression, VFS or asset decoding is implemented. The existing Pak footer probe remains the only PAK code and is not duplicated.


## Actualización Bloque 4 — conexión del unwind al supervisor (2026-12-11)

Se añadieron GuestUnwindRegistry::rtl_lookup_function_entry y rtl_virtual_unwind: la primera devuelve el RUNTIME_FUNCTION validado y la base invitada; la segunda aplica el unwind implementado, restaura registros XMM no volátiles y devuelve los metadatos del language handler. guest_execution::unwind_guest_thread_with_registry conecta esa operación al nivel supervisor de ejecución. Se corrigió además un error de compilación en la preparación TLS: build_tls_thread_template ya devuelve Option, por lo que se eliminó el Some anidado.

Esto todavía no equivale a la integración completa de las importaciones nativas RtlLookupFunctionEntry/RtlVirtualUnwind ni a SEH/C++ exception dispatch. Siguen pendientes la ABI real de CONTEXT, retorno de puntero a .pdata para la llamada importada, invocación de language handlers/MSVC personalities y pruebas de ejecución con el EXE original. El CI de la cabeza 006412b89921ed10090f8f7c5c34b2e720851407 está en cola/ejecución; el CI anterior falló por el Option anidado ya corregido. Bloque 4 sigue ABIERTO.


### Block 5 update — bounded IoStore TOC body reader (2026-12-11)

Commit `11ef57ffcde76df51544be63f95ce58566836811` adds a bounded parser for the mandatory IoStore TOC body tables: chunk IDs, 40-bit chunk offset/length pairs, version 4/5 perfect-hash arrays, compressed-block descriptors, v10 AES-CTR IV skipping, compression method names, optional signature skipping, and opaque directory-index extraction. It validates cursor bounds, chunk ranges, method indices and block sizes. Seven synthetic tests were added. Follow-up work-log commit: `5418e6733d93e79e4e7310ac2f92a7bad38811e7`. **Not yet CI-verified and not tested on SurrounDead files.** Directory index remains opaque; .ucas reading, decryption, decompression, partition handling, chunk metadata and VFS remain future tasks.


### Block 5 update — IoStore inventory and container pairing

The read-only Python package inspector now validates the fixed 144-byte header of each discovered .utoc and reports its basic metadata and validation problems. It also lists same-stem .ucas candidates, including partition-style suffixes, without reading payloads. Two regression tests cover valid headers/pairing and truncated headers. Commits: ebde7093d8dd8a8e03e83b5eaa66f5235eedc688 and 4d28edfc4e1a04da8c9e6ad70ba784cd3e4a04ca; work-log commit 6a43c52f88f88c31a7af65b47e019826d68a9deb. CI run 1518 is queued; this is not yet verified. No new real-game inventory has been performed, so IoStore presence remains unknown.


### Block 5 — Task 1 implementation: partition-aware IoStore payload reads

`translator/src/iostore_reader.rs` connects parsed TOC chunk ranges and compressed-block descriptors to a read-only `.ucas` partition source. It resolves logical offsets into the base `.ucas` and `_sN.ucas` partitions using the TOC partition size, supports block reads spanning a partition boundary, and returns full compressed block payloads plus chunk-overlap ranges for the next decompression stage. It fails closed on absent/truncated partitions, invalid indexes, arithmetic overflow, uncovered chunk ranges and oversized reads. Synthetic tests cover supported paths and failures. It does not decrypt/decompress or decode directory indexes. The supplied SurrounDead inventory reported Pak files but no IoStore pair, so real-game applicability remains unverified; existing Pak support still only probes footer metadata. Task 1 is implementation-complete but remains CI- and real-container-validation-gated.


### Block 5 — Android SAF bridge for IoStore partition reads

`android/app/src/main/java/org/surroundead/android/IoStorePartitionAccess.kt` maps logical compressed-block offsets to the base `.ucas` and `_sN.ucas` partition paths and reads through the existing read-only SAF access helper. Each positional read is capped at 1 MiB; partition-boundary reads are split safely. `IoStorePartitionLayoutTest.kt` covers single-file mapping, partition-boundary splits, bounded chunking, absent partitions, invalid counts and overflow. The repository also already contains a bounded Pak v11 primary-index probe and full-directory-index probe with SHA-1 checks and tests, but these are not yet proven against the user's actual Pak files. The supplied inventory previously reported no IoStore containers, so actual IoStore use remains unconfirmed.


### Block 5 — Task 1: reader implementation and focused validation

Task 1 now has a bounded Rust IoStore TOC parser and partition-aware compressed payload reader, including full chunk-ID lookup and reads across base `.ucas` / `_sN.ucas` partitions. The Android SAF adapter resolves the same partition layout and performs read-only positional reads in 1 MiB requests. Validation: workflow `48826050370` passed all 13 isolated Rust TOC/reader tests and the Android unit-test suite; workflow `48826435941` passed isolated Android ARM64 compilation, focused Rust tests and Android unit tests. The full translator suite remains blocked by unrelated parallel Block 4 dispatcher compilation errors (12 arguments supplied where 13 are required) and a prior unrelated `RtlCompareMemory` resolver test. The supplied game inventory found Pak archives but no `.utoc/.ucas`, so actual-game IoStore applicability remains unverified. The existing Pak v11 primary-index and directory-index probes are available, but actual Pak version/content validation still requires re-running the inspector on the user's original folder. No decryption, decompression or VFS mounting is claimed as part of Task 1.


## Block 5 — Task 4: Pak v11 encoded-entry metadata

Added a bounded Kotlin decoder for the packed v11 `FPakEntry` record, with six synthetic tests and archive/codec/block validation. Also completed the Task 3 SAF call chain by passing the primary index's encoded-entry size and declared entry count into the directory-index inspector. This is still metadata-only and has not been validated against the actual SurrounDead PAK files. CI for the final Task 4 commit series remains pending; the first triggered runs were still in progress and predated the final integration commits. Next: connect each live directory-index offset to a bounded slice of the primary index's encoded-entry blob and exercise the decoder through the actual inspection path.


## Block 5 — Task 5: directory-to-FPakEntry metadata connection

The primary-index probe retains its bounded encoded-entry blob, and the directory-index probe now sends its sampled live entry offsets through the bounded v11 FPakEntry decoder. The SAF inspection path passes archive size and footer compression-method count, and reports metadata for up to 12 sample paths. Added tests cover the primary blob retention, successful two-entry metadata audit, and malformed record rejection. This is source-complete but CI and real-archive validation are pending; no payload reads, decompression, decryption, extraction, or VFS mounting are implemented.
