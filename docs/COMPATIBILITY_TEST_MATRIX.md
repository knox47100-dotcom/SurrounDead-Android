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

## Important new driver match

A public Winlator Mali fork documents a Vortek + DXVK path for Mali-G57 and newer GPUs, and a minimum Mali-G52 with driver 49.x for Vortek configurations. The POCO C71's public device record identifies Mali-G57 r49p1. This is a specific documented hardware-family/driver-generation match and upgrades the DirectX 11 compatibility route to our first experiment.

It is not proof that the exact firmware, driver extensions, game renderer or 3 GB memory budget will work. Full plan: [MALI_G57_COMPATIBILITY_PATH.md](MALI_G57_COMPATIBILITY_PATH.md).

Source: https://github.com/celeste411/winlator_mali

## Runtime candidates and order

| Priority | SurrounDead launch mode | Graphics path | Why test it | Main blocker |
|---|---|---|---|---|
| 1 | `-force -d3d11` | Vortek + DXVK | Public Mali fork explicitly documents this family of Mali-G57/49.x configuration; DXVK translates D3D11 to Vulkan | Exact firmware extensions, DXVK compatibility, game-specific renderer and memory |
| 2 | `-force -d3d11` | Vortek + WineD3D Vulkan renderer | Alternative D3D11 translation route if DXVK fails | Vulkan path and performance overhead |
| 3 | `-force -d3d11` | Vortek + WineD3D OpenGL renderer | Fallback if Vulkan translation is unstable | OpenGL feature gaps and likely performance cost |
| 4 | `-force -vulkan` | Wine Vulkan loader / host Vulkan | Separate Unreal Vulkan RHI route that may avoid D3D translation | Windows Vulkan loader/RHI interoperability and UE driver profile |
| 5 | Default D3D12 | VKD3D-Proton | Original default rendering path | Highest extension and memory burden; last resort |

SurrounDead's experimental launch options `-force -d3d11` and `-force -vulkan` are recorded in SteamDB and developer troubleshooting material:
- https://steamdb.info/app/1645820/config/
- https://steamcommunity.com/app/1645820/discussions/1/506208224013197978/

## Controlled test sequence

1. Keep the stock r49p1 device driver. Do not flash or replace Android's system GPU driver.
2. Establish that the chosen compatibility runtime starts and detects the host Mali/Vulkan device.
3. Test D3D11 + Vortek + DXVK as one isolated configuration.
4. If it fails, capture the failure reason, restore the known-good profile, then test D3D11 + WineD3D Vulkan.
5. Test D3D11 + WineD3D OpenGL only as a separate fallback.
6. Test `-force -vulkan` separately; it is an Unreal Vulkan RHI route, not a DXVK setting.
7. Test default D3D12/VKD3D only after the other routes.
8. Start at a low render/window resolution such as 800×450. This reduces pixel work but does not remove CPU-side world data or all texture allocations.
9. Record whether the game reaches the menu, loads a world, renders the environment/UI, handles input/audio, saves and reloads.
10. Only call it playable after repeatable sustained gameplay, not after a splash screen.

Change one environment variable or driver option at a time. The Mali fork documents an extension-visibility workaround for missing textures on some Mali drivers; use it only as a controlled fallback if that symptom occurs, not as a universal default. Keep overlays disabled during first boot attempts.

## Pass/fail definitions

- **P0 — container startup:** compatibility runtime and Wine environment start.
- **P1 — renderer startup:** selected Vulkan/D3D path creates a working renderer.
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
- Mali fork's Vortek configuration: documented community configuration for Mali-G57 / driver 49.x class, not proof for this exact firmware/game.
- SurrounDead DX11/Vulkan launch options: SteamDB metadata and developer troubleshooting post.
- SurrounDead running on Winlator/Mali-G57: **no verified public evidence found**.

## Legal and distribution note

Use only a game installation and files that the user is authorized to use. Do not commit, redistribute or bundle the Windows game executable, proprietary assets or modified game packages in this repository.
