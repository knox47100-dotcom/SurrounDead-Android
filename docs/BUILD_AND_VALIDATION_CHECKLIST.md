# Build and validation checklist

This is the repeatable Gate A/B/C validation record. A source commit is not a passing build. Record the exact commit SHA, workflow run, job, step and artifact for every pass.

## Gate A — build foundation

### Rust host tests and formatting

    cargo fmt --manifest-path translator/Cargo.toml -- --check
    cargo test --manifest-path translator/Cargo.toml --all-targets

### Android ARM64 native integration (no diagnostic APK)

The Android workflow installs JDK 17, Android platform 35, Build Tools 35.0.0, NDK 27.2.12479018 and CMake 3.22.1, then runs:

    gradle --no-daemon :android:app:externalNativeBuildDebug
    gradle --no-daemon :android:app:testDebugUnitTest

This compiles the JNI library with the Rust ARM64 static runtime and runs Android unit tests. It does **not** assemble or publish an APK. Do not add an APK packaging step for a diagnostics/probe app; APK packaging belongs to the later playable-runtime integration gate.

### Native research checks

    cargo check --manifest-path translator/Cargo.toml --target aarch64-linux-android
    cargo test --manifest-path translator/Cargo.toml --all-targets
    python -m py_compile scripts/inspect_unreal_package.py tests/test_inspect_unreal_package.py
    python -m unittest discover -s tests -v

### Required result record

- Commit SHA:
- Android workflow run / job:
- Rust/native workflow run / jobs:
- Rust test count and result:
- Python test count and result:
- Native library / test artifacts and SHA-256 (if retained):
- Any skipped checks and reason:

## Current CI diagnosis (2026-12-10)

Recent push and pull-request runs on work/pe-api-bridge-audit fail before the first step. Raw job metadata reports runner_id: 0, an empty runner name, zero steps and a two-to-three-second lifetime. There are no job logs. Earlier diagnostics builds on another branch did receive hosted runners and passed. This establishes that the current failed runs did not reach compilation; it does not identify whether the cause is a transient GitHub runner issue, account quota/billing, repository policy or branch-specific configuration.

Do not "fix" source code based on these empty runs. Do not label the current branch built. Repository owner must inspect the Actions UI/account settings for the exact startup error if runner assignment continues to fail.

## Gate B — SAF folder access

Verify on a real Android device/provider:
- [ ] Select the existing extracted game folder.
- [ ] Close and restart the app; verify persisted folder permission.
- [ ] Use the in-app saved-folder action to rescan without reopening the picker.
- [ ] Revoke the saved permission in-app; verify stale URI is removed and a new scan requires folder selection.
- [ ] Query metadata for the two Pak files.
- [ ] Read bounded byte ranges from a seekable descriptor.
- [ ] Handle a missing document cleanly.
- [ ] Handle a short read cleanly.
- [ ] Handle permission revocation cleanly.
- [ ] Detect/report a provider that cannot supply positional reads.
- [ ] Confirm original files remain unchanged.

The pure path/range tests do not replace these provider/device tests.

## Gate C — real Pak footer verification

After Gate A passes:
- [ ] Run the Android inspector against both actual Pak files.
- [ ] Save each report's filename, size, footer version, footer offset, index offset/size, encryption flag, GUID and method names.
- [ ] Compare the Kotlin result with the Rust parser on the same bounded tail bytes.
- [ ] Verify the index range does not overlap the footer and remains within EOF.
- [ ] Identify unsupported version/layout or encrypted-index cases without guessing keys.
- [ ] Only then design the version-specific index parser.

No user game data should be copied into this repository. Use metadata and bounded test fixtures only.


## Additional static dynamic-loader probe

The Rust PE inspector now scans up to 32 MiB of the `.rdata` section for known dynamic-loader API names in ASCII and UTF-16LE. This check is heuristic only. It must be correlated with disassembly; a string match is not proof of a call or runtime use.

Synthetic tests cover both encodings, case-insensitive matching, empty input and hit caps. Required validation once CI is restored:
- [ ] `cargo fmt --manifest-path translator/Cargo.toml -- --check`
- [ ] `cargo test --manifest-path translator/Cargo.toml --all-targets`
- [ ] Run the inspector against the actual Shipping executable and preserve its exact report.
- [ ] Compare loader-name hints with the executable's import table and disassembly.
- [ ] Record that missing strings do not prove absence of dynamic loading.

