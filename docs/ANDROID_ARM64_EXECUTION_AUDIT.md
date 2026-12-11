# Android ARM64 runtime connection audit

Audit date: 2026-12-11
Branch: `work/android-arm64-execution-gate`
Base: `00df79a04deca4019e3ae6aed9ab34583d99a64f`

## Confirmed call graph

### Current Android path

```text
Android MainActivity
  -> JNI nativeStartProcess
  -> surroundead_runtime_start_process (Rust C ABI)
  -> GuestProgram::run_executable_entry_point_with_loaded_runtime
  -> bounded x64 interpreter
```

The JNI bridge also exposes PE module-set loading and process bootstrap. Those steps create and validate guest state; they do not imply that translated ARM64 instructions are being used.

### Optional translated-function path in Rust

```text
GuestProgram::run_translated_function_arm64
  -> arm64::translate_x64_function_subset
  -> execute_translated_x64_function_arm64_with_translation
  -> AArch64Cpu (Unicorn backend)
```

This path is guarded by `feature = "unicorn-backend"`, accepts a caller-supplied bounded function, and is not invoked by the process-start C ABI.

## Confirmed integration blocker

`android/app/src/main/cpp/CMakeLists.txt` builds the Rust library with `--no-default-features`. This omits the optional Unicorn backend and all feature-gated translated-function execution entry points from the Android Rust library.

This configuration is intentional in the existing build comments: the Unicorn native C backend has not yet been cross-built for Android ARM64. Enabling the Cargo feature without first supplying and validating the Android native dependency is not a safe fix.

## Work completed in this branch

- Corrected `docs/TRANSLATION_EXECUTION_GATE.md` so it no longer incorrectly says that no dispatcher exists.
- Distinguished the interpreter-backed process start from optional bounded translated-function execution.
- Recorded the exact Android feature-gating blocker and a safe integration order.
- Preserved all source branches and the active work of parallel chats; no source files were overwritten and no branches were merged.

## Required proof before enabling translated execution in the APK

A real Android ARM64 smoke test must:
1. Build the chosen backend for `arm64-v8a` with pinned, reproducible sources.
2. Translate a known x64 leaf function such as `mov eax, 42; ret`.
3. Execute the emitted AArch64 bytes on the device CPU (not in a host-only test).
4. Verify the return value, guest RIP, guest RSP, flags and memory side effects.
5. Verify W^X permissions and instruction-cache synchronization.
6. Fail closed for unsupported instructions and invalid memory access.

Only after this proof should the translated-function entry be connected to process dispatch. A single leaf-function smoke test is a backend proof, not a game port.
