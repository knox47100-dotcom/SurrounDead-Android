# x64 instruction inventory prototype

This crate is the first executable-code analysis stage for the SurrounDead x64-to-ARM64 feasibility work.

It uses the Rust `iced-x86` decoder to linearly decode x64 bytes and count instruction mnemonics and control-flow instructions. Its CLI opens a PE image, selects code sections, and prints bounded instruction statistics. Unit tests cover a short known instruction sequence, an invalid encoding and control-flow mnemonic classification. The formatting check and unit tests are run in GitHub Actions; inspect the latest workflow result before treating a commit as validated.

## Run

```sh
cargo test --manifest-path translator/Cargo.toml --all-targets
cargo run --release --manifest-path translator/Cargo.toml -- path/to/SurrounDead-Win64-Shipping.exe
```

## Strict limits

- This is a **decoder/inventory**, not an x64-to-ARM64 translator.
- It does not execute the game, patch the EXE, unpack assets, or write to game files.
- Linear decoding is approximate: executable sections may contain embedded data, jump tables, padding or unreachable bytes. A correct translator needs control-flow recovery, relocation awareness and function-level validation.
- The current report does not identify every indirect branch, dynamically loaded library, exception edge or self-modifying code path.
- No proprietary game binary or asset belongs in this repository. Run it locally against the user's own extracted copy.

The CLI now also reads x64 `.pdata` runtime-function records and, when ranges map safely into an executable section, decodes those function ranges individually instead of sweeping the entire section. `.pdata` is not a complete function list: leaf functions and code without unwind entries may be absent. The next proof gate is to build a control-flow graph for selected functions, preserve instruction boundaries and relocation targets, then implement a deliberately small fail-closed ARM64 translation subset with differential tests. Unsupported instructions must stop the translation rather than silently emit incorrect code.


## ARM64 translation proof-of-concept

The `arm64` module is a deliberately fail-closed encoder prototype, not yet a usable recompiler. It currently translates only:
- `NOP` and plain `RET`;
- `MOVSXD r64, r/m32` for register sources (`SXTW`) and a bounded base-plus-positive-displacement memory form (`LDRSW`); indexed and negative-displacement forms remain rejected;
- `CDQE` (`48 98`) as `SXTW X0, W0`; operand-size-default `CWDE` and `CDQ` remain unsupported and fail closed;
- No direct `PUSH`/`POP` lowering is currently supported. A first attempt was withdrawn because guest RSP is a guest virtual address, not a host pointer; see `WORK_LOG.md`.
- direct unconditional `JMP` within a bounded function;
- register-to-register `CMP`, `SUB`, `AND`, `OR` and `XOR` (32/64-bit) plus a limited set of direct conditional branches (`JE/JNE`, unsigned/signed comparisons, sign and overflow), using two-pass internal-target fixups;
- 64-bit register-to-register `MOV`;
- 64-bit immediate `MOV`;
- simple 64-bit `MOV` loads/stores through one base register with no index or displacement.

It rejects most arithmetic, unsupported conditional branches, indexed or RIP-relative memory, SIMD, atomics, exceptions, calls, and all other forms. This is intentional: x86 flags, Windows x64 ABI, stack/unwind semantics, RIP-relative addressing and ARM64 register/state mapping need explicit implementations and tests. The emitted bytes are not executable as a game function: no code cache, general relocation/linker, calling-convention bridge, exception handling, import shims or Android process integration exists. The function-level entry point only resolves supported direct branch targets inside the supplied byte range; it does not yet translate calls, jump tables, or the full x86 flag model.

The CI suite checks emitted AArch64 instruction words for the supported 32-bit and 64-bit MOV cases and verifies that unsupported addressing forms fail rather than being mistranslated. These tests validate instruction encoding only; they do not yet validate execution against x86 reference semantics.


## Internal direct-branch fixup proof

