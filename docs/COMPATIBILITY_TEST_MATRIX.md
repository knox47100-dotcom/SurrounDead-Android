# SurrounDead Android compatibility test matrix

This is a research plan for running the **original Windows game** in a local Android compatibility container if a lawful native UE Android build path is unavailable. It is not a native port and contains no game files.

## Device baseline

- POCO C71 / Xiaomi 25028PC03G
- UNISOC T7250 / UMS9230E, ARM64
- Mali-G57
- Android 15
- 3 GB physical RAM configuration; public device records report approximately 2.7 GB OS-visible memory
- Public device-specific Vulkan record identifies stock Mali-G57 driver r49p1 and a passing baseline/core graphics validation. No game benchmark is published.

Sources:
- https://www.mi.com/global/product/poco-c71/specs/
- https://fauxvkdb.canonspike.com/device/xiaomi-25028pc03g
- https://fauxvkdb.canonspike.com/report/3820

## Game-specific facts that shape the launch profile

SteamDB's current configuration identifies:
- Install directory: `SurrounDead`.
- Steam launch executable: `SurrounDead.exe`.
- Main game executable: `SurrounDead/Binaries/Win64/SurrounDead-Win64-Shipping.exe`.
- Experimental launch arguments: `-force -d3d11` and `-force -vulkan`.
- Windows depot size: about 1.87 GiB installed / 1.54 GiB download.
- SteamOS compatibility: marked Playable, with Proton 11.0-2 recommended.

PanPlay bundles Proton 11.0-2 arm64ec. The version match is useful, but SteamOS runs x86-64 Linux on different CPU/GPU hardware; it does not prove ARM64EC/FEX/PanVK compatibility. The Windows depot also includes NVIDIA/DirectML/Streamline-related plugin binaries, which may be unused or may need game-specific handling on Mali. Do not delete or replace proprietary game files in the research repository.

Sources:
- https://steamdb.info/app/1645820/config/
- https://steamdb.info/depot/1645821/apps/
- https://steamdb.info/app/1645820/depots/

Additional SteamOS/Proton observations:
- SteamDB says the game runs successfully on SteamOS, marks it Playable, reports no internet requirement for single-player, and notes H.264 support is required.
- Steam Deck's default controller setup is not fully functional for every action and some text is small; this supports our plan for a custom touch/controller layout and readable UI.
- ProtonDB has community reports of missing textures on some Proton builds when effects are set to Low/Medium. These are not universal or current-device results, but they warn us not to force every graphics option to its minimum without visual checks.
- Steam Deck performance reports use a very different APU and much more memory than the POCO C71; they cannot be used as an FPS estimate for Android.

Sources:
- https://steamdb.info/app/1645820/config/
- https://www.protondb.com/app/1645820

## Strongest current runtime foundation candidate: PanPlay

PanPlay v1.3.1 is an open-source Android launcher that already combines Wine/Proton, FEX, DXVK, VKD3D-Proton, a built-in X server and a bundled PanVK driver. It provides per-game render API selection (DXVK, VKD3D, WineD3D, OpenGL/Zink or Vulkan), Direct3D feature-level tests, MangoHud and session logs. Its release notes report D3D11 feature-level and D3D12 test scenarios on a Mali-G57 Lenovo TB336FU.

PanPlay's documented shortcut model already supports per-game arguments, environment variables, CPU architecture, display resolution, selected graphics driver, FEX preset, FPS cap, audio backend, render API and presentation path. Its documented external launch intent is debug-build-only, so a production SurrounDead app should be based on a source fork / integrated module rather than relying on an undocumented cross-app shortcut API.

The exact POCO C71 is not in its published test table. The release uses Android minSdk 28 and targetSdk 28; its build notes explain the legacy target is used because newer target SDK W^X restrictions interfere with executing Wine from app data. That needs a separate Android 15 and distribution-policy review before forking. PanPlay is therefore our leading runtime-base candidate, not a proven SurrounDead solution.

