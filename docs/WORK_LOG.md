# Engineering work log — SurrounDead Android

This is the durable anti-duplication log. Read it before starting a new task. The authoritative architecture, full module inventory and gate definitions remain in [MASTER_PROJECT_MAP.md](MASTER_PROJECT_MAP.md); this file records what changed, what was actually verified, what must not be repeated, and the single next task.

## Fixed project rules

- Target: original SurrounDead on POCO C71 through one dedicated Android ARM64 APK.
- Not acceptable as substitutes: Winlator, Wine/Box64 launcher, generic Windows emulator, clone, or another game.
- Do not create, request, or package another diagnostic APK. CI must test source without packaging/uploading an APK.
- Keep original game data external and read-only; do not ask the user to redownload large archives.
- Work only on `work/pe-api-bridge-audit`; never merge into `main` without explicit approval.
- No claims of playability until the original game launches and gameplay is demonstrated on the target device.
- Prefer code + automated tests over another roadmap, survey, or duplicate subsystem.

## Current verified baseline

**Last fully observed CI commit in this continuation:** `994ea413a826757d2817d12be85bd675c223aa22`.

The following three GitHub Actions runs completed successfully for that source revision:

| Workflow | Run | Result | What it actually checked |
|---|---:|---|---|
| Android and translator tests (push) | 48651365294 | PASS | Rust translator tests, Android SDK setup, Android unit tests |
| x64 instruction inspector checks (PR) | 48651378867 | PASS | Rust formatting and decoder tests |
| Native port research checks (PR) | 48651378696 | PASS | Android ARM64 Rust compilation, host translator tests, Python package-inspector tests |

The Android workflow job explicitly ran **Run Android unit tests** successfully. APK packaging/upload was removed from that workflow. These checks validate source/tests only; they do not launch SurrounDead or create a playable APK.

### Implemented foundations already present — do not recreate

- Android/Kotlin SAF folder selection and read-only game-folder access helpers.
- Bounded PE metadata inspection and normal/delay import inventory support.
- Unreal Pak footer, primary-index and directory-index probe groundwork in Rust/Kotlin. Real-file validation and a mounted VFS remain separate gates.
- Rust PE metadata/relocation/import/TLS and planning modules.
- Checked guest memory, guest stack/thread planning, TLS layout planning, code-cache and control-flow analysis foundations.
- Integer-only Windows x64 argument-location planning into AAPCS64 registers/stack; not a callable complete ABI bridge.
- Experimental fail-closed x64-to-AArch64 instruction lowering. It is a narrow encoder subset, not a CPU, executable loader or full recompiler.
- `MOVSXD r64, r/m32`: register form uses AArch64 `SXTW`; bounded base-plus-positive-displacement memory form uses `LDRSW`. Indexed and negative-displacement forms are explicitly rejected and covered by tests.

## Chronological change record

### 2026-12-10 — MOVSXD and CI policy

- `d31c32a8548664a7f83a255de5c33a60b6d69285`: added bounded MOVSXD register and memory translation plus positive and fail-closed tests.
- `66b381ae56364ddcab5724045f1ec7d0110ed77b`: changed Android CI to run Rust and Android unit tests without assembling or uploading any APK.
- `994ea413a826757d2817d12be85bd675c223aa22`: documented the milestone and updated project map/PR notes.
- CI evidence for `994ea413`: all three runs listed above passed.

## Explicitly do not repeat

1. Do not create another diagnostic APK or APK-only test branch.
2. Do not restart the ValDroid/Unity comparison as though its managed Unity runtime could execute this Unreal native x64 game.
3. Do not resume Box64/Wine as the product architecture; it was superseded by the user's explicit native ARM64 engine requirement.
4. Do not add fake Win32 API stubs or broad API wrappers before an executable guest runtime and ABI proof exist.
5. Do not redo the existing SAF path validation, Pak footer parsing, import inventory, guest-memory planner, ABI argument planner, or MOVSXD implementation without a concrete failing test or newly discovered requirement.
6. Do not count files, modules, or documentation as a percentage of a playable port.

## Single next engineering task

**Extend the instruction translator only after auditing its current supported-instruction table and tests.** Select one high-frequency x64 instruction that is currently unsupported and has a semantics-preserving AArch64 lowering that can be tested in isolation. Implement the narrow supported forms, reject unsupported forms explicitly, add encoding/semantic tests, run formatting + host tests + Android ARM64 compilation, and append the exact commit/test evidence here and to the master map.

Do not claim that an isolated instruction increment proves whole-program execution. The major unresolved gates remain: complete x64 architectural state/flags/SIMD/atomics, executable loader/dispatcher, Windows/Unreal services, actual Pak/VFS streaming, graphics/audio/input, and a real engine-function/game-startup proof. The supplied Windows package still lacks the Unreal project/source and Android game binaries identified in the master map.

## Update protocol for every future continuation

1. Read this log and the master map before editing.
2. Check the current branch and latest commit; inspect existing code/tests before choosing work.
3. Choose one task that is not already recorded as complete.
4. Implement code and tests; do not substitute a plan for implementation.
5. Run relevant CI and inspect job steps/results; distinguish pass, fail, queued and unverified.
6. Record changed files, commit SHA, test names/results, remaining limitations, and the next single task in this log and master map.
7. Keep the PR draft and branch unmerged unless the user explicitly approves otherwise.


### 2026-12-10 — bounded CDQE translation

- Commit `014bbe6897e54229e8ae51ed6caf4fbf58c938a4`: added the x64 `CDQE` instruction (`48 98`) to the bounded function translator. It sign-extends EAX into RAX using AArch64 `SXTW X0, W0` under the existing register mapping.
- Added a test that checks the exact emitted instruction words and instruction count, plus fail-closed tests proving operand-size-default `CWDE` and `CDQ` are not accidentally treated as CDQE.
- Source-level change only at this point. CI for the new commit must complete before calling this increment validated. No full x64 flags/CPU state, dispatcher, ABI or game execution is implied.
- Next task after CI: inspect the instruction-frequency/unsupported-opcode evidence already available in the repository, then choose one additional isolated instruction. Do not expand implicit sign-extension handling into other operand-size variants without separate semantics and tests.

### CI checkpoint — CDQE commit `014bbe6897e54229e8ae51ed6caf4fbf58c938a4`

- Push run `48651921856` (x64 instruction inspector checks): **PASS**, including formatting and decoder tests.
- Push run `48651921833` (native port research): **PASS**, including Android ARM64 Rust compilation, host translator tests, and Python package-inspector tests.
- PR run `48651930819` (x64 instruction inspector checks): test job **PASS**.
- PR run `48651930993` (native port research): both jobs **PASS**.
- Android source/unit-test push run `48651921653` and PR run `48651930876`: still **in progress** at last inspection; both had completed Rust tests and Java/SDK setup, but SDK platform/build-tools installation was still running and Android unit tests had not started. Do not mark Android unit tests passed until the jobs finish.
- Therefore the new CDQE code has passed the native ARM64 compile and host translator tests. Full Android/Kotlin test status remains pending. No APK was packaged.


### 2026-12-10 — register PUSH/POP guest-stack lowering

- Commit `08af53523d1cc05c5b66af707d1f0ebfd42d755b`: added register-only 64-bit `PUSH` and `POP` to the bounded function translator. The guest RSP is represented by AArch64 X4; PUSH decrements X4 and stores the selected GPR, POP loads from X4 and increments it, and POP RSP correctly replaces X4 with the loaded value. PUSH RSP stores the decremented pointer.
- Tests assert exact emitted AArch64 words for PUSH RCX/POP RDX and the special RSP cases. Immediate PUSH and 16-bit PUSH are explicitly rejected. The existing register-only 64-bit scope is intentional.
- Important runtime precondition: X4 must hold a host-addressable pointer to the mapped guest stack for the emitted LDR/STR operations. This patch does not yet connect the translator to the guest-memory allocator or prove guest-VA-to-host mapping.
- CI for this commit has not yet appeared in the workflow-run query; treat this change as unverified until checks complete.
- Next: integrate guest stack mapping and translated-code execution through a small executable ARM64 harness, or prove the existing runtime plan already provides the required pointer mapping. Do not add more stack opcodes until this boundary is resolved.


### 2026-12-10 — guest/host address bridge and PUSH/POP correction

- `08af53523d1cc05c5b66af707d1f0ebfd42d755b` briefly added direct register PUSH/POP lowering. Review against `guest_memory.rs` exposed a correctness flaw: GuestMemory explicitly stores guest VAs as integers and does not alias them to host pointers, while emitted LDR/STR would dereference X4 directly. The direct lowering was therefore withdrawn in `ce7b6d88cf8c8e952cbbd4c4bd48c6efabdc45e7`; do not count PUSH/POP as supported. This is recorded to prevent the unsafe approach being reintroduced.
- `427316d785aa4d9d8b797d8d578db0948bf2f26d`: added checked `RuntimeRegion::guest_address_to_host` and reverse `host_address_to_guest` mapping with overflow/range checks and tests. This provides a bounded address-calculation primitive only; it does not connect guest RSP to a host pointer, execute generated code, or enforce access permissions by itself. Permission enforcement still depends on the region's page protection plan and caller.
- CI query returned no workflow runs/statuses for the new code commit at the time of this log update. Treat the mapping change as unverified until host tests and Android ARM64 compilation run successfully.
- Next task: design and test a register-state representation that keeps guest-visible x64 RSP distinct from any host backing pointer, then define a safe memory-operation lowering/dispatcher contract. Do not simply map RSP directly to a host pointer, because guest code can observe and manipulate the architectural RSP value.


### 2026-12-10 — guest address mapping and x64 flags semantics

- `427316d785aa4d9d8b797d8d578db0948bf2f26d`: checked guest-VA ↔ host-address translation added to `RuntimeRegion`. Push run `48652614160` (x64 decoder checks) passed; push native research run `48652614297` and PR native research run `48652626705` passed, including Android ARM64 Rust compilation and host translator tests. The Android source-test runs `48652614047` and `48652626515` were still in progress at last check; Kotlin unit tests had not yet started. The guest mapping primitive is tested but does not itself bind guest RSP to a host stack pointer.
- `d4ad5e4a717db039a47d22b4fe2006f5bc8b2e48` plus `c5da54e3f38cfd1873097f49f276f6c895e5092d`, corrected by `4c51980df5a3ae20ce002ab318eac2dd90066c14`: added `x64_flags.rs`, a pure architectural RFLAGS model with width-checked ADD/SUB/logic result updates and all 16 x86 condition-code evaluations, including parity. Tests cover carry, borrow, signed overflow, auxiliary carry, parity, reserved bit 1, and preservation of IF/DF. This is semantic state support, not yet wired into a full instruction interpreter or dispatcher.
- The new flags commits did not yet have workflow runs visible when recorded. Treat them as unverified until CI passes.
- Current next task: connect the existing `GuestThreadContext` RFLAGS/RIP/GPR state to a tested interpreter/dispatcher boundary. Do not duplicate the thread-context model or map guest RSP directly to a host pointer.


### 2026-12-10 — thread-context arithmetic execution helpers

- Commit `e96e5e44fc6fd02c1491ff1fbd0caa8ed4fddfca`: connected the new x64 flags semantics to the existing `GuestThreadContext`. Added condition evaluation from stored RFLAGS and bounded ADD/SUB operations on architectural GPR slots. The helpers implement x86 write-width rules: 8/16-bit writes preserve upper bits, 32-bit writes zero-extend, and 64-bit writes replace the full register. Invalid indices/widths fail without mutating state.
- Tests cover 8-bit preservation, 32-bit zero-extension, arithmetic flags, condition evaluation, and invalid-input non-mutation. This is a small interpreter semantic primitive, not yet a decoder/dispatch loop, memory operand engine, or full instruction executor.
- CI for this newest thread-context commit had not yet appeared at the time of writing. The preceding x64 flags commit `4c51980df5a3ae20ce002ab318eac2dd90066c14` has push/PR workflows running; their final outcomes still need inspection.
- Next: connect decoded instruction operands to these state helpers through an explicit interpreter step interface, keeping memory access behind checked guest-memory APIs. Do not add more direct host-pointer memory lowering.


### CI checkpoint — guest mapping and thread-context state

- Guest mapping commit `427316d785aa4d9d8b797d8d578db0948bf2f26d`: push x64 run `48652614160` passed; push native run `48652614297` and PR native run `48652626705` passed, including Android ARM64 compilation and host translator tests. Android unit tests in push run `48652808255` and PR run `48652825842` were still running at last check.
- Thread-context state commit `e96e5e44fc6fd02c1491ff1fbd0caa8ed4fddfca`: push x64 run `48652941214` passed; PR x64 run `48652959643` passed. Push native run `48652941232` had completed ARM64 compilation and host translator tests successfully. PR native run `48652959634` had ARM64 compilation passed and host translator tests still in progress. Android source tests `48652941323` (push) and `48652959756` (PR) were still running setup; Kotlin tests had not started at last check.
- No APK was packaged by these workflows. Treat any still-running Android job as pending, not passed.


### 2026-12-10 — first bounded x64 interpreter step

- `05086231cc5d5056f42bd25f8264ca5dc32a20e0` and `df98085a9156cab1117af2f2de26684bdd404439`: added and exported `interpreter::step`, a one-instruction execution path operating directly on `GuestThreadContext`.
- Supported subset: NOP; register-register MOV (32/64-bit); register-register ADD/SUB; register-register CMP; AND/OR/XOR/TEST; CDQE; register MOVSXD; direct JMP; and all 16 direct Jcc conditions through architectural RFLAGS including PF.
- Explicitly unsupported and rejected: memory operands, immediate arithmetic/moves, PUSH/POP, CALL/RET, SIMD, atomics, indirect control flow, exceptions, and OS/runtime calls. External direct branches are surfaced as `TransferOutsideCode` for a future dispatcher. No instruction is claimed supported outside this exact subset.
- Tests cover sequential stepping, arithmetic/flags, parity branch, sign extension, 32-bit zero-extension, external branch handoff, out-of-range RIP, and fail-closed memory/CALL behavior with no partial state mutation.
- CI for these interpreter commits has not yet been observed. Do not call this validated until host tests and Android ARM64 compilation pass.
- Next: integrate checked guest-memory reads/writes into the interpreter for a minimal bounded memory operand subset, without direct dereference of guest virtual addresses; then add CALL/RET only after stack translation and dispatcher return-edge semantics are defined.


### 2026-12-10 — checked memory operands in the interpreter

- Commits `45c69893efd68a7491b99a1228bc25a4e49a25f7`, `80ed4516de55f2de2eb76737e655c55da1c461db`, `eec6ae3414417ac6c17c022392f5507a8b8eca02`: added `step_with_memory` to the bounded interpreter. It supports MOV between 32/64-bit GPRs and 32/64-bit guest memory using GuestMemory's permission-checked read/write methods. Effective addresses cover base + optional scaled index + signed displacement and RIP-relative references; segment overrides and absolute/no-base forms are rejected.
- Tests cover register load/store, indexed addressing, RIP-relative addressing, read-only pages, unmapped reads, and state non-mutation on faults. Guest addresses remain integer VAs and are never dereferenced as host pointers.
- CI for this newest memory-interpreter change is not yet observed. Host tests and ARM64 compilation must pass before this is considered validated.
- Next: expand memory operand widths and arithmetic operations only after this subset passes CI; then implement stack and call/return using checked guest memory plus explicit dispatcher state.


### CI checkpoint — interpreter integration and compile correction

- Initial interpreter/memory commit `eec6ae3414417ac6c17c022392f5507a8b8eca02` failed CI because `InterpreterError` derived `Copy` while containing non-Copy `GuestMemoryError`. The same build also reported an existing unused-import warning for `PageAccess` in `runtime_memory.rs`.
- Corrected the error derive in `1534e2c55db797f3d4ec5b19df4416f4086d8291`. Push x64 instruction-inspector run `48653579396` then passed formatting and decoder tests. This confirms the type-derive correction on that revision; it does not yet prove the full interpreter/memory test suite.
- The latest full checks were triggered on `a62c8bbf8d009dbf9b595335fd86b71f615163cf`: push native run `48653695805`, push Android/translator run `48653695876`, push x64 run `48653695946`, and PR runs `48653701783`, `48653701796`, `48653701767`. At last inspection, native ARM64 compilation and Rust/decoder tests were still in progress; Android Kotlin unit tests had not started. Treat all these as pending until rechecked.
- The compile failure is not hidden: its exact cause and correction are recorded here. No APK was packaged.


### 2026-12-10 — guest stack synchronization and direct CALL/RET

- Commit `2848a0a0e0a94f6ce1e967f7d0c2178b55a48486`: added exact-byte guest stack push and checked RSP setter. Exact push does not round the pointer, matching x86 CALL/PUSH behavior.
- Commits `8117ec0f289bd6b6c6c2b733a8c568bae7990d30` and `828f4236663517c321020e188b0236a4b866653f`: thread-context GPR writes now keep architectural RSP and GuestStack.rsp synchronized and reject out-of-range updates.
- Commit `a00af7e701c0f8ebe3f7ee443d6920e81297449a`: interpreter now supports direct relative CALL and near RET through checked GuestMemory. CALL pushes next RIP into guest stack memory; RET reads it and restores RSP. Stack mismatch and memory faults fail closed. External targets are returned as dispatcher handoffs.
- Tests cover internal call/return, external return handoff, read-only stack write failure, RSP mismatch, exact push and RSP synchronization. This still does not provide indirect calls, RET imm16, API dispatch, or a complete call ABI/shadow-space manager.
- CI for `a00af7e` is running: push native run `48653992852` and x64 inspector run `48653992906`; ARM64 compile and host tests have not completed at the last check.
- Next: verify these checks, then implement a dispatcher that consumes TransferOutsideCode and resolves translated functions/import bridges without treating external targets as executable bytes in the current slice.


### CI checkpoint — CALL/RET and stack synchronization corrections

- Initial CALL/RET build `a00af7e701c0f8ebe3f7ee443d6920e81297449a` failed compilation because `sub_gpr` still called the renamed `write_gpr_result`. Corrected in `9e304d9d1a13298816ab5639e786acc40ab45719`.
- The next host run `48654114298` passed ARM64 compilation and reached host tests: 166 passed, 1 failed. The only failure was a test fixture initializing RSP beyond the stack's declared end (0x2004 while the range ended at 0x2000), not an interpreter execution assertion. Corrected fixture in `546d236811307abb235de9ba2fda94e23e8584fe` to start inside bounds and retain the exact 8-byte push assertion.
- The Android/translator run `48654114150` also failed at the same single Rust test, so Android unit tests were skipped. Re-run full checks after the fixture correction; do not mark CALL/RET validated yet.


### CI checkpoint — direct CALL/RET stack implementation

- Corrected stack-test commit `546d236811307abb235de9ba2fda94e23e8584fe`: x64 inspector push run `48654211352` passed; native research push run `48654211333` passed both Android ARM64 compilation and all host translator tests. The Android source-test push run `48654211318` was still installing Android SDK packages at last check; Kotlin unit tests had not started.
- The PR checks on `1ac94dc8991798d9a30289f6b4fa6b66e877a975` were still in progress at last check (native run `48654276837`, x64 run `48654276847`, Android run `48654276915`).
- Later code commit `6e11402c63bd4bba43a4b7020c95c015378f7dc8` adds checked memory ADD/SUB/CMP/AND/OR/XOR/TEST and rejects LOCK-prefixed operations. Its push workflows `48654495841`, `48654495798`, and `48654495726` were running; ARM64 compilation, host tests and x64 tests were not yet complete. Do not mark this increment validated yet.


### CI checkpoint — checked memory arithmetic/logical subset

- Code commit `6e11402c63bd4bba43a4b7020c95c015378f7dc8`: x64 inspector push run `48654495798` passed; native research push run `48654495726` passed Android ARM64 compilation and host translator tests. The Android source-test push run `48654495841` was still installing SDK platform/build tools at last check; Kotlin unit tests had not started.
- The memory arithmetic tests cover memory-destination ADD, register-destination ADD from memory, CMP flags, XOR memory, TEST without destination write, LOCK rejection, and no state mutation on write permission fault.
- This subset is now validated on host and ARM64 compile, but Android/Kotlin tests are still pending. It is not a full x64 CPU: byte/word register views, immediate forms, indirect branches, SIMD, atomics and broad memory semantics remain missing.


### 2026-12-10 — interpreter PUSH/POP and immediate forms

- Commits `b5d7f9976251eca4385f1ae1c8afb7221effe30f` and `aefe20d03937852dbbd863c5f3007c0ff2f3548e`: added register-only 64-bit PUSH/POP to the interpreter using checked GuestMemory and exact guest stack updates. PUSH RSP stores the pre-decrement value; POP RSP replaces RSP with the popped value and rejects values outside the modeled stack. Tests cover normal and special cases plus permission faults.
- Commit `29e4e0b809852c20402fd852c2f2533df22bb7ae` added register immediate arithmetic, compare, logical and MOV forms. CI exposed that the generic MOV dispatch consumed immediate forms before the later immediate branch, causing MOVABS to be rejected. The immediate case is now handled inside the generic MOV operand match in `1ee8046f551951ef1a352138db7c5e7ac1f1028f`; a focused MOVABS decode test remains to verify the full 64-bit immediate path.
- The immediate-form test run `48654737485` and corresponding Android/native runs `48654737498` / `48654738059` failed on that MOV dispatch ordering (171 tests passed, one failed). This was a real code-path bug, not suppressed. Re-run CI on the fix before marking immediates validated.
- Current supported interpreter scope now includes register-register and selected immediate 32/64-bit operations; checked memory MOV and arithmetic/logical operations; direct JMP/Jcc/CALL/RET; and checked register PUSH/POP. All other forms remain rejected.
- Next: verify the immediate fix and PUSH/POP tests, then add a bounded interpreter dispatcher over registered guest code ranges and explicit external import handoff. No real Windows API bridge or Unreal entry-point execution exists yet.


### 2026-12-10 — bounded interpreter dispatcher

- Commits `75e1b731a0d85d7a5b6a565d80a3bed0a5111185` and `702255df3cd7f61bc35a95433953a1a6bdbd995b`: added `dispatcher.rs` and exported `GuestProgram`. It registers non-overlapping guest x64 code regions, executes one interpreter step at a time, follows direct branches across registered regions, hands off unmapped targets without invoking them, and stops at code end or an instruction budget.
- Tests cover cross-region direct JMP, cross-region CALL/RET with checked guest stack, external target handoff, infinite-loop budget exhaustion, and invalid/overlapping code regions.
- This dispatcher runs the bounded Rust x64 interpreter, not cached ARM64 machine code. It is a control-flow integration proof; it is not the final native translated-code dispatcher and does not implement Windows imports.
- CI for the dispatcher commits is running: push native run `48655301565` and Android/translator run `48655301619`. ARM64 compile and host tests have not completed at last check.
- Immediate-form correction commit `1ee8046f551951ef1a352138db7c5e7ac1f1028f` passed x64 decoder checks and native ARM64 compilation/host tests. Android source tests were still running SDK/Gradle setup; focused MOVABS tests are included.
- Next: verify dispatcher CI, then define a real external import-service registry and bridge invocation contract. The current dispatcher only returns external targets; it never calls them.


### 2026-12-10 — indirect control flow and Win32 memory-service bridge

- Commit `4c9256b357ceb610ee39b06e21409b3423f9bbf7`: added indirect CALL through GPR or checked memory and indirect JMP through GPR or checked memory. This enables IAT-like indirect call targets to be surfaced by the dispatcher. The push native run `48655471513` passed ARM64 compilation and host tests; x64 inspector was not run for this commit.
- Commits `d2350e1f5b63a60e9358a09b4ba34916a67a3493` and `30fde7fb37cc31f8261243adf6f1c8292aafe81c`: separated external CALL targets from ordinary external branches in StepOutcome, so only calls are eligible for import-service invocation.
- Commits `9cf45b07ddbce05c3659886494bb7ef2fadb6c6c` and `f89a68a192a0df872dc62fa7fa519db0ec071e8c`: added a checked Win32 memory-service registry for memcpy, memmove, memset, RtlCopyMemory, RtlMoveMemory, RtlZeroMemory and RtlFillMemory. It validates the guest return edge, stack bounds, memory permissions and a 16 MiB per-call size cap; it never casts the bridge address to a host function pointer.
- Commit `bd89d1302ef27b225a26e0df1ddc0e3507332384`: connected the service registry to GuestProgram.run_with_services. An indirect CALL through a guest IAT-like slot can now resolve to a registered memory service, perform checked guest-memory work, return to guest code and continue. Tests cover the full path and service edge cases.
- CI for these latest service/dispatcher commits is pending. Do not count this as a complete Win32 API layer: file I/O, process/thread APIs, synchronization, virtual memory APIs, loader APIs, graphics/audio/input, and Unreal services remain absent.
- Next: validate service-dispatch CI, then build the Windows virtual-memory/heap service layer needed for PE allocations and Unreal runtime startup.


### CI checkpoint — Win32 memory-service bridge fixes

- Initial service bridge commit `bd89d1302ef27b225a26e0df1ddc0e3507332384` failed compilation because `ServiceError` derived Copy while wrapping non-Copy `GuestMemoryError`. Removed Copy in `d769199fabda7d4123caaacb5efa0d77f0e11f8e`.
- The next run on `d769199` compiled but four service tests failed: direct service-unit fixtures had RSP at stack end (0x8000) while the return address was stored at 0x7ff8. The bridge correctly reads from architectural RSP; test fixtures were wrong. Corrected fixtures in `736e831b99bb19dde0d3d30957c54b10d6556198` to model the already-executed CALL with RSP=0x7ff8.
- Full push CI is now running on `b73e7de7d5444f302662f308e333a70a4002452c`: native run `48656043560`, x64 run `48656043548`, Android/translator run `48656043537`. Host tests, ARM64 compilation and Android unit tests are pending at last inspection.
- Do not count the service bridge as validated until this latest run completes. No APK packaging was involved.


### 2026-12-10 — guest virtual memory allocator foundation

- Commits `588b39380cf9871242878a44f450671aa64313d5` and `977558bf2bf52b5985ce6399577d5633e9cfda0f`: added `GuestVirtualMemory` with 4 KiB page rounding, 64 KiB allocation granularity, bounded guest user address range, collision skipping for automatic allocations, exact-base release, and whole-allocation protection changes. W^X remains enforced by GuestMemory.
- Tests cover page rounding, exact unmap, collision skipping, requested-base alignment, zero-size rejection, protection changes, and W+X rejection.
- This allocator is not yet wired into the Win32 service registry or Unreal loader. VirtualAlloc/VirtualFree/VirtualProtect guest-call handling remains the next integration task.
- CI for the allocator code has not yet been observed; treat it as unverified until host tests and ARM64 compilation pass.


### CI checkpoint — Win32 memory services fully green

- Commit `b73e7de7d5444f302662f308e333a70a4002452c`: native research run `48656043560` passed both Android ARM64 Rust compilation and host translator tests; x64 inspector run `48656043548` passed formatting/decoder tests; Android/translator run `48656043537` passed, including the Android unit-test step. This validates the checked memory-service registry and its dispatcher integration on host, ARM64 compile, and Android source tests.
- No APK was packaged. The allocator addition at `5bf827cb23d3ccc8b8adc89771b6a087fba458cf` is a newer code change and remains unverified while runs `48656329175`, `48656329122`, `48656329164` are in progress.


### 2026-12-10 — virtual-memory API integration