`translate_x64_function_subset` now performs a bounded two-pass translation for the tiny supported instruction subset, direct unconditional `JMP`, register-to-register `CMP`/`SUB`, and a limited set of direct conditional branches. It records each x64 instruction boundary, emits placeholder AArch64 `B` words, and patches only targets that map to an instruction boundary inside the same function. It rejects external targets, targets into the middle of an instruction, and branches outside the AArch64 imm26 range. Tests cover forward and backward unconditional and conditional branches, compare/subtract encodings, and rejected unsupported conditions/targets. The supported conditional branches consume flags set by the immediately preceding supported CMP unless intervening translated instructions are flag-neutral. This is a control-flow/linking primitive only; it is not a complete function translator and does not make the game executable.


## Per-function translation coverage probe

The PE CLI now attempts the current fail-closed ARM64 subset on each bounded `.pdata` function range and reports accepted functions, translated instruction counts, rejection reasons and the percentage of accepted function ranges. This is a coverage measurement only: an accepted function is **not** thereby proven ABI-correct or safe to execute in the game. `.pdata` can omit leaf functions, and the report does not include all reachable code, indirect targets or dynamically generated code. When no usable `.pdata` ranges exist, the CLI falls back to linear inventory and does not claim a translation-coverage percentage.

The new report should be run locally against the user's own `SurrounDead-Win64-Shipping.exe`. It reads the executable only and does not patch it or write generated game code to disk.


The analysis crate also exposes `collect_rip_relative_references`, which records each RIP-relative instruction's byte offset, length, mnemonic and original x64 target virtual address. `ImageAddressMap` now provides checked preferred-VA to mapped-VA calculations and computes a relocated signed disp32 from a translated instruction's next address, with image-bound and overflow checks. This is relocation groundwork only: it does not map PE sections, apply base relocations, validate page permissions, rewrite RIP-relative instructions, or make the current translator accept RIP-relative memory.


## PE base-relocation engine

The `base_reloc` module applies a bounded PE base-relocation directory to an already-laid-out, flat image buffer indexed by RVA. It supports `ABSOLUTE` padding entries, `HIGHLOW` 32-bit fixups and `DIR64` 64-bit fixups, including positive and negative image-base deltas. It validates block sizes, directory bounds, target RVAs, supported relocation types and arithmetic overflow before changing any image bytes; malformed directories therefore fail closed without a partial patch.

This is deliberately not a PE image mapper: a future loader must still map headers and sections into the flat RVA layout, parse the optional-header data-directory entry safely, establish memory protections, resolve imports, and handle TLS, unwind metadata and architecture-specific runtime requirements. The relocation engine has not yet been run against the user's game executable, and it does not make the existing x64-to-ARM64 subset executable.


## PE64 image mapping and import inventory

The `pe_image` module now maps an AMD64 PE32+ file into a flat buffer indexed by RVA. It validates the DOS/PE signatures, machine and optional-header type, section-table bounds, raw-file ranges, virtual section ranges and overlaps, image-size limits, and data-directory bounds. Headers and section raw bytes are copied into their RVA positions; the remaining virtual tails are zero-filled. It then applies the previously implemented `DIR64`/`HIGHLOW` base-relocation engine when the requested runtime base differs from the preferred base.

The same module enumerates PE import descriptors, DLL names, name/hint or ordinal thunks, and IAT slot RVAs. A preliminary classifier groups imported symbols into memory, threads, filesystem, networking, graphics, audio, input, security, C runtime, or unknown families. The command-line inspector prints this mapping/import inventory when it can parse the input executable.

**This is not yet a Windows compatibility layer.** Import slots are not bound to working Android functions; no Win32/NT API shims, calling-convention bridge, TLS callbacks, exception/unwind registration, page protections, dynamic loading, or execution entry path are implemented. A successful static map does not mean the game can run. The mapper also has not yet been validated against the user's complete SurrounDead executable/package.


