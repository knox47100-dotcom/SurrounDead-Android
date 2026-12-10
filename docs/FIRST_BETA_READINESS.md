# First beta readiness — SurrounDead Android

Date: 2026-12-10
Branch: `work/pe-api-bridge-audit`
Status: **blocked — no playable beta build exists**

## Beta definition

The first beta means the original SurrounDead title starts from the dedicated Android APK, reaches its real title/menu, loads a real world, accepts touch input, and completes a short gameplay/save/reload smoke test on the POCO C71. A diagnostic screen, package scanner, empty Unreal shell, mock menu, or asset browser is not a beta.

The requested APK target (<300 MB) and external read-only game-data folder remain goals, not achieved properties.

## Verified project facts

- The supplied game folder was reported to contain Windows x86-64 EXE/DLL files and Pak files.
- No Unreal project source tree (`.uproject`, `.uplugin`, `Source/`, `Build.cs`, `Target.cs`) or Android-cooked native libraries were found in the user's inventory.
- The repository contains an Android SAF folder-access foundation, PE metadata inspection, a limited x64 instruction translation experiment, resource/graphics policy planners and synthetic Pak-footer parsers.
- It does not contain an Unreal Engine runtime, complete Windows compatibility layer, complete x64-to-ARM64 translator, DirectX 12 renderer, audio/input integration, Pak index/VFS implementation or game startup path.
- No actual Pak footer has been verified against the user's two game Pak files in this session.
- The local execution environment has Java and Python but no `cargo`, `rustc`, `rustfmt` or Gradle executable. No local Rust/Android build can be truthfully reported.

## Current CI evidence

Latest inspected run for current branch tip `984980a19d3dba4ac67e40fd0be52afc91663e28`:

- GitHub Actions run: `48620830599` (Native port research checks, PR #2).
- Both jobs failed before exposing logs or steps:
  - Unreal package inspector job `149418316529`
  - Rust translator job `149418317949`
- Both returned `logs_url: null` and `steps: null`.
- Therefore no Python, Cargo, formatting, test or compile command is evidenced as having run. This is a runner/startup failure, not a compiler diagnostic. Do not label source as passing or failing compilation from this run.
- PR #2 remains draft and unmerged.

## Two Unreal paths — keep them distinct

### Path A: genuine Android Unreal build

Requires an Android-capable Unreal project/source and content that can be cooked for Android, plus a compatible Unreal engine/toolchain and Android SDK/NDK/JDK. The existing Windows Shipping executable and Windows-cooked Pak files are not a substitute for that project. Without the game source/project and platform-compatible content, this path is blocked.

### Path B: game-specific Windows compatibility runtime

Would require, at minimum, a reliable PE loader, x64-to-ARM64 translation/recompilation, Windows API/ABI replacements, thread/TLS and exception/unwind support, dynamic DLL handling, file/registry/system services as needed, graphics translation from the game's actual rendering path, shader/resource/synchronization support, audio, input and asset container support. The current code only explores small isolated parts. A few translated instructions or an import inventory do not approach a working runtime.

No generic emulator or replacement game is in scope.

## Required gates before calling anything a beta

1. **Build gate:** obtain a functioning CI runner or a reproducible build machine; run Rust formatting, all Rust tests, Python inspector tests, Android unit tests and Android debug build. Save exact run URL, commit and logs.
2. **Package-data gate:** run the app against the actual two Pak files; compare Kotlin and Rust footer reports; identify encryption, index format and compression. Then implement only the confirmed index/container formats with bounded reads and integrity checks.
3. **Architecture gate:** establish a viable Path A or Path B with a real proof-of-concept executing the original game's code on ARM64. This is the largest unresolved blocker.
4. **Runtime gate:** load the original game to its real menu with logs proving original game code is running.
5. **Playable gate:** load a world; validate rendering, controls, audio, inventory, save and reload; measure memory, frame time and thermal behavior on the target POCO C71.
6. **Beta packaging gate:** package/sign the dedicated APK, retain the external game-data folder, verify first install/relaunch/recovery and measure APK size. Only then distribute a beta.

## Immediate action

Do not spend more effort adding speculative instruction opcodes or a guessed Pak index before the build gate and real-file evidence are available. First restore a runner that actually starts jobs and run the existing checks. In parallel, the decisive product dependency is access to a legitimate Android-capable Unreal project/source or a separately proven, feasible game-specific compatibility architecture. Until one of those exists, a playable first beta cannot be completed from the currently inventoried files.

## Truthful status

- Playable beta: **not built**
- Diagnostic APK: **not newly verified in this continuation**
- Rust compilation/tests: **not verified**
- Android compilation/tests: **not verified**
- Actual Pak format: **not verified**
- Unreal runtime: **not implemented**