- Commit `154bcfbd80eef391040a848d96fd532233f74033`: added non-mutating GuestMemory read/write permission preflight methods for transactional API behavior.
- Commit `9c17b1dc0bdc4668833cce3e985a048cbfe55004`: extended the checked Win32 service registry with VirtualAlloc, VirtualFree and VirtualProtect. Current supported semantics: MEM_RESERVE|MEM_COMMIT together, MEM_RELEASE with size zero, and protection changes over one complete allocation. Supported protections are PAGE_NOACCESS, PAGE_READONLY, PAGE_READWRITE, PAGE_EXECUTE and PAGE_EXECUTE_READ; W+X and unsupported flags fail closed.
- Commit `d6235aaf0fdcb852e5da8e9138b24813c5f90402`: added dispatcher support to run with both import services and GuestVirtualMemory.
- Commit `fdf08fbcc05dee976071d07387525f6c811a4438`: corrected service tests to model a separate CALL frame for each imported API call; the return address is at RSP, not at the stack top after a prior call returned.
- Tests cover allocate/round-up, protect old-protection output, free/unmap, W+X rejection, unsupported allocation flags, and an indirect IAT-style VirtualAlloc call through GuestProgram.
- CI for this latest integration has not yet completed. The allocator-only code passed native ARM64 compile and host tests on `5bf827c`; the full VirtualAlloc/Free/Protect service path still needs fresh CI.
- Next: validate this integration, then add the limited Windows heap API surface and last-error handling. Partial decommit, arbitrary subrange VirtualProtect, MEM_RESERVE-only, and broad Win32 API coverage remain unsupported.


### CI checkpoint — VirtualAlloc/Free/Protect compile correction

- Initial virtual-memory service integration commit `d6235aaf0fdcb852e5da8e9138b24813c5f90402` failed ARM64 compilation because `GuestMemoryAccess` was not imported into `win32_services.rs`. This was a source import error; the compiler identified the exact missing type.
- Added the import in `35156873a177d8910cda91942aa0b83032239bd9`. The latest checks are running on `85265ee9438c359698b5a3c1b1156c3d64f49f50`: Android/translator run `48656786028`, x64 run `48656785988`, native run `48656786084` (queued at last check).
- The service test fixture was also corrected in `fdf08fbcc05dee976071d07387525f6c811a4438` to place a fresh return address at RSP for each simulated imported call. Do not mark VirtualAlloc/Free/Protect validated until the latest runs finish.


### CI checkpoint — virtual-memory service subset passed native checks

- Latest code revision `85265ee9438c359698b5a3c1b1156c3d64f49f50`: native research run `48656786084` passed Android ARM64 Rust compilation and all host translator tests; x64 inspector run `48656785988` passed formatting/decoder tests.
- Android/translator run `48656786028` had completed Rust tests and Android SDK setup and was at Gradle setup; Android unit tests had not started at last inspection.
- This validates the new virtual-memory service code on host and ARM64 compile. Android/Kotlin source tests remain pending. No APK was built.


### 2026-12-10 — per-thread Win32 state services

- Commit `34e787295a5c5c03cddc28337ebde3b907879fff`: added per-thread `last_error`, `process_id`, and `thread_id` to GuestThreadContext; updated all known constructors in thread, interpreter, dispatcher and service tests.
- Commit `dff6c8b15fd39886aff8da46f5a7378b56dee56f`: added checked guest-call services for GetLastError, SetLastError, GetCurrentProcessId, GetCurrentThreadId, GetCurrentProcess and GetCurrentThread pseudo-handles. Tests cover state set/get and identity/pseudo-handle return values.
- This is still a narrow system-service subset. Thread creation/scheduling, process handles, synchronization objects, timers, TLS, file I/O, loader APIs and exceptions are not implemented.
- CI for `dff6c8b` is running: native `48657141443`, x64 `48657141367`, Android/translator `48657141486`. Do not mark this new service increment validated until all relevant tests finish.


### CI checkpoint — guest thread metadata initializer correction

- Win32 per-thread service commit `dff6c8b15fd39886aff8da46f5a7378b56dee56f` compiled for ARM64 but host tests failed because `abi_marshalling.rs` contained one additional GuestThreadContext test initializer that had not received the new `last_error/process_id/thread_id` fields.
- Corrected that initializer in `69d5593b34682be854b4c5c116c32799f10b8350`. The exact compiler error and location are recorded here to prevent repeating this incomplete struct migration.
- Re-run host tests and Android ARM64 compile on the corrected revision before marking the per-thread service increment validated.


### CI checkpoint — per-thread Win32 state services passed

- Corrected GuestThreadContext test initialization in `abi_marshalling.rs` (commit `69d5593b34682be854b4c5c116c32799f10b8350`) and reran the native research workflow on `fbdae2af5d2961993af723e44f98e7a1f702ee9e`.
- Native run `48657371681` passed both Android ARM64 Rust compilation and host translator tests; Python package-inspector tests also passed. This validates the added LastError/process/thread identity fields and service tests at the Rust level.
- Android/Kotlin unit tests and x64 inspector were not part of this specific run; do not claim those were re-run here.


### 2026-12-10 — sparse guest memory backing

- Commit `920aded7e7117d01f72835d26b4dffde34c724c3`: replaced eager per-region Vec backing with 4 KiB sparse pages. Unwritten pages read as zero; pages are allocated only on writes or non-empty initial data. Added resident-page accounting and cross-page read/write tests.
- Commit `a963b445149ee446c8360adf0b9f874a180e6230`: increased the bounded VirtualAlloc request limit to 1 GiB per region and added a 64 MiB sparse allocation test. The 16 MiB cap remains for copy/fill operations.
- This makes large reserved guest regions cheap until touched; it does not increase the POCO C71's physical RAM or make an 8 GB-minimum game fit in 3 GB. Aggregate resident-memory budgeting and page eviction are not implemented.
- CI for sparse backing and large VirtualAlloc has not yet been checked. Run host tests and ARM64 compilation before treating this as validated.


### 2026-12-10 — sparse memory and transactional VirtualProtect

- Commit `920aded7e7117d01f72835d26b4dffde34c724c3`: GuestMemory now stores lazy 4 KiB pages; a 1 GiB zero-filled reservation consumes no resident pages until written. Added cross-page access and resident-page tests.
- Commit `a963b445149ee446c8360adf0b9f874a180e6230`: VirtualAlloc per-region cap raised to 1 GiB, with a 64 MiB reservation test. Copy/fill cap remains 16 MiB.
- Commits `2d91fa5fd867ffa6160a71798756cbcfbfa1b5d8`, `707bcf4b91cb75d111b5dbd00b5ef4fcea789383`, `0bfaf77ca15e8b772fae4197cdb3d057b5a41a18`, `9f0010ea8074dd93ab861beffacc6fba51279ad3`, `892e0f53ed158efe5306746890b529ad9eeb8bb7`: added transactional VirtualProtect old-protection output. It preflights both target and output, writes the old value before applying new permissions, and supports the output pointer aliasing the protected allocation. VirtualProtect now accepts the same 1 GiB cap as allocation.
- These are memory model changes; latest CI has not yet been checked. Aggregate resident-memory budgeting, page eviction, reserve-only/partial commit and partial-page protection remain missing.


### 2026-12-10 — guest heap arenas and Heap* service integration

- Commits `a2d01b31b5662a3171c0838a779782610530e9b4`, `38acc3321bc8288c35b7e70d78769b38d5ee2d33`, `a44d96e0e34ef398587748ee5868370451db82c3`, `20a090623efa65b0970adfd2d8a31042f6b2bb35`: added `GuestHeapManager` with 16-byte-aligned first-fit arenas, free-block coalescing, growth under a 256 MiB per-heap cap, zero-memory allocation, reallocation/copy, and stable process heap. The process heap cannot be destroyed. Added tests for reuse, zeroing, realloc preservation, bounds, flags and process-heap stability.
- Commits `d32e714a4d7f3bba7e270978a22cbee2bc134611` and `85e12069212741592ead03b4db68af451a9ebfd4`: added GetProcessHeap, HeapCreate, HeapDestroy, HeapAlloc, HeapFree, HeapReAlloc and HeapSize services, plus dispatcher runtime mode passing both GuestVirtualMemory and GuestHeapManager. Added an end-to-end test with two indirect IAT-style calls (GetProcessHeap then HeapAlloc).
- Commit `7d0e29dc3f8517c199fca114316684a5ffd104cb`: fixed the heap-dispatch test so guest code, IAT slots and stack occupy distinct guest address ranges.
- CI for this heap integration has not yet been checked. Do not claim Heap* services validated until host tests and ARM64 compilation pass.


### 2026-12-10 — heap API sequence coverage

- Commit `cbae7d7a053b5a884013f393f12d3d68659f6838`: added a full service-call test sequence covering HeapAlloc, HeapSize, HeapReAlloc (including data preservation), HeapFree and HeapDestroy through the checked bridge registry.
- This supplements the dispatcher integration test for GetProcessHeap followed by HeapAlloc. The heap manager is still a guest-side arena model, not the host allocator or a complete Windows heap implementation.
- CI validation completed successfully on commit `cbae7d7a053b5a884013f393f12d3d68659f6838`: native run `48658693600` passed package-inspector tests, host translator tests and Android ARM64 compilation; x64 run `48658693731` passed formatting/decoder tests; Android run `48658693665` passed translator research tests and Android unit tests. No APK was packaged.


### 2026-12-10 — VirtualQuery service

- Commit `5e591f9addb32b1429ec67f17b9c49dfdeab3b30`: added address-containing allocation lookup to GuestVirtualMemory and retained the original allocation protection separately from the current protection.
- Commit `e5ffb1b42c0af2f8d67c9fd83e2e5988afdf8f83`: added a checked VirtualQuery bridge service that writes the x64 48-byte MEMORY_BASIC_INFORMATION layout for committed guest allocations, reports original/current protection and MEM_PRIVATE, and returns zero for untracked addresses or undersized output buffers. Added tests for interior addresses, changed protection, region size, and invalid queries.
- Initial CI run `48662061720` exposed a test-only stack setup bug in the second VirtualQuery call (the guest return address had already been popped); the implementation test for a valid query passed. Fixed the test by restoring the guest return slot before the second call (commit `9040aa010f87c6a450f342b66f0a6a4d38f6da35`). On the corrected commit, native run `48662161709` passed Android ARM64 compilation, all host translator tests and package-inspector tests; x64 run `48662161683` passed. Android/Kotlin unit workflow `48662161869` passed the Rust research tests and was still installing the Android SDK when last checked.


### 2026-12-10 — Windows guest system information

- Commit `269050571bda7118a21751bf1ea1b9e804d03db8`: added a bounded `GetSystemInfo` bridge handler that writes the 48-byte x64 `SYSTEM_INFO` layout into guest memory. It reports AMD64 guest architecture, 4 KiB pages, 64 KiB allocation granularity and a conservative single-processor guest view, rather than leaking the ARM64 host architecture.
- Added a bridge-call test checking guest architecture, page size, processor fields, allocation granularity and return flow.
- First CI exposed a test-only compile error: the test called a nonexistent 16-bit read helper. Fixed the assertion to use the checked byte-read API in commit `df4a475745d2339deb81a85026b8b9624399a031`. The initial implementation also passed the ARM64 compile step; full CI for the correction remains to be confirmed. This is a compatibility shim, not a complete Windows system-information implementation.
### 2026-12-10 — native system-information alias

- Commit `13335e26598a1990bc017ae52cac71b0c8a2d6d4`: added `GetNativeSystemInfo` as an alias of the bounded x64 guest `SYSTEM_INFO` response. This is the correct guest-facing behavior when the process itself is AMD64; the handler does not expose the ARM64 host architecture.
- Extended the bridge test to call both `GetSystemInfo` and `GetNativeSystemInfo`, verify the full 48-byte result is identical, and verify each guest call returns through its own stack frame.
- The previous `GetSystemInfo` correction commit `df4a475745d2339deb81a85026b8b9624399a031` has successful native, x64-inspector and Android/translator workflow runs (`48663461427`, `48663461537`, `48663461422`). The new alias commit still requires its own CI validation. No APK was packaged.


### 2026-12-10 — deduplicated remaining-work roadmap

- Rewrote section 6–7 of `docs/MASTER_PROJECT_MAP.md` to remove completed foundations as standalone tasks and separate them from incomplete runtime subsystems.
- Marked PE mapping/base-relocation processing, import inventory, TLS metadata/layout planning, guest memory/heap services, limited thread state, bounded ABI bridge, experimental x64 lowering, SAF reads, Pak footer probes and ARM64 source compilation as existing foundations only. None is misrepresented as a complete loader, CPU, Windows runtime, Pak filesystem or playable port.
- Removed obsolete Gate A language that implied building another diagnostics APK. CI remains source/test-only; the user's game files stay external and read-only.
- The active remaining work is now ordered: (1) real executable loader/import binding/TLS/unwind, (2) CPU execution and Windows runtime/threading, (3) real Pak index/VFS, (4) graphics/audio/input backend, (5) Android APK integration, (6) on-device gameplay proof and optimization.
- No code capability was promoted to complete by this documentation change. The actual game has not been launched; no playable APK exists.


### 2026-12-10 — guest PE image mapping boundary

- Added `translator/src/guest_pe_loader.rs` and exported it from the translator library.
- New `load_pe_into_guest` pipeline reuses the existing bounded AMD64 PE parser/relocator, optional strict import registry, and page-protection planner, then maps the resulting image into the integer-addressed `GuestMemory` model.
- The loader groups adjacent pages with identical permissions into separate guest regions, preserving read-only headers, read/execute code, and read/write data; W+X remains rejected by the existing page planner and GuestMemory policy.
- Guest base must satisfy the Windows 64 KiB allocation granularity. Address arithmetic is checked. If any region mapping collides or fails, previously inserted regions are rolled back. The returned descriptor records entry point, import counts/binding status, and exact region bases; unload removes only those regions.
- Tests cover page-permission separation, guest reads/writes, code write denial, alignment validation, rollback on a late collision, and unload.
- This bridges PE image metadata into the sparse guest address space; it does not bind imports unless a complete ABI-compatible registry is supplied, execute the entry point, implement TLS callbacks/unwind, or run Unreal. It is not yet validated against the user's actual EXE because the original game files are not available in the repository/runtime.
- CI must validate host tests and Android ARM64 compilation for the new module. No APK was built or uploaded.


### 2026-12-10 — per-thread guest static TLS lifecycle foundation

- Added `translator/src/guest_tls.rs` and exported `guest_tls` from the Rust library.
- `GuestTlsManager` registers bounded static-TLS templates, commits the validated module TLS index into the writable guest image slot, allocates a separate initialized/zero-filled guest TLS block for each module/thread pair, and releases blocks on thread detach.
- Attachments return the image's TLS callback addresses as explicit work items for the execution layer. The manager does not invoke callbacks, fabricate a TEB/TLS vector, or claim full Windows TLS semantics; callback scheduling and thread-local access through the Windows TEB remain required.
- Includes bounds for TLS block size, module count and attachment count; checked address arithmetic; duplicate-registration/attachment checks; and tests for independent per-thread blocks, index writes, detach isolation and failed-registration rollback.
- This advances remaining stage 1 only. It does not finish TLS, import/DLL loading, unwind registration or exception dispatch. Actual SurrounDead TLS metadata has not been re-read from the original EXE in this environment.
- CI validation is pending. No APK was built.


### 2026-12-10 — guest TLS CI correction

- CI on revision `b3d91f1618385821ab6b32a6d810368c439a78d4` found one failing TLS test: when the global attachment limit was already reached, an unknown module ID incorrectly returned the capacity error instead of `UnknownModule`.
- Corrected validation order in `guest_tls.rs`: module identity is now checked before duplicate-attachment and global-capacity checks. This is a deterministic error-reporting fix; it does not expand Windows TLS semantics.
- New revision: `e952cd3fbb2706c700b7dae0beff3a0fd6d8978d`. CI rerun is required before calling the TLS foundation validated. No APK was built.


### 2026-12-10 — strict Win32 import allowlist and guest thunk registry

- Added `translator/src/win32_imports.rs`: a closed allowlist maps the currently implemented Kernel32/KernelBase memory, virtual-memory, heap and process/thread metadata services, plus a small UCRT/MSVCRT memcpy/memmove/memset subset, to deterministic guest thunk tokens.
- The tokens are intercepted by the existing guest dispatcher and route to checked Rust service handlers; they are never cast to host function pointers. Unknown DLLs/symbols, API-set DLL names, forwarded exports and ordinal imports fail closed rather than receiving guessed addresses.
- Registry construction is deterministic, bounded by checked address arithmetic, and tested for stable distinct thunks and rejection paths. The registry is not yet wired into a one-call PE load/start sequence, and its allowlist is not asserted to cover the actual SurrounDead import table.
- Commits: `10768c063e19319be9cb8ebaca6fa624888371c1`, `be80c8e961adb787987bdc8e29c9735a56bd2f41`, `d8b3c2f6acbba93700589291b3cc44c45d5a8114`. CI is running; no APK was built.


### 2026-12-10 — PE mapping integrated with strict Win32 import resolution

- Added `load_pe_into_guest_with_win32_imports` to the guest PE loader. It parses the AMD64 image, builds the explicit Win32 import allowlist from normal and delay imports, creates the guest thunk/service registry, validates and patches all IAT slots, then maps the image pages with the existing section-derived permissions.
- The returned runtime object retains the service registry for as long as guest code can call its thunk tokens. Unsupported imports fail before any guest image page is mapped.
- Added tests for a supported Kernel32 import being patched to an intercepted guest thunk and for an unsupported CreateFileW import failing without mapping pages.
- This is now a connected PE-map + allowlisted-import path for a narrow service subset, not a complete Windows DLL loader or EXE startup: missing APIs, API-set/forwarded exports, TLS callback execution, TEB, unwind/exception runtime, DLL initialization and actual game imports remain unresolved. CI for commit `76c14ff3502dfca0aa4de07d3586beaa6498601f` is running. No APK was built.


### 2026-12-10 — guest TEB, TLS-vector integration, and unwind metadata registry

- Added `guest_teb.rs`: a bounded x64 guest TEB memory layout with self pointer, stack bounds, process/thread IDs, TLS vector pointer and LastErrorValue. Each guest thread receives separate TEB/vector mappings; allocation rolls back if the second mapping collides. Teardown validates both mappings before removal.
- Connected `GuestTlsManager` to the TEB TLS vector: module TLS blocks are attached and published at their assigned index, and detach clears the slot and releases the block. Added per-thread LastErrorValue synchronization helpers between TEB memory and the interpreter context.
- Added `guest_unwind.rs`: validates a module's runtime-function table and UNWIND_INFO records, checks function ranges/overlap and chained-function references, registers metadata per module, and looks up the unwind record for a guest instruction pointer.
- Important boundary: the TEB is guest memory only; GS-base installation/GS-relative execution is not implemented. TLS callback addresses are still returned as work items and are not executed. The unwind registry stores/looks up metadata but does not perform stack unwinding, restore nonvolatile registers, dispatch SEH handlers, or run language-specific exception personalities.
- CI exposed a Rust derive error in the new TEB error enum (it owns non-Copy errors); removed the invalid Copy derive. A fresh compile/test run for the TEB + unwind additions is in progress. Earlier ARM64 compile attempt for the first TEB revision failed for that exact reason; do not count that revision as validated. No APK was built.


### 2026-12-10 — coordinated TEB/TLS thread teardown

- Added a guest-thread teardown path that first validates the TEB and TLS-vector mappings and every attached module TLS block, clears the corresponding TLS vector slots, detaches all per-thread module TLS blocks, then releases the TEB and vector mappings.
- Added lookup of the module TLS indices currently attached to a guest thread and a test covering complete cleanup of all guest TLS blocks plus TEB/vector memory.
- Validation milestone: GitHub Actions run `48668325370` on source revision `a7fc71277690` completed successfully for Android ARM64 compilation, host translator tests, and package-inspector tests. That success includes the TEB/TLS-vector and unwind-registry implementation, but predates the latest coordinated-teardown additions. Current run for the latest source is pending; no APK was built.


### 2026-12-10 — checked integer x64 frame unwind

- Extended `guest_unwind.rs` from metadata registration/lookup to a transactional one-frame unwind for a bounded integer subset: PUSH_NONVOL, ALLOC_LARGE, ALLOC_SMALL, SET_FPREG, SAVE_NONVOL and SAVE_NONVOL_FAR.
- Restores only valid Windows x64 nonvolatile integer registers, advances guest RSP through checked guest stack bounds, reads the caller return address from guest memory, and commits the cloned thread context only after the complete unwind succeeds.
- Fails closed for XMM save operations, machine-frame unwind, chained unwind records, unsupported operations and missing guest stack memory. It does not dispatch SEH handlers or language-specific exception personalities; chained records currently register only when exact targets are present, but execution refuses them until recursive chained unwind is implemented.
- Added success and rollback tests. CI for this newest source revision is pending. No APK was built.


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


## 74. TLS callback lifecycle orchestration API (2026-12-10)

- Added explicit Windows DLL callback reasons (PROCESS_DETACH, PROCESS_ATTACH, THREAD_ATTACH, THREAD_DETACH) and `GuestTlsManager::invoke_callbacks` for an attached module/thread pair.
- The manager resolves the module base and invokes each callback in declared order through `GuestProgram::run_tls_callback`; callbacks must already exist in registered guest code regions. Unsupported instructions/imports or missing attachment stop the sequence with an error; no success is fabricated.
- This is explicit callback dispatch, not automatic DLL loader notifications or complete process/thread attach-detach orchestration. A complete loader still must order module registration, TLS block/index setup, callback execution, DllMain, rollback and unload correctly.


## 75. PE export metadata parser (2026-12-10)

- Added a bounded PE32+ export directory parser that inventories exported names and ordinals and distinguishes image RVAs from forwarder strings. It validates directory and array bounds, export counts, ordinal indexes, string termination and function RVAs; duplicate names and malformed data fail closed.
- This supplies metadata required for real DLL import binding, but it does not load DLL files, map dependency modules, resolve forwarders recursively, implement API-set contracts, or execute exports. Those remain stage-1 blockers.
- CI immediately before this parser change passed the native ARM64 compile, host translator tests and x64 instruction inspector. The new export parser and TLS callback manager additions require their own CI run.


## 76. Guest DLL export resolution layer (2026-12-10)

- Added a guest DLL registry for modules that have already been mapped by a caller. It resolves exported names and ordinals to guest virtual addresses and follows bounded PE forwarder chains across registered modules.
- Forwarder cycles, missing modules/exports, malformed names, out-of-image RVAs, address overflow and excessive recursion fail closed. A complete import map can be generated for normal and delay imports without writing partial IAT state.
- This does not yet load DLL files from the game/Windows runtime, parse API-set schema contracts, execute DllMain, implement LoadLibrary/GetProcAddress semantics, or provide a complete set of real Win32 DLLs. The supported built-in memory-service allowlist remains separate.


## 77. PE-file export registry integration (2026-12-10)

- Added a bounded PE data-directory reader and connected `GuestDllRegistry::register_pe_file_exports` to the PE32+ image mapper and export parser. It extracts export names/ordinals/forwarders from a DLL file for a caller-selected guest base and records the mapped image size.
- Important boundary: this parses/registers DLL export metadata only. The caller must still map the DLL into `GuestMemory`; dependencies must be registered before forwarder/import resolution; IAT writes must be committed after all dependencies resolve. It does not claim a functioning Windows DLL loader.


## 78. Expanded x64 unwind restoration coverage (2026-12-10)

- Added a separate guest XMM6-XMM15 context and an unwind entry point that restores nonvolatile XMM registers for `UWOP_SAVE_XMM128` and `UWOP_SAVE_XMM128_FAR`. The existing integer-only API fails closed when these operations require SIMD state.
- Added `UWOP_PUSH_MACHFRAME` support for both documented layouts, restoring guest RIP and saved RSP from checked guest memory. Added synthetic tests for XMM restoration and machine-frame restoration.
- Still unsupported: chained unwind execution, language-specific exception personalities, SEH dispatch/registration, vectored handlers, and full exception propagation. These tests do not prove the game's exception behavior.


## 79. Mixed Win32-service and guest-DLL import binding (2026-12-10)

- Added `load_pe_into_guest_with_dlls`: normal and delay imports are resolved first against the bounded Win32 service allowlist, then against exports of caller-registered guest DLL modules. The combined binding plan is validated and applied before guest pages are mapped; unresolved imports fail before page mapping.
- Added a synthetic loader test proving a guest DLL export resolves to its guest base + RVA and is written into the main image's IAT.
- The dependency DLLs still must be mapped and registered by the caller. API-set contracts, full DLL search order, LoadLibrary/GetProcAddress dynamic loading, DllMain notifications and unload reference counts remain missing.


## 80. End-to-end TLS callback dispatch test (2026-12-10)

- Added an integration test that registers a module TLS template, attaches a guest thread, registers the callback's guest code region, invokes the THREAD_ATTACH callback through `GuestTlsManager::invoke_callbacks`, and verifies sentinel return plus restoration of caller RIP/RSP.
- This proves the callback path connects the TLS manager and dispatcher for a synthetic RET-only callback. It does not establish that actual SurrounDead DLL callbacks can execute, that their imports are available, or that all Windows loader notification ordering is correct.


## 81. TLS callback failure rollback hardening (2026-12-10)

- Callback dispatch now restores the caller's complete architectural thread context if the guest callback encounters an interpreter/dispatcher error, not only when it returns to the wrong address or exhausts its budget. Guest-memory side effects are intentionally not rolled back.
- Added a test for an unsupported guest instruction inside a callback and verifies caller context restoration. This is execution-state rollback only; full SEH handling of the callback exception remains unimplemented.
- Corrected the XMM unwind fixture's operation/info nibble ordering after CI caught that it encoded UWOP_EPILOG rather than UWOP_SAVE_XMM128.


## 82. DLL entry-point callback support (2026-12-10)

- Added `GuestProgram::run_dll_main`, which invokes a guest DLL entry point with the Windows x64 `(module, reason, reserved)` argument registers, shadow space, guest return sentinel and BOOL result capture. Caller architectural context is restored; LastError is preserved.
- The PE DLL metadata registry now records the validated image entry point when parsing a PE file, allowing the caller to locate DllMain. It is still the caller's responsibility to sequence TLS callbacks, DllMain, dependency initialization, failure rollback and detach/unload notifications.
- A TLS callback integration test initially failed because the synthetic guest stack had not been mapped into GuestMemory. The fixture was corrected; a fresh CI run is required. No actual DLL entry point has been executed.


## 83. Language-specific exception handler metadata lookup (2026-12-10)

- Added `language_handler_for_ip` to the guest unwind registry. It returns a validated guest handler address and distinguishes EHANDLER, UHANDLER and combined flags for the function containing the guest IP.
- Added a synthetic metadata lookup test. This is only handler discovery: it does not construct complete EXCEPTION_RECORD/CONTEXT structures, invoke `__C_specific_handler` or C++ personalities, dispatch VEH/SEH, or implement exception continuation/search/unwind semantics.


## 84. Registered DLL entry-point dispatch bridge (2026-12-10)

- Connected the guest DLL registry's validated entry-point address to `GuestProgram::run_dll_main`. Callers can invoke a registered module's DllMain with an explicit loader reason and reserved argument; modules without an entry point return `None`.
- Added bounded entry-point setter validation (address must lie inside the registered image) and an integration test for a synthetic guest DllMain returning TRUE.
- This still leaves loader lifecycle orchestration to the caller. The runtime does not yet automatically load dependency graphs, run process/thread notifications in Windows-correct order, handle DllMain failure rollback, or unload modules safely.


