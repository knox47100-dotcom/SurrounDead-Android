## Project map and fixed roadmap

The single source of truth for repository paths, device/game findings, implemented foundations, missing runtime components, fixed project rules and the ordered engineering gates is [`docs/MASTER_PROJECT_MAP.md`](docs/MASTER_PROJECT_MAP.md). Work must follow that roadmap in order; update it after each meaningful milestone. The immediate task is to restore a verifiable current-branch build, validate external-folder reads, and inspect both real Pak files. No playable port is claimed.

# SurrounDead Android — dedicated APK port research

**Product target:** one dedicated Android APK for the original SurrounDead PC game. The user wants to install it once, open it directly, and avoid Winlator/PanPlay, a separate Windows launcher, or downloads from inside the app.

## Current truth

There is **no playable SurrounDead Android port yet**. The Kotlin/NDK app in `android/` is a diagnostics shell only; it does not execute the game. It now includes a read-only Android Storage Access Framework folder inventory and bounded Pak footer inspection. The footer parser understands known serialized layouts for Pak versions 1–11, but has only been tested with synthetic fixtures; the user's actual Pak files have not yet been verified. An earlier Android CI run built an ARM64 diagnostics APK, not the game. Recent checks on the active research branch passed for the Android shell, native-port research tests and x64 decoder tests; these validate research code and the diagnostics shell only, not SurrounDead gameplay. See [the build checklist](docs/BUILD_AND_VALIDATION_CHECKLIST.md).

The original PC game files must remain untouched. Do not contact the developer/rightsholder, send emails, or make external requests on the user's behalf. Do not put proprietary game binaries/assets or extracted game code in this repository.

## What "port" means here

The requested product is a dedicated, self-contained APK. There are two technically different ways such a product could be made:

1. **Native Unreal Android build:** compile the game from its Android-capable Unreal project/source, plugins and Android-cooked assets. Those inputs are not in the supplied PC package.
2. **Game-specific static recompilation:** translate the game's own AMD64 code to ARM64 and replace the required Windows/Unreal platform interfaces with native Android code. This is not a general Windows emulator, but it is a major unproven reverse-engineering project.
3. **General Windows compatibility runtime:** explicitly rejected as the product architecture; do not build or package Winlator/Wine/Box64 as the core solution.

The user has rejected a generic Windows emulator/launcher. Do not silently substitute one or implement a bundled compatibility stack while calling it a native port. Any such architecture must be clearly disclosed and approved first.

## Technical blocker

SurrounDead is a packaged Windows Unreal Engine 5.6 Shipping build. The EXE and Pak/IoStore files are cooked runtime outputs, not an editable Unreal project or Android build environment. Putting them in an APK, changing extensions, or changing Gradle settings does not convert Windows x64 machine code into Android ARM64.

With the currently identified files, a normal native Unreal build path is not established. The active no-source candidate is game-specific static recompilation to ARM64. The existing Rust tool is only a PE/code-analysis prototype with a tiny fail-closed instruction subset; it is nowhere near a complete recompiler or runtime.

## Project rules

- Keep original game files intact; inspect read-only and work on copies/generated files only.
- Do not contact developers or rights holders.
- No external launcher and no first-run downloads as product requirements.
- Do not deliver a generic Windows-game launcher as the requested port.
- Do not describe a diagnostic app, shell, renderer demo, or CI build as playable SurrounDead.
- Do not claim the game runs until gameplay is demonstrated on a physical device.
- Keep research changes on the existing research branch; do not merge to `main` without explicit approval.

## Immediate engineering gates

1. Use the in-app read-only folder inventory or Python package inspector on the user's local game folder.
2. Establish the game's actual Windows graphics backend/API requirements.
3. Decide and document a valid execution model before writing a game launcher.
4. Verify CPU/API compatibility and asset loading with a minimal, lawful proof of concept.
5. Measure memory, frame times, thermal behavior and stability on the POCO C71.
6. Package a single APK only after the proof of concept works; no external downloads.
7. Release only after real gameplay, controls, audio, saving and sustained performance pass on-device tests.

## Target device risk

The priority device is the POCO C71 with 3 GB physical RAM, Unisoc T7250 and Mali-G57. This is a severe memory/performance constraint for a UE5.6-scale open-world game. Storage-backed memory extension is not equivalent to physical RAM.

## Release gate