## Latest CI observation (2026-12-10, after API audit work)

Runs 48613948860 (Android push), 48613942233 (native PR), 48613942220 (decoder PR), 48613942219 (Android PR), and the newest PR runs 48613964482 / 48613964429 / 48613964348 all failed before any job step. Raw job metadata still reports `runner_id: 0`, an empty runner name and `steps: []`. No compiler or test command ran, so these runs do not indicate whether the new source compiles. Do not retry blindly or infer a source failure from this startup state.

Additional CI recheck after delay-load import work: runs 48614175252 (Android push), 48614152119 (native push), 48614168051 (native PR), 48614168008 (decoder PR), and 48614168036 (Android PR) also ended before the first step. The Android job reports runner_id 0, empty runner name and zero steps; native/decoder jobs show the same startup pattern. No source validation has occurred.


## Resource planner regression added (2026-12-10)

The Rust memory planner now accepts an explicit `large_heap_enabled` flag and selects Android's normal or large heap guidance accordingly. A regression test checks both values. These Android heap classes are not native-process or GPU-memory limits; the computed cap is only an internal policy ceiling. Cargo execution remains pending a real runner.


## Additional resource and graphics edge-case tests (2026-12-10)

- The graphics profile now rounds extents downward and clamps to the physical device maximum; a 7-pixel maximum regression case prevents an 8-pixel alignment step from exceeding the reported limit.
- The memory planner validates the selected heap-guidance class, rather than always requiring a nonzero normal class even when largeHeap is explicitly enabled. A regression test covers the selected large class. The app still does not opt into largeHeap; this test validates policy consistency only.
- Required validation remains `cargo fmt --manifest-path translator/Cargo.toml -- --check` and `cargo test --manifest-path translator/Cargo.toml --all-targets` on a working runner. Neither test is marked passed.


## Inventory boundary correctness (2026-12-10)

The SAF inventory now detects a further row in the current directory after reaching the 40,000-document cap. This prevents the final directory from being silently truncated when no queued subdirectories remain. Device/provider testing remains pending.


## SAF path-resolution hardening (2026-12-10)

- Path segments are still normalized across leading, trailing and repeated '/' separators for compatibility with the existing path contract; empty path continues to mean the selected root. Parent/current-directory traversal, NUL and overlong segments remain rejected.
- Child lookup now gathers all exact display-name matches. Zero matches is reported as missing; more than one match is rejected as ambiguous instead of silently selecting the first SAF provider row.
- `contains()` now returns false only for `FileNotFoundException`. Security, provider and I/O failures propagate to the caller rather than being misreported as a missing file.
- Added pure unit coverage for unique matches, duplicate-name rejection and missing-name handling.
- Validation status: source updated, but JUnit/Gradle build and real-provider tests are still pending. The GitHub Actions runner startup issue remains a separate blocker; do not mark Gate A or Gate B passed.


## Build recovery task 2 — runner-startup blocker confirmed (2026-12-10)

The workflow definitions were reviewed without finding a source-level YAML/configuration defect that explains the observed failures:
- Android workflow uses `ubuntu-latest`, checkout, stable Rust, Java 17, Android platform 35/NDK 27.2.12479018/CMake 3.22.1, Gradle 8.9, then Cargo and Android build commands.
- Native research workflow has separate Python and Rust/Android-target jobs.
- x64 decoder workflow runs Cargo formatting and tests.
- The Android module uses AGP 8.7.3, Kotlin 2.0.21, compileSdk 35, Java/Kotlin 17 and JUnit 4.13.2. Static inspection alone cannot prove compatibility or compilation.

For commit `78e5d6311d9a44d307650eae67e0e332d618bebf`, the push Android run `48622043069` and PR runs `48622053173` (Android), `48622053383` (native/Python), and `48622053392` (x64 decoder) all failed before the first step. Their jobs report `runner_id: 0`, empty runner names, and empty step lists. The job-log download returns 404 BlobNotFound. Thus no compiler, formatter, Python test, Gradle task or APK packaging command ran.

This repeats the same pre-runner pattern already seen on earlier commits. It is not evidence of a Kotlin/Rust/Python source error, and changing source or pinning random dependency versions would be guesswork. No workflow changes were made because the evidence points to runner provisioning/account/repository Actions configuration rather than a failing build step.