## Delay-load imports and fail-closed IAT binding plans

The PE mapper now also parses data-directory index 13 (delay-load imports). It accepts RVA-based delay descriptors and rejects legacy VA-based descriptors rather than guessing how to relocate them. Normal and delay-load imports share a canonical registry key format (`lowercase-dll!Symbol` or `lowercase-dll!#ordinal`).

The `import_plan` module creates an IAT binding plan only when **every** imported symbol has a supplied bridge address. It validates all IAT destinations before producing writes and validates the complete write set before mutating the image, preventing partial IAT binding. This is plumbing, not a Win32 implementation: the repository currently supplies no verified API bridge addresses, so a real game import table remains unresolved and cannot be executed. The mapper reports normal and delay-load import counts separately.


## Page protection planning

The `page_plan` module derives 4 KiB (or caller-selected power-of-two) page access from PE headers and section characteristics. It merges section access at page granularity, bounds-checks every section, and rejects writable+executable pages (W^X). The inspector prints the resulting read/write/execute page counts. This is a planning and validation layer only: it does not call Android `mmap`, `mprotect`, or `munmap`, does not reserve a guest address range, and does not make PE code executable.


## Explicitly rebased RIP-relative LEA/MOV proof

The ARM64 encoder now has a single-instruction helper for a narrow but important case: RIP-relative `LEA`, 32/64-bit `MOV` loads, and 32/64-bit `MOV` stores with no index register. The caller must supply the already-rebased Android address for the referenced target. Memory operations materialize that address in reserved temporary register X16 and then issue an ARM64 load/store; LEA materializes it directly in its destination register. Unsupported opcodes, widths, indexed addressing, malformed byte spans, and 32-bit address overflow are rejected.

This helper is intentionally **not automatically wired into whole-function translation**: doing so safely requires the loader's preferred-base/mapped-base map and a code-cache layout, plus a guarantee that X16 is reserved across all translated guest code. It currently handles one instruction at a time and does not translate RIP-relative atomics, SIMD, indirect control flow, or arbitrary memory forms. Its tests validate emitted instruction words and bounds/rejection behavior, not end-to-end execution.


The shared `ImageAddressMap` now also provides checked RVA-to-runtime-address and RVA-range mapping. It rejects addresses at or beyond the image end, range overflow/out-of-image spans, and mapped-address arithmetic overflow. This is the address translation primitive needed by a future code cache and RIP-relative translator; it does not allocate or reserve virtual memory.


## Native process memory region (mmap/mprotect)

The new `runtime_memory` module adds an actual Unix/Android host-memory primitive: it reserves anonymous RW memory with `mmap`, exposes the selected runtime base so the PE mapper can apply base relocations against the real address, copies a mapped flat image, then applies a validated `PageProtectionPlan` using coalesced `mprotect` ranges. It rechecks W^X and rejects mismatched page layouts. The region is released by `munmap` on Drop. Its tests cover allocation, image copying, bounds, read-only/RW protection transitions, and invalid plans.

This is still only memory placement. It does not register unwind tables, run TLS callbacks, resolve imported Windows APIs, create a Windows process/thread environment, translate a complete function, or call the PE entry point. The executable remains non-runnable until those systems and the call/return/stack model are implemented and validated. On Android, the caller must use the actual host page size (queried through `sysconf`); the existing static inspector's 4 KiB page report is not a runtime guarantee for every device.


### Architectural flags primitive

`x64_flags.rs` models RFLAGS arithmetic status and all 16 x86 conditional predicates, including parity. It is not yet wired into the translator or a dispatcher; do not interpret its existence as full CPU execution support.


`GuestThreadContext` now exposes bounded ADD/SUB helpers and x86 condition evaluation backed by `x64_flags.rs`. These are state-semantic building blocks only; the decode/dispatch loop and memory operand interpreter remain missing.


### Bounded interpreter