## 85. GS base threaded through dispatcher and loader callbacks (2026-12-10)

- `GuestProgram::run_with_gs_base` now routes all dispatched memory operands through the interpreter with the calling thread's guest TEB base.
- Added GS-aware TLS callback and DllMain entry points. Added variants that also carry the checked Win32 service registry, guest virtual-memory allocator and guest heap manager, so callbacks can make supported imported calls while using GS-relative TEB accesses.
- `GuestTlsManager` and `GuestDllRegistry` now expose corresponding lifecycle invocation methods that pass these runtime services and the explicit GS base through to guest execution.
- These APIs are still explicit caller-driven operations. They do not install host GS, schedule host guest threads, automatically create/tear down TEBs, implement complete DLL notifications or supply unsupported Win32 imports.


## 86. Combined Win32 service + VM/heap + GS dispatch entry point (2026-12-10)

- Added a dispatcher entry point that runs normal guest code with all three bounded runtime layers active together: Win32 service thunks, guest virtual memory/heap managers, and explicit per-thread GS base. This avoids forcing the caller to choose between Windows memory services and TEB-relative memory access.
- The corresponding TLS callback and DllMain variants already accept the same runtime managers and GS base. This is still limited to the implemented Win32 allowlist and interpreter subset; it is not a complete Windows process runtime.


## 87. Dynamic module lookup primitives (2026-12-10)

- Added guest module-handle lookup and `GetProcAddress`-style name/ordinal resolution against the registry of already loaded guest DLL metadata. Returned addresses are guest virtual addresses and forwarders continue through the bounded resolver.
- These are registry primitives, not yet imported Win32 service implementations: guest string-pointer decoding, `GetProcAddress` thunk dispatch, `LoadLibrary` file search/loading, API-set contracts and module reference counts remain to be integrated.


## 88. Bounded multi-frame guest stack walking (2026-12-10)

- Added integer-only and SIMD-aware bounded stack-walk APIs that repeatedly apply registered Windows x64 unwind metadata up to a caller-supplied frame budget, stopping when the guest IP leaves known function ranges.
- Added a two-frame synthetic test proving return-address and RSP progression across registered functions. This is stack walking over supported unwind operations, not full exception dispatch; chained records, language handlers and unsupported prolog operations still fail closed.


## 89. Guest-memory GetProcAddress argument decoding (2026-12-10)

- Added a bounded GetProcAddress-style helper that accepts a guest pointer to an ANSI export name or a low-word ordinal and reads the name directly from checked guest memory with a 4096-byte cap and checked address arithmetic.
- This remains a registry helper, not a wired kernel32 service thunk. It does not implement LoadLibrary, API-set mapping, or dynamic dependency loading.


## 90. Normal + delay import guest-DLL binding coverage (2026-12-10)

- Expanded the guest DLL loader integration test to bind one normal import and one delay-load import from the same registered guest DLL export table. Both IAT slots must receive the expected guest base + export RVA.
- The prior native validation at source revision `dec4f070` passed ARM64 compilation and host translator tests; this expanded test needs a fresh run.


## 91. PE TLS directory to guest TLS lifecycle integration (2026-12-10)

- Added `GuestTlsManager::register_pe_file_module`: it maps/parses a PE32+ image, reads data-directory index 9, builds the bounded static-TLS template, writes the assigned TLS index into the already-mapped guest image, and registers the module's initial data/zero-fill/callback addresses.
- Added a synthetic PE fixture test that parses the TLS directory, verifies the image TLS index write, allocates a per-thread block with raw data plus zero-fill, and checks the relocated callback address.
- This is an end-to-end synthetic PE/TLS path. It still does not validate the original game's actual executable/DLL TLS data or automatically sequence callbacks with DllMain notifications.


## 92. GetProcAddress ordinal/pointer test correction (2026-12-10)

- CI showed the guest string fixture address was below 0x10000, which Windows GetProcAddress interprets as an ordinal resource pointer. The helper's behavior was correct; the test now places the ANSI symbol string above that range so it exercises the pointer-name path.


## 93. PE data-directory reader signature fix (2026-12-10)

- CI on the synthetic PE TLS integration test found that the new standalone data-directory reader compared against the four literal characters `PE\\0\\0` instead of the PE signature bytes. Corrected the signature check to the actual `PE\0\0` byte sequence. The underlying PE mapper already used the correct signature check.


## 94. Stage 1 validation checkpoint (2026-12-10)

- CI at source revision `1b0e9260bd766084c7c55e376aea93868a6fc2b0` passed: Android ARM64 Rust compilation, host translator tests, x64 instruction inspector tests, and package-inspector tests.
- The passing host suite includes the guest PE TLS directory integration test, GetProcAddress pointer/ordinal decoding, DLL export/forwarder resolution, normal+delay IAT binding, DllMain callback dispatch, GS-aware callback dispatch, XMM/machine-frame unwind and multi-frame stack walk.
- Android Gradle unit tests were still in progress at this checkpoint. This is not an actual game binary validation and does not close stage 1.


## 95. Bounded Windows API-set namespace v6 parser (2026-12-10)

- Added `translator/src/api_set_v6.rs`, a bounded parser for Windows API_SET_NAMESPACE version 6. It validates namespace size, entry/value table bounds, count caps, UTF-16LE names, contract naming and host DLL names before storing contract mappings.
- Added importer-alias selection with a default-host fallback. Contract normalization accepts `.dll` suffixes and resolves case-insensitively. Malformed ranges, unsupported versions, invalid UTF-16, duplicate contracts and missing mappings fail closed.
- Added synthetic tests for importer-specific host selection, default-host fallback, unsupported version, truncation, invalid table offsets and invalid names. The parser is registered in `lib.rs`.
- Important limitation: this parses a supplied v6 schema blob only. It does not yet acquire the Windows API-set namespace from a guest PEB, support schema v4/v5, connect API-set resolution to PE imports/forwarders, or load the selected host DLL. It does not close the API-set loader task.
- CI run `48672708593` for source revision `14ef6ce7966436b15a960f548ca1d4ef9f926bfa` is in progress; treat this increment as unverified until the workflow finishes. No APK or game launch.


## 96. API-set v6 import resolution bridge (2026-12-10)

- Connected the bounded API_SET_NAMESPACE v6 parser to guest DLL import resolution with `GuestDllRegistry::resolve_imports_with_api_set`.
- API-set contract names in PE import descriptors are translated to the importer-specific host DLL (or the default host) before export lookup. Ordinary DLL names continue through the existing path.
- Resolution remains fail-closed: the selected host DLL must already be mapped/registered and expose the requested name/ordinal. This bridge does not read the namespace from the guest PEB, load dependencies, resolve API-set forwarders, implement API-set schema v4/v5, or provide callable LoadLibrary/GetProcAddress Win32 thunks.
- Source changed after CI run `48672708593`; a fresh CI run is required. Stage 1 remains OPEN and no original game binary has been executed.


## 97. API-set forwarders and guest PEB integration (2026-12-10)

- Extended recursive export-forwarder resolution so API-set contracts encountered inside forwarded exports are translated through the caller-supplied API_SET_NAMESPACE v6 map, using the module containing the forwarder as the importer alias.
- Added `translator/src/guest_peb.rs`: bounded minimal x64 PEB mapping, read-only API-set namespace mapping, validation before mapping, rollback on partial map failure, and API-set namespace acquisition by reading PEB.ApiSetMap (offset 0x68) and its declared size.
- Added the TEB ProcessEnvironmentBlock pointer field at x64 offset 0x60 and a method to link a guest thread TEB to its process PEB.
- Added DLL-registry entry points that obtain the API-set namespace from guest PEB memory before resolving exports/imports.
- Added synthetic tests for PEB namespace mapping/readback, TEB-to-PEB linkage, forwarder API-set resolution, and the PEB-backed resolution path.
- Important scope limit: this is a minimal PEB subset and API-set schema v6 only. It is not a full Windows PEB/Ldr module list, API-set v4/v5 parser, dynamic dependency loader, or callable LoadLibrary/GetProcAddress implementation. PEB/namespace mapping is supplied by runtime setup; it is not yet initialized from a real Windows process environment. Stage 1 remains OPEN.
- CI was triggered by source changes; record final status only after the latest revision completes. No original game executable has been run and no APK was produced.


## 98. Process-to-thread PEB attachment (2026-12-10)

- Added `GuestPebManager::attach_thread`: after a guest thread TEB exists, process setup can publish the process PEB pointer into TEB.ProcessEnvironmentBlock at offset 0x60.
- Added a test covering process PEB creation, thread TEB creation, and the TEB-to-PEB pointer relationship.
- This completes the minimal synthetic PEB → TEB → API_SET_MAP pointer chain for the implemented schema-v6 path. It does not implement native Windows process startup, PEB loader lists, module reference counts, or automatic DLL load/unload.
- CI for source revision `31082810d071649deea24f7ccb563d91aee961f6` is queued/running; validation remains pending. Stage 1 stays OPEN.


## 99. API-set v6 / PEB / TEB integration CI validation (2026-12-10)

- Latest source revision under validation: `31082810d071649deea24f7ccb563d91aee961f6` (PEB mapping, API-set namespace lookup from PEB, and process PEB → thread TEB attachment).
- GitHub Actions run `48673865614`: native translator host tests passed; Android ARM64 target compilation passed; package-inspector tests passed.
- GitHub Actions run `48673865564`: x64 instruction inspector tests passed.
- GitHub Actions run `48673865497`: Rust research component tests passed and Android Gradle unit tests passed.
- This confirms compilation and synthetic/unit tests only. It does not validate the loader against the original SurrounDead executable or its 38 Windows DLL dependencies, and does not demonstrate execution of any original game code.
- Stage 1 remains OPEN. Outstanding implementation includes automatic dependency discovery/loading and rollback, callable LoadLibrary/GetProcAddress services, full process/thread TLS and DllMain notification ordering, host GS context switching, chained unwind execution, and complete SEH/VEH/language-handler dispatch. Actual executable/DLL validation is blocked because those original binary files are not present in the repository or this execution environment. No APK or game launch was produced.
- Do not advance to Stage 2 or mark Stage 1 complete until these loader requirements are implemented and validated against the real files; if the original files remain inaccessible, record that as an external validation blocker rather than claiming completion.


## 100. Seven-gate Stage 1 closure specification (2026-12-10)

- Added docs/STAGE1_CLOSURE_GATE.md to consolidate the seven outstanding closure areas into explicit implementation, rollback, integration-test, and real-game acceptance criteria.
- The seven gates are: (1) recursive dependency graph + transactional PE/DLL loader, (2) callable dynamic loader APIs, (3) automatic process/thread TLS and DllMain lifecycle, (4) automatic per-thread GS/TEB integration, (5) chained x64 unwind execution, (6) SEH/VEH/language-handler dispatch, and (7) real SurrounDead executable/DLL validation.
- This commit is an engineering specification and anti-regression gate, not implementation of those seven systems. Existing code remains bounded prototypes; no new runtime capability is claimed here.
- Critical blocker remains unchanged: original game EXE/DLL bytes are not mounted in this environment. Synthetic CI cannot establish real-game loader compatibility. Stage 1 remains OPEN; Stage 2 must not begin.


## 101. Recursive PE/DLL dependency closure planner

- Added `translator/src/guest_dependency_graph.rs` and registered it in `translator/src/lib.rs`.
- The planner normalizes DLL/EXE names, deduplicates normal/delay dependency names, discovers the reachable transitive closure, and emits deterministic dependency-first ordering.
- Missing modules are explicit (including missing roots); dependency cycles are retained as back-edges so a future loader can map the complete cycle before binding IATs.
- Added unit tests for transitive ordering, missing transitive dependencies, cycles, case/extension normalization, duplicate imports, invalid names, duplicate nodes, and empty roots.
- Source commits: `6c3956fcafc0dbe057b2a4256f83a06ddf7207a4` (implementation), `233b9fc6555decba703d42f32bfe78cb74d4c5da` (module registration).
- Scope is intentionally limited: this is a dependency planner over already-discovered dependency names. It does not read DLLs from SAF, recursively parse their PE imports, map images, bind IATs, or perform transactional rollback. Stage 1 gate 1 remains OPEN.
- CI was not triggered for this push commit in the workflow-run lookup; the new tests are authored but are not yet verified by a CI run.


## 102. PE-backed dependency discovery

- Extended `GuestDependencyGraph` with `insert_pe_file(module, bytes)`.
- It validates the AMD64 PE32+ header, maps the image only into a temporary metadata buffer at its preferred base, extracts both normal and delay-import DLL names, and inserts the normalized dependency set.
- This removes the previous manual-only boundary: dependency discovery can now consume actual EXE/DLL bytes supplied by the caller.
- Added a fail-closed test proving malformed PE input does not mutate the graph.
- Source commits: `5a3b5768c2a177fbb70275c1ecf9aefb28d4ef05` and `f73f421c61e68c08418b75c61ecb0c085ec5202b`.
- Still not a complete recursive loader: a caller must supply each reachable file's bytes; SAF file enumeration/opening, Windows DLL search policy, API-set host resolution, image mapping transactions, IAT binding, refcounts, and rollback remain to be implemented.
- The three CI workflows for the first commit are queued; no pass is claimed yet.


## 103. Bounded module lookup and reference-count primitives

- Extended the guest DLL registry with bounded GetModuleHandleA/GetModuleHandleW argument decoding directly from checked guest memory. ANSI names are capped at 32 KiB; UTF-16 names are capped at 16,384 code units and require aligned pointers, terminators, and valid UTF-16.
- Added per-module reference counts, checked increment overflow, and decrement/removal semantics. Reaching zero removes only the registry record and returns its metadata; it deliberately does not unmap guest pages or claim a safe unload. The future lifecycle coordinator must run detach notifications, ensure no thread is executing the image, release dependencies, and then unmap it.
- Added synthetic tests for ANSI/UTF-16 module lookup and reference-count transitions.
- Source commit: 2513f5ab801e10591278510fc60591ea6aed17bc.
- These are callable Rust registry primitives, not yet guest-callable Win32 thunks. LoadLibraryA/W, LoadLibraryExA/W, FreeLibrary dispatch, recursive file acquisition/mapping, dependency reference propagation, and lifecycle-safe unload remain open. Stage 1 is not closed.


## 104. Dependency-root normalization and test-fixture corrections

- CI exposed two planner fixture/normalization defects: extensionless roots were always treated as DLLs even when an executable node existed, and one normalization test named a DLL node but requested a different explicit EXE node. The planner now prefers an existing .exe for an extensionless root and otherwise uses the normalized .dll name; the DLL-only fixture now requests its extensionless root.
- Corrected the ANSI GetModuleHandle fixture to contain an actual NUL terminator rather than the two printable characters backslash and zero.
- The first CI run on commit 2513f5ab exposed these issues (280 passed, 3 failed). Follow-up source commits: d2eb78460aa7f6f99e4063f3645202727eb77813 and b9fa96382f1af6957fbe0a58387d2e4202a621df. Validation of the corrected HEAD is pending; do not treat earlier failures as passing.


## 105. ANSI module-name terminator correction

- The first fixture edit still encoded a literal backslash followed by the character zero; CI correctly caught that the parser then consumed the trailing backslash as part of the module name. The fixture now contains a real NUL byte terminator.
- Source commit: 37589055ecd1d7d2c59eda4464b429b3cc782840. The corrected source revision still requires a fresh CI result; previous runs on 2513f5a and b9fa963 failed and are not counted as validation.



### 2026-12-10 — two-phase guest module-set loader (source implementation; CI pending)

- Added `translator/src/guest_module_set_loader.rs` and exported it from `translator/src/lib.rs`.
- The new coordinator takes a pre-discovered dependency graph plus the caller-supplied PE bytes and guest bases. It validates the requested root, checks duplicate/missing image inputs and duplicate guest bases before touching guest memory, then pre-registers every supplied image's export table before mapping any image. This allows import resolution across known DLL cycles instead of requiring every dependency to be loaded before its importer.
- It maps images in dependency-first order through the existing checked PE mapper and Win32/DLL import resolver. If a later image fails, it unmaps images already mapped by this transaction in reverse order. A matching reverse-order unload entry point was added; its contract explicitly requires guest threads to be stopped and detach callbacks completed first.
- Corrected `GuestDllRegistry::register_pe_file_exports` so a PE with no export directory (normal for an EXE and valid for some DLLs) is registered with an empty export table instead of failing with EmptyDirectory.
- Added four preflight tests: unknown root, missing reachable file, duplicate module names, and duplicate guest bases all reject before guest-memory mutation. These tests do not exercise a real PE module set.
- Commits: `cd6b74eb0682b0aca9b70b540ed637ed40923e9a` (coordinator), `2c5a687bfd490f7c8afda3ce513115c825c3525d` (module export), `e2742bdcc2226f08ff57e202128e51a191a53fa3` (test assertion fix), `c193dea12c791a0f76ac5a57505a704b3ccdc171` (empty export-directory support).
- CI run `48677712000` was observed in progress at the last check; the translator test step was running and Android unit tests had not started. Do not count this increment as validated until the run finishes green.
- Limitations: this is not yet an automatic Windows DLL loader. The caller must supply the graph, every non-system PE image's bytes, and guest base assignments. Missing system DLLs work only when every imported symbol is covered by the existing checked Win32 allowlist; unsupported imports fail closed. The coordinator does not run TLS callbacks, DllMain, LoadLibrary/FreeLibrary guest thunks, process/thread startup, GS switching, or execute SurrounDead. Stage 1 remains OPEN; no game launch or playable APK.
- Next task: complete CI review, then connect the module-set transaction to the actual Android SAF-backed PE file source and a deterministic guest address allocator. Do not claim the module loader is game-ready until tested against the actual EXE and its complete dependency set.



### 2026-12-10/11 — SAF-backed runtime dependency preflight integrated into Android app

- Added `android/app/src/main/java/org/surroundead/android/RuntimePreflight.kt`. It recursively inventories the user-selected game folder through the existing read-only SAF abstraction, with depth/file/read/string/descriptor/thunk bounds. It parses AMD64 PE32+ headers and section mappings, normal imports, delay imports (RVA-based descriptors only), and builds the reachable module closure from the SurrounDead executable. It reports duplicate basenames, malformed modules, and imported DLLs absent from the supplied folder.
- Connected the home-screen action to this pipeline. The action is now explicitly named “PREPARAR Y ANALIZAR EL RUNTIME”; it no longer labels a PE header mapping as a game launch attempt. The app's status text now says plainly that it inventories modules but does not execute Windows code.
- Fixed delay-import attribute validation to accept RVA-based descriptors and bounded data-directory parsing by the actual optional-header size.
- Commits: `226bfc8654178aafe3ddcb0fedb0984c8bea8b69` (preflight scanner), `5b5a36f8afe44e0bd47a9d946552f36aacf92cda` (delay-import fix), `dd1873331319450c34b19b070cb0c71d155cdf09` (Android UI integration), `b9bf97b7f7066262a025f6324aacb78d6e9ec996` (optional-header bounds).
- CI for the latest commits was still running at the last observation: Android/translator and native research workflows had not yet completed. Earlier baseline workflows at `923bafd72c2b78ab9e8201e4e85729a58751d028` passed, but that does not validate these changes.
- This is a connected game-folder ingestion and dependency-preflight path, not a Windows loader or CPU runtime. It does not resolve system DLL APIs, map the PE closure into guest memory, bind the IAT, run TLS/DllMain, create guest threads, translate all x64 instructions, mount/stream PAK assets, translate DirectX 12, or run audio/gameplay. No game execution or APK readiness is claimed.
- Next integration milestone before testing against the user's copy: consume this discovered module manifest in the Rust guest loader, define a real Windows system-DLL bridge coverage report, and build a deterministic guest address-space / loader transaction around the actual bytes. The user's game folder test is then required to validate real paths, PE tables and PAK variants.



### 2026-12-11 — Rust translator linked into Android JNI build (CI validation pending)

- Changed the translator crate to emit both `rlib` and Android-linkable `staticlib` artifacts.
- Added a bounded C ABI: `surroundead_runtime_abi_version` and `surroundead_runtime_inventory_x64`. The latter calls the existing x64 decoder on caller-provided byte ranges, returns instruction/invalid/control-flow counts, caps input at 16 MiB, and catches Rust panics at the ABI boundary.
- Reworked Android CMake to build the Rust crate for `aarch64-linux-android` with the installed NDK clang linker and link the static library into `libdeviceprobe.so`. The JNI Vulkan report now calls the Rust ABI on a tiny known instruction sequence and prints ABI/decode results, proving the native app loads the same translator crate rather than merely testing it on the host.
- Updated Android CI to install the Rust Android target and run `externalNativeBuildDebug` (native shared library only; no APK packaging) before Android unit tests.
- Commits: `3203a7e1126be0d141f4821960ab39407d3d2693` (crate types), `734a545bd39cefe2f4f6b70fe76a86bf1d772bf5` (C ABI), `c30afa6ef6bf59999c42c4ca5e7596b3eebbf16e` / `1603eaa8e475f35f5c91d32c04988a16a3aefcbe` (CMake integration), `48116753c2bc4d5c3ae374d3489ea3b1d310016b` / `fd87afb7570f6681afb00180b4e3cd89d1d3585c` (JNI bridge), `e60dbaba92743631689304d7559f3d088ef67e2b` (CI native build step), `fb8df3802b0190805d1f66c7a87315fa9bbf95fe` (Cargo.lock dependency), `515e075b32f8a303eaffc32a6b60d9eef025adb0` (Cargo.toml newline correction).
- Initial CI failures were caused by literal backslash-n characters accidentally written into Cargo.toml; that manifest defect was corrected. A new CI run for `515e075b32f8a303eaffc32a6b60d9eef025adb0` was in progress at the last check. Do not claim the Rust/NDK/JNI link is validated until its CMake step passes.
- This bridge only proves that a small x64 decoder function is linked and callable from JNI. It is not a full CPU emulator, a Windows ABI, or game execution. The current decoder still rejects most instructions; Windows services, guest process/thread scheduling, exception dispatch, PAK asset streaming, DirectX 12 translation, audio, and game startup remain incomplete.



### 2026-12-11 — PE import symbols and Rust JNI ABI tests

- Extended the SAF scanner to extract imported symbol names and ordinal imports, including delay imports, so the real game DLL closure can be compared against the Rust Win32 service allowlist. Added per-module symbol-count limits and report truncation to keep hostile/malformed packages bounded.
- Added Rust unit tests for the exported C ABI using a known two-instruction x64 sequence and invalid/null/oversized input cases.
- Commits: `b50d5514c2c040f84c2b6764f47cd157f0501589` (symbol extraction), `f475bd822ceb24769887094731b4ccfdd6d095d4` (memory/report bounds), `93b9258b1e75ed6780373202de892e41b9e5b3ad` (C ABI tests), `01a3c05a211022bfd07da6c4ab438083a7da089f` (import lookup-table fallback).
- At the time of this entry, earlier host Rust and Android ARM64 compile checks had passed for commit `93b9258b1e75ed6780373202de892e41b9e5b3ad`; the Android CMake JNI static-library link step was still running in workflow `48678643704` on the preceding commit. The latest scanner change has a new workflow run pending. Do not report the JNI link as green until that step completes.



### 2026-12-11 — Android native-link validation and combined package preflight

- CI successfully completed `externalNativeBuildDebug` on commit `21fc1cf1e90b6299e2751976af6e811320c2e297`: NDK CMake built the Rust `aarch64-linux-android` static library and linked it into the JNI shared library. No APK was packaged. This is the first verified Android-native Rust/JNI link in this branch.
- The same run then caught one stale `startExperimentalLaunch` reference in the folder-picker callback; the callback now points to `startRuntimePreflight` (commit `8e6282094f09a2854081005da345580c27866a47`). The scanner now extracts symbol names and ordinals (bounded) and the single home-screen action combines PE dependency analysis with the existing read-only Unreal Pak/package inspector (commit `728266e8c68ce062f82217b2ff35f9ccb4225206`).
- The Kotlin unit-test run on the older commit failed only on that stale callback reference after the CMake JNI build had passed. A fresh Android workflow for the corrected callback and combined scan is running; no claim of final green status until it completes.
- The combined action is now the intended first real-copy test harness: select the already-extracted game folder once, then it inventories the executable/DLL dependency closure and reports the existing PAK footer/index metadata without modifying or copying any game files. It is still a preflight harness, not a game launcher.



### 2026-12-11 — Combined game-folder preflight CI passed; automatic module address plan added

- CI run `48679020758` completed successfully on commit `728266e8c68ce062f82217b2ff35f9ccb4225206`: Rust host tests, Android ARM64 Rust/NDK CMake build, JNI static-library link, and Android Kotlin unit tests all passed. This did not package an APK or run the game.
- Added deterministic guest PE address planning to `guest_module_set_loader.rs`: preserve each PE's preferred image base where possible, allocate non-overlapping 64 KiB-aligned fallback ranges when preferred bases collide, and provide `load_dependency_closure_auto` so callers no longer need to assign every module base manually. Rollback and unload now attempt cleanup for every mapped module even if one unmap reports an error.
- Added synthetic PE tests for preferred-base collision planning and complete map/unmap of a small two-module dependency closure. First CI run exposed a malformed synthetic PE signature fixture; corrected the fixture bytes and gave the auto-load fixture distinct preferred bases because the synthetic images intentionally contain no relocation table. The corrected branch run is pending.
- The automatic loader still depends on caller-supplied module bytes and a prebuilt dependency graph. It does not discover files through SAF itself, resolve all system DLL APIs, invoke TLS/DllMain, start a guest process, or execute SurrounDead.


## 106. Automatic TEB-backed guest execution entry points (2026-12-10)

- Added `translator/src/guest_execution.rs` and exported it from the translator crate.
- `run_guest_thread` and `run_guest_thread_with_runtime` derive GS base from the active guest thread ID through `GuestTebManager`; callers no longer pass an arbitrary GS address for these entry points.
- Both entry points synchronize the guest thread's LastErrorValue into its TEB after every dispatch attempt, including dispatch errors that occur after a bridged service may have changed LastError.
- Added tests for rejecting execution without a TEB for the active thread and for LastError synchronization on a failed dispatch.
- This closes an API-integration gap for GS selection; it does not install host GS, context-switch host GS, implement a scheduler, or make existing direct dispatcher APIs automatically safe. Runtime users must route execution through this wrapper. Stage 1 remains OPEN.
- Source commits: `75e68b97781845088d4f5076bf53e0f2afc5de4c` and `5841a12e7b900e29806dda552b1fa13dad1419f1`. CI validation pending.


## 107. Ordered DLL lifecycle coordinator (2026-12-10)

- Added `translator/src/guest_dll_lifecycle.rs` and exported the module.
- Centralizes dependency-first process/thread attach and reverse-order detach for registered DLLs. For modules with static TLS, it allocates the per-thread block, publishes it in the TEB TLS vector, invokes TLS callbacks with the active thread's GS base, and then invokes DllMain. Detach invokes DllMain before TLS callbacks and releases the TEB slot/block.
- Failed attach attempts release the current module's TLS allocation; previously committed modules are rolled back in reverse order on a best-effort basis. Lifecycle state is only removed when rollback succeeds.
- Explicit limitations: caller must supply the dependency order and an already-created guest TEB/thread; this is not a complete Windows loader lock, does not implement re-entrancy or concurrent loader serialization, and rollback errors are not yet accumulated separately. Dynamic LoadLibrary still needs to connect to this coordinator and the mapping loader.
- Source commits: `9f7edd8bfbfbf582e5cae87a77e16271586da6f6`, `d325aeaa73edcdb8553096d730dda6d3f5b86ba6`, and rollback follow-up pending CI. Stage 1 remains OPEN.