**External gate required:** the repository owner must open the failed run in GitHub Actions and inspect the banner/details for runner provisioning, then check repository Settings → Actions → General (whether Actions are enabled and allowed actions/runners), account billing/Actions minutes or spending limits, and any organization/repository policy restricting hosted runners. If GitHub displays a service-side runner error, wait for service recovery. Once a job actually receives a runner, rerun the affected workflow and capture the first real step failure, if any.

Current result: task 2 has been investigated to the limit of the available repository connection, but cannot be declared complete until a hosted runner executes the workflows. There is no validated diagnostics APK and no playable game APK. Do not proceed to task 3 until Gate A has real test/build output.


## Build recovery task 2 — Gate A restored and validated (2026-12-10)

**Task 2 is complete for the current validated commit** d286ae94f22aca25d4f01e465e3270114d856b45. The repository was made public by its owner, after which hosted runners started and exposed real source errors instead of failing before the first step.

Corrections made from actual CI output:
- Fixed the UNWIND_INFO parser's extra-slot value width (u16 to u32).
- Corrected the ADVAPI32 import-family classifier for Registry and Security symbols.
- Corrected regression expectations and bounded-function fixtures for AArch64 branch offsets and terminal control flow.
- Added Rust formatting normalization to the x64 workflow and committed the formatted Rust sources.
- Replaced a direct Vulkan 1.1 symbol reference with a guarded instance-procedure lookup for vkGetPhysicalDeviceFeatures2, avoiding an unresolved Android loader symbol on the minimum supported API.

Successful pull-request validation for the exact commit:
- x64 formatting and host tests: run **48631763119**, job **149457291883** — success; **126 Rust tests passed**, 0 failed.
- Native research checks: run **48631762918** — both jobs succeeded. Android ARM64 target compilation and host Cargo tests passed; **126 Rust tests passed**, 0 failed.
- Python package-inspector checks: run **48631762918**, job **149457290815** — compile passed; **5 Python tests passed**.
- Android diagnostics build: run **48631762904**, job **149457291431** — Gradle build succeeded, APK existence check passed, artifact upload succeeded.

Diagnostics artifact:
- Name: surroundead-android-diagnostics-only-not-the-game
- Artifact ID: 16447433023
- ZIP size: **1,160,943 bytes**
- Uploaded ZIP SHA-256: 542a4a9d248691175cde0c5152f7b9e708b1b0c3fad03aeae6bfa994b6e102c6
- Download: https://github.com/knox47100-dotcom/SurrounDead-Android/actions/runs/48631762904/artifacts/16447433023

This completes the CI/build recovery task and Gate A for the diagnostic/research foundation. **It does not produce a playable SurrounDead port.** The artifact is explicitly a diagnostics APK. Gate B still requires real-device SAF provider tests; Gate C still requires reading and validating the two actual game Pak files. No Pak index, VFS, game runtime, renderer or gameplay has been implemented.


## Task 3 — POCO C71 SAF and real Pak footer validation (2026-12-10)

The existing Android diagnostics app already runs `GamePackageInspector` against the selected SAF tree and calls `PakFooterProbe` for each discovered Pak (up to eight). The Kotlin probe reads only the final 1 MiB using positional reads and accepts only a known footer layout ending at physical EOF. It reports version, footer offset, index offset/size, encryption state, key GUID, frozen flag and declared compression method names. It does not parse or mount the Pak index.

- Added `docs/DEVICE_PAK_VALIDATION.md` with the exact on-device procedure and Gate B/C acceptance criteria.
- Automated foundation is green on validated commit d286ae94f22aca25d4f01e465e3270114d856b45: 126 Rust tests, 5 Python tests, ARM64 target check and Android Gradle assembleDebug/artifact upload.
- **Gate B is pending:** the diagnostics APK must be installed and exercised on the actual POCO C71; persisted SAF permission and the selected provider's seekable descriptor behavior cannot be verified by hosted CI.
- **Gate C is pending:** no real game Pak footer report has been returned yet. Synthetic tests do not prove the user's actual Pak versions or layout.
- Keep all game files on the user's device. Do not upload or commit Pak files, EXEs or extracted assets to this public repository. Only the PAK FOOTER report section and any exact provider error are needed.
- The known successful diagnostics artifact is run 48631762904, artifact 16447433023. A later successful Android run may provide a newer artifact.
- Do not start index parsing until actual footer metadata is captured and reviewed. Even a footer pass does not mean the index is parsed, decryptable or mountable.


