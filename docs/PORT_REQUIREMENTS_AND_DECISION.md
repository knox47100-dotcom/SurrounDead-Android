# Product requirements and technical decision

## User-visible product target

The requested deliverable is one dedicated Android APK for the original SurrounDead PC game:
- install the APK once and launch the game from its own app icon;
- no Winlator/PanPlay app, external launcher, RootFS setup, or downloads from inside the app;
- keep the user's original PC installation untouched;
- include any legally distributable support components in the APK itself;
- provide touch controls and sensible low-memory graphics defaults;
- never label a diagnostic shell or demo as the game.

This is a product requirement, not proof that the current game files can support the result.

## Two technically different meanings of "port"

### A. Native Android game port
The game is built for Android ARM64 and Android graphics/input/audio APIs. This is the closest meaning of a conventional native port. It normally requires an Android-capable Unreal project/build path, game source, plugin and middleware source/SDKs, and Android-cooked assets. The supplied Windows Shipping EXE and Pak/IoStore package do not contain that build environment.

### B. Self-contained PC-build compatibility port
The original Windows game binary remains a Windows x64 binary, while a game-specific Android package bundles the CPU/API translation and support runtime needed to execute it. The user does not install a separate launcher or download components at first launch.

This can look like one dedicated APK, but technically it still contains a compatibility runtime. Bundling it does not turn the Windows binary into native ARM64 code, and it does not remove Windows API or DirectX translation requirements. It also raises substantial compatibility, licensing, package-size, memory, GPU-driver and performance questions.

The user has rejected a generic Windows emulator/launcher as the product. Do not silently choose route B and present it as a native port. Any future proposal using bundled translation must be explicitly described and approved before implementation.

## Current evidence and blocker

The game package previously identified is a packaged Unreal Engine 5.6 Windows x64 Shipping build. The repository does not contain the game's source project, Android target, native Android game libraries, or an Android-cooked build.

Therefore:
- placing the EXE/Pak files in an APK is not a port;
- changing file extensions or Gradle settings cannot translate x64 Windows code to ARM64 Android;
- reducing graphics settings cannot make the Windows executable load on Android;
- a native route is blocked until a legitimate Android-capable game build path exists;
- a self-contained compatibility route is a separate engineering investigation, not a guaranteed shortcut and not equivalent to a native port.

### C. Game-specific static recompilation (new research path)

A third route now needs investigation because unofficial Skyrim ports demonstrate static recompilation of a specific PC executable to ARM64 without a general Windows emulator. A separate Skyrim Special Edition project documents x86-64-to-ARM64 recompilation. This is not a drop-in tool: it requires translating the game's machine code and replacing the Windows, graphics, audio, input and runtime interfaces it uses.

For SurrounDead, the route must be assessed against its actual Unreal Engine 5.6 x64 executable, dynamically loaded engine modules, Windows API dependencies, graphics RHI and Pak/IoStore content. The Steam DirectX 12 requirement is not enough to prove the exact runtime path. The Skyrim Direct3D 9 solution cannot simply be reused for this game.

The Android app now contains a bounded, read-only PE metadata probe for up to two EXE files. It reports architecture, PE format, subsystem, section count and ordinary imported DLL names. This is preliminary inventory, not a recompiler and not proof of compatibility. See [STATIC_RECOMPILATION_RESEARCH.md](STATIC_RECOMPILATION_RESEARCH.md).

## Required engineering gates

1. **Input evidence:** run the read-only package inspector against the user's local copy. Never alter, extract, rename or delete original files.
2. **Execution model:** document whether a candidate is native ARM64 or a bundled compatibility runtime. Do not blur the distinction.
3. **Graphics/API:** identify the actual DirectX feature level and graphics backend used by this game build; verify Android Vulkan driver support before selecting a translation path.
4. **CPU/runtime:** assess a game-specific x64-to-ARM64 static recompilation path and its Windows API replacements; separately assess any self-contained compatibility runtime only if the user explicitly approves it.
5. **Assets:** verify that cooked assets can be consumed by the selected runtime without bypassing encryption/DRM or redistributing proprietary content.
6. **Memory/performance:** test real peak memory, GPU/CPU frame times, thermal throttling, loading and stability on the POCO C71. A 3 GB device is a severe constraint.
7. **Packaging:** produce one installable APK with no first-run component downloads only after the previous gates pass.
8. **Release:** claim playable only after real gameplay is demonstrated on the physical target device.

## Non-negotiable project rules

- No developer contact or requests.
- No changes to the user's original PC game files.
- No DRM circumvention.
- No proprietary game binaries/assets committed to this repository.
- No external launcher or user-facing download workflow.
- No generic emulator presented as a native port.
- No fake progress, fabricated benchmarks, or unverified APK links.
- Keep work on the research branch; do not merge to main without explicit approval.