## 108. Lifecycle coordinator tests and rollback hardening (2026-12-10)

- Added synthetic tests for dependency-order process attach/reverse detach state and thread attach/detach state, including rejection of thread attach before process attach.
- Hardened process/thread attach failure handling: previously committed modules are now unwound in reverse order on a later attach failure; successful rollback removes the matching lifecycle state.
- These tests exercise coordinator bookkeeping with modules that have no TLS template or DllMain entrypoint. They do not yet prove callback execution order against real PE DLLs, loader-lock behavior, re-entrancy, or dynamic LoadLibrary integration.
- Source commits: `3797693a5e265073b0d9bc4b3c32d065ee6841cc`, `3f6fb8300bc78c440c503b644dc3c4c09fda5778`, `39092ae11d6a641180f3eb19a90dbd43fe858eda`, and `b51747a55914c5c2f07fcbe7af3b8558bd08cf13`. CI pending. Stage 1 remains OPEN.


## 109. DLL lifecycle batch validation and CI compile correction (2026-12-11)

- The first CI run for the lifecycle coordinator exposed a Rust type-inference defect in the thread-attach rollback list (Vec<str>); the rollback collection is now explicitly Vec<String>.
- Added whole-batch preflight for process attach, process detach, thread attach, and thread detach. Duplicate module names and missing/duplicate lifecycle states are rejected before any guest callback or TLS allocation occurs, preventing invalid later entries from leaving earlier modules partially changed.
- Added a regression test proving that a duplicate process-attach batch is rejected without marking any module attached.
- This is a lifecycle correctness/compile fix, not evidence that the full runtime builds yet. Fresh CI for commit 01e66770ee5e1a5aee0296db5e4108c6adfbea38 has not yet returned. Stage 1 remains OPEN.


## 110. Bounded chained Windows x64 unwind (2026-12-11)

- Replaced the unconditional CHAININFO rejection in `GuestUnwindRegistry::unwind_one_frame` with bounded traversal of validated chained `RUNTIME_FUNCTION` records from the same registered image.
- The current fragment applies only unwind operations whose code offsets have executed; each chained parent record is processed using its complete prolog state. The frame context and optional XMM bank remain transactional: changes are committed only after every record and the return edge succeeds.
- Added a maximum chain depth of 32 and visited-record cycle detection. Missing/invalid chain targets remain fail-closed.
- Added regression coverage for chained register restoration, cyclic chains, and partial-prolog unwinding. These are synthetic metadata/stack tests, not evidence of compatibility with SurrounDead's actual `.pdata`/`.xdata`.
- CI for commit 60b15c67753fb302d1856606e1c2bff2fa5820c0 passed the x64 inspector checks; full Android/translator checks were still running when this entry was written. Newer commit 8627a088e66e0af07385ae3e1e1552f9ea6b1a6a adds the partial-prolog regression test and awaits CI.
- Stage 1 remains OPEN. SEH/VEH dispatch, full dynamic loader APIs, real file-backed recursive DLL loading, and validation against original game binaries remain incomplete.


## 111. Chained unwind registration hardening and fixture correction (2026-12-11)

- Registration now verifies that every CHAININFO target is an exact runtime-function record, that chained frame-register/frame-offset state matches the parent record, and that chains terminate within the configured 32-record bound without cycles.
- Runtime traversal retains independent cycle/depth guards as defense in depth. Chained parent records are processed after the fragment's unwind-code array, consistent with the documented Windows x64 unwind sequence.
- Added a partial-prolog test; its first CI attempt exposed a test-only unmapped stack fixture, which was corrected by extending the mapped guest stack. No runtime behavior was changed for that fixture correction.
- Microsoft reference used for the chain ordering and frame-state requirements: https://learn.microsoft.com/en-us/cpp/build/exception-handling-x64?view=msvc-170
- Latest commit 6d36aacb1884f0e417314c2b82621b304c7ed128 has CI queued/in progress. Do not count these tests as passing until the corresponding run completes.


## 112. Partial-prolog unwind fixture bounds correction (2026-12-11)

- Follow-up CI on the previous fixture adjustment still failed with `StackPointerOutsideRange`: the synthetic thread stack was declared as [0x7000, 0x8000), while its test RSP and saved return address were at 0x8000. The guest memory mapping was already 0x7000–0x9000, but the GuestStack descriptor was not.
- Corrected the descriptor size from 0x1000 to 0x2000 so the declared guest stack matches the mapped region and contains the test RSP. This changes only the test fixture, not unwind runtime behavior.
- Commit: 1bafc7d8869aba092557a685938c001b2ee43c52. CI for this correction is pending; chained unwind remains unvalidated until it passes.
- Stage 1 remains OPEN.

 
## 113. Callable module/procedure lookup service bridge (2026-12-11)

- Added guest-callable service kinds for `GetModuleHandleA`, `GetModuleHandleW`, and `GetProcAddress`; added these names to the explicit Win32 import allowlist.
- Added registry-aware dispatch entry points and a `GuestProgram` runtime path that passes the already-mapped guest DLL registry into the service bridge. Existing dispatch paths remain unchanged and fail closed if a registry-dependent service is invoked without a registry-aware path.
- `GetModuleHandleA/W` read bounded NUL-terminated guest strings and resolve only modules already registered in the guest DLL registry. `GetProcAddress` resolves a bounded guest ANSI symbol string or a low-valued ordinal through the existing export/forwarder resolver.
- Failure paths return NULL and set guest LastError to the corresponding bounded Win32 error values (module-not-found 126, procedure-not-found 127, invalid parameter 87). This does not implement filesystem lookup, DLL mapping, LoadLibrary, or FreeLibrary.
- Source commits: `8924c6d20f769a126deab38d55e336cdf207cb4b`, `827239a6e3820568c2c68dd70ca11e146d22cd91`, `680adf951a642cb0a9153a714a9ad55cd972a267`.
- CI for the latest dispatcher integration is pending. No claim of successful compilation or tests until the workflow finishes.
- Stage 1 remains OPEN; dynamic loading and lifecycle ownership remain incomplete.

 
## 114. GS-aware execution integration for DLL lookup services (2026-12-11)

- Added a dispatcher entry point combining the guest DLL registry with explicit per-thread GS base.
- Added `run_guest_thread_with_runtime_and_dll_registry`, which derives GS from the active TEB, dispatches with the registry-aware Win32 bridge, and synchronizes LastErrorValue back to the TEB even when dispatch reports an error.
- This closes an integration gap in the previous lookup-service work: the registry-aware dispatcher now has a normal guest-execution wrapper instead of requiring callers to bypass the TEB execution invariant.
- Source commits: `3b0adf9201ed81ed759d856fe64e1017dd987b32`, `95ab48cd0053e58f66334707a7a89b58cf3eee60`.
- CI pending. No claim of successful compilation/tests yet.
- Stage 1 remains OPEN. The lookup services still only resolve modules already mapped and registered; file-backed loading, LoadLibrary/FreeLibrary, loader locking and real game validation are incomplete.

 
## 115. DLL lookup bridge regression tests (2026-12-11)

- Added service-level regression tests proving that GetModuleHandleA resolves a registered guest module to its guest base and that GetProcAddress returns NULL with ERROR_PROC_NOT_FOUND (127) for an absent export.
- Corrected the test's bounded NUL-terminated ANSI fixture length.
- Test commit: `9093d021e24aa900b6e34536ca532679337b2078`; fixture correction: `218846841a2020ad018e7c61d68de46730c3ba4f`.
- These are synthetic registry/guest-memory tests, not calls into SurrounDead binaries. Latest CI status pending.

 
## 116. Bounded recursive module discovery provider (2026-12-11)

- Added `guest_module_discovery.rs` with an abstract `GuestModuleFileProvider` boundary suitable for a future Android SAF-backed provider and deterministic host-side fixtures.
- Discovery starts from the executable, parses normal and delay imports, recursively requests available dependencies, and builds the existing dependency graph before touching guest memory.
- Missing non-root modules are reported as external dependencies; the existing loader still accepts them only when every import is covered by the explicit Win32 bridge allowlist. Unresolved imports remain fail-closed.
- Added defensive limits: 256 modules, 256 MiB per PE file and 768 MiB aggregate raw input; module names reject path separators, drive-colon syntax and NUL.
- On successful discovery, the existing address planner and transactional module-set loader map/relocate/bind the complete discovered closure. This is still an in-memory provider interface, not yet wired to Android SAF and not a complete Windows loader.
- Added synthetic tests for root discovery, missing-root no-mapping behavior and unsafe module-name rejection.
- Source commits: `df7726ded8e64bb29fe9eadae489d22cb0ce4e09`, `3a3be6544f3199890f5415bcd92ed61e4111d39f`.
- CI for the integrated source is running; no passing result claimed yet.

 
## 117. Recursive provider request deduplication and CI baseline (2026-12-11)

- Hardened recursive discovery so every normalized module name is requested from the provider at most once, including missing external DLLs. This avoids repeated SAF lookups when several imports refer to the same absent module.
- Added a fixture-provider request-count regression test.
- The previous integrated discovery source revision passed all three CI workflows: Android/translator tests, native port research checks and x64 instruction inspector checks (run group for commit `910b43de5d54f40df4ccc3ce19d079b53a6088ae`). The deduplication follow-up commit `a71d4b68834cbe874aad06694c4d67db1454ef54` has new CI queued; its result is not yet known.
- Important boundary: Android SAF is not yet wired into the Rust `GuestModuleFileProvider`; the existing Kotlin preflight separately scans PE files. The Rust loader still maps images into its guest-memory model, does not automatically orchestrate DLL loading/attach, and does not execute the game. No playable APK exists.

## 118. End-to-end recursive module discovery fixture (2026-12-10)

- Extended the synthetic PE fixture so it can carry a bounded normal-import directory while keeping its import thunk table empty. This isolates dependency discovery and mapping from symbol-export resolution.
- Added an integration test for the Rust discovery path: `game.exe -> first.dll -> second.dll`. It verifies the provider is queried once for each module, the dependency-first graph order is correct, and all three PE files are discovered. The test deliberately stops before image mapping because symbol binding requires valid export fixtures; it does not claim that three images were mapped.
- This closes a missing test gap between the previously separate graph-ordering tests and the recursive provider. It does not connect Android SAF to Rust and does not demonstrate execution of any SurrounDead code.
- Initial test commit: `28bd8631610f3eb2672e4ab8cc864b26210aed61` (failed because the fixture used an empty thunk table, which the current symbol-oriented PE import inventory does not preserve). Refactored discovery from mapping and corrected the fixture in commits `1fde5bdc19a267584322b56b0943983619f899b9` and `3ef1684a9c5b6ca07c4fc4d592c37f1e32d6d5f4`.
- The first CI attempt exposed and documented the empty-thunk fixture limitation; the corrected test is now queued. It is not considered validated until Android/translator CI passes.
- Stage 1 remains OPEN. The Rust static library is already cross-built for Android ARM64 by CMake and linked into the C++ probe JNI library. However, the JNI surface currently exposes only ABI/decoder smoke functions; it does not expose the PE loader, guest memory, module discovery, execution dispatcher or SAF-backed provider. The Kotlin SAF preflight and Rust provider are therefore still separate components, not a connected game runtime.

## 119. Bound the complete dependency-name work queue (2026-12-10)

- Tightened the recursive discovery budget so the 256-module cap counts every distinct normalized dependency name attempted, including absent external DLLs. Previously the cap counted only files successfully returned by the provider, allowing a graph with many missing imports to grow the pending/attempted sets beyond the intended module limit.
- This is a defensive correctness fix in the discovery boundary; it does not change the supported Windows API set or claim runtime execution.
- Source commit: `32e338cd7f051aeef8915bb2b138b32f630479c1`. CI is queued/in progress and must pass before this change is considered validated.


## 120. SAF-to-JNI-to-Rust PE image loader bridge (2026-12-11)

- Added a stable C ABI around the existing Rust GuestMemory and load_pe_into_guest_with_win32_imports path. The opaque handle owns guest memory and retains the Win32 import registry while loaded images exist; the C ABI returns guest base, entry point, image size, mapped-region count and import counts. Invalid arguments and unsupported imports fail closed; panics are caught at the FFI boundary.
- Added synthetic PE32+ FFI tests for successful image mapping and invalid-input rejection.
- Replaced the C++ probe's manual PE section-copy simulation with a call into the Rust PE loader. The JNI path reads the selected file descriptor with a 256 MiB cap, passes the existing file bytes into Rust, and reports actual GuestMemory mapping and checked import binding. It does not call the entry point or execute guest code.
- Connected MainActivity.startRuntimePreflight to pass the discovered root executable's SAF-backed read-only descriptor into the JNI/Rust loader after dependency inventory.
- Source commits: Rust C ABI 99ed63419d6181633a7125496e026d464cd645a8, FFI tests 0dd50ad8155bb7dfa099ec50e0cdb2139052ad90, C++ JNI bridge f6a5eba9dc028182274608a47ff2f105848d0c73, bool ABI correction 77c59bdc2846ebd5d42075d3c7d9d20512243703, SAF activity integration 1ed06c5931a16d31eede446ce2c5aa2c0fa51480.
- CI checkpoint at recording time: x64 instruction inspector run 48687539511 passed; Android/translator run 48687539534, native research run 48687539538, C++ JNI Android run 48687506023, and SAF activity Android run 48687594522 were still in progress. Do not claim the Android build or Rust FFI tests passed until their jobs finish.
- Limitations: the runtime handle is currently created and destroyed within the PE-load probe, so the mapped image is not retained for a later dispatcher call. This path loads only the root executable; it does not yet provide recursive SAF-backed DLL bytes to GuestModuleFileProvider, invoke DLL TLS/DllMain lifecycle, or execute the PE entry point. It is a real Rust loader integration milestone, not game startup or a playable port.
- Next task: implement a bounded SAF-backed recursive module provider that supplies dependency files to discover_and_load_guest_modules without copying the entire game folder or exceeding the POCO C71 memory budget. Keep unresolved system DLL imports fail-closed until their services are implemented.


## CI checkpoint update for section 120 (2026-12-11)

- Commit 77c59bdc2846ebd5d42075d3c7d9d20512243703 passed all three source workflows: x64 instruction inspector run 48687539511, native port research run 48687539538 (including host tests and Android ARM64 Rust compilation), and Android/translator run 48687539534 (including JNI library build and Android unit tests).
- The intermediate Android run for C++ bridge commit f6a5eba9dc028182274608a47ff2f105848d0c73 failed only while resolving junit:junit:4.13.2 because Maven Central returned HTTP 429. The subsequent full Android run for 77c59 passed, so this was a transient dependency-rate-limit failure rather than a source compile/test failure.
- Latest SAF activity integration commit 1ed06c5931a16d31eede446ce2c5aa2c0fa51480 has passed the Android JNI library build step (including Kotlin compilation). Its Android unit-test step was still in progress at the last check; no final result claimed yet.


## 121. Configurable bounded dependency discovery budgets (2026-12-11)

- Added `GuestModuleDiscoveryLimits` and `discover_and_load_guest_modules_with_limits`, allowing the Android integration to choose per-file, aggregate raw-input and module-count ceilings appropriate to a constrained process. The existing API remains source-compatible and delegates to the default limits.
- Invalid/inconsistent limits are rejected before provider reads; file, aggregate and dependency-name caps are enforced during discovery, before guest memory is modified.
- Added synthetic tests for oversized roots, aggregate closure overflow, missing-dependency count enforcement, invalid budgets and the no-mapping-on-rejection invariant.
- Source commits: `b2379d961dcda2f10fe9d607038f5680553abe07`, `f11b8c7e6060f650f2e75392821fc36a6670d16a`.
- CI has not yet been observed for these commits. This does not connect SAF to Rust or establish a safe device memory target; the current defaults remain generous research ceilings and must not be used as a POCO C71 tuning claim.
- Next: expose the Rust dependency-closure loader through a persistent runtime handle and feed it only the recursively reachable SAF files, with strict per-file and aggregate limits and no full-folder copy.


## 122. Persistent Android runtime session for retained PE image (2026-12-11)

- Replaced the one-shot JNI PE probe lifecycle with explicit `nativeCreateRuntime`, `nativeAttemptLoadPe(runtimeHandle, ...)`, and `nativeDestroyRuntime` operations. The Rust opaque handle now remains owned by the Android activity session after the root PE image is mapped; the mapped GuestMemory and loaded-image/import-registry state are no longer destroyed immediately after the probe call.
- MainActivity serializes load/destroy operations with a lock, creates a fresh session for each launch preflight, retains it after a successful load, and destroys it in `onDestroy`. The JNI bridge validates a non-null handle and leaves ownership with Kotlin.
- Extended the Rust FFI test to verify the image remains in the handle after return and that a second overlapping mapping fails without discarding the first mapping.
- Source commits: `f824e91c25ab55300c5b6b020a77d2198b3f6a7a` (JNI lifecycle), `9a4e87d935a1ff41b4dc48f2ed72e256e6ebac35` (Kotlin session ownership), `ba98a936b1b05c349426e0e8cb91fdefd8d5170e` (retention regression test).
- This completes only the persistent root-image session boundary. It does not yet load recursive DLLs, expose guest-memory reads/dispatch, run TLS/DllMain, execute the entry point, or start SurrounDead. No APK is claimed.
- Next single task: replace root-only preflight mapping with a bounded SAF-backed recursive DLL provider feeding the same persistent runtime handle, while keeping file-size and aggregate memory ceilings explicit.
- CI status at log time: queued; no result claimed until workflows finish.


### 2026-12-11 — bounded x64 NOT register translation

- Added a narrow NOT register-only form to the bounded x64-to-AArch64 function translator. It emits AArch64 ORN with the destination register as the inverted source and zero register as the other source, for both 64-bit and 32-bit GPRs.
- This lowering preserves the x86 requirement that NOT leaves arithmetic flags unchanged; the emitted ORN does not modify AArch64 NZCV. The translator rejects memory NOT and unsupported register widths.
- Added exact-word regression coverage for NOT RAX, NOT R9D, the instruction count, and rejection of memory NOT. CI passed: native ARM64 compile + host translator tests and Unreal package-inspector tests (run 48689527041); Android source build + Rust translator tests + Android unit tests (run 48689581876). These validate compilation/tests only, not game startup.
- This does not provide complete x64 execution, memory-write fault handling, SIMD, atomics, Windows/Unreal APIs, Pak/VFS, rendering, or game startup. Do not count this isolated opcode as a playable-port milestone.
- Next single task after CI: inspect the next unsupported-opcode evidence and choose one semantics-preserving bounded lowering; do not expand NOT to memory operands until translated memory writes use the guest-memory/protection runtime.


### CI confirmation — bounded NOT translation

- Source commit: ee18e732b87ff4fb94e89247adf61e018c0d981a.
- Native port research run 48689527041: **PASS**. Android ARM64 Rust compilation, host translator tests, and Unreal package-inspector unit tests completed successfully.
- Android and translator run 48689581876: **PASS**. Rust research tests, JNI library build, and Android unit tests all completed successfully. No APK packaging was performed.
- This confirms the isolated NOT change compiles and its tests pass; it does not establish x64 program execution or compatibility with SurrounDead.


### 2026-12-11 — x64 NEG architectural flag semantics

- Commit 5cd0bd199aa0240da5219030485f1fabb2a39150 adds X64Flags::neg for operand widths 8, 16, 32 and 64. It computes the two's-complement result and models NEG's defined CF, AF, OF, ZF, SF and PF effects while preserving unrelated RFLAGS bits.
- Added regression cases for zero, one, signed minimum, 32-bit truncation, 64-bit wraparound, invalid widths, and preservation of IF/DF.
- This is a semantic helper for the interpreter/runtime; it is not yet wired into the x64 interpreter or translator. No CI run was returned for this commit at the time of this log entry, so treat it as unverified until tests/formatting and Android ARM64 compile complete.
- Next single task: integrate NEG into the bounded interpreter's arithmetic execution path using this tested flag helper, or reject it explicitly if its operand forms exceed the interpreter's checked memory/register model.


### 2026-12-11 — integrate x64 NEG into checked interpreter

- Commit: 8e87e57e685cd1bddc3b975b5edc9d9191c6a7a4.
- Added register and memory forms of x64 NEG to the single-step guest interpreter, using the existing width-aware x64 NEG flag helper.
- Register writes follow x86 width rules (including 32-bit zero-extension and preservation of upper bits for 8-bit writes). Memory forms use checked GuestMemory reads/writes; flags and RIP are committed only after a successful memory write.
- Added regression tests for RAX, R9D signed-minimum overflow, AL upper-bit preservation/zero result, writable memory, and read-only write-fault rollback.
- Workflow lookup immediately after commit returned no run yet. Treat as **not CI-validated** until host tests, ARM64 compilation, and Android tests complete.
- This is a stronger integration milestone than the standalone flag helper, but still a small interpreter subset. It does not enable arbitrary game code, SIMD, atomics, exceptions, full Windows APIs, Unreal, Pak/VFS, rendering/audio/input, or game startup. Stage 1 remains OPEN.
- Next task: use the interpreter/dispatcher boundary to define a coherent executable module entry path with bounded code-region mapping and import-call handoff; do not claim game launch until the real EXE/DLLs are available and the path is tested against them.


### 2026-12-11 — NEG CI failure analysis and byte-register correction

- The first CI run for commit 8e87e57e685cd1bddc3b975b5edc9d9191c6a7a4 exposed a real test failure: the new AL test reached the interpreter but the common register-view helper did not yet model low-byte GPR aliases. The NEG arithmetic itself and checked memory NEG test passed; 316 other tests passed and one test failed.
- Corrected the shared register view to represent AL/CL/DL/BL/SPL/BPL/SIL/DIL and R8L–R15L, and enabled width-8 read/write masking through the existing architectural GPR write path. High-byte AH/CH/DH/BH remain intentionally unsupported because they require separate REX/high-byte alias handling.
- Correction commit: 948386f50ba80dd7899237362e0ecf50f94ac466.
- New native research run 48704742197 and Android/translator run 48704742212 were queued/in progress at the time of this note. Do not mark the correction validated until all relevant jobs pass.


## CI confirmation — NEG interpreter and low-byte aliases (2026-12-11)

- The follow-up revision 948386f50ba80dd7899237362e0ecf50f94ac466 is now confirmed by all three push workflows: native port research (run 48704742197), x64 instruction inspector (run 48704742325), and Android/translator (run 48704742212). All three completed with conclusion `success`.
- This confirms the low-byte GPR alias correction, host Rust tests, Android ARM64/JNI build, and Android unit-test workflow at that revision. It does not validate execution of SurrounDead or prove broad x64 compatibility.
- Integration audit reconfirmed the next blocker: the JNI-owned `RuntimePeHandle` retains only individually loaded `GuestLoadedPeRuntime` images. The dependency-closure loader and guest execution dispatcher exist as separate Rust components, but the persistent C ABI does not yet own a loaded module set, GuestProgram, thread/TEB context, or runtime services as one process session. Android SAF currently passes only the root executable descriptor, not the discovered dependency closure.
- Therefore no guest entry point is called. Next implementation milestone is a transactional module-set C ABI and persistent process-session object; then wire SAF module-file provider into it. Only after code sections, thread stack/TEB, TLS/DllMain lifecycle and import-service dispatch are connected may a bounded entry-point smoke execution be attempted. Stage 1 remains OPEN; no APK/game launch is claimed.


## Transactional module-set FFI milestone (2026-12-11)

- Added a C-compatible `RuntimeModuleFile` input record and `RuntimeModuleSetSummary` output to the persistent Rust runtime. New `surroundead_runtime_load_module_set` accepts a bounded caller-supplied inventory (maximum 256 modules, 256 MiB per file, 768 MiB aggregate), validates UTF-8 basenames and PE images, builds the dependency graph, plans guest addresses, and calls the existing rollback-capable dependency-closure loader.
- Successfully loaded module sets are retained in `RuntimePeHandle.module_sets`, keeping module/export registries alive for the session. Failure is fail-closed; no entry point, TLS callback, or DllMain is invoked. This is a loading API, not a process-start API.
- Added FFI regression tests for a minimal root EXE load/retention and for invalid input leaving guest memory/module sets unchanged.
- Added the matching JNI C++ declaration/bridge that accepts arrays of module names, file descriptors and sizes, reads bounded file contents, and returns a textual load summary. Declared the matching Kotlin external method. The SAF scanner does not yet discover/collect the recursive DLL closure or call this method; that remains the next Android integration task.
- Initial CI caught one type mismatch in the root entry-point summary (`u64` vs `Option<u64>`); corrected it by mapping the module result directly. CI for the corrected FFI and JNI integration is running; do not mark this milestone validated until all workflows complete.
- No guest code is executed and no playable APK/game launch is claimed.


## SAF-to-module-set integration (2026-12-11)

- MainActivity now takes the already-discovered reachable PE dependency closure from `RuntimePreflight.scan`, opens each module through the existing read-only SAF API, and passes basenames + file descriptors + exact sizes through the new JNI module-set method. Descriptors are closed in a `finally` block on both success and failure.
- Added an Android-side safety gate: at most 256 modules, each at least 256 bytes and at most 256 MiB, aggregate file bytes at most 256 MiB. Larger closures are rejected with an explicit message instead of risking an uncontrolled allocation on the low-RAM target. No game files are copied or modified on disk.
- The native C++ bridge reads the bounded descriptors, constructs the C ABI records, and calls the transactional Rust loader. Root EXE and reachable DLLs are now passed together rather than mapping only the root executable.
- Rust host/native CI for the FFI + its regression tests completed successfully on the preceding source commit. The Android/JNI workflow for the current Kotlin/C++ wiring is still pending; do not claim the device-side integration validated until it completes.
- The module set is mapped and retained only. It still does not prepare a full Windows process environment, execute TLS/DllMain or the EXE entry point, translate the complete x64 ISA, or launch Unreal/gameplay.

- Follow-up hardening: the persistent handle now rejects mixing standalone PE loads with module-set transactions, and rejects a second module-set transaction in the same address space. This prevents overlapping mappings and ambiguous ownership until a real multi-process/address-space allocator exists. Latest guard change is awaiting CI.


### 2026-12-11 — runtime load-mode isolation regression coverage

- Commit `f33e63ce41cf8ae359822cd22a54e32437513a12`: added an FFI regression test proving a runtime session cannot mix standalone PE mapping with transactional module-set loading, cannot load a second module set into the same guest address space, and preserves the original loaded mode after rejected calls.
- Android/JNI CI for the SAF bridge revision completed successfully: run `48705694134`, job `149716155632`; the Android JNI library linked with the Rust runtime and Android unit tests both passed. A subsequent docs-only run `48705726151`, job `149716263650`, also completed successfully.
- The isolation regression test is newly added on top of those CI-verified revisions and still requires a fresh CI run for commit `f33e63c`.
- Current boundary: SAF discovers and hands the bounded dependency closure to JNI; Rust transactionally maps and retains the module set. There is still no integrated process session owning a populated executable code map, PEB/TEB/TLS initialization, dispatcher state and Win32 service runtime. In particular, do not invoke TLS callbacks, DllMain or the EXE entry point from this state.
- No APK was packaged and no original game executable was run. Next single task: build a safe, tested bridge from loaded PE section metadata to executable-only GuestProgram regions, then attach process/thread setup behind explicit initialization gates.


### Test correction — load-mode isolation fixture