## Task 3 result and task 4 implementation — actual Pak v11 files (2026-12-10)

The user supplied the on-device inventory from the POCO C71: 272 documents examined, 66 folders and zero read errors. Both actual game archives were opened and their v11 footers recognized by the Android probe.

- `SurrounDead-Windows.pak`: 1,614,785,687 bytes; index offset 1,612,702,484; index size 679,834; footer offset 1,614,785,466; index unencrypted; declared method Oodle.
- `CrashReportClient.pak`: 6,610,107 bytes; index offset 6,493,832; index size 24,793; footer offset 6,609,886; index unencrypted; declared method Zlib.
- Both key GUIDs are all-zero. The footer-only gate passes for both real files. The report proves successful folder enumeration and tail reads. It does not independently prove that persisted folder permission survives a full app restart, so that sub-check remains unconfirmed.
- Research confirms Pak v11 uses the UE4.25+ primary index with a mount FString, entry count, path-hash seed, optional path-hash/full-directory index descriptors, encoded-entry byte array and non-encoded-file count. This differs from the legacy flat index.
- Added `PakPrimaryIndexProbe.kt`: bounded to 1 MiB, verifies primary-index SHA-1 against the footer, parses only the primary header and requires exact byte consumption. It refuses non-zero non-encoded-file arrays; no file names or encoded entry records are decoded.
- Integrated the primary-index probe into the diagnostic report and added Kotlin unit fixtures for valid metadata, hash mismatch, malformed boolean, unsupported non-encoded files, absent optional path-hash index, invalid secondary bounds, truncation and trailing bytes.
- Android CI now runs `:android:app:testDebugUnitTest` before assembling the diagnostics APK.
- **Pending:** Android unit test/build run for the new parser; then install the newly built diagnostics APK and capture actual primary-index SHA-1/header output from both Pak files. No index validity is claimed yet.


## Task 2 — Windows executable compatibility audit (2026-12-10)

- [x] Record actual PE32+ AMD64 Windows executable identity from the POCO C71 report.
- [x] Record SizeOfImage (172,445,696 B), .text (124,422,716 B), .pdata (6,151,020 B / about 512,585 records), two TLS callbacks and about 1.23 million DIR64 relocations.
- [x] Record the 38 Windows DLL dependencies and group them as graphics/audio, OS/windowing, network/system/security and MSVC/UCRT runtime requirements.
- [x] Compare current PE mapper and bounded ARM64 translator with those requirements.
- [x] Record the decision: NO-GO for executing the Windows EXE using the current translator/runtime.
- [ ] Measure actual function-level translator acceptance and instruction-level coverage from the proprietary EXE. The binary is not in the repository and the supplied on-device report does not include this output; no percentage is fabricated.
- [ ] Demonstrate a translated engine function executing under a correct ARM64 ABI, TLS, unwind and API runtime.

**Task 2 audit is complete; implementation feasibility is not.** The current translator is a small instruction subset, not a complete x64 recompiler. No playable build is produced by this milestone.


## Task 3 — Windows API bridge scope (2026-12-10)

- [x] Define subsystem mapping candidates for Windows imports (OS/runtime, memory, threads, graphics, audio, input, network, crypto and COM/shell).
- [x] Define fail-closed symbol registry and explicit unsupported-symbol behavior.
- [x] Define required exact import census, dynamic API discovery, guest ABI, handle/memory model and vertical-slice acceptance criteria.
- [ ] Extract the complete symbol-level normal and delay-load import inventory from the actual Shipping EXE.
- [ ] Identify dynamically resolved API targets and startup-critical call paths.
- [ ] Implement and test the x64 guest ABI/call thunks and handle/memory model.
- [ ] Implement only proven startup-critical Windows API replacements.
- [ ] Demonstrate a real engine startup milestone on the Android device.

**Task 3 status: scope documented; runtime and API bridge implementation not started.** See `docs/WINDOWS_API_BRIDGE_PLAN.md`. Do not interpret the subsystem table as implemented compatibility.
