# Translation and execution readiness gate

## Current status

The Rust translator is a fail-closed instruction-conversion prototype. It is not an x64 execution engine, not a Windows compatibility layer, and not a playable game runtime.

The bounded function translator currently accepts only its implemented instruction subset. Direct branches must target decoded instruction boundaries inside the supplied byte range. A bounded block must end in a zero-operand RET or an unconditional internal JMP; empty input and fall-through are rejected.

## What is implemented

- Decoding x86-64 instructions with iced-x86.
- Encoding a deliberately limited AArch64 subset.
- Rewriting supported direct internal JMP/Jcc targets after destination offsets are known.
- Rewriting selected RIP-relative LEA/MOV operations when the caller supplies an already-rebased target address.
- Rejecting unsupported opcodes, operand forms, branch destinations, and out-of-range AArch64 branches.

## What is not implemented

- A dispatcher that executes translated blocks and transfers control between them.
- A complete x64 guest register context with correct preservation and synchronization across every translated block.
- A guest x64 stack implementation integrated with CALL, RET, stack arguments, shadow space, and Windows x64 calling conventions.
- Indirect calls/jumps, external call thunks, exception/unwind dispatch, TLS setup/callback execution, and thread-local state.
- A complete Windows API compatibility layer. An import registry containing ARM64 function addresses does not make those functions callable under the Windows x64 ABI.
- DirectX/DXGI/D3D to Vulkan translation, shader conversion, audio, input, and window/surface lifecycle.
- A complete instruction decoder/recompiler coverage strategy for the game's executable code.
- Execution of the game's actual PE image on Android.

## Required gates before any game-code execution

1. **Instruction semantics:** differential tests compare x64 reference behavior with translated ARM64 behavior for every supported instruction and flag condition.
2. **Control-flow closure:** every reachable branch/call target is mapped to a translated block or an explicitly implemented bridge; no target may fall into unowned memory.
3. **Guest state:** all x64 GPRs, RFLAGS, RIP, and guest RSP semantics survive block transitions exactly.
4. **ABI boundary:** Windows x64 arguments, return values, volatile/nonvolatile registers, stack alignment, shadow space, and error state are translated through verified ARM64 thunks.
5. **Memory model:** guest address translation, page permissions, faults, and executable-code invalidation are defined and tested.
6. **PE loader lifecycle:** imports, delay imports, relocations, TLS, unwind metadata, and process initialization are complete before entry-point execution.
7. **Platform services:** filesystem, synchronization, threads, clocks, networking, audio, input, and graphics calls have tested implementations or explicit unsupported behavior.
8. **Device validation:** the actual game package is tested on the target Android device, with crash logs, memory use, frame pacing, thermal behavior, and sustained gameplay measured.

## Release rule

Do not label an APK as a port or playable build unless it launches the actual game content, reaches interactive gameplay, and passes repeatable device tests. A package inspector, runtime probe, loader test, or translator test APK is diagnostic only.
