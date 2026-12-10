# Build and validation checklist

This is the repeatable Gate A/B/C validation record. A source commit is not a passing build. Record the exact commit SHA, workflow run, job, step and artifact for every pass.

## Gate A — build foundation

### Rust host tests and formatting

    cargo fmt --manifest-path translator/Cargo.toml -- --check
    cargo test --manifest-path translator/Cargo.toml --all-targets

### Android ARM64 diagnostics build

The Android workflow installs JDK 17, Android platform 35, Build Tools 35.0.0, NDK 27.2.12479018 and CMake 3.22.1, then runs:

    gradle --no-daemon :android:app:assembleDebug
    test -s android/app/build/outputs/apk/debug/app-debug.apk

This artifact is a diagnostics/probe APK, not a playable game port.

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
- APK artifact name, size and SHA-256:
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
