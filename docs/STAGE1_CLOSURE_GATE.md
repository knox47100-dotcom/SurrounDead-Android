# Stage 1 — Windows x64 loader closure gate

Status: **OPEN — not certified complete**  
Branch: work/pe-api-bridge-audit  
Scope: Windows x64 process/loader services required by the original SurrounDead Shipping executable. This document is an acceptance gate, not a claim that the features below already exist.

## Ground rules

- Guest addresses are integer virtual addresses. Never cast them to Android host pointers.
- Unsupported imports, PE features, unwind opcodes, and exception paths must fail closed; never bind fake addresses or silently skip them.
- Map images and resolve dependencies transactionally. A failed load must leave no partial mappings, registry entries, TLS blocks, TEB slots, or reference counts.
- Do not mark a feature complete from a parser-only test. Require integration tests that exercise actual guest-memory and dispatcher paths.
- Keep the user's game folder external and read-only. Android SAF-backed reads must be the only source of game binaries at runtime.
- Do not begin Stage 2 until all seven gates pass. An external blocker does not equal completion.

## Gate 1 — Dependency graph and PE/DLL loader

Already present: bounded PE32+ mapping/relocations; normal and delay import inventory; page mapping with rollback; export parsing; name/ordinal/forwarder registry; API-set v6 parsing and PEB-backed resolution; normal/delay IAT binding for already-registered modules.

Required to close:
- Discover dependencies from normal and delay imports recursively, normalize Windows module names, resolve API-set contracts, and detect cycles.
- Define deterministic Windows-compatible search policy using the guest application directory and explicitly approved system-runtime set; do not search arbitrary Android paths.
- Read DLL bytes through the Android SAF-backed random-access provider without copying the whole game directory.
- Map each dependency, register exports/entry point, relocation, TLS and unwind metadata, then bind imports.
- Commit the graph only after every dependency succeeds; on any error roll back every mapping and registry insertion in reverse dependency order.
- Track module state and references; reject duplicate base/name collisions and invalid unload order.
- Test missing DLL, missing symbol, forwarder chain, API-set alias, dependency cycle, duplicate module, relocation failure, mapping collision, and rollback after failures at every stage.

Current blocker: no original EXE/DLL bytes are available in this repository execution environment, so the real dependency graph and required imports cannot be enumerated or tested here.

## Gate 2 — Callable dynamic loader APIs

Already present: registry helpers for module-handle lookup and GetProcAddress-style name/ordinal resolution from checked guest memory; bounded export forwarders.

Required to close:
- Add real guest-call thunks for GetModuleHandleA/W, GetProcAddress, LoadLibraryA/W, LoadLibraryExA/W, FreeLibrary, and required error reporting.
- Decode guest strings with bounded ANSI/UTF-16 readers; validate pointer/ordinal form and Windows argument registers/stack.
- Connect LoadLibrary to Gate 1's transactional dependency loader; connect FreeLibrary to reference counting and safe unload.
- Make thunks callable from the dispatcher, TLS callbacks, and DllMain with correct LastError behavior and guest return values.
- Test calls from guest code, invalid pointers, ordinal lookup, forwarded exports, repeated load/free, failed load rollback, and reentrant loader calls.

Current limitation: registry lookup helpers are not callable Win32 loader services. No dynamic LoadLibrary implementation exists.

## Gate 3 — Process/thread lifecycle, TLS and DllMain

Already present: bounded guest PEB/API-set mapping, TEB/TLS-vector memory model, static TLS templates and per-thread blocks, explicit callback and DllMain dispatch with guest GS base.

Required to close:
- Add a single lifecycle coordinator that owns process attach, thread attach, thread detach, process detach and module unload order.
- For process attach, initialize dependency modules before dependents; run TLS callbacks and DllMain in Windows-compatible order; treat DllMain FALSE as load failure.
- For thread attach/detach, attach/detach each loaded module's TLS block, publish/clear TEB TLS vector slots, and dispatch notifications in Windows-compatible order.
- On every failure, undo only completed operations in safe reverse order and restore thread/registry/memory state.
- Prevent loader-lock reentrancy/deadlocks or explicitly fail unsupported reentrant operations.
- Keep LastError and per-thread GS/TEB context consistent across every callback.
- Test multi-module dependency order, multiple threads, callback failure, DllMain FALSE, partial attach rollback, thread teardown, repeated attach/detach, and module unload with live references.