- The first isolation-test revision `f33e63ce41cf8ae359822cd22a54e32437513a12` exposed a fixture issue: the standalone PE test attempted to rebase an image that intentionally has no relocation directory, so the loader correctly rejected it. This was a test setup error, not a runtime regression.
- Corrected the standalone fixture to load at its preferred image base in commit `c10cec288d1d599f6598678a558cb24073719da7`. The corrected commit must pass host tests and Android ARM64 compilation before this regression is considered closed. The earlier failure remains recorded; do not treat it as a pass.


### 2026-12-11 — executable-only dispatcher map integration

- Commit `580755360262af77633354fccc1381dbe34316d1` adds an exact mapped-region-size query to checked guest memory; interior addresses are not accepted as region bases.
- Commit `637985139f299e5a1082b658cc8cbcd3bfbbee25` adds `GuestProgram::from_loaded_images`: it copies only read+execute, non-writable PE mappings into the interpreter map, validates every mapping against its owning image range, requires nonzero PE entry points to land in executable code, and enforces a 128 MiB aggregate executable-byte cap. Tests cover data/header exclusion, invalid entrypoint, image-range escape and budget rejection.
- Commit `114d1ce709178b758bb082415d33a92661295bce` connects this builder to the persistent Rust module-set session. The runtime retains the dispatcher map alongside mapped modules and import registries; if code-map construction fails, it unloads the whole module set and rejects the transaction. It still does not start guest threads, invoke TLS/DllMain, or call the EXE entry point.
- CI for the preceding corrected load-mode test passed: commit `c10cec288d1d599f6598678a558cb24073719da7` passed native x64-to-ARM64 compile/tests and inspector tests; the Android source run for that exact commit remained pending at last inspection. CI for the executable-map integration commit `114d1ce` has just been queued and must be checked before considering this increment validated.
- Memory tradeoff: dispatcher currently owns a bounded copy of executable bytes in addition to guest mapped memory. This is deliberately capped at 128 MiB; it is a bring-up gate, not proof that the full SurrounDead image fits the POCO C71 memory budget.


### CI correction — executable map test type

- The first executable-map CI run for `114d1ce` found a test-only Rust type mismatch: `GuestLoadedPeImage.image_size` is `usize`, but one oversized-budget fixture supplied `u64`. Production code compiled for Android ARM64; host tests stopped at this fixture compile error.
- Corrected the fixture in commit `2fd8d2cf744e830650ad6148166be720e2c25940`. Fresh push CI is running for the corrected revision; do not count this block as validated until host tests, ARM64 compile and Android JNI tests complete successfully.


### 2026-12-11 — coordinated guest process and initial-thread bootstrap

- Commits `846b3058cb525c5e8ea574295da3529c4103f09e`, `cb2877a1607cd7ad69074d50b5f26a7d8f246f69`, and `cfad58ec545ab807217ec9dbbafcd8cb3a7c41fa`: added and exported `guest_process.rs`, a process-level coordinator over the existing PEB, TEB, TLS, guest stack and `GuestThreadContext` modules.
- The coordinator validates/maps an API-set-backed PEB, maps an explicit bounded guest stack, creates the TEB and TLS vector, publishes the process PEB pointer into the TEB, and creates the architectural thread context. Failed TEB/PEB attachment rolls back the stack/TEB mappings. Thread teardown releases TLS attachments, TEB/vector and stack; process teardown is rejected while its threads remain.
- Added four focused tests: complete PEB/TEB/stack/thread composition and API-set readback; rollback when TEB allocation collides; process teardown gating plus complete cleanup; and invalid stack rejection without partial mapping.
- The module is data/bootstrap orchestration only. It does not schedule host threads, invoke TLS callbacks or DllMain, call the EXE entry point, or imply a functioning Windows process. It is not yet connected to the persistent C ABI runtime handle or Android JNI path.
- CI for the new module has not yet completed. The prior commit `450d70862cbc72a7747c6ee22671f97f0b3c81ce` has Android/translator run `48706718270`: ARM64 research tests passed; Android SDK installation was still in progress at last inspection. A fresh CI run is required for the process-bootstrap commits.
- Next block: connect the module-set's validated PE TLS metadata and per-module identities into this coordinator without re-parsing or guessing file bytes; preserve rollback across module registration and thread attachment. Do not enable guest startup callbacks yet.


### Process-bootstrap TLS integration extension — 2026-12-11

- Commit `00d195e40ac9209831b104c07d51739db0ab21d5` adds `GuestProcessRuntime::register_module_tls_template`, allowing an already validated `TlsThreadTemplate` for a mapped PE image to be registered through the process coordinator. The existing per-thread attach path now has a single coordinator entry point: allocate initialized TLS, publish the block pointer in the TEB TLS vector, and release it during coordinated thread teardown.
- Added an end-to-end synthetic test for template registration, image TLS-index slot write, TEB vector publication, initialized block contents and cleanup of TLS/TEB/stack before process teardown.
- This API intentionally accepts a parsed template; automatic extraction from the exact module-set loader output and module-to-process ownership are still outstanding. No callback or DllMain is executed.
- CI for the process bootstrap and TLS extension remains pending; do not count the block validated until host tests, Android ARM64 compilation and Android JNI/unit-test workflow finish.


### CI checkpoint — coordinated process bootstrap/TLS commit `00d195e40ac9209831b104c07d51739db0ab21d5`

- Push run `48707007566` (x64 instruction inspector checks): **PASS**; Rust formatting and decoder tests completed successfully.
- Push run `48707007478` (native port research): **PASS**; Android ARM64 Rust compilation, host translator tests (including the new process/TEB/TLS integration tests), and Python package-inspector tests all passed.
- Push run `48707007486` (Android source tests): still **in progress** at last inspection. Rust ARM64 research tests passed; Android SDK setup had completed, but SDK platform/build-tools installation, JNI link and Android unit tests had not yet completed.
- Therefore the Rust process-bootstrap/TLS increment is validated by host tests and Android ARM64 compilation. The Android/JNI integration remains pending; no APK was packaged.


### Loaded-module static TLS metadata bridge — 2026-12-11

- Commits `021a9d4323b9cfef88838595f57d99cf3615532b`, `15e063afad821aadbf8d756f76a5cf027e5de1d7`, `4670d58d9b6835a054cb94f590af5c3d25bd46df`, and `084d112c96ee6069d7168e0a64dd04a7b6951a22` extend the module-set loader to parse PE data-directory entry 9, build bounded TLS templates from the relocated image representation, and retain each template with a stable module identity. All templates are validated before any module is mapped, so malformed TLS metadata cannot leave a partial module set mapped.
- `GuestProcessRuntime::register_loaded_module_tls` now consumes the retained metadata for a loaded module and registers it against the actual mapped image base. Modules without a TLS directory are explicitly skipped.
- Added synthetic tests for relocated static-TLS bytes, zero-fill, index slot RVA, deterministic module identity, and malformed TLS directory rejection before memory mapping.
- The metadata-to-process API is present, but the C ABI module-set load path does not yet instantiate a process or call this registration method. TLS callback execution and DllMain remain disabled.


### CI checkpoint — PE module-set TLS metadata bridge commit `084d112c96ee6069d7168e0a64dd04a7b6951a22`

- Run `48707456630` native port research: **PASS** — Android ARM64 Rust compile, host translator tests (including module-set TLS extraction and malformed-directory rollback tests), and Unreal package-inspector tests.
- Run `48707456658` x64 instruction inspector checks: **PASS**.
- Run `48707456721` Android source tests: still in progress. The Rust x64-to-ARM64 research component tests passed; Android SDK setup was still running. JNI linking and Android unit tests have not yet run.
- No APK has been packaged. Do not label the Android/JNI stage complete until its remaining workflow steps pass.


### Transactional module-set static TLS registration — 2026-12-11

- Commit `ce7815ef13616bb8de4e8728fffcc321e40e2299` adds `GuestTlsManager::register_modules_batch`. It prevalidates module-ID uniqueness, aggregate module capacity, template bounds, and readable+writable TLS index slots before writing any index. It snapshots prior slot values and restores already-written slots if a later write unexpectedly fails. New tests cover all-or-nothing rejection and successful multi-module registration.
- Commit `16166997e20a7f03a056119e7cd78c0238212e2b` adds `GuestProcessRuntime::register_loaded_module_set_tls`, which consumes the exact retained templates and stable IDs from `LoadedGuestModuleSet` and submits them as one batch. Modules without static TLS are skipped; the method reports the number registered.
- This is a coordinator API only. It is not yet called by the persistent C ABI runtime or Android JNI session. A real loaded PE TLS index slot must be mapped writable; the existing extraction fixture intentionally tests metadata only and is not a valid writable-slot registration fixture. No TLS callbacks, DllMain or EXE entry point are invoked.
- CI runs have now been created. For `ce7815ef13616bb8de4e8728fffcc321e40e2299`, native port research `48707907859` and x64 inspector `48707907868` passed; Android/JNI run `48707907826` remains in progress. For process bridge commit `16166997e20a7f03a056119e7cd78c0238212e2b`, native research `48707925537` and x64 inspector `48707925741` are still in progress at last poll. The docs commits also triggered Android-only runs `48707947745` and `48707952066`, both still in progress. Do not mark the combined increment validated until these workflows finish.


### Persistent C ABI process bootstrap — 2026-12-11

- Commit ce8f44a6869b0aa3e7ec0cdee04229a5eb28ae17 adds a persistent GuestProcessRuntime owner to RuntimePeHandle and a bounded C ABI bootstrap entry point. It requires caller-supplied API-set namespace bytes (no fake Windows namespace is generated), creates the guest PEB and initial TEB/stack/thread context, registers the loaded module-set static TLS as one transaction, and attaches each static-TLS module to the initial thread's TLS vector. It returns PEB/API-set/TEB/TLS-vector/stack metadata. It explicitly does not execute TLS callbacks, DllMain, or the EXE entry point.
- Commit e0d10f7e1eb42861512d689af0beec9d95d0553b adds C ABI success and invalid-API-set rollback tests. CI exposed two incorrect test expectations: GuestMemory::region_size returns Result, not Option. Commit 987f9b1d18903dfeac2478f4b6f7859fa4aa99c2 corrects those assertions to expect UnmappedAddress.
- CI evidence: on commit e0d10f7, Android Rust tests and native host tests failed only at those two test assertion type mismatches; ARM64 library compile succeeded and the x64 formatting/test job failed at the same test compile error. An earlier Android source workflow for TLS batch commit ce7815e linked the JNI library successfully, but its Kotlin unit-test dependency download failed with Maven Central HTTP 429. The corrected commit 987f9b1 must pass fresh host tests, ARM64 compile, JNI link and Android unit tests before this block is marked validated.
- The JNI C++/Kotlin layer has not yet been wired to call this new process-bootstrap function. Android also has no native Windows API-set namespace source yet; the next JNI integration must provide a real, validated namespace asset or file, not invent one. No APK has been packaged and no game code has run.


### Android process-bootstrap JNI bridge — 2026-12-11

- Commits `e22462486f3bd165356271b6a633cc17bb14b8ef`, `ac9a638e0545a1b3faadf9809dff8b62c2d43d5f`, `f1da69be4fedc45f34d6693c187ca7831aaf54c9`, `90331ceb0dd5a1da7c6c67fb8e206da35550bc3e` and the follow-up formatting correction wire the persistent process-bootstrap C ABI through JNI and MainActivity.
- The Android flow now exposes a SAF document picker for a caller-provided binary `ApiSetNamespace` dump, reads it through a bounded descriptor (16 bytes–16 MiB), and calls the Rust process bootstrap. The bridge returns PEB, TEB, TLS-vector, stack and static-TLS counts. Failed bootstrap attempts close the one-shot runtime session instead of leaving a non-retryable session displayed as reusable.
- The UI explicitly warns that `apisetschema.dll` is not itself the raw PEB namespace blob. No namespace is fabricated, and no Windows system file is silently assumed to be present in the game directory.
- The JNI bridge is now connected in source, but the API-set dump is an external prerequisite. Until a real compatible namespace dump is supplied and tested, successful Android process bootstrap is **not verified**. The new C++/Kotlin commits still require fresh CI.
- Prior baseline validation on `987f9b1d18903dfeac2478f4b6f7859fa4aa99c2`: Android source/unit workflow `48708658704` **PASS**; x64 inspector `48708658737` **PASS**; native research ARM64 compilation + host tests job in `48708658701` **PASS**. The separate Unreal package-inspector job in that native workflow remained in progress at last poll. These checks predate the new JNI bootstrap bridge.
- No APK has been assembled or installed. This increment completes the code connection for block A but does not close the real-input validation gate or make the game executable.


### Diagnostic APK packaging gate added — 2026-12-11

- Commit `dcd04db373bdef5cd330fa31909edc7c14c7cd20` changes the Android CI workflow from source/JNI/unit-only validation to also run `:android:app:assembleDebug` and upload `app-debug.apk` as a 14-day workflow artifact.
- This is a diagnostic/preflight APK only. It does not execute the Windows game, translate DirectX, or establish playability. The workflow run created before this workflow-file revision does not include the packaging step; a fresh run on the updated workflow is required.


### SAF API-set bridge hardening — 2026-12-11

- The Android document picker now reads the selected file through a bounded `ContentResolver.openInputStream` stream instead of assuming every Storage Access Framework provider exposes a seekable file descriptor. The 16 MiB cap is enforced while streaming, before allocation grows beyond the limit.
- Added `surroundead_runtime_validate_api_set_namespace`, a non-mutating C ABI validator for the supported API-set v6 schema, plus a test covering valid, malformed and null input.
- JNI validates the namespace before attempting one-shot process bootstrap. A malformed or unsupported file now returns `API_SET_INVALID` and leaves the loaded PE session intact, so the user can choose a different file without reloading the game modules.
- Only failures after valid input reaches process construction consume/close the one-shot runtime session. This avoids wasting large module-set reloads on an incorrect file selection.
- The Kotlin/C++ signatures now pass a bounded byte array; this is compatible with SAF providers backed by pipes or cloud document streams, unlike `pread` on a non-seekable descriptor.
- Fresh CI for these commits is running; do not claim this increment passes until the Android JNI build, Kotlin tests, Rust tests and diagnostic APK assembly finish.


- Follow-up UI correction: the API-set picker remains visible after an `API_SET_INVALID` response, allowing another file to be selected without rebuilding/reloading the PE module set.


### 2026-12-11 — bounded LEA execution in guest interpreter

- Commit `29d3f40021874dfb5ec543605bf5dc51bd40eb41`: added a narrow `LEA` implementation to `translator/src/interpreter.rs`.
- Supported forms: 32-bit and 64-bit GPR destinations with ordinary effective-address memory operands, including base + scaled index + displacement and RIP-relative addressing. LEA computes the address only; it does not read guest memory.
- Segment-overridden LEA is rejected deliberately. 16-bit destinations and unsupported register forms remain rejected. Flags are preserved and 32-bit destination writes use the existing zero-extension semantics.
- Added tests for scaled addressing/displacement, 32-bit zero extension, RIP-relative address calculation without a memory mapping, flag preservation and fail-closed segment-prefix rejection without state mutation.
- CI for this commit: Android/translator run `48709872737`, x64 inspector run `48709872745`, and native research run `48709872758` were created; at the time of this update they were in progress/queued. Treat LEA as **implemented but not yet CI-verified** until all relevant jobs finish.
- Separate earlier CI runs for the API-set/JNI block still had Android work in progress: run `48709660880` was linking JNI; run `48709656454` had reached Android unit tests. Neither had yet completed APK assembly/upload at last poll.
- This is one instruction in the experimental interpreter, not a complete CPU or a playable runtime.

**Next single task:** wait for and inspect CI for the LEA commit; fix any real failures before selecting another instruction or runtime subsystem.

- CI follow-up for LEA commit `29d3f40021874dfb5ec543605bf5dc51bd40eb41`: x64 instruction-inspector run `48709872745` **PASS**; native research run `48709872758` completed Android ARM64 compilation, host translator tests, and Unreal package-inspector tests successfully (job cleanup was still finishing at poll time). Android source/JNI/Kotlin job `48709872737` was still at Android SDK setup, so Android-specific verification remains pending.

- Android packaging follow-up on earlier API-set/JNI commit `874323ac86c0ca1c6ba41ab3ac8ab82ce5fe81a7`: run `48709656454` completed successfully, including Rust tests, Android JNI link, Kotlin unit tests, `assembleDebug`, and artifact upload. Artifact `surroundead-android-diagnostic-apk` (2,136,494 bytes; artifact ID `16484454432`) exists and expires 2026-12-25. This is a **diagnostic/bootstrap app only**, not a playable SurrounDead APK. A second run `48709660880` remained in Android unit tests at last poll. The LEA commit's Android job `48709872737` was still installing Android SDK components.


### Step 1 — x64 interpreter expansion: shifts and 16-bit GPR views

- Commit `17e627b7888963b3cbcae7e0b8d6a78ba01beee8`: added x86-defined result/flag handling for SHL, SHR and SAR. Count-zero preserves flags; AF and undefined multi-bit OF are preserved rather than fabricated; count masking is width-aware; invalid counts fail closed.
- Commit `594d2e8fe798557a57649b39bd9342a4eed65d3d`: wired SHL/SHR/SAR into the checked interpreter for register and memory operands, immediate and CL counts, and 8/16/32/64-bit widths. Added 16-bit GPR aliases and UInt16 memory access width. Memory write faults leave thread flags/RIP unchanged.
- Added tests for byte/word/dword shifts, CL count, carry/overflow behavior, 16-bit memory update and write-fault rollback.
- CI for these commits is required before counting this work as verified. This does **not** complete Step 1: SIMD/XMM state and instructions, atomic/LOCK semantics, x86 exceptions/SEH, complete instruction/register coverage, and execution integration remain unimplemented. Do not describe the x64 CPU as complete.


### Step 1 — atomic exchange and compare-exchange slice

- Commit `b4f3719804d47ebeeb9b490877bd7ea157431a47` adds XCHG and CMPXCHG for supported register/memory operands and permits LOCK only on a bounded set of memory read-modify-write instructions (ADD/SUB/AND/OR/XOR/XCHG/CMPXCHG).
- Commit `7c15cab94d0c0c5e4be5d0f12d43e0f12725a601` corrects the 64-bit CMPXCHG comparison mask.
- Register state is staged on a clone so invalid stack-register writes do not partially mutate the guest context; checked memory writes occur before committing staged register/flags/RIP state. Tests cover successful and failed CMPXCHG, XCHG, LOCK memory ADD and illegal LOCK register form.
- Important limitation: the current interpreter has no parallel guest scheduler. Mutable guest-memory access serializes operations only within the current execution path; it is not yet a cross-thread atomic backend. LOCK semantics must be upgraded before guest threads execute concurrently.
- CI for the atomic slice is running on commit `b4f3719804d47ebeeb9b490877bd7ea157431a47` (runs 48711001842, 48711001775, 48711001735). Do not mark verified until completed.
- Step 1 remains OPEN: no XMM/YMM architectural state or SIMD execution, no complete atomic instruction family, and no architectural exception dispatch/SEH integration.

- CI finding and correction: the first atomic test run showed the implementation and new XCHG/CMPXCHG tests passed, but two older/new LOCK assertions still expected all LOCK forms to be rejected. The invalid register-destination LOCK encoding is rejected by iced-x86 as `InvalidInstruction`; the valid memory LOCK ADD now expects successful serialized RMW. Commit `633d98e9722595f71137dc285db067640f64f517` updates those expectations. Fresh CI is required.


### Step 1 architecture decision research — full CPU core feasibility (2026-12-11)

The current hand-written interpreter cannot honestly be declared a complete x86-64 CPU: it implements a bounded subset and rejects unsupported opcodes. Research found Unicorn Engine as a possible CPU-core replacement/integration candidate: its upstream project lists x86-64 among supported guest architectures, confirms Android as a supported platform, and documents Android NDK cross-builds for arm64-v8a. Upstream also states Unicorn is GPLv2. Its FAQ describes it as a CPU emulator, not a Windows userland/runtime; syscalls still need an OS/service layer. Sources: upstream README https://github.com/unicorn-engine/unicorn, Android build instructions https://github.com/unicorn-engine/unicorn/blob/master/docs/COMPILE.md, FAQ https://github.com/unicorn-engine/unicorn/blob/master/docs/FAQ.md.

This creates a material licensing choice because this repository currently uses MIT licensing. Do not vendor/link Unicorn or change the app's licensing without explicit project-owner approval. A permissively licensed complete x86-64 backend has not yet been established. The current implementation continues as a custom bounded interpreter while this choice is unresolved. Step 1 is not complete.



### Step 1 architecture decision — isolated Unicorn backend scaffold (2026-12-11)

The user approved the recommended architecture: use Unicorn as the x86-64 CPU core while keeping the project's Windows/PE/Unreal compatibility runtime as a separate layer. The first implementation slice is committed on the research branch:

- `7bd54945f099be3e0d3fe853727b2453d419af64`: added `cpu/unicorn-backend/Cargo.toml`, a separate GPL-2.0-only crate pinned to `unicorn-engine = 2.1.5` with only the x86 architecture feature.
- `f6c20cba282a757bf9761bd41cb4f388aad58ab8`: added a bounded x86-64 CPU adapter exposing explicit guest memory mappings, register access, and instruction-count-limited execution. The adapter rejects writable+executable mappings and unbounded execution requests. Synthetic tests cover MOV/ADD execution, GPR result/RIP, W^X rejection and zero-instruction rejection.
- `94dadb429b154d7eec4f3e0a18de97a641f03b94`: added component-boundary and license notes.
- `a4103ac19c434e1e2eae1a850794a51b88e29b38`: added a dedicated host CI workflow for the isolated backend.

**Important:** this is a separate CPU-backend experiment, not yet connected to the Android app or the MIT translator/runtime. The repository's main MIT license has not been changed. The Unicorn component is marked GPL-2.0-only; any future combined binary/APK or shared-library distribution must undergo a proper license/packaging review. Do not assume that placing code in a separate crate alone resolves combined-distribution obligations.

The host CI workflow must pass before this scaffold is treated as validated. Android ARM64 cross-compilation, integration with `GuestMemory`/`GuestThreadContext`, Windows exception and syscall/service bridges, and a real SurrounDead executable test are still open. Unicorn does not implement Windows APIs or Unreal Engine services. Step 1 remains OPEN.


- Validation result: dedicated host CI run `48711745347` completed successfully; the isolated Unicorn crate compiled and all three synthetic tests passed on the host. A separate Android ARM64 cross-compilation job has since been added to `.github/workflows/unicorn-backend.yml`, but GitHub has not produced a run for that workflow revision yet, so ARM64 build status is unverified. The crate remains disconnected from the Android JNI runtime and from `GuestMemory`/`GuestThreadContext`; do not call Step 1 integrated or complete.


### 2026-12-11 — Android ARM64 Unicorn cross-build diagnosis

- Workflow run `48712073792`: host Unicorn crate build/tests passed; Android ARM64 cross-build failed during `unicorn-engine-sys` Bindgen because Clang included the runner's host `/usr/include/stdint.h` and could not find host glibc headers (`bits/libc-header-start.h`). This is a cross-compilation sysroot configuration failure, not evidence of an Android-compatible build.
- Commit `6e32ef0454923b8b82198e4aa8a5424c182dbd59` updates the workflow to derive the installed NDK path from `ANDROID_HOME`, verify the NDK sysroot, and pass explicit Android target/sysroot arguments to Bindgen. A new validation run is in progress as of this entry; do not count Android ARM64 as passed until that run completes successfully.
- The CPU backend remains isolated from `GuestMemory` and `GuestThreadContext`; no runtime adapter, JNI integration, or execution of the actual SurrounDead executable exists yet. The CPU/backend milestone is therefore still open.


### Android JNI linker correction — 2026-12-11

- Commit `0b214b6a1b5420b29eccc47daea57175aa45d8c2` changes the Android CMake Rust invocation from default `cargo build` (all auto-discovered targets) to `cargo build --lib`. The translator crate contains both the Android-consumed `staticlib` and a host CLI at `src/main.rs`; the failing Android job explicitly attempted to link the CLI executable and failed on `-lpthread`. Android only needs `libsurroundead_x64_inspector.a`, so excluding the CLI is the narrow correction. It does not remove pthread support from the Rust runtime library or change host CLI builds.
- This is a source-level diagnosis and fix. Fresh Android JNI CI is required to confirm the static library builds and links; do not mark fixed until the workflow passes. The prior 347 Rust tests passed before the JNI link failure.


### Android ARM64 JNI link failure — dependency boundary correction (2026-12-11)

- Commit `b3755cde34a1a61e3c02b32b26fdd98f3343512c` removes the `surroundead-unicorn-backend` path dependency from `translator/Cargo.toml`.
- The Android JNI linker log showed `uc.c.o`, `vl.c.o`, `cpu.c.o`, `list.c.o`, `glib_compat.c.o`, and `gtestutils.c.o` inside `libsurroundead_x64_inspector.a`, all rejected as incompatible with the Android AArch64 target. These objects came from Unicorn's native C dependency, pulled into the translator static library through the accidental Cargo dependency edge.
- The translator source does not use the Unicorn adapter; the Unicorn crate is intentionally maintained and tested as a separate GPL-2.0-only experiment. Removing the unused dependency restores that boundary and prevents its C objects from entering the MIT translator/JNI archive. It does not delete or modify the Unicorn backend or its dedicated workflow.
- This is the narrow architectural fix for the observed linker error. It is **not yet verified**: the next Android CI run must confirm that Cargo rebuilds the translator archive without Unicorn objects, JNI links, and Android unit tests execute. Do not mark the Android build as passing until then.


### Android translator feature boundary correction — 2026-12-11

- The initial removal of Unicorn from the translator dependency graph was incomplete: the translator still imports `X64Cpu`, `CpuContext`, and the `GuestMemoryProvider` bridge. CI failed with unresolved-crate errors in `lib.rs` and `guest_memory.rs`.
- Corrected the architecture rather than restoring an unconditional dependency: `surroundead-unicorn-backend` is now optional behind the `unicorn-backend` Cargo feature. The feature remains enabled by default for host development/tests, preserving the existing Unicorn integration and tests there.
- Android CMake explicitly builds with `--no-default-features`, preventing Unicorn native C objects from entering the ARM64 JNI archive. The guest-memory adapter and backend-specific test are feature-gated. The exported x64 execution C ABI remains present on Android and returns status 4 (backend unavailable), rather than falsely reporting execution.
- This fixes the build boundary, **not** Android x64 execution support. A native ARM64-compatible CPU backend or correctly cross-compiled Unicorn backend is still required before executing the Windows game. Host tests and Android JNI CI must both pass before validation is complete.


### 2026-12-11 — verified continuation baseline and gates 2–5 audit

- Branch head at audit: `0181d520afb102f32d120c06d1f00f2e6eed7985`. `main` was not changed.
- The diagnostic APK is confirmed by the user as working on the POCO C71. This closes the diagnostic-app check only; it is not a SurrounDead launch.
- GitHub Actions at this revision:
  - Android diagnostic/JNI build + translator tests: run `48783629741` **PASS**. JNI library build, Android unit tests, diagnostic APK assembly and artifact upload all succeeded.
  - Native research: run `48783629571` **PASS**. Android ARM64 Rust compilation and host translator tests succeeded.
  - Isolated Unicorn x64 backend: run `48783629560` **PASS**. Host tests and Android ARM64 cross-compilation succeeded.
  - x64 inspector checks: run `48783629580` **PASS**.