Sources:
- https://github.com/zenithblue-oss/panvk-kbase-android/tree/main/apps/panvk-launcher (current PanPlay 1.3.1 source)
- https://github.com/zenithblue-oss/panplay/releases/tag/panplay-v1.3.1 (release metadata)

## PanVK driver path: PanVK + FristOneRR Wrapper + DXVK

A community Vulkan driver project, **FristOneRR PanVK**, is explicitly built for Mali-G57 phones using Android's kbase kernel driver and is designed for Winlator + DXVK.

Its current 3.7.0 documentation:
- targets Mali-G57 / G68 / G77 / G78 (Valhall v9);
- supports DXVK 2.7–3.x on those GPUs with FristOneRR Wrapper 3.1.0;
- lists Direct3D 11 for 64-bit games;
- lists several Mali-G57 devices and Unisoc T820 / T606 devices in its compatibility table;
- warns that it is not a conformant Vulkan implementation and that some heavy D3D12 games still fail while loading.

The POCO C71 itself is not in the published supported-device list, and its exact kbase interface / firmware compatibility remains unknown. This is the strongest candidate to investigate, not a verified C71 configuration.

Sources:
- https://github.com/FristOneRR/FristOneRR-Panvk-Driver
- https://github.com/FristOneRR/FristOneRR-Panvk-Driver/releases

## Runtime candidates and experiment order

SurrounDead exposes experimental DirectX 11 and Vulkan launch modes. The strongest first candidate is a Mali-G57-focused Vulkan driver and a wrapper specifically tuned for it, translating D3D11 through DXVK.

| Priority | SurrounDead launch mode | Driver / wrapper | Translation | Why test it |
|---|---|---|---|---|
| 1 | `-force -d3d11` | PanVK 3.7.0 + FristOneRR Wrapper 3.1.0 | DXVK 2.7 or 3.x | Explicit Mali-G57 Valhall target; D3D11 64-bit documented |
| 2 | `-force -d3d11` | PanVK + FristOneRR Wrapper 3.1.0 | DXVK 2.4.1 | Older fallback if 2.7/3.x has a game-specific regression |
| 3 | `-force -d3d11` | Vortek / universal Mali path | DXVK | Alternative Mali community route if PanVK is incompatible with this firmware |
| 4 | `-force -d3d11` | Vortek | WineD3D Vulkan, then OpenGL | Fallback translation paths if DXVK fails |
| 5 | `-force -vulkan` | Stock Mali Vulkan first; PanVK only as a separate experiment | Unreal Vulkan RHI through Wine Vulkan loader | Separate path; PanVK is non-conformant and may expose different RHI issues |
| 6 | Default DirectX 12 | PanVK + FristOneRR Wrapper 3.1.0 | VKD3D-Proton | Last resort; heavy D3D12 games can fail during loading |

SurrounDead launch modes:
- https://steamdb.info/app/1645820/config/
- https://steamcommunity.com/app/1645820/discussions/1/506208224013197978/

## Important texture-format decision

PC games often use BCn/DXT texture formats. Mali hardware does not natively support all PC BCn formats, so some compatibility stacks emulate them using ASTC/ETC.

However, current PanVK instructions explicitly recommend **BCn texture emulation = none** with PanVK, warning that BCn-to-ASTC/ETC conversion can cause wrong colors, higher RAM use or crashes. Winlator Mali's older wrapper path offers BCn-to-ASTC/ETC emulation with a persistent cache, but that is not automatically correct for PanVK.

- PanVK profile: begin with BCn emulation disabled, as its documentation recommends.
- Vortek / Winlator Mali profile: evaluate BCn-to-ASTC/ETC only with the matching driver/runtime, measuring memory and texture correctness.
- Never apply one texture strategy globally to every driver.

## Memory and thermal controls