Current limitation: callbacks are caller-driven and not orchestrated automatically. Guest GS is passed explicitly to the interpreter; no host GS register context switch or real scheduler exists.

## Gate 4 — GS/TEB execution integration

Already present: GS-relative interpreter memory path with explicit guest TEB base, TEB self/stack/client ID/TLS/LastError/PEB fields, and dispatcher/callback variants accepting GS base.

Required to close:
- Make every guest execution entry point obtain the GS base from the active guest thread automatically; no caller may accidentally omit it.
- Switch the active guest TEB context on guest thread scheduling and restore it on return/preemption.
- Synchronize LastError with the TEB at Win32 call boundaries.
- Validate all GS-prefixed addressing modes required by actual executable code, including operand widths and address-size behavior.
- Model required TEB fields discovered from actual imports/disassembly; do not assume the minimal structure is enough.
- Test thread switches and callback nesting with distinct TEB values.

Current limitation: there is no guest scheduler and no host GS integration. The current explicit-base path is a useful interpreter bridge, not complete Windows GS semantics.

## Gate 5 — Chained unwind and complete x64 unwind execution

Already present: .pdata/UNWIND_INFO validation, integer and SIMD save restoration, machine-frame support, bounded multi-frame walk, handler metadata lookup.

Required to close:
- Execute validated CHAININFO records in the correct Windows x64 order, with cycle/depth bounds and exact function-table membership.
- Correctly handle partial prologs using the control PC and epilog scopes for supported UNWIND_INFO versions.
- Validate all unwind opcode semantics, slot counts, frame-register rules and machine-frame stack bounds.
- Register/unregister function tables with module lifecycle and remove them transactionally on unload.
- Test chained records, nested chains, chain cycles, partial prologs, epilog boundaries, malformed metadata, stack bounds, and SIMD preservation.

Current limitation: chained records are validated but unwind_one_frame explicitly rejects them. The bounded stack walker is not Windows RtlVirtualUnwind.

## Gate 6 — SEH, VEH and language-specific exception dispatch

Already present: lookup of validated EHANDLER/UHANDLER metadata and unwind primitives.

Required to close:
- Define guest EXCEPTION_RECORD, CONTEXT, DISPATCHER_CONTEXT and exception flags with correct x64 layout/alignment.
- Implement first-chance vectored exception handlers, frame-based language-handler search, unwind phase, termination handlers, and continuation semantics.
- Invoke guest language handlers through the dispatcher with correct Windows x64 ABI and GS/TEB context.
- Support required MSVC C/C++ personality routines and CRT exception helpers only after their exact imports/behavior are identified; unsupported personalities must fail explicitly.
- Preserve nonvolatile GPR/XMM state and enforce bounded handler/recursion budgets.
- Test handled/unhandled exceptions, nested exceptions, continue-execution, continue-search, unwind termination, invalid handler pointers, and exception during exception dispatch.

Current limitation: handlers are discovered but never executed. There is no complete SEH/VEH or C++ exception runtime.

## Gate 7 — Real SurrounDead validation and integrated proof

Required to close:
- Read the original EXE and all dependent DLLs from the user's external SAF folder, without modifying them.
- Produce a machine-readable import/dependency report and verify every dependency/symbol is accounted for by a real guest DLL or a tested Win32 service.
- Register real PE TLS and unwind metadata for each image.
- Execute guest entry/initialization code only after Gates 1–6 pass; record every unsupported instruction/API/exception path.
- Demonstrate startup progressing through the real executable without fabricated success states.
- Capture reproducible logs for loader order, module bases, IAT bindings, TLS callbacks, DllMain notifications, exception paths and rollback.
- Only after the real executable reaches a stable engine startup boundary may the project claim Stage 1 complete.

Current blocker: original game files are on the user's Android device and are not mounted in this GitHub execution environment. Static metadata from the user's earlier inventory is not a substitute for byte-level validation.

## CI and release policy

CI success proves compilation and the tests actually run by that workflow; it does not prove compatibility with SurrounDead. Every code increment must run host translator tests and Android ARM64 compile checks. Do not create diagnostic APKs. Do not merge the draft PR or change the project's target architecture without the user's approval.

## Exit decision

Stage 1 may be marked COMPLETE only when Gates 1–6 are implemented and tested and Gate 7 demonstrates the original SurrounDead binary executing through the Windows loader startup path. Until then the truthful status is OPEN. Stage 2 (CPU x64→ARM64 expansion) remains blocked by this gate.