- Gate 2 (x64 CPU on ARM64): the isolated Unicorn backend is an x86-64 *guest* CPU and its crate cross-compiles for Android ARM64. The translator already contains an optional runtime execution bridge and guest-memory provider. **It is not linked into the Android app**: `android/app/src/main/cpp/CMakeLists.txt` deliberately invokes Cargo with `--no-default-features`, so the Android JNI library returns backend-unavailable status for guest execution. The isolated backend is marked GPL-2.0-only; do not link/package it into the app until distribution and license obligations are reviewed. Passing a cross-compile is not proof that the game can execute.
- Gate 3 (Windows startup/runtime): partial foundations exist—PE image/module-set mapping, selected import bridges, process/PEB/TEB structures, static TLS planning/lifecycle and a bounded interpreter/dispatcher. Still missing complete DLL loader semantics, real Windows x64 ABI coverage, full TLS callback/thread lifecycle, SEH/unwind execution, synchronization and the APIs/dynamic loads actually required by the game's startup trace. No original game entry point has been run.
- Gate 4 (Pak/VFS): the Android read-only probes parse the v11 primary-index metadata and classic full-directory path index with bounds/SHA-1 checks. They only list paths/offsets. No FPakEntry decoding, payload reads, decompression (including Oodle), VFS mount or streaming exists. The Rust Pak probe remains footer-only.
- Gate 5 (graphics/audio/input): only capability/profile planning and device Vulkan reporting exist. No D3D12/Vulkan renderer, shader conversion, resource/barrier synchronization, presentation loop, audio backend or game input integration exists.
- No code or APK changes were made as part of this audit. Do not count these four gates complete. The next implementation must be selected from a real dependency-safe vertical slice; first resolve the Unicorn licensing/integration decision, then prove the runtime bridge with a synthetic Windows x64 program inside the Android JNI build before attempting the proprietary game.


## Recursive SAF-to-JNI module-set loading checkpoint — completed on 2026-12-11

The branch already contained the intended recursive module-set path; it was verified rather than reimplemented:

- `RuntimePreflight.scan` inventories the selected game folder read-only, parses AMD64 PE imports and delay imports, and returns only the root executable plus locally available reachable EXE/DLL dependencies. It does not copy or modify source files.
- `MainActivity.startRuntimePreflight` opens read-only SAF descriptors for that closure, applies the Kotlin-side per-file, aggregate-byte and module-count checks, and passes the module basenames, descriptors and sizes to `nativeLoadModuleSet`.
- `device_probe.cpp` validates JNI array dimensions, reads the descriptors with bounded `pread`, and calls the Rust C ABI. The native layer caps the set at 256 modules and the file/set byte limits before handing it to Rust.
- `surroundead_runtime_load_module_set` copies the supplied module bytes into owned Rust buffers, reconstructs the PE dependency graph, invokes the existing automatic guest-address planner and rollback-capable dependency-closure loader, creates a bounded `GuestProgram` from executable mappings, and retains the module set/program in the persistent runtime handle.
- The Android/Kotlin flow retains the runtime handle after this operation. Original game files remain external and read-only.

Validation on current branch HEAD `a6f3df2326d2e3a3a24e692257a0b551b94ecf07`:
- Android JNI build and translator tests: run `48791217500` — PASS.
- Native port research checks: run `48791217579` — PASS.
- x64 instruction inspector: run `48791217852` — PASS.
- Isolated Unicorn backend checks: run `48791217495` — PASS.

This completes the integration block for *loading and retaining the discovered PE/DLL module set*; it does **not** complete Windows process startup or prove the real game's dependency closure. No original SurrounDead executable was present for an end-to-end test. No game code was executed and no playable APK was produced.

Anti-duplication: do not recreate the SAF scanner, descriptor bridge, JNI module-set call, Rust dependency graph, automatic address planner, transactional module-set loader, or persistent handle as separate tasks. Next block is process startup + ordered DLL/TLS attach + bounded initial-thread dispatch, using existing components.

### Guest process bootstrap and Android API-set bridge — verified checkpoint (2026-12-11)

A re-audit confirms this block is already implemented and must not be rebuilt:
- Rust C ABI validates and consumes a caller-supplied API-set v6 namespace, creates the guest PEB, initial TEB, TLS vector, stack and thread context, registers retained static-TLS templates, and attaches their initial-thread blocks.
- Android JNI validates the namespace before consuming the one-shot bootstrap, then calls the Rust bootstrap. Kotlin reads the selected document through a bounded stream (16 bytes–16 MiB) and exposes the picker.
- The bootstrap is structural only: it does not invoke TLS callbacks, DLL_PROCESS_ATTACH/DllMain, or the EXE entry point. No real Windows API-set dump or SurrounDead startup has been validated.
- CI for branch HEAD `008082213718bd25f96fdbc7b94f0e095c9f8f7d`: Android JNI build and translator tests, run `48792185422`, PASS.

Next implementation block: integrate the retained module set with ordered DLL process attach (TLS callbacks then DllMain), then bounded initial-thread entry-point dispatch. Fail closed on unsupported instructions/imports; synthetic end-to-end tests are required before calling startup functional. No playable APK is produced by this checkpoint.


### DLL lifecycle integration — code committed, verification pending (2026-12-11)

- Connected `GuestProcessRuntime` to the existing `GuestDllLifecycle` coordinator through `attach_loaded_module_set`; it passes the module-set dependency order, retained DLL registry, process TLS manager, initial thread/TEB and bounded instruction budget.
- The process bootstrap now registers TLS templates and delegates TLS block attachment, TLS callbacks and DLL process notifications to that coordinator. This removes the previous separate pre-attach loop so TLS is not attached twice.
- Corrected lifecycle semantics for the executable: its TLS callbacks participate in process attach/detach, but its PE entry point is not incorrectly invoked with the DllMain signature. EXE startup remains a separate, not-yet-implemented dispatch.
- Commits: `1553eca7a60e902afe1c8c9f682d2801f624eee8`, `912140946494f6882189b1210db04201a553422e`, `7d393fc854c5ed2b8a936150ea3c734f0b405a13`.
- Initial status at the time of this entry was pending CI. This was superseded by the verified checkpoint below: push runs `48794050649`, `48794039975` and `48794039947` passed, and regression coverage was added in `e497b4df7901f0453aff3be5f14dd88a8ec2ce75`.
- Block 2 is now complete for ordered DLL/TLS lifecycle integration only. The actual EXE entry-point dispatch is the next block. No original game code has been executed; no playable APK exists.

### 2026-12-11 — Block 2: ordered DLL/TLS process lifecycle integrated and verified

- `e497b4df7901f0453aff3be5f14dd88a8ec2ce75`: added a regression test proving that the EXE image's process entry point is never invoked with the DLL entry-point ABI. DLL attach/detach and TLS callback sequencing remain the responsibility of `GuestDllLifecycle`.
- The already-added `GuestProcessRuntime::attach_loaded_module_set` path is now part of the C ABI process bootstrap: it attaches static TLS blocks, runs registered TLS callbacks, and sends DLL_PROCESS_ATTACH in dependency order, with reverse-order rollback on failure. The EXE is included for TLS processing but its AddressOfEntryPoint is not miscalled as DllMain.
- The C ABI bootstrap test verifies the initial PEB/TEB/thread setup and that the thread RIP remains at the EXE entry point after loader notifications. This is process preparation, **not** execution of the game's main entry point.
- `ea362737be4b98283cf2c6fc0518c122674b64b1`: removed APK assemble/upload steps from `.github/workflows/android.yml`. CI now tests source, Rust, JNI and Android unit tests without creating a diagnostic APK.
- Verification:
  - Android JNI build and translator tests, push run `48794050649`: **PASS**. Rust tests, Android ARM64 JNI library build and Android unit tests passed; no APK assembly/upload steps were present.
  - Native port research, push run `48794039975`: **PASS**, including Android ARM64 compilation, host translator tests and Python inspector tests.
  - x64 instruction inspector, push run `48794039947`: **PASS**, including rustfmt and decoder tests.
- Scope boundary: Block 2 completes the ordered process/thread DLL lifecycle integration at the current bounded interpreter level. It does **not** prove the actual SurrounDead DLL callbacks run successfully, because the user's real PE files are not being executed in CI and many Win32 imports remain unsupported. It also does not execute the EXE entry point or start the game.
- Next block: controlled execution of the EXE entry point, with a correct Windows x64 startup stack/return path and fail-closed handling for unsupported instructions/imports. Do not generate a diagnostic APK. A playable APK remains out of reach until the actual game startup path, services, graphics, assets and input are integrated and tested.


### 2026-12-11 — Block 3: first bounded EXE-entry dispatch slice (not complete)

- Added GuestProgram::run_executable_entry_point: it creates a Windows x64 entry stack frame (32-byte shadow space, 8-byte return alignment), does not pass DllMain's module/reason/reserved arguments, uses a private return sentinel, applies a strict instruction budget, and supplies the initial thread's GS/TEB base.
- The guest thread context is retained at an unresolved external target or instruction-budget stop so a future runtime/service layer can resume it. External addresses are never called as host function pointers.
- Added regression tests for a synthetic EXE entry routine returning through the sentinel and for an unresolved import yielding as an external target.
- Added surroundead_runtime_start_process C ABI and a result structure so the caller can explicitly begin the initial EXE entry after process bootstrap. The exact initial thread ID is retained; startup dispatch is one-shot to prevent accidentally invoking the PE entry point twice.
- Commits: 606448fcc6f90273d51bc51556a3bfed4af6f4eb, 508fb6047c3f6dda625ce368c6589f6828b7e748, b9b167d70ded22a988f6a16a85c0dfc0c8358fe8, 3728c330427ef0827c47fa74cb2b23ed9c788fc5.
- Verification is pending. CI runs attached to the first code commit are running, but later commits in this slice are not yet covered by a fresh run. Do not mark Block 3 complete until the final branch head passes Android ARM64/JNI build and Rust tests.
- Critical limitations: the C ABI start call is not yet wired into the Android JNI/Kotlin runtime flow; the Android build disables the optional Unicorn CPU backend, and the bounded interpreter is not a complete x86-64 CPU. The startup path currently has no complete Win32 import/service implementation, no real game-file execution, and no Unreal Engine, Pak/VFS, renderer, audio or input runtime. A real SurrounDead startup is therefore not established and no playable APK exists.

- CI correction: the first synthetic EXE-return test exposed an incorrect expected RSP (the test expected the pre-RET value); the implementation's RET correctly consumes the sentinel and advances RSP by eight. The assertion is corrected in commit `9f2680196e320d4f7a21bb1ddb340e8497488ac0`; a fresh run against the final branch head is still required.

- Follow-up wiring: the one-shot C ABI entry dispatcher is now declared to Android JNI (`nativeStartProcess`) and the Kotlin class declares the native method. It is not invoked automatically by bootstrap or exposed as a play button; no game-start claim is made. The returned guest state is inspectable, but there is not yet a resume API for servicing the first unresolved import. JNI/Android validation is pending.


### 2026-12-11 — Block 3 hardening: reject unresolved DLL/TLS calls

- Review of the full-runtime attach path found a correctness issue: GuestDllLifecycle treated any DispatchStop::ExternalTarget as a successful TLS callback or DllMain return. That could silently accept an unresolved imported API and continue initialization with partially executed guest code.
- Commit 939f09666e4e8f4359686f113f7776e9714ce58f changes process attach/detach handling to accept only the private guest-return sentinel. Other external targets now produce UnexpectedDispatchStop; TLS blocks are detached on attach failure.
- Commit 7b870f1fb69bacf55a1ee772acba305f39b87659 adds a regression test proving TLS callback validation accepts the private sentinel and rejects a normal unresolved external address.
- This is fail-closed correctness hardening, not proof of game startup. The new source/test commit still needs formatting, host tests, Android ARM64/JNI compilation and Android unit tests. No APK was generated.
- The previously observed CI runs for commit 7bb79a151b5fbdc4dc379a2e69e46dfe2b584e52 were still running/queued at the last poll; they do not include these later commits.
- Next task: add a synthetic end-to-end process-start test that exercises module-set load, process bootstrap, DLL/TLS attach and EXE entry dispatch through the retained runtime handle. Keep unsupported imports/instructions fail-closed. Block 3 remains open.


### 2026-12-11 — Block 3: retained-runtime startup/resume regression test

- Commit a24142eb888cf6da7da42d0c8d763ba9e776b083 adds a C-ABI integration test that loads a synthetic PE module set, bootstraps the process/initial thread with a validated API-set namespace, and dispatches the EXE entry point through the retained runtime handle.
- Commit 9c9c5a98c64669cc17c2292cbc7ff47f1590a2e8 corrects the expected architectural RSP after the synthetic entry returns.
- Commit 20a9ef1b9dd0f3287d5abbbf6b0b9c4098cce3d6 strengthens the test: the first call exhausts its one-instruction budget after NOP, the resume call executes RET and returns to the private sentinel, and subsequent start/resume attempts are rejected. This verifies the bounded C-ABI start/resume state machine against a synthetic image; it does not validate the real game or complete Windows execution.
- CI status for these newest commits is not yet available from GitHub Actions/status queries. Do not mark the test passing until the host translator tests and Android ARM64/JNI workflow execute on this source revision.
- Block 3 remains open. Next: inspect CI, fix concrete failures, and add coverage for unresolved external targets during DLL/TLS attach before considering this block ready to close.


### CI failure diagnosis and follow-up fixes — Block 3 (2026-12-11)

- The first completed Rust/decoder CI runs for commit 7bb79a151b5fbdc4dc379a2e69e46dfe2b584e52 failed one translator test: the Wcslen fixture encoded each UTF-16 character with three zero bytes (UTF-32-like layout), so the correct Windows UTF-16 routine returned 1 rather than the test's expected 4. The other 352 Rust tests passed in that run; Android/JNI build steps were skipped after the Rust test failure.
- Commit 7411e8f6324c77c87ff227820f4aa6cf2f43d4a2 corrects the test data to UTF-16LE and compares two distinct wide strings. This corrects the test fixture, not the service implementation.
- Review of the new start/resume integration test found a real C-ABI reporting bug: resume classified the private return sentinel as an unresolved external target. Commit 9f58551fae84726ffe91ad37019d8d98d3a9ce09 maps that sentinel to the same successful bounded-return status as the initial start call. The test now covers budget exhaustion, resume-to-return, and rejection of repeated calls.
- Commit eab44bd4f0c56ff0e98bb27d587d8d8e508040f9 restores the lifecycle struct derive after adding the TLS callback validator. Latest workflow runs observed on that revision were queued; later source changes need a fresh CI result before validation.
- Current state: fixes committed, but latest Rust tests, Android ARM64/JNI build and Android unit tests are still unverified. Block 3 remains open.


## Block 3 — cerrado tras verificación CI (2026-12-11)

Se cierra el Bloque 3 en el alcance de runtime sintético y arranque controlado del proceso invitado. La revisión CI para el commit de código `9f58551fae84726ffe91ad37019d8d98d3a9ce09` terminó con todos los trabajos relevantes en verde:

- x64 decoder/formatting, run `48799782059`: PASS.
- Android JNI + pruebas del traductor y Android, run `48799782090`: PASS; incluye compilación de la biblioteca JNI enlazada con el runtime Rust y ejecución de Android unit tests.
- Compilación Android ARM64 + pruebas host del prototipo, run `48799782034`, job `150034408847`: PASS.
- Inspector de paquetes Unreal, run `48799782034`, job `150034409340`: PASS.

El alcance completado incluye la ruta sintética de carga/bootstrap/start/resume del EXE, el retorno controlado por sentinel y el rechazo fail-closed de callbacks/importaciones externas no resueltas. **Este cierre no significa que SurrounDead arranque ni que exista una APK jugable.** No se generó APK. Siguen pendientes la compatibilidad real con los binarios del juego, cobertura amplia de Win32/Unreal, VFS/Pak completo, gráficos, audio, entrada y validación en dispositivo.

**Siguiente bloque: Bloque 4 — ampliar la ejecución y los servicios necesarios para el juego, empezando por una auditoría de imports/API reales y límites de compatibilidad; no crear APKs de diagnóstico.**


## Bloque 4 — primera ampliación de servicios CRT (2026-12-11)

Se inició el Bloque 4 con una ampliación acotada del bridge CRT, manteniendo el principio fail-closed:

- `Win32MemoryService::Memchr`: busca un byte dentro de una longitud máxima validada y devuelve la dirección invitada encontrada o NULL.
- `Win32MemoryService::Strnlen`: calcula longitud hasta NUL o hasta el máximo indicado, sin leer fuera del rango solicitado.
- Se añadieron bindings de imports para `memchr` y `strnlen` desde `ucrtbase.dll` / `msvcrt.dll`, más pruebas de dispatch y resolución.
- Commits: `c887224280b5769ac14dc60d08d2aa2e196cf6dd`, `3a469f02473a3951174db089ceb595335bcf951f`, `ed4419bc4f0790d1f69ffe9c487a1343c9541d68`.

**Verificación pendiente:** CI del código nuevo está ejecutándose/en cola; no contar estas funciones como validadas hasta que pasen las pruebas host, ARM64 y Android/JNI. Estas APIs se añaden como cobertura general del CRT; no hay evidencia aquí de que el ejecutable real de SurrounDead las importe. No se afirma que la lista completa de imports del juego esté resuelta.

**Siguiente tarea única:** revisar el inventario real de imports del EXE y DLL originales disponible en los archivos del usuario, compararlo con el allowlist actual y priorizar las APIs faltantes por dependencia y riesgo; implementar solo servicios con semántica acotada y pruebas.


### Bloque 4 — corrección semántica y estado de CI (2026-12-11)

- Revisión de `memchr`: leer todo el rango antes de buscar no respeta el comportamiento de C cuando encuentra el byte antes de una página/rango no mapeado. Se cambió a lectura incremental byte a byte, deteniéndose en la primera coincidencia y validando overflow de la dirección.
- Se endureció la prueba con un rango invitado de solo tres bytes: `memchr` busca hasta ocho bytes pero encuentra NUL dentro del rango mapeado; `strnlen` comprueba longitud limitada y terminación NUL.
- Commits de corrección/pruebas: `23397ebe3018bd302ec1a039a26475bd8d19bf01`, `755b42d268c1d85ff082e1ca0d370c92bc56450e`.
- Estado CI al registrar: x64 decoder run `48801499039` en ejecución; Android/JNI run `48801499074` en cola; native research run `48801499230` en cola. No afirmar que los nuevos servicios están validados hasta que terminen todos los gates.
- Contexto de importaciones reales: hay constancia de un inventario de **38 dependencias Windows**, pero no se han recuperado nombres exactos de funciones importadas por el EXE/DLL. Por tanto `memchr` y `strnlen` son cobertura CRT genérica y no se deben presentar como APIs confirmadas del juego.


### Bloque 4 — ampliación conjunta de CRT wide y memoria RTL (2026-12-11)

- Se añadieron servicios acotados `wcsnlen`, `wcsncmp` y `RtlCompareMemory` al dispatcher invitado.
- `wcsnlen` y `wcsncmp` respetan el límite de unidades UTF-16 y leen desde memoria invitada; no convierten punteros invitados en punteros del host.
- `RtlCompareMemory` devuelve el número de bytes idénticos desde el comienzo de ambos rangos, con longitud máxima validada y lecturas incrementales.
- Se añadieron bindings para `wcsnlen`/`wcsncmp` de UCRT/MSVCRT y `RtlCompareMemory` de NTDLL, además de pruebas sintéticas de dispatch y resolución.
- Commits: `9e2dabf89f86c39b3547485fca9a18cbf75862b2`, `b65b9d5b609de37a8c3830bbfa437c66a239bc9e`, `4fb1a67889a8ca2afe9be22e8e48a667621f5f1a`.
- CI está en ejecución/en cola en runs `48802099190`, `48802098060`, `48802097994`, `48802131045`, `48802131263`, `48802131202` y sus PR checks. No marcar como verificado hasta que terminen.
- Estas APIs son cobertura general del runtime; no hay evidencia de que SurrounDead importe estas funciones concretas. El inventario de 38 dependencias no contiene los nombres exactos de funciones importadas.

**Siguiente conjunto de trabajo:** completar semántica del loader/imports y servicios de proceso con pruebas; mantener APIs no implementadas en fail-closed. No generar APKs de diagnóstico ni atribuir estos shims a imports reales sin el inventario PE detallado.


### Bloque 4 — corrección detectada por CI en cadenas UTF-16 acotadas (2026-12-11)

- Los primeros tests de la ampliación fallaron en `wide_bounded_crt_and_rtl_compare_services_use_guest_memory`: el helper de lectura UTF-16 devolvía error cuando se agotaba exactamente el límite, aunque `wcsnlen`/`wcsncmp` deben aceptar ese prefijo.
- Se corrigió el helper para devolver los caracteres leídos al alcanzar el límite; la lectura no acotada sigue rechazando una cadena que no termina dentro del máximo global.
- Commit de corrección: `2693c778b3e88fb5fdf58eedca38e6ac3aa74621`.
- CI del commit de corrección: push runs `48802446074` (decoder), `48802442527` (Android/JNI) y `48802442410` (native); PR runs `48802453301`, `48802453202`, `48802453197` y `48802453637`. En el último sondeo seguían en ejecución o cola; no marcar el conjunto como verificado hasta que todos los gates relevantes terminen.


### Bloque 4 — conjunto NTDLL RTL de memoria (2026-12-11)

- Se completó el binding de `RtlCopyMemory`, `RtlMoveMemory`, `RtlZeroMemory` y `RtlFillMemory` junto con `RtlCompareMemory`.
- Se añadieron pruebas agrupadas que validan firmas y orden de argumentos, movimiento con rangos solapados, copia, relleno y puesta a cero sobre memoria invitada.
- Commits: `2b2a41b356f045aeecb81251e7036a72ad9b6d70` (bindings) y `8f746d4a8611831f6e39226dadecfe7e2aa560ed` (pruebas).
- El conjunto es cobertura NTDLL genérica del runtime; no se afirma que esas funciones estén en el import table de SurrounDead. CI pendiente para el commit de pruebas.


### Bloque 4 — consolidación de memoria RTL y estado real de cierre (2026-12-11)

- El conjunto NTDLL RTL cubre `RtlCopyMemory`, `RtlMoveMemory`, `RtlZeroMemory`, `RtlFillMemory` y `RtlCompareMemory`; las pruebas incluyen solapamiento de origen/destino, copia, relleno y puesta a cero en memoria invitada. Commits `2b2a41b356f045aeecb81251e7036a72ad9b6d70` y `8f746d4a8611831f6e39226dadecfe7e2aa560ed`.
- CI del conjunto: x64 decoder push run `48803117914` PASS; CPU Unicorn aislado host y cross-compile ARM64 run `48803150079` PASS; inspector Unreal PR run `48803150068` PASS. En el último sondeo, Android/JNI run `48803150152` y native translator/ARM64 job de `48803150068` seguían en ejecución. Unicorn se valida como backend aislado de investigación y no se integra en el APK; la licencia GPL-2.0-only sigue siendo una barrera para integrarlo en el proyecto MIT.
- No se puede cerrar el Bloque 4: siguen sin implementarse el loader EXE/DLL completo, la ejecución x64 suficiente para el binario real, threads/scheduling/synchronization Windows, servicios de archivos/loader requeridos, unwind/SEH y validación con el EXE/DLL originales. El inventario disponible solo enumera 38 dependencias Windows, sin nombres exactos de funciones importadas, y no se encontró un EXE/DLL ni un informe PE con import table detallado en los archivos accesibles para esta sesión.
- Por ello no se añadirán más shims Windows al azar ni se afirmará que el bloque está terminado. El siguiente paso determinante es obtener el ejecutable y DLL originales o un informe completo de imports/exports/relocations/TLS/exception directory, y ejecutar el loader contra esos datos. Los servicios CRT/RTL añadidos son cobertura genérica, no imports confirmados del juego.


### Bloque 4 — import audit del EXE principal y CRT observado (2026-12-11)

- El usuario ejecutó el análisis por partes sobre `SurrounDead-Win64-Shipping.exe`: PE32+ AMD64, 168,432,128 bytes, 9 secciones y cabecera PE válida.
- Se identificaron 38 DLL de importación normal, con recuentos parciales de símbolos en KERNEL32 (266), USER32 (145), GDI32 (34), ADVAPI32 (29), ole32 (15), WS2_32 (43), CRT y otras dependencias. También se detectaron 14 nombres de delay-load.
- Corrección importante: el pequeño script de diagnóstico en Termux leyó el campo equivocado de los descriptores delay-load al intentar contar funciones; los ceros mostrados no significan que esas DLL no tengan imports. El inventario de nombres sí queda registrado; las funciones retrasadas deben verificarse con el parser Rust.
- Commit `33751c870158350e579149ab32ffa33098ee85be`: se añadieron contratos API-set UCRT observados y alias VCRUNTIME al resolver de servicios acotados.
- Commits `ac0c4c8cb613da303362f2dd44080867ac2a4e7b` y `5ccb9303900a45c2650eeac5ce2722271aef37aa`: se implementaron `malloc`, `calloc`, `realloc` y `free` sobre el heap invitado del proceso, con límites, overflow checks y pruebas.
- Commits `21b99d4d7618cc6225f8783215111c81c76a10df`, `e9c56c672b13d9deaa9dfad941215571c8c16060`, `fb0b9f70ba099520cdfda53474c47b4222616771`, `95c0c911770655e9409413ce0177800422621f71`, `840d0dc7f40bd8ef68d52bc7e271f8ef08d90b27` y `6fe0667ae3ccd73faf62f5f29f2f27f8bda8d63e`: servicios acotados para `strcpy_s`, `wcscpy_s`, `strcat_s`, `_stricmp`, `_wcsicmp` y `_strnicmp`, con pruebas de terminación NUL, ERANGE y comparación ASCII insensible a mayúsculas.
- Se añadió `docs/SURROUNDEAD_EXECUTABLE_IMPORT_AUDIT.md` para conservar el inventario y las condiciones de aceptación del Bloque 4.
- **Estado de verificación:** decoder workflow del commit `6fe0667...` estaba en ejecución/cola en el último sondeo; Android/JNI, tests del traductor y prototipo ARM64 aún no habían terminado. No declarar estos cambios validados hasta tener los resultados.
- **Estado del Bloque 4:** sigue abierto. Este trabajo añade CRT útil, pero no resuelve los 122 símbolos C++ decorados de MSVCP140, el conjunto completo de imports Win32, la compatibilidad MSVC EH/SEH, el loader de la dependencia real, ni el arranque del juego original. No se afirma que el EXE arranque ni que haya APK jugable.


### Corrección de tests CRT tras primer CI (2026-12-11)

- El primer job completo de tests del traductor, en la ejecución x64/decoder del commit `6fe0667...`, compiló el código pero terminó con **360 tests PASS y 2 FAIL**: las dos pruebas nuevas encadenaban varias llamadas interceptadas sin restaurar el RSP y el slot de retorno invitado; la segunda llamada leía fuera del stack de prueba. No era un fallo de compilación ni evidencia de que el heap CRT estuviera validado.
- Commit `9570ae228b42719143bbddd21e44843462f3f7d0`: cada llamada sucesiva en ambas pruebas ahora prepara un nuevo slot de retorno en la pila invitada.
- Nueva verificación pendiente en push runs `48809461048` (decoder) y `48809461365` (Android/JNI + Rust tests). Hasta que terminen, el resultado de la corrección sigue sin verificar.


### Verificación parcial y ampliación strdup (2026-12-11)