PanVK documents `PANVK_HEAP_MB`, which controls how much GPU memory is reported to games. Its default is based on a portion of system RAM; the documentation allows tuning it and says to lower it if Android kills the app. This matters on a 3 GB phone.

Do not hardcode a guessed heap value. Measure:
- Android available RAM before launch;
- app process PSS/RSS after container startup;
- memory after menu and world loading;
- whether Android kills the app or another process;
- texture corruption and missing geometry;
- thermal status during a sustained session.

PanVK also warns that heavy D3D12 games can crash or fail during loading and recommends a game's D3D11 mode where available. This reinforces D3D11 as the first SurrounDead experiment.

## Secondary Mali route: Vortek and Winlator Mali

A separate Winlator Mali fork documents Vortek configurations for Mali-G57 / Mali-G52 with driver 49.x, including DXVK and WineD3D paths:
- https://github.com/celeste411/winlator_mali
- https://github.com/ar37-rs/winlator_mali

Winlator Mali Bionic 1.2.1 documents BCn-to-ASTC/ETC emulation with persistent cache, native EGL post-processing (FSR, SGSR, FXAA), optional ZeroFG frame generation, Mali telemetry, touch/gyro/gamepad/rumble, a live control editor, community configurations and save management. The developer marks 1.2.1 as the final Winlator Mali release and says development has moved to DXML, a separate Mali-focused Direct3D translation project. DXML is a watchlist item, not a verified dependency or tested SurrounDead runtime.

Sources:
- https://github.com/GunaCharanTeja/WinlatorMali
- https://github.com/GunaCharanTeja/WinlatorMali/releases

## First SurrounDead shortcut profile to test

This is a **test hypothesis**, not a known-working configuration. PanPlay's shortcut model can represent it directly:

| Field | First test value | Why |
|---|---|---|
| Game name | SurrounDead | Dedicated per-game profile |
| Executable | `SurrounDead.exe` | SteamDB launch executable; main shipping binary is under `SurrounDead/Binaries/Win64/` |
| Arguments | `-force -d3d11` | Use the game's experimental D3D11 route |
| Render API | DXVK | Translate D3D11 to Vulkan |
| Driver | PanPlay bundled PanVK | Driver is documented for Mali-G57 Valhall; exact C71 firmware remains unverified |
| FEX preset | Intermediate | PanPlay's default; avoid aggressive TSO-off presets until multithreaded UE behavior is stable |
| FPS cap | 30 | Initial thermal/frame-pacing target, not a measured result |
| Resolution | Launcher default / 1280×720 display | Keep the initial test within the phone's 720p display; reduce further only through a supported render-scale/game setting |
| Audio | Launcher default | Change only if audio initialization fails |

Initial in-game quality hypothesis (not yet tested): use 1280×720 output, cap to 30 FPS, reduce shadows and post-processing first, keep textures/effects at Medium initially, and lower foliage/view distance one step at a time. This is deliberately not “everything Low”: community Proton reports have seen missing textures with some Low/Medium effects settings. Upscaling is optional and only enabled if the chosen PanPlay renderer actually exposes a supported FSR/SGSR path. Disable performance overlays for the first boot and enable them only for measured sessions.

Important unknown: SteamOS Proton Playable status is tested with Steam's own runtime integration. PanPlay does not ship the Steam desktop client. The game may or may not initialize Steamworks features when launched directly from its folder. Do not bypass Steam DRM or replace Steamworks components; if a legitimate installation requires a Steam client service that PanPlay cannot provide, record that as a blocker.

SteamDB says the title is single-player and does not require internet for single-player play, but that does not prove it has no Steam client dependency.

## Controlled test sequence