`interpreter::step` executes a small register-only subset against `GuestThreadContext`: NOP, register MOV/ADD/SUB/CMP/AND/OR/XOR/TEST, CDQE, register MOVSXD, direct JMP and direct Jcc. It rejects memory operands, immediates, calls/returns, SIMD, atomics and OS services. It is not a full CPU executor.


`interpreter::step_with_memory` adds checked MOV loads/stores between 32/64-bit GPRs and `GuestMemory`, including base/index/displacement and RIP-relative addressing. It rejects unsupported segment/absolute forms and propagates memory permission/bounds errors. This is not yet general memory-operand support.


The interpreter also supports direct relative CALL and near RET using checked guest stack memory, with explicit external-target handoff. Indirect calls, RET imm16 and Windows API dispatch remain unsupported.


Memory ADD/SUB/CMP/AND/OR/XOR/TEST are now implemented for register-memory and memory-register forms through checked GuestMemory access, with LOCK-prefixed operations rejected. This increment is awaiting CI validation.


The interpreter now supports checked register PUSH/POP, including RSP special cases, and selected immediate 32/64-bit MOV/ADD/SUB/CMP/AND/OR/XOR/TEST forms. The immediate MOV dispatch fix is awaiting CI revalidation.


`dispatcher::GuestProgram` runs the bounded interpreter across registered non-overlapping x64 code regions, follows direct cross-region branches, surfaces external targets without invoking them, and enforces an instruction budget. This is not yet the native ARM64 translated-code dispatcher.


Indirect CALL/JMP are supported through GPR or checked guest memory. `GuestProgram::run_with_services` can resolve registered external CALL targets to a small checked Win32 memory-service registry (memcpy/memmove/memset and Rtl* memory helpers), then resume guest execution. This is only the first API subset; it is not a complete Win32 layer.


The checked service registry now includes a bounded VirtualAlloc/VirtualFree/VirtualProtect subset backed by GuestVirtualMemory. It supports combined reserve+commit, release, and whole-allocation protection changes; W+X, partial protection, reserve-only and partial decommit are rejected.


Additional guest-call services include GetLastError/SetLastError, GetCurrentProcessId/GetCurrentThreadId, and current-process/current-thread pseudo-handles. These use per-thread guest context fields and do not create host OS objects.


GuestMemory now uses sparse 4 KiB pages; large VirtualAlloc regions are zero-filled lazily instead of allocating their full reservation immediately. VirtualAlloc is capped at 1 GiB per region; copy/fill operations remain capped at 16 MiB.


Guest memory uses sparse 4 KiB pages, so zero-filled VirtualAlloc reservations are lazy. VirtualAlloc/VirtualProtect support up to 1 GiB per allocation; VirtualProtect preflights and writes the old-protection output transactionally, including output pointers inside the target allocation.


The runtime includes a bounded guest heap manager and checked GetProcessHeap/HeapCreate/HeapDestroy/HeapAlloc/HeapFree/HeapReAlloc/HeapSize services. Arenas use 16-byte-aligned first-fit allocation and coalescing, with a 256 MiB cap per heap. This is not a full Windows heap implementation.


The heap service tests now exercise HeapAlloc/HeapSize/HeapReAlloc/HeapFree/HeapDestroy end-to-end at the bridge layer, including preservation of guest bytes across reallocation.


The Win32 memory bridge includes a bounded VirtualQuery implementation for tracked committed guest allocations. It emits the x64 48-byte MEMORY_BASIC_INFORMATION layout, preserving initial allocation protection separately from current protection. Untracked/reserved/decommitted regions are not modeled as Windows does; see the work log for scope and validation status.


The bounded Win32 bridge also exposes `GetNativeSystemInfo` with the same AMD64 guest `SYSTEM_INFO` layout as `GetSystemInfo`. Both APIs report guest architecture and page/allocation parameters, not the ARM64 host. This remains a narrow compatibility shim.