- La corrección del stack de las dos pruebas CRT quedó validada por x64 instruction inspector run `48809461048`, commit `9570ae228b42719143bbddd21e44843462f3f7d0`: **362 tests PASS, 0 FAIL**.
- Después se añadió `_strdup`/`strdup` y `_wcsdup`/`wcsdup` como duplicación de cadenas invitadas en el heap del proceso, con liberación del bloque si falla la escritura. Commits `bc579ef94fd92dbcdd966279315efa14688bd722`, `132ac007a6c46e6cd707ac9ced4de225959a8d6f` y `9d91fc0a866ad20ad4e7ec7e2da68658fc6e9e89`.
- La verificación de la revisión más reciente que incluye duplicación de cadenas está pendiente: push runs `48809699493` (Android/JNI + tests Rust), `48809699357` (decoder/tests) y `48809699511` (native research).
- El PASS 362/362 anterior valida la revisión previa al añadido strdup, no debe extrapolarse a los commits posteriores hasta que termine la nueva CI.


### Bloque 4 — runtime matemático UCRT mediante XMM (2026-12-11)

- Se amplió el dispatcher para las funciones escalares observadas de CRT matemático: variantes f32/f64 de `sin`, `cos`, `sqrt`, `fabs`, `log`, `exp`, `pow`, `acos`, `asin`, `tan`, `atan`, más `_finite`.
- Los argumentos y retornos de punto flotante se leen/escriben en el estado XMM invitado (almacenado en los registros YMM), respetando la convención Windows x64 para estos casos. No se convierten punteros ni registros invitados en punteros del host.
- Se añadieron bindings y tests de dispatch para sin f64, powf, _finite y acosf. Los servicios implementan un subconjunto escalar de libm; no equivalen a la UCRT completa ni a su comportamiento de locale/errno/excepciones.
- Commits: `bb6bf52610195cd2b3ec021ea2f2828c28e86e36`, `90d59c50eb6e4abffbc81c099ef3c041c0741760`, `a7d7536a0a578abf851c95aa7891b2463c7fcbd0`, `b6fd4343e6a9a6790202b76c1c91efb1edaef26a`, `bca6a198682ce8db7e6f47286243b96b01576363`, `f3fbe67565153ef20b9a15150fe593512177023a`.
- CI de esta ampliación sigue pendiente; el último PASS 362/362 corresponde al commit anterior `9570ae2...` y no cubre este código nuevo.


### Corrección del fixture de strdup tras CI (2026-12-11)

- El run decoder `48809699357` del commit `9d91fc0...` compiló y ejecutó 363 pruebas: 362 PASS, 1 FAIL. El único fallo fue que el lado esperado del test contenía los dos caracteres `\\0` en vez de un terminador NUL; el resultado real del servicio era correcto.
- Commit `57a7f946d6cc8c0c073830220c9ca2f96b810c5c`: corregido el fixture esperado.
- La revisión más reciente que incluye este arreglo y el puente matemático XMM necesita nueva CI antes de validarse.


### Bloque 4 — más imports matemáticos observados (2026-12-11)

- Se añadieron `logb`, `logbf` y `modff` al bridge CRT usando XMM0 y, para `modff`, el puntero de salida invitado en RDX. `logb` calcula exponentes normales/subnormales por descomposición de bits y distingue cero, infinito y NaN; `modff` separa parte integral/fraccionaria y contempla infinito/NaN.
- Se añadieron bindings y una prueba que comprueba `logbf(8)=3` y `modff(3.25)` devuelve 0.25 y escribe 3.0 en el puntero invitado.
- Commits: `623198c0c0f468f00531f89aa0fd8fa4976d8b17`, `a8aaa83b64b3a6dd8cac0320786a5fb144d4057b`, `cc977076e03d97d0cf42b1c024a67ae7f8221c9a`.
- CI para esta ampliación sigue pendiente. Este bridge cubre solo las funciones listadas; aún no se han implementado todas las 56 importaciones matemáticas ni los detalles completos de errno/fenv/locale de la UCRT.


### Bloque 4 — ampliación CRT basada en el inventario completo (2026-12-11)

- El archivo `surroundead_imports_completos.txt` quedó disponible y fue leído completo: contiene nombres de importaciones normales y diferidas del EXE principal. El análisis anterior que decía que solo había nombres de DLL queda superado por este inventario.
- Se añadieron servicios invitados acotados para `wcscat_s`, `strncpy`, `wcsncpy` y `strncpy_s`; se conectaron al allowlist CRT y se agregó una prueba de dispatch para las variantes de copia/append narrow y wide.
- Los servicios respetan límites de lectura/escritura de memoria invitada y devuelven códigos EINVAL/ERANGE para los casos cubiertos. No se debe interpretar esto como implementación total de la semántica UCRT, locale o invalid-parameter handlers.
- Commits de esta ampliación: `f22d4f417cb28b7225b6bdd7ae097e69aa47ed81`, `2fe48506dd62be31ada125ed5e5e3cad45c3942d`, `9a7a32ae29d986ed334b64f17aaf13f06c61b40b`, `832bfb7d7a12c740de7d631dd0e8f9cae3b4d246`, `f832f841f335f32525324c10e4c9cc027a68c5ea`.
- CI del último commit `f832f841...`: Android/JNI run `48814223875`, x64 inspector `48814223799`, native research `48814223746`; los tres estaban en cola/en ejecución en el último sondeo. No declarar PASS hasta obtener conclusión.
- Sigue abierto el trabajo principal: cientos de imports Win32/UI, ABI MSVCP140, unwind/SEH, dependencias DLL reales, ejecución integrada del EXE y validación ARM64/dispositivo.


### Validación CI de la ampliación UCRT string (2026-12-11)

- El commit de código `f832f841f335f32525324c10e4c9cc027a68c5ea` pasó x64 instruction inspector run `48814223799`: **366 passed, 0 failed**.
- Android JNI run `48814223875`: **success**; la compilación de la biblioteca JNI y las pruebas Rust finalizaron correctamente.
- Native port research run `48814223746`: **success**; compilación ARM64 y pruebas host del traductor correctas, además del chequeo del inspector Unreal.
- Se comparó el inventario completo de 996 imports normales y 112 diferidos contra el allowlist actual. Solo 69 imports normales están actualmente enlazados por `resolve_import`; 927 quedan fuera de ese allowlist y deben clasificarse entre servicios Windows faltantes, exports de DLL invitadas y dependencias opcionales/desktop-only. Los 112 delay imports requieren resolución y clasificación separada.
- La validación CI no prueba el arranque del ejecutable original ni la jugabilidad. Bloque 4 continúa abierto.


### Bloque 4 — ampliación de búsqueda y concatenación CRT (2026-12-11)

- Se añadieron servicios acotados para `strncat`, `strcspn`, `strspn`, `strpbrk` y `_wcsnicmp`, con bindings para los imports exactos del API-set CRT string.
- `strncat` limita tanto la lectura de entrada como el tamaño combinado escrito en memoria invitada; las funciones de búsqueda devuelven offsets/punteros invitados, nunca punteros host.
- Se añadieron pruebas sintéticas de dispatch para concatenación, búsqueda de caracteres y comparación wide case-insensitive.
- Commits: `78557f2b07f882b091d51fc058d824c6f6897bd6`, `2b80321a814d895cd01202eb809212e89ed17b68`, `6473bbb734dd491e48b7c1440f3efa8ffed2770b`, `132c17990b6f8a010efbe1f4eb95535f8f54e577`, `75b84be1a8c55b9079c64bc2eb85d1eb2dd7b329`, `006d658092fc1a62a5cfe0fa22d4f5dc192ac81a`.
- CI del código ampliado: Android/JNI run `48815686875` en cola al registrar esta nota. No extrapolar los 366 PASS del commit anterior a esta revisión hasta que finalice esta CI.


### Bloque 4 — VCRUNTIME string search y CRT character classification (2026-12-11)

- Implementados servicios invitados acotados para `strstr`, `strchr`, `strrchr`, `wcsstr`, `wcschr` y `wcsrchr`; devuelven direcciones del espacio invitado, no punteros host.
- Añadidos `isspace`, `isupper`, `isxdigit`, `iscntrl`, `isalnum`, `isdigit`, `isalpha`, `isprint`, `toupper`, y las variantes wide `iswupper`, `iswlower`, `iswalnum`, `iswalpha`, `iswspace`, `iswxdigit`, `iswdigit`.
- Añadidas pruebas de dispatch para búsquedas narrow/wide, clasificación ASCII y conversión a mayúsculas; añadidas pruebas de resolución de imports exactos VCRUNTIME/CRT.
- Limitación deliberada: las funciones narrow usan clasificación ASCII; las funciones wide usan predicados Unicode de Rust. No se declara compatibilidad completa con locales de Windows/UCRT.
- Commits de código: `a72066c0840a637ad3d5e0127c93ff53150ca71c`, `3f2cc197b8eab7c811e7f16f42d0601bfccc9043`, `26e2b5985773b56867dc7629bdb51afdaf1ef3c7`, `3dfcf2873f818fb98742df891334478aef83d1ea`, `e72dd874150efe9103e18f8db23e2cc12d417727`, `365470629815dd649723756034aefd52a33a9d79`, `33b7a8e0c17be8e9751563d2d6667d9d92b8d7a4`, `262f513fac1f0cd7101fd2fdd606e1ffc3db8294`, `238b56c3d131a44b8bcf82041ee26dd396735a90`.
- Snapshot estático: 96/996 imports normales enlazados por el puente; 900 fuera del allowlist. Los 112 delay imports siguen separados.
- CI de commit `238b56c3...` está pendiente al registrar esta nota: x64 `48817008642`, Android/JNI `48817008636`, native ARM64 `48817008668`.


### Block 4 — PE exception directory surfaced by the image mapper (2026-12-11)

- The PE32+ mapper now parses IMAGE_DIRECTORY_ENTRY_EXCEPTION (directory index 3) into validated x64 RUNTIME_FUNCTION records.
- It rejects mismatched zero RVA/size, non-12-byte table sizes, out-of-image directory/record RVAs, invalid or overlapping function ranges, and truncated/invalid tables.
- `PeImage.runtime_functions` exposes the parsed records for the unwind registry integration stage. Tests cover valid and malformed synthetic directories.
- This is not full unwind/SEH: registration into the process registry, XMM state integration, language-handler execution, C++ personality routines, and real EXE validation remain open.
- Code commit: `e50ed4747ff58dfff670da0d18243a044ce6a34b`; CI running at the time of this log update.


### Block 4 — unwind metadata pre-registration in PE dependency closure (2026-12-11)

- The transactional module-set loader now maps each dependency during preflight, reuses the mapped image for TLS extraction, and registers nonempty x64 runtime-function tables in a GuestUnwindRegistry before committing any module mappings.
- LoadedGuestModuleSet retains the validated registry. Malformed .pdata/.xdata therefore fails before the first module is mapped.
- Code commit: e4f332799d0bc92bfa40603683be12f021bbc447.
- Still missing: connect this registry to guest exception dispatch and implement/test imported RtlLookupFunctionEntry, RtlVirtualUnwind, MSVC C++ exception personalities and language-handler invocation. This change alone does not make SEH complete.


### Corrección de fixtures tras CI del parser de excepciones (2026-12-11)

- El primer CI del cambio de PeImage falló al compilar porque tres fixtures construían PeImage directamente y no incluían el nuevo campo runtime_functions. No fue un fallo de la lógica de parseo; el compilador identificó exactamente los tres inicializadores incompletos en import_plan.rs, page_plan.rs y guest_pe_loader.rs.
- Se actualizaron esos tres fixtures con runtime_functions vacío. Commits de corrección: b8c30d6b46ff45bdb7188735c790fb9937b9e95c, 22c24a1050193b371432702ab6b8c712ef82fd43, ec3cd7e8067da7bbfc54e33115b1104cf637c40b.
- El CI de la revisión corregida aún no aparece al momento de esta anotación; no se declara PASS hasta que corra.


### Block 4 — supervisor-side virtual unwind API (2026-12-11)

- Added RtlLookupFunctionEntry-style registry lookup returning a copied RUNTIME_FUNCTION and guest image base.
- Added transactional RtlVirtualUnwind-style supervisor operation restoring integer/XMM state and returning language-handler metadata.
- Added guest_execution::unwind_guest_thread_with_registry to consume the registry retained by LoadedGuestModuleSet.
- Added tests for lookup, XMM restoration, handler metadata, and execution-layer use.
- This is not full imported Win32 SEH ABI: guest CONTEXT serialization, pointer-return semantics for RtlLookupFunctionEntry, execution of language handlers, MSVC C++ personality dispatch, and exception search/unwind phases remain open.
- CI also exposed a nested Option bug in TLS preflight (build_tls_thread_template already returns Option); fixed by removing an extra Some wrapper in commit ed08b726c02f94be13533299bdd6747b059ca432.


### 2026-12-11 — Block 5 parallel start: IoStore TOC header groundwork

- User authorized beginning Block 5 in parallel while Block 4 continues in another chat. Changes are confined to the existing `work/pe-api-bridge-audit` branch and new Block 5 source paths; no proprietary game files are added.
- Commit `0e4b34039d193c4d9d3b1150879c407e77f5e639`: added `translator/src/iostore_toc.rs`, a bounded read-only parser for the fixed 144-byte Unreal IoStore `.utoc` header. It validates magic, supported TOC versions 1–10, header/block-entry sizes, flags, bounded counts, compression-name limits, directory-index bounds, partition fields and version-gated perfect-hash counts. It reports header metadata and a checked minimum fixed-body size only.
- Commit `006412b89921ed10090f8f7c5c34b2e720851407`: registered the new module in `translator/src/lib.rs`.
- Added six synthetic unit tests covering legacy partition defaults, version 3 fields, bad magic/version/truncation, invalid sizes/flags/counts, directory/partition inconsistencies and version-gated perfect-hash fields.
- **Validation status: NOT YET VERIFIED.** The GitHub Actions workflow-run lookup returned no push or pull-request runs for the module-registration commit. Do not claim the Rust tests or Android ARM64 compile passed until CI is observed.
- Scope limits: no actual `.utoc`/`.ucas` file has been identified in the supplied SurrounDead inventory; no body/index parser, chunk lookup, directory-index parser, AES/decryption, compression, partition reader, VFS or asset decoder is implemented. Existing Pak footer parser is reused, not duplicated.
- Reference used for the TOC wire layout: `r6e/paksmith` IoStore format notes, cross-validated there against CUE4Parse. Treat this as a research reference, not proof of the exact game's container version.
- Next Block 5 task: parse the bounded fixed TOC body arrays (chunk IDs, chunk offset/length records, compressed-block table and compression-name table) with strict file-range and arithmetic validation; keep directory-index decoding and payload reads as separate gates.


### 2026-12-11 — Block 5 delivery 2: bounded IoStore TOC body reader

- Commit `11ef57ffcde76df51544be63f95ce58566836811` expands `translator/src/iostore_toc.rs` from header-only parsing to mandatory TOC tables.
- Corrected the prior minimum-body calculation: chunk IDs (12 bytes each), chunk offset/length (10 bytes each), v4+ perfect-hash seeds, v5+ overflow indices, compressed-block records (12 bytes each), v10 AES-CTR IVs (12 bytes each), and compression-method names. Signature header minimum is accounted for separately.
- Added bounded cursor decoding for chunk IDs (including big-endian chunk index), 40-bit big-endian chunk offsets/lengths, packed little-endian 40/24/24-bit compression-block records, version-gated hash arrays, compression method names, optional signature skip and optional directory-index byte extraction.
- Validates chunk padding, method indexes, compression block sizes, perfect-hash overflow indexes, chunk ranges against the uncompressed block stream, and checked cursor arithmetic.
- Added 7 synthetic unit tests for normal chunk/block parsing, version 5 hash arrays, signed/indexed sections, invalid header fields, invalid ranges/padding/compression records.
- Important limitations: directory index is retained as opaque bytes (not decoded to paths yet); no .ucas reads, partition routing, AES decryption, codec decompression, per-chunk metadata decoding, or VFS. The parser does not claim actual SurrounDead compatibility until tested against its real containers.
- Validation: GitHub workflow file `.github/workflows/native-port-checks.yml` covers `translator/**` and runs host Rust tests plus Android ARM64 cargo check. A workflow run has not yet been observed for this commit; do not mark tests passed until a run reports success.
- Format cross-checks: r6e/paksmith IoStore TOC format documentation, with its field layout cross-checked against CUE4Parse/retoc. Exact references: https://github.com/r6e/paksmith/blob/main/docs/formats/container/iostore-utoc.md and https://github.com/trumank/retoc.


### 2026-12-11 — Block 5 delivery 3: Android/game-folder inventory recognizes IoStore

- Commit ebde7093d8dd8a8e03e83b5eaa66f5235eedc688 extends scripts/inspect_unreal_package.py to inspect only the first 144 bytes of each discovered .utoc, validate basic header fields and report version, chunk/block counts, compression block size, flags, encryption method and bounded errors.
- The report now lists candidate .ucas companions sharing the TOC stem, including partition-style _sN suffixes. It never reads .ucas payload bytes and does not claim that a matching filename proves a valid partition.
- Commit 4d28edfc4e1a04da8c9e6ad70ba784cd3e4a04ca adds two Python tests: valid version-3 header plus multi-partition filename pairing/read-only behavior, and truncated-header reporting.
- Validation pending: CI is the source of truth for Python tests and Rust tests; the last observed workflow was queued. No real game folder was re-scanned during this change.
- This closes the first inventory gap: the inspector can now tell whether actual .utoc files exist and whether matching .ucas names are present. It still does not establish that SurrounDead has IoStore containers until the user's folder is inspected with this updated tool.


### Block 5 — Task 1: partition-aware IoStore payload reader (2026-12-11)

- Added `translator/src/iostore_reader.rs`, registered from `translator/src/lib.rs`. It maps each TOC chunk's uncompressed stream range to its compressed blocks and reads each complete compressed block from the correct `.ucas` partition through a read-only random-access source trait. It supports single-file layouts and partitioned layouts using the TOC partition size/count, including blocks crossing a partition boundary.
- The reader returns compressed block bytes plus per-block chunk-overlap metadata. It does not decrypt or decompress (Task 2). It enforces checked arithmetic, partition-count limits, a 256 MiB per-chunk compressed-read cap, file-length checks, and fail-closed handling of missing/truncated partitions and uncovered ranges.
- Added synthetic Rust tests for multi-block chunks, partition-boundary reads, missing/truncated partitions, invalid chunk indexes, uncovered ranges, out-of-partition offsets and read caps.
- The supplied game inventory reported Pak files and no IoStore files; no actual `.utoc/.ucas` pair has been inspected. Thus this completes reusable reader implementation and synthetic coverage, but does not establish that SurrounDead uses IoStore or prove compatibility with its shipped assets. Existing Pak code still probes footer metadata only; actual Pak index parsing is not claimed.
- CI must run against this commit before Task 1 is called validated. Decryption, decompression, directory-index decoding and VFS integration remain outside Task 1.


### Block 5 — Task 1 Android SAF connection

- Added `IoStorePartitionAccess.kt`: resolves logical compressed-block offsets to the base `.ucas` and `_sN.ucas` files and reads the block through the existing SAF `GameFolderAccess.readAt` path. Reads are split into bounded 1 MiB positional requests and can cross a partition boundary without copying whole archives.
- Added pure Kotlin layout tests for single-file offsets, partition-boundary splitting, safe request chunking, missing partitions, invalid partition counts and arithmetic overflow. `GameFolderAccess` now exposes its existing 1 MiB positional-read cap to this adapter and its class documentation reflects the new connection.
- The repo already contains read-only Pak v11 primary-index and full-directory-index probes with SHA-1/bounds checks and unit tests. They are existing groundwork, not proof that the user's Pak files are v11 or that all Pak versions/entry formats are supported. The current inventory has not yet been re-run against the user's actual folder.
- CI exposed two pre-existing IoStore TOC test-fixture omissions (the fixtures declared a 32-byte compression-method table but did not include it). These fixtures were corrected in commit `ff74c4c2f0be61c085269f9cc7df444539297875`; the follow-up CI is queued and must be checked before validation is declared.

### 2026-12-11 — corrección de fixtures IoStore y limpieza de validación Android

- Corregidos los dos fixtures de translator/src/iostore_toc.rs que omitían tablas obligatorias: la tabla de nombres de compresión en la prueba de perfect-hash y la tabla de rangos de chunks en la prueba de padding. El parser se mantiene estricto; no se debilitó la validación para hacer pasar pruebas incompletas.
- Actualizado docs/BUILD_AND_VALIDATION_CHECKLIST.md: la validación Android se limita a compilar la biblioteca JNI/Rust y ejecutar pruebas unitarias. Se elimina el paso de ensamblar una APK de diagnóstico, que no debe volver a generarse.
- Commits: ff74c4c2f0be61c085269f9cc7df444539297875 (fixtures), 209a22eb84ed6efa4352d1596209ff5e9f642765 (checklist).
- Estado de validación: pendiente de observar CI para el commit con las correcciones. No se afirma que el build Android o la suite completa hayan pasado.
- Límite fundamental que sigue abierto: el dispatcher Android ejecuta el subconjunto x64 interpretado; no ejecuta el código ARM64 producido por el lowering. No se conectará ese camino de forma ficticia ni se declarará un arranque jugable sin una implementación y pruebas reales.


## 2026-12-11 — guest RtlLookupFunctionEntry ABI wiring

- Added the ntdll import mapping for `RtlLookupFunctionEntry` and a checked Win32 service implementation backed by the process `GuestUnwindRegistry`.
- The service returns the guest `RUNTIME_FUNCTION` address inside the mapped `.pdata` table and writes the guest image base through the optional output pointer; it never exposes a host pointer.
- Added a combined service-dispatch path and routed the dispatcher / loaded-module guest-execution entry point through the same unwind registry retained by the transactional module-set loader.
- Added a focused service test for lookup, guest pointer identity, and image-base output.
- This is not full Windows exception support: `RtlVirtualUnwind` guest ABI / CONTEXT serialization, SEH dispatch, MSVC C++ personality handling, remaining import/dependency closure, and real EXE startup validation remain open. Block 4 stays open until those are implemented and tested.

### 2026-12-11 — resolver ntdll: corrección de importaciones inaccesibles

- El CI de la revisión previa detectó que RtlCompareMemory, RtlCopyMemory, RtlMoveMemory, RtlZeroMemory y RtlFillMemory eran inalcanzables: el primer bloque para ntdll.dll retornaba antes de llegar a un segundo bloque que los declaraba.
- Unificados los servicios ntdll.dll en una única rama de resolución. Se conserva el rechazo cerrado para nombres no soportados.
- Commit: cbf75ec4fe67b6853da1c383069285eb3af2834b.
- La ejecución que descubrió el defecto corresponde al commit anterior; no valida esta corrección. Se requiere una nueva ejecución de Rust tests, ARM64 y JNI antes de declarar el arreglo validado.

### CI evidence — fixtures IoStore corregidos y defecto ntdll localizado (2026-12-11)

- Run 48824825557: el inspector Python terminó PASS; la compilación cruzada ARM64 terminó PASS. La suite host terminó con 390 PASS y 1 FAIL, exclusivamente por RtlCompareMemory no resuelto en ntdll.dll.
- Run 48824825508: la misma suite detuvo el flujo Android antes de Gradle/JNI por ese mismo test fallido; por tanto no hubo build JNI ni pruebas Android en ese run.
- Los siete tests IoStore, incluidos los dos fixtures corregidos, aparecen PASS en ambos jobs.
- El defecto de ntdll fue corregido después en cbf75ec4fe67b6853da1c383069285eb3af2834b. Esa revisión aún no tiene CI asociado visible; no se declara validada la corrección ni el build JNI.


## 2026-12-11 — guest RtlVirtualUnwind ABI connection

- Added the ntdll!RtlVirtualUnwind import mapping and a Win32 service path using the process GuestUnwindRegistry.
- The bridge reads the x64 stack arguments (fifth argument CONTEXT*, sixth argument EstablisherFrame*), serializes the Windows SDK x64 CONTEXT layout explicitly, applies the currently supported guest unwind operations, writes the recovered integer/XMM state back to guest memory, and returns the guest language-handler address only for the requested handler type.
- The x64 CONTEXT offsets are based on the Microsoft CONTEXT (x86 64-bit) definition, not the host Rust struct layout. The service verifies that the supplied ImageBase and RUNTIME_FUNCTION guest pointer match the registered guest .pdata record.
- Added a focused regression test for the x64 CONTEXT register offsets, stack arguments, caller RIP/RSP restoration, and establisher-frame output; added import-resolver coverage.
- Commit series: 1fa2bfd, f7c9ae8, 1365240, 2c32ffe, 333241f, 8de936c, edf154d.
- Important limits remain: epilogue/prologue-specific Windows unwinder behavior and ContextPointers are not implemented; the supplied HistoryTable is not consumed; this does not dispatch SEH or MSVC C++ handlers. Existing unwind op coverage is partial. CI for this exact change must pass before the ABI bridge is considered validated, and Block 4 remains open.


### Block 5 — Task 1 validation checkpoint (2026-12-11)

- Added identity-based chunk lookup (`find_iostore_chunk_index` / `read_iostore_chunk_by_id`) so callers can resolve the full FIoChunkId rather than relying only on TOC array positions.
- Focused isolated Rust harness result: workflow run `48826050370`, IoStore test job **PASS** — 13 tests passed, 0 failed. This includes TOC parsing, chunk identity lookup, multi-block reads, partition-boundary reads, truncated/missing partitions, invalid indexes, uncovered ranges and read caps.
- Android unit-test result: workflow run `48826050370`, Android SAF/unit-test job **PASS** — Gradle `:android:app:testDebugUnitTest` completed successfully, including the new partition-layout tests.
- Android ARM64 isolated compile result: workflow run `48826435941`, `rustc --target aarch64-linux-android` compile of the standalone IoStore reader harness **PASS**; the same run's focused Rust tests **PASS** and Android unit tests **PASS**.
- The full translator suite is currently independently blocked by parallel Block 4 edits in `dispatcher.rs` (calls supply 12 arguments to `run_tls_callback_internal`, which now requires 13); a previous full-suite run also showed an unrelated `RtlCompareMemory` resolver test failure. These are not failures in the isolated IoStore reader, and are not changed in this Block 5 task.
- Scope truth: the supplied SurrounDead inventory reported Pak archives but no `.utoc/.ucas` pair. The repository already has bounded Pak v11 primary-index and directory-index probes; no real game container has been provided/re-scanned with those probes. Task 1 implementation and isolated tests are complete, but compatibility with the game's actual archive version remains unverified until its inventory is run against the user's folder.


### Unwind correctness follow-up (2026-12-11)

- Fixed SAVE_NONVOL / SAVE_XMM128 address calculation to use the fixed frame base (FrameRegister - 16*FrameOffset) when a frame register is active, rather than a potentially dynamically adjusted RSP. Added a regression for a changed RSP.
- EstablisherFrame now follows the prologue transition: RSP until UWOP_SET_FPREG has executed, then the frame-register-derived fixed frame base. Added a prologue/body test.
- Language handlers are suppressed while ControlPc is inside the prologue. The parsed language-handler data RVA is retained and exposed as a guest pointer for future SEH dispatch.
- Added a bounded epilogue suffix simulator for common ADD/LEA + POP + RET/JMP forms. Unsupported epilogue sequences fail closed rather than silently applying the wrong prologue unwind recipe. Added an add/pop/ret regression.
- This still does not implement the complete x64 epilogue grammar, version-2 epilogue scopes, ContextPointers, Windows SEH dispatch, or MSVC C++ exception handling. CI for the latest commits is queued; none of these changes are marked validated until the relevant Rust/Android workflows finish.