1. Keep the stock Android system driver intact. Do not flash or replace the device's system GPU driver.
2. Establish that the chosen compatibility runtime starts and detects the host Mali/Vulkan device.
3. Test D3D11 + PanVK + FristOneRR Wrapper + DXVK as one isolated configuration.
4. If it fails, capture the failure reason, restore the known-good profile, then test the older DXVK version or the Vortek route separately.
5. Test WineD3D Vulkan and OpenGL as independent fallbacks.
6. Test `-force -vulkan` separately; it is an Unreal Vulkan RHI route, not a DXVK setting.
7. Test default D3D12/VKD3D only after the other routes.
8. Start at a low render/window resolution such as 800×450. This reduces pixel work but does not remove CPU-side world data or all texture allocations.
9. Record whether the game reaches the menu, loads a world, renders the environment/UI, handles input/audio, saves and reloads.
10. Only call it playable after repeatable sustained gameplay, not after a splash screen.

Change one environment variable or driver option at a time. Keep overlays disabled during first boot attempts. Preserve a known-good container profile before changing runtime or driver settings.

## Pass/fail definitions

- **P0 — container startup:** compatibility runtime and Wine environment start.
- **P1 — GPU/renderer startup:** selected driver, wrapper and D3D path initialize without software rendering or device-lost errors.
- **P2 — game boot:** SurrounDead reaches its main menu.
- **P3 — world load:** a save/world loads and the player can move.
- **P4 — gameplay loop:** movement, inventory, combat, loot and save/load work.
- **P5 — sustained playability:** repeatable gameplay without OOM termination, renderer reset, severe corruption or persistent thermal throttling.

A pass at one level does not imply the next level passes.

## Resource budget warning

The Steam store lists 8 GB RAM as the PC minimum. The target phone has 3 GB physical RAM, and Android plus the compatibility runtime also need memory. Lowering resolution and quality cannot shrink all CPU-side game data, world state, shaders or runtime allocations. Out-of-memory termination remains a major risk even if the renderer initializes.

## Current evidence quality

- Official hardware specs: high confidence for published POCO C71 configuration.
- Arm GPU feature matrix: high confidence for Mali-G57 architecture capabilities, not a specific phone driver.
- POCO C71 r49p1 validation record: community evidence for basic Vulkan behavior, not a game benchmark.
- PanVK 3.7.0: documented Mali-G57 Valhall support and related-device tests, but no exact POCO C71 test.
- Vortek: documented community configurations for Mali-G57 / driver 49.x class, not proof for this exact firmware/game.
- Winlator Mali 1.2.1: feature reference, but final release; DXML remains a separate developing project.
- SurrounDead running on Winlator/Mali-G57: **no verified public evidence found**.

## Legal and distribution note

Use only a game installation and files that the user is authorized to use. Do not commit, redistribute or bundle the Windows game executable, proprietary assets or modified game packages in this repository.

## Game configuration and graphics-profile integration

Public game-specific guidance confirms the Unreal config directory under `%LOCALAPPDATA%/SurrounDead/Saved/Config`, with both `Windows` and `WindowsNoEditor` folders present in some installs. The developer's own keybinding fix references both folders; community reports identify `GameUserSettings.ini` and `Engine.ini` in the `Windows` folder.

Sources:
- Developer keybinding path: https://steamcommunity.com/app/1645820/discussions/0/4206994023683171172/
- Community config path and resolution notes: https://www.reddit.com/r/SurrounDead/comments/1d4v4le/
- Unreal graphics configuration examples: https://steamcommunity.com/sharedfiles/filedetails/?id=2868215190

Implementation plan:
- Before first launch, create or update `GameUserSettings.ini` and `Engine.ini` in the Wine prefix's `drive_c/users/xuser/AppData/Local/SurrounDead/Saved/Config/Windows` and `WindowsNoEditor` locations.
- Keep the first profile conservative: 1280×720, 30 FPS cap, reduced render scale, shadows/post-processing/ambient occlusion reduced, and textures/effects not forced to the absolute minimum.
- Provide Smooth, Balanced and Quality presets plus restore-original settings.
- Back up every pre-existing config before changing it; never delete user settings automatically.
- Treat all profile values as experimental until verified in the actual game build. Unreal versions and game updates can ignore or override individual CVars.
