# Translation and execution readiness gate

## Verified implementation status

The repository contains three distinct execution layers that must not be conflated:

1. **x64 interpreter:** the process-entry path in `GuestProgram::run_executable_entry_point_with_loaded_runtime` and the C ABI `surroundead_runtime_start_process` currently use the bounded interpreter.
2. **x64-to-AArch64 translator:** `arm64::translate_x64_function_subset` emits a deliberately limited AArch64 instruction subset. Unsupported instructions and invalid control flow fail closed.
3. **Optional translated-function executor:** `GuestProgram::run_translated_function_arm64` can execute one caller-bounded translated function through the optional `unicorn-backend`. It is not automatic process dispatch and is not the path used by `surroundead_runtime_start_process`.

## Android build blocker (confirmed)

The Android CMake build invokes Cargo with `--no-default-features`. The `unicorn-backend` feature is therefore disabled in the Android static library. The translated-function dispatcher and translated ARM64 C ABI are guarded by `#[cfg(feature = "unicorn-backend")]` and are not compiled into that Android artifact.

The Android JNI layer currently calls the interpreter-backed process-start/resume C ABI. Consequently, the presence of the translator and the bounded dispatcher in the Rust source tree does **not** mean the Android APK executes translated ARM64 game code.

Do not remove `--no-default-features` or enable the optional backend until its native dependencies have been cross-built and tested for Android `arm64-v8a`. The current isolated backend depends on Unicorn Engine; its Android cross-build and licensing/deployment implications must be resolved explicitly.

## What is implemented

- x64 decoding with `iced-x86`.
- A fail-closed AArch64 encoder for a limited set of x64 instructions.
- Validation and rewriting of supported direct internal branches.
- Selected RIP-relative LEA/MOV rewriting when the caller supplies a rebased target.
- An opt-in bounded translated-function execution route when `unicorn-backend` is enabled in a supported build.
- A bounded x64 interpreter and process-entry path, with retained thread state for interpreter resume.
- PE mapping, dependency closure, import preflight, guest memory, PEB/TEB, TLS and unwind foundations.

## What is not integrated or proven

- ARM64 translated execution in the current Android JNI/runtime build.
- Automatic dispatch that chooses translation for supported functions and safely falls back to interpretation for unsupported functions.
- Cross-function calls, indirect calls/jumps and complete x64 control-flow coverage.
- A complete Windows x64 ABI bridge for arbitrary calls into native Android code.
- Complete Win32 process, thread, synchronization, filesystem, networking and dynamic-loader compatibility.
- DirectX/DXGI/D3D-to-Vulkan translation, shader conversion, audio, input and Android surface lifecycle.
- Successful startup or gameplay of the actual SurrounDead PE/asset set on Android.
- Performance, memory, frame pacing and thermal validation on the target POCO C71.

## Required next integration sequence

1. Produce an Android-compatible ARM64 execution backend, or a native AArch64 code-execution backend, with explicit W^X and instruction-cache handling.
2. Add a small C/Rust ABI smoke test that executes a translated `mov eax, 42; ret` function on Android ARM64 and verifies return state and guest stack.
3. Connect the tested backend to a single bounded dispatcher entry while preserving the guest register/flags/stack contract.
4. Add a policy layer: translate only functions that pass the translator's validation; otherwise use the interpreter or return an explicit unsupported result. Never silently execute incomplete translations.
5. Add cross-backend differential tests for every enabled instruction and flags condition.
6. Only after these gates pass, connect bounded dispatch to process startup and DLL/API call boundaries.
7. Test with the real game files in read-only mode and collect crash, memory, frame-time and thermal evidence.

## Release rule

Do not label an APK a playable port unless it launches the actual game content, reaches interactive gameplay, and passes repeatable tests on the target device. A package inspector, loader test, interpreter smoke test, translator test or backend probe is not a playable build.
