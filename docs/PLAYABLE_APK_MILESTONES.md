# Playable APK milestone tracker

This tracker counts only major gates. A gate is removed from the remaining count only when its acceptance criteria are met; partial prototypes do not count as completed.

## Remaining: 10 of 11

| # | Major gate | Status | Acceptance criteria |
|---|---|---|---|
| 1 | Package/device/architecture feasibility inventory | COMPLETE | Confirmed available package type, missing Unreal source/build files, target Android ABI/GPU/RAM constraints, and the native-port route. |
| 2 | PE image lifecycle and dependency closure | IN PROGRESS | Correct mapping, relocations, imports/delay imports, TLS, unwind metadata, entry-point checks, and deterministic failure for unresolved dependencies. |
| 3 | Whole-image code discovery and control-flow closure | IN PROGRESS | Analyze actual executable code ranges, validate direct/indirect edges, discover jump tables and function boundaries, and account for all reachable code. |
| 4 | Correct x64-to-ARM64 translation | IN PROGRESS | Cover the game's real instruction mix with verified x64 flags, memory, SIMD, atomics, and branch semantics; differential tests pass. |
| 5 | Executable dispatcher and guest machine state | NOT STARTED | Run translated blocks with a complete guest register/RFLAGS/RIP/RSP context, block linking, indirect branch resolution, and safe code-cache lifecycle. |
| 6 | Windows x64 ABI and API bridge layer | NOT STARTED | Verified ARM64 thunks for Windows x64 calls, arguments, stack/shadow space, return values, and required system APIs. |
| 7 | Process, thread, TLS, unwind, and synchronization runtime | IN PROGRESS | Correct process startup, TLS callbacks, exception/unwind handling, thread lifecycle, synchronization, and runtime services. |
| 8 | Unreal asset/package loading | NOT STARTED | Read the actual game's PAK/IoStore content and provide the asset/runtime formats needed by the Android execution path. |
| 9 | Graphics, audio, input, and Android surface backend | NOT STARTED | Implement the game's actual graphics API path and required shader/resource conversion, audio, input, and lifecycle. |
| 10 | Android reader/port APK | NOT STARTED | Build one ARM64 APK containing the adapted runtime; let the user select the folder containing their own legally obtained SurrounDead files; validate and load those files without copying the full game into the APK, without Windows-emulator UI, and without downloading extra components inside the app. |
| 11 | Device validation and playable release | NOT STARTED | Install on target hardware, reach interactive gameplay, test sustained sessions, fix crashes, and measure memory, frame pacing, heat, and stability. |

## Work completed in the current block

- Added `translator/src/code_cache.rs`: validates guest-to-ARM64 instruction maps, requires exact instruction-boundary dispatch lookups, rejects overlapping guest ranges, tracks generations, and invalidates intersecting blocks. This is a code-cache data structure only; it does not execute translated bytes or reclaim code concurrently.

- Added a bounded control-flow analyzer with decoded instruction-boundary tracking.
- Reports direct internal and external edges, indirect calls/jumps, invalid instructions, branches into instruction interiors, and fall-through beyond the supplied range.
- Rejects empty ranges and address overflow.
- Added focused tests for internal loops, external branches, indirect branches, invalid bytes, branch-into-instruction, fall-through, and RET termination.
- Exposed the analyzer as a translator module.
- Hardened PE TLS directory parsing: validates raw-data ranges, four-byte TLS index storage, aligned callback arrays, callback target VAs, and bounded null-terminated callback lists.
- Added regression coverage for callback-count overflow and callback-array bounds.
- Reworked the bounded Windows x64 UNWIND_INFO parser: validates versions/flags, operation-slot lengths, prologue offsets, frame-register consistency, handler trailers, and chained RUNTIME_FUNCTION records; preserves full 32-bit extra-slot offsets.
- Fixed the control-flow analyzer's block structure so the bounded-range report is syntactically complete; retained conservative reporting of indirect edges and out-of-range flow.

## Important limits

The analyzer is a linear sweep over a caller-supplied byte range. It does not yet discover code/data boundaries in the full game executable, resolve jump tables, or prove that all reachable functions have been found. Therefore gate 3 remains in progress.

The guest stack code is a validated address/frame model only. It does not write a guest stack, execute CALL/RET, or bridge the Windows x64 ABI. Gates 5 and 6 remain open.

No playable APK exists yet. The agreed product is an Android reader/port APK: the APK contains the adapted runtime and reads the user's existing game files from a selected folder; the game data is not bundled into the APK. Diagnostic APKs, PE-loader tests, and translator tests do not satisfy gates 10 or 11. Never reduce the remaining count for a partial implementation.

The native-port workflow now includes `cargo test --manifest-path translator/Cargo.toml --all-targets` and watches `translator/**`. The latest push and pull-request workflow attempts reported failure, but GitHub returned no job steps and its log blobs were unavailable; therefore the Rust tests are still unverified and no passing build is claimed.