- Machine-frame unwinding now restores EFLAGS as well as RIP/RSP; the x64 virtual-unwind result carries EstablisherFrame only when defined, leaving the output untouched for epilogue PCs. Added/extended regression coverage.


### Block 4 — MSVC x64 SEH scope-table groundwork (2026-12-11)

- Added a bounded parser for the x64 MSVC `SCOPE_TABLE` format used by `__C_specific_handler`: validates the record count, table byte range, each protected instruction interval, filter funclet RVA, and landing-pad RVA against the owning `RUNTIME_FUNCTION` and image.
- Classifies validated records as filter, finally/cleanup, or catch-all metadata and adds regression coverage for all three forms plus truncation, count-limit, and out-of-function rejection.
- This is deliberately **not** represented as SEH support complete: it does not build `EXCEPTION_RECORD` / `DISPATCHER_CONTEXT`, search frames, call guest filter/finally funclets, continue execution, or perform second-pass unwinding. `__C_specific_handler` remains unresolved until the dispatcher can safely invoke guest funclets with the correct Windows ABI.
- No Block 5 files were changed. The branch CI for the preceding commit was queued; this parser commit must pass the translator and Android workflows before it is treated as validated.


### Block 4 — SEH scope semantics correction (2026-12-11)

- Corrected scope classification: an x64 MSVC scope record with `HandlerAddress == 0` denotes a termination/finally funclet regardless of its `JumpTarget`. A catch-all decision cannot be inferred from the record; it depends on the filter funclet returning `EXCEPTION_EXECUTE_HANDLER`.
- Added ControlPc-to-scope matching that validates the PC against its owning `RUNTIME_FUNCTION` and preserves compiler table order, plus tests for nested/overlapping scopes, finally records and out-of-function PCs.
- This prevents the metadata layer from falsely classifying a cleanup record as a catch-all handler. Guest filter/finally invocation and two-pass SEH dispatch remain unimplemented.


### 2026-12-11 — Block 5 task 2: bounded IoStore reconstruction

- `d0b995c8e09c0e87e6966a61b542f50a6deaf8b5`: added `translator/src/iostore_decode.rs`, a bounded chunk reconstruction stage.
- `44d8f9dd8b9d00b453bf6a963097aafdaed2e7d1`: added each overlap's source offset inside its decompressed block to the reader payload.
- `9170c3d07da58d65b0efe46a8d511b9862618b56`: registered the decoder module.
- `4e4a9c02868a9dad8b21c4f3f468bc0d2e6751af`: included decoder unit tests in the isolated IoStore harness.
- `c80e6fd076faee628a571c0796e2125937819fb6`: added decoder and harness paths to focused workflow triggers.
- `6d6415af6be9f205f976f47a2704a2952dab4d88` and `e36e8440104ab7902c871e015e05f351d1fb271a`: hardened compressed/uncompressed size validation, byte accounting, and regression cases.
- `23576754938c61f1154d4512b0f54d2544d981e0`: added the decoder and harness paths to pull-request workflow triggers.
- Implemented only the implicit `None` codec. Oodle/Zlib/Gzip/LZ4/Zstd and all other named codecs return an explicit unsupported-codec error; encrypted containers return an explicit encrypted-container error. No keys or decompression implementation were fabricated.
- Tests authored: uncompressed multi-block reconstruction, encrypted rejection, named/unknown codec rejection, descriptor-size mismatch, block coverage gaps, and output caps.
- CI for `e36e8440104ab7902c871e015e05f351d1fb271a` was observed queued (run `48830360027`, IoStore focused checks); no pass is claimed yet.
- This work does not validate real game resources. The supplied package inventory had no `.utoc/.ucas`, so the actual `.pak` path remains a separate requirement.

**Next Block 5 task:** inspect the existing Pak reader/probe and real package metadata; add a bounded, testable resource-processing path for the actual Pak format without changing the parallel Block 4/runtime integration work. Keep unsupported encryption/compression fail-closed.

## Executable startup now consumes the loaded process unwind registry (2026-12-11)

Added `GuestProgram::run_executable_entry_point_with_loaded_runtime` and the execution-layer wrapper `run_loaded_executable_entry_point`. They pass the exact `GuestUnwindRegistry` produced by dependency-closure preflight into the dispatcher's Win32 service-call path, alongside the process service table, guest DLL registry, VM/heap managers, and the active thread's TEB-derived GS base. Regression tests exercise a minimal EXE entry point returning through the Windows x64 startup frame and verify LastError synchronization.

This closes an API wiring gap only. The dispatcher still executes its bounded interpreter subset; the ARM64 translation cache is not executed, and this does not implement SEH/C++ exception dispatch or demonstrate original game startup. CI must pass before considering this integration validated.


### Block 5 — Task 3: cross-validation of Pak v11 directory entries (2026-12-11)

- Extended the bounded full-directory-index parser to cross-check every live entry offset against the primary index's encoded-entry byte range. An offset at or beyond the encoded-entry size is rejected; negative values remain rejected except Unreal's explicit deleted-entry sentinel.
- The parser now counts live encoded entries separately from deleted records and checks the live count against the primary index's declared entry count before presenting paths.
- Added regression tests for an in-range offset, an offset exactly at the upper bound, a mismatched live-entry count, and deleted-entry accounting.
- The Android inspection path now supplies the primary index's encoded-entry size and declared count to the directory parser, so the validation is applied to actual SAF reads rather than tests alone.
- This remains metadata validation only: FPakEntry serialization, payload reads, decompression, extraction and VFS mounting are not implemented. Oodle remains unsupported and encrypted indexes remain blocked.
- CI for the commits below must pass before this task is marked validated.
- Commits: `8cd95439bc53eb48791bf4fdac675eac023cd16b` (parser), `9b408f911a68b11e2ab22d58960da340609c6017` (tests).
- Next: inspect and implement a bounded FPakEntry metadata decoder only against verified version-11 serialization rules; do not infer record layout from offsets alone.


### 2026-12-11 — complete import-closure preflight before guest mapping

- Commit `ae34d800eb20bd3c9d79fb3f4bfda2e84a5f7583` introduced preflight resolution for every module's normal and delay-load imports after all supplied DLL export tables are registered, but before the first guest image is mapped.
- Commit `af0a57f4d9b9076604bc9b2c8f1bd459ba999061` extracted the per-module check and added tests for a supported Win32 service, an unresolved MSVC C++ exception import, and a symbol supplied by a registered guest DLL.
- Commit `d4c8605fbb018392257f5f1ffc2219b01e6fe62b` corrected the test export-table value types and removed a duplicate import declaration.
- The preflight follows the loader's existing resolution precedence: checked Win32 bridge first, then exports from the supplied guest DLL closure. It does not create stubs, resolve API-set contracts that are not already represented by the current loader, implement missing MSVC runtime exports, or prove that the original game dependency set is complete.
- Push CI for `d4c8605f`: Android JNI/translator tests, native ARM64 research checks, and x64 inspector checks were all **queued** at the time of this entry. No tests are claimed passed.
- This is an earlier-failure/transaction-safety improvement, not proof of game startup. Next: obtain completed CI evidence, then extend the exception runtime beyond metadata parsing into a real bounded dispatch contract without faking guest handler execution.


### 2026-12-11 — per-module import coverage report

- Commits `384ec690c1fa043b805981f15e83dcc6629aa3f9` and `110c63c32ca6876eaf2b8afea1dc87a8c7686779` add a reusable `GuestModuleImportAudit` for normal and delay-load imports.
- Each module report separates imports covered by checked Win32 services, imports resolved from registered guest DLL exports, and unresolved imports. It records normal/delay counts and exposes `is_complete()` / `total_imports()`.
- The report is non-binding and does not modify IATs, map images, or create API stubs. The new test combines one Win32 API, one registered guest-DLL export and one missing MSVC exception-runtime export, and asserts that the delay import remains visible as unresolved.
- CI for commit `110c63c3`: Android JNI/translator tests and native research checks were **queued** at last inspection. No pass is claimed.
- This improves visibility of the module import surface, but it does not reduce the underlying missing API count or implement C++ exceptions. Next: complete CI and then use this report against the actual EXE/DLL set when those binaries are available to the runtime loader.

- Follow-up commit `e16579a04aed58e0e7013fa19577fb2e2634201f` wires the loader's pre-map validation through the full per-module report, preserving the separate normal/delay counts and classifying every import before the first mapping. Its CI runs (Android JNI/translator, native ARM64 research, x64 inspector) were queued at last check.


### Block 5 — Task 4: bounded Pak v11 encoded FPakEntry decoder (2026-12-11)

- Added `PakEncodedEntryProbe.kt` to decode one bit-packed v11 encoded-entry record at a checked directory-index offset. It interprets the 32-bit flag word, optional explicit compression-block size, 32/64-bit offset and sizes, implicit stored-size rule for method 0, encrypted state, block count, and optional per-block compressed lengths.
- The parser validates method indexes against the footer method count, record and archive bounds, positive sizes, block-count consistency, compressed-block length totals when serialized, and arithmetic overflow. It reads metadata only; it does not read payload bytes, decrypt, decompress, or extract assets.
- Added six synthetic Kotlin tests covering stored entries, compressed single/multi-block records, encrypted block lengths, explicit block-size encoding, unsupported codec indexes, truncation, and archive bounds.
- Fixed Task 3's Android inspection connection: the directory-index inspector now receives the primary index's encoded-entry byte size and declared entry count, and the primary-index caller passes both values. Previously those values were referenced without being parameters, leaving the integration incomplete.
- Commits: `52e9348fbb9cd56a9cd3356ab0aaf70734c58c80` (decoder), `e1f7d8d629e1e61bbc06fe50811d20d023894dbe` (tests), `81b7e6d000208e492b6f1e608f1d599c0df1f2f7` (directory inspector bounds), `38a09166e41b990a87f4a3993df84bc5fa4790c3` (primary-index call site), `ac9550d8f8797cce58a20d399bf05accef795eae` (overflow guard).
- The workflows triggered by the first decoder commit were still in progress at last inspection (Android/JNI run `48863135575`, IoStore focused run `48863135233`, plus native/inspector workflows). Those runs predate the subsequent test and integration commits; they are not evidence that the final Task 4 revision passed. Final validation remains pending.
- Format evidence: the v11 encoded-entry flag/field order is based on the byte-level v11 specification in go-unrealpak, cross-checked against UE Pak entry field documentation. This parser intentionally does not decode classic inline local-file headers or any payload.
- Next: connect the decoder to the existing directory-index entry offsets and bounded primary-index encoded-entry bytes, then validate against real v11 archive metadata before any payload reader is attempted.



### 2026-12-11 — bounded x64 register PUSH/POP translation (Block 4)

- Commit `b49298c2a3576812666f2cc13175dc7fd3d5e36b` adds function-subset lowering for register-only 64-bit `PUSH` and `POP` to AArch64 guest-stack loads/stores.
- Handles the x64 `PUSH RSP` rule (stores the pre-decrement RSP value) and `POP RSP` rule (the popped value replaces RSP, with no post-load increment).
- Adds exact AArch64 encoding tests for RAX/RSP/R9 forms and fail-closed tests for memory operands, immediate PUSH and 16-bit PUSH.
- This does not implement PUSH/POP memory/immediate forms, the complete x64 stack instruction family, a translated-code executor, or a working process runtime. It is a bounded translator increment only.
- Validation: source/tests were added; no workflow run was returned for this push at the time of recording. Do not mark CI passed until a run executes successfully.
- Next: extend bounded stack/control-flow lowering only where the guest stack mapping and ABI semantics are explicit, then run host tests and Android ARM64 compilation.


### 2026-12-11 — bounded x64 epilogue stack forms (Block 4)

- Commit `e2c0434c586539fc812af83498a0a02d26f746c0` adds `LEAVE` lowering and bounded `RET imm16` lowering.
- `LEAVE` is lowered as MOV RSP,RBP; POP RBP. `RET imm16` loads the return target, applies the exact 8-byte return plus immediate stack discard, and branches through reserved X16. Immediate adjustments beyond AArch64 imm12 are rejected.
- Added exact-word tests for `LEAVE; RET 16` and a rejection test for an oversized stack adjustment. These extend the prior register PUSH/POP cases; they do not establish general x64 stack execution.
- Validation remains pending: no CI success is claimed. The repository branch was concurrently advanced by another project task; changes were rebased by refetching the latest file and writing only the Block 4 translator file.
- Next: inspect and verify emitted instruction semantics and obtain host/Android ARM64 CI results before expanding coverage.


### Block 5 — Task 5: connect directory offsets to bounded FPakEntry metadata (2026-12-11)

- The primary-index parser now retains the encoded-entry byte blob after validating its declared length and the primary index SHA-1. The blob is already capped by the existing 1 MiB primary-index read limit.
- The directory-index parser now retains a bounded sample of (path, encoded offset) references and passes those offsets into PakEncodedEntryProbe. It rejects the directory-index result if any sampled live record cannot be decoded or if its metadata points outside the PAK archive.
- The live SAF inspection call now supplies the encoded-entry blob, footer compression-method count, and archive size. The inspection output reports bounded metadata for up to 12 sample entries (stored size, uncompressed size, method index, block count and encrypted flag); no file payload is read.
- Added two directory-index integration tests for valid two-entry decoding and malformed entry rejection, and strengthened the primary-index test to assert that the encoded-entry bytes are retained.
- Commits: 89d464d96cf4bc072854d3a5900c00072c24af1a (retain encoded blob), 404bf3124d446a8e5c125ae3764955a6de596e67 (directory offset audit), 6d1e2fd070539c47a073fd3f6bde5352a1345f33 (integration tests), 1c0b9949e9745fe7f73e7005c72557a1b0e56c4c (primary-index assertion).
- CI for the final commits has not yet returned a run at the time of this log entry. The work is source-complete but not test-validated; real SurrounDead PAK validation is also still outstanding.
- Next: execute the focused Android unit tests, resolve any compile/test failures, then check real PAK index metadata before moving toward a bounded payload reader. Oodle, encrypted PAK support, extraction and VFS mounting remain out of scope.


### 2026-12-11 — sign-extended immediate PUSH lowering (Block 4)

- Commits `195ea76da4d02dd5ab619ac68486d7372153e78f` and `6aa85dee4aef86a287f036b5801dfc3ac1e4f2d2` add lowering for x64 `PUSH imm8` and `PUSH imm32` forms.
- Both forms sign-extend to the architectural 64-bit stack slot, materialize the full value in reserved X16, decrement guest RSP (X4), and store the slot.
- Regression tests cover negative imm8 (-1) and positive imm32 (0x12345678), including exact emitted instruction words.
- This extends the previously implemented register PUSH/POP and LEAVE/RET forms. It does not yet implement memory PUSH/POP, a full x64 ABI, or execution of generated ARM64 code.
- Validation: source changes and tests are committed; CI status must be checked independently. No test pass is claimed here.


- Follow-up commit `67b2b66b7a18ff3fb247cfac58cc1d6ebab4183c` removes an unnecessary limitation in `RET imm16`: the full x86 16-bit cleanup range is now represented by up to two AArch64 ADD-immediate instructions (high shifted part and low part). A regression test covers the maximum immediate, including the additional 8-byte return-address pop. This is still bounded instruction lowering, not full guest execution.


### 2026-12-11 — Block 4 regression corrections

- Fixed a stale translator test that still expected `PUSH imm8` to be rejected after the immediate form had been implemented. The test now rejects only unsupported memory/16-bit forms and explicitly asserts that `PUSH imm8` translates.
- Corrected an architectural semantic error in register `PUSH RSP`: x86-64 pushes the value of RSP from before the decrement. The lowering now snapshots guest RSP into reserved X16, decrements X4, then stores the snapshot. The exact-word regression test checks this ordering.
- These are correctness fixes to the existing bounded translator, not an expansion of runtime capability. The ARM64 code executor, full x64 instruction coverage, and original game startup remain unimplemented/unverified.
- Commits: `32c24bd2cd4e0d15aa645f38cbc381f7170cfffe` (stale test correction), `498aea3e8dc381033d1ff05372e81e2237e4049f` (PUSH RSP semantics).
- Validation: changes are committed; CI/test execution must be checked on the latest branch head. No pass is claimed until the corresponding jobs finish successfully.

- Follow-up regression coverage in `087e2ca06a91d29cd2528901a0dcb140b3392a37` now checks positive `PUSH imm8` and negative `PUSH imm32` sign-extension, in addition to the existing negative imm8 and positive imm32 cases.


### 2026-12-11 — First executable translated-AArch64 path

- Added an isolated AArch64 CPU backend using Unicorn's ARM64 engine alongside the existing x64 engine. It restores X0–X15, X30/LR, NZCV and PC, supports bounded instruction/time execution, W^X code mappings, permission-checked lazy guest-page mapping, and write-back of guest-writable pages.
- Enabled Unicorn's `arch_aarch64` build feature in the isolated GPL-2.0 backend crate. The GPL component remains separated from the translator/runtime crate.
- Connected `translate_x64_function_subset` to the AArch64 CPU engine through `execute_translated_x64_function_arm64` and a C ABI entry point, `surroundead_runtime_execute_translated_arm64`. State is committed only after successful execution.
- The execution bridge currently accepts a bounded self-contained x64 function ending in plain `RET`; it maps x64 GPRs to X0–X15, uses X30 as a private translated-block return sentinel, then reads the actual guest return address from guest RSP and commits the x64 RSP/RIP result. Guest data accesses are serviced by the existing sparse, permission-checked `GuestMemory`.
- Added end-to-end tests for translated `mov eax,42; ret` register/return-state execution and `mov [rcx],rax; ret` guest-memory write-back, plus backend AArch64 instruction execution and invalid execution-range rejection.
- This is **an actual AArch64 instruction execution backend**, but it is currently Unicorn-emulated AArch64, not a native host JIT. It is a bounded translated-function execution path, not a complete x64 process dispatcher: unsupported x64 instructions, cross-block control flow, calls/import thunks, full Windows exception delivery, and SurrounDead's real EXE startup remain outside this implementation.
- Commits: `d9375b7` (AArch64 backend), `10d44c5` (enable ARM64 engine), `193652d` (translator/runtime bridge), `9b669a9` (register/return integration test), `751a8a3` (guest memory write-back test).
- Validation: CI jobs were queued/running at the time of this entry. No tests are declared passed until the latest run completes successfully.

- Follow-up correctness tests now execute a translated conditional branch and verify x64 ZF/CF restoration. In particular, x86 CF is the inverse of AArch64 C after SUBS/CMP; the bridge now handles that inversion and preserves unmodeled PF/AF bits.
- CI caught four compile errors in TLS callback wrappers after the unwind-registry parameter was introduced. Fixed all four call sites and forwarded the optional registry into the internal dispatcher in `11d8224b384cb3252b382cdd736ed3f02cfa01f1`.
- The isolated Unicorn backend CI completed successfully after enabling `arch_aarch64`: both Android ARM64 cross-compilation and backend tests passed on commit `10d44c5a62a71b2d9158045d8153aa2f009225d8`. Translator integration tests and the latest full build remain pending; the earlier inspector run failed on the TLS-wrapper compile error described above.

- Added a translated conditional-branch integration test for `CMP/JE` and x64 ZF/CF restoration (`c8f6a9c`), plus a stable C ABI fallback returning backend-unavailable when the optional CPU feature is disabled (`be77d25`).


### 2026-12-11 — opt-in ARM64 translated-function execution through GuestProgram (Block 4)

- Commit `3e89e56451de77470a9b587eb52b83056beb1473` adds `GuestProgram::run_translated_function_arm64` behind the existing `unicorn-backend` feature.
- The dispatcher now offers a real execution entry that validates the current RIP against its registered executable region, bounds the caller-supplied function length to that region, copies the active guest CPU state into the translated executor, and commits registers/RIP/flags/vector state only after successful translated execution.
- The path returns the actual guest RET target and translated instruction count. It does not silently fall back to the interpreter.
- Added a dispatcher-level integration test for `mov eax,42; ret`, checking RAX, RSP, RIP and the external return target.
- This is still a caller-bounded single-function opt-in, not automatic dispatch of arbitrary basic blocks: callers must provide the exact function length, functions must end in a plain RET, and unsupported x64 instructions fail closed. Calls/import bridges, conditional cross-block chaining, SEH/C++ exception delivery, and original EXE startup remain unresolved.
- Validation: source/test committed; no workflow run was returned for this commit at first inspection. Do not claim the dispatcher integration test or full translator CI passed until a corresponding run completes.


### 2026-12-11 — translated internal branch-chain execution through GuestProgram (Block 4)

- Extended `execute_translated_x64_function_arm64` to accept a bounded function whose final instruction is either a plain `RET` or an internal direct unconditional `JMP`; the translator still validates that every direct branch target lands on an instruction boundary inside the supplied function bytes.
- Conditional direct branches and internal unconditional branches can now be followed by the ARM64 engine within the same translated function. Execution remains bounded by the existing guest-instruction and host-time budgets, and the path still fails closed on unsupported x64 instructions.
- Added executor and dispatcher integration tests for a `JE -> internal JMP -> RET` chain, including guest return-address/RSP handling. Corrected the reported count assertion to reflect all decoded instructions in the translated function, including an unreachable instruction.
- Updated dispatcher module/API documentation to distinguish the interpreter-backed default process path from the explicit translated-function entry.
- Commits: `dc18719588c44dde9ae1d2363e8012f8b0fac732` (terminal internal-JMP acceptance), `c7fac288e27a6518ea2b417ef66002afc592058b` (executor regression), `2d5582e6fe0c5446b71c30524adad3776f12c80c` (dispatcher regression), `d7b86d19790d5e5e8fa171b6271a5fd3919a52d7` and `6519cc900844e71d1fa8b17d96036f92c461a0a0` (assertion correction), `4b0b2588adf8fe5a1f8d2921dfdd0575b2ea2b6f` (dispatcher docs).
- Validation: CI runs for earlier commits in this sequence were still in progress at last check; the native research workflow also showed an unrelated focused IoStore test failure. The latest test assertions/docs commits did not yet have their own workflow runs. No pass is claimed for the new dispatcher tests.
- Scope boundary: this completes the opt-in, single-function dispatcher connection for internal direct branch chains. It does **not** implement external branch exits, automatic basic-block chaining/cache dispatch, guest CALL/import thunks, arbitrary x64 instruction coverage, SEH/C++ exception delivery, or original SurrounDead EXE startup. These remain Block 4 work.

- Follow-up from the first CI log: fixed the dispatcher test's return slot so it lies inside the mapped guest stack (RSP starts at the final mapped 8-byte slot), and changed the conditional-branch regression to the currently supported register-register `CMP` form. Also removed duplicated test attributes and restored the missing test attributes on the translated guest-memory write-back case.
- Fresh CI was queued for the translator changes at commits `b16ab189aa7963436b2651498d80d276555db32d` and `ac58a9fec54694b7f2cab24a59db94b57b1de899` (Android JNI/translator, x64 inspector, native research). The older CI run exposed unrelated existing failures in PUSH/POP expected encodings, SEH scope-table truncation, import-audit ordering, and IoStore block-size error classification; those files are outside this dispatcher integration change and were not modified here.


### 2026-12-11 — bounded translated-function cache wired into dispatcher (Block 4)

- Added `TranslatedFunctionCache` alongside the existing basic-block metadata cache. It retains exact source bytes and translated ARM64 bytes, compares source bytes before reuse, and is bounded to 128 entries / 8 MiB of generated code. Cache insertion failure is non-fatal; the function still executes uncached.
- Wired `GuestProgram::run_translated_function_arm64` to reuse cached translations and execute the cached ARM64 bytes through the same permission-checked AArch64 backend. Added a cache-reuse dispatcher test and cache tests for exact-source validation, replacement of stale code, eviction limits, and range invalidation.
- Split translation from execution with an internal helper so the dispatcher can execute cached translated bytes without re-decoding/retranslating the function on each call.
- Commits: `8f90182abc07c61b51f36c9b0e7ab5f4bf8d6568` (cache), `6f0592de0e0b06fd62a9a18c23f54bfce2ae3870` (cache tests), `5f2018977ee39747c0da3dbf6f96b59a2392d761` (translation/execution split), `c091fa5e57646cf4c1a8a3bafcfeeee8dbeab170` (dispatcher cache wiring), `3904330adc7fddd7059cdf9108bc1414346166a2` (dispatcher reuse test), `f7dad71756b2d168dfe3281a4c24ebc8df7dd4d6` (cache docs).
- Validation: source and regression tests are committed. GitHub Actions jobs for earlier commits remain queued/in progress; the most recent cache-related commits did not yet return CI runs at the time of this entry. Do not claim the cache tests or the overall translator suite passed until CI completes.
- Scope boundary: this cache is for caller-delimited functions and exact source bytes. It is not yet the automatic basic-block cache/dispatcher for the full EXE, does not chain external branch exits or guest calls, and does not solve import thunks, SEH/C++ exceptions, or original game startup.


### 2026-12-11 — immediate CMP support in bounded ARM64 functions (Block 4)

- Extended the fail-closed x64 translator to accept register/immediate CMP forms for 32-bit and 64-bit GPRs, including sign-extended imm8 and sign-extended imm32 encodings. The immediate is materialized in reserved X16/W16 and compared with SUBS to the zero register, preserving the guest operand while producing NZCV for supported conditional branches.
- Added translation regressions for positive imm8, negative imm8 at both widths, and full imm32; added a GuestProgram ARM64-dispatch regression that exercises both taken and not-taken JE paths from the same cached function bytes.
- Commits: 2a11003f9e1c9aeac50a51d9a96093bbb743fe27 (CMP immediate implementation), ca0e7ae80ff70d417aa3a2a78aeec983b1eedec8 (encoding expectation correction), c8855d76e370d263fa3e3f37b493cf98b192c8e4 (dispatcher branch-path regression).
- Validation: source changes are committed. No GitHub Actions run was returned for the latest commit when checked, so the new tests are not yet verified as passing. Earlier native translator CI was failing on five pre-existing assertions (two ARM64 PUSH/POP encoding expectations, SEH scope-table truncation, IoStore block-size classification, and import-audit ordering); none of those unrelated files were changed in this task.
- Scope boundary: this extends the existing caller-bounded, RET-terminated execution path; it does not add automatic process dispatch, external branch chaining, guest CALL/import thunks, or Windows exception handling.


### 2026-12-11 — immediate TEST support in bounded ARM64 functions (Block 4)

- Extended the bounded x64 translator to accept register/immediate TEST forms for 32-bit and 64-bit GPRs, including imm8/imm32 extension according to operand width. The lowering materializes the immediate in reserved X16/W16 and uses ANDS to the zero register, reproducing the defined ZF/SF and cleared CF/OF without modifying the guest operand.
- Added encoding regressions for positive and negative immediates at both widths and a dispatcher-level test that executes both zero and nonzero TEST outcomes through the cached ARM64 function path.
- Commits: 20dbae7bf433962595805c407ae944fb38e968cd (translator and encoding tests), 924212a694cc903dfbe5c82872292d33d46ff657 (dispatcher path tests).
- Validation: implementation and tests are committed. GitHub Actions for the preceding CMP work were still queued when inspected; the TEST changes require their own CI run and are not yet verified as passing.
- Scope boundary: still caller-bounded functions that terminate in RET or a verified internal branch path to RET. Automatic process-wide dispatch, external calls/imports, broad x64 coverage and SEH/C++ exception delivery remain out of scope.