No APK may be called a SurrounDead port until it launches the original game and demonstrates working gameplay, world loading, controls, audio, save/load, stability, memory use and sustained performance on the target device.

A separate static-recompilation research track now examines whether the Windows x64 executable can be translated to ARM64 with game-specific Windows/graphics/audio/input replacements, following the broad technique used by some unofficial PC-to-Android ports. The in-app folder inspector now reads bounded PE headers, section metadata, normal and delay-load DLL imports with symbol names, approximate exception-directory entries, TLS callback counts and base-relocation counts by type from up to two likely game executables. This is analysis only; it does not recompile or run the game. See `docs/STATIC_RECOMPILATION_RESEARCH.md`.


## x64 code-analysis prototype

The new `translator/` Rust crate is a first step toward understanding the executable's machine code. It uses `iced-x86` to inventory instruction mnemonics, parse x64 `.pdata` runtime-function records, and decode bounded function ranges. Its formatting check and four unit tests pass in CI. **It does not translate instructions to ARM64 and cannot run SurrounDead.** Linear decoding can encounter embedded data; `.pdata` also omits some leaf functions. See [translator/README.md](translator/README.md) for the exact scope and next proof gate.


## 3 GB low-RAM target

The diagnostics app now reports process PSS, Java heap use, native heap allocation, Android memory class and available physical RAM. A provisional first-playable target of at most 1,024 MiB process PSS and a 64 MiB texture pool are documented as profiling goals, not guaranteed limits or settings already applied to SurrounDead. See [docs/LOW_RAM_3GB_STRATEGY.md](docs/LOW_RAM_3GB_STRATEGY.md). Unreal memory optimization requires control over runtime configuration and asset loading; Android's guidance recommends measuring actual process memory and adapting texture pools, LODs and asset residency rather than assuming PC RAM requirements transfer directly.


## External game folder and APK size target

The intended packaging layout is a small dedicated APK (the user's requested target is **under 300 MB**) plus the user's already-extracted original game folder stored separately on the device. The APK should not duplicate the large Windows game archives or silently download them again. The 300 MB figure is a packaging target, not a measured build size or a promise that the eventual runtime can fit inside it.

`GameFolderAccess.kt` adds a read-only Storage Access Framework access layer: it remembers the selected folder permission, lists entries, resolves safe relative paths, and opens individual files as read-only file descriptors. This is the foundation for a future native asset reader to stream files from the existing folder without copying them into the APK.

**Important boundary:** this does not yet parse Unreal `.pak`/IoStore containers, mount Unreal virtual filesystems, load the Windows executable, or launch the game. The existing folder inventory remains metadata inspection only. The folder-access class is not yet connected to a game runtime.


## Version-aware Pak footer inspection

The Rust and Android probes now recognize the known serialized footer layouts for Pak versions 1–11, including historical encryption/GUID placement and the two version-8 sizes. This remains footer metadata only: the index is not parsed, decrypted, decompressed or mounted. See [Pak format notes](docs/PAK_FORMAT_NOTES.md) and the [build/validation checklist](docs/BUILD_AND_VALIDATION_CHECKLIST.md).


## Windows API and dynamic-loading research

The static inspector now classifies normal and delay-load imports separately, preserving IAT RVAs and coarse subsystem requirements. It recognizes additional graphics, networking, COM/runtime, registry, input and multimedia DLL families. A bounded scan of up to 32 MiB of `.rdata` also reports ASCII/UTF-16LE strings associated with common dynamic-loader APIs. These are static hints only: they do not implement Win32, prove call-site reachability, or discover every runtime-generated lookup. See [the API bridge matrix](docs/WINDOWS_API_BRIDGE_MATRIX.md).

Current branch source changes remain unverified because recent GitHub Actions jobs terminate before runner assignment and execute zero steps. The current branch must not be described as compiled or tested until a real workflow run passes.


The Rust resource planner was corrected to select Android `largeMemoryClass` only when `android:largeHeap` is explicitly enabled. Both heap classes are guidance for the Java heap, not hard caps on native process PSS or Vulkan memory. A regression test covers both configurations; the latest branch still needs a real Cargo/Android build run before verification.


The Rust resource planner was corrected to select Android `largeMemoryClass` only when `android:largeHeap` is explicitly enabled. Both heap classes are guidance for the Java heap, not hard caps on native process PSS or Vulkan memory. A regression test covers both configurations; the latest branch still needs a real Cargo/Android build run before verification.
