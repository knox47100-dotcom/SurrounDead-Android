# SurrounDead Android compatibility test matrix

This is a research plan for running the **original Windows game** in a local Android compatibility container if a lawful native UE Android build path is unavailable. It is not a port and contains no game files.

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

## Runtime candidates

Winlator is a Windows compatibility environment using Wine and Box86/Box64. Its presence does not guarantee that any specific game will run.

| Priority | Game launch mode | Translation path | Why test it | Main blocker |
|---|---|---|---|---|
| 1 | `-force -vulkan` | Windows Vulkan RHI through Wine's Vulkan loader to Android Vulkan | Could avoid D3D12 translation and use the stock Mali Vulkan driver | Windows Vulkan loader/RHI interoperability and UE driver profile |
| 2 | `-force -d3d11` | DXVK 1.10.x or WineD3D | SurrounDead exposes an experimental D3D11 launch mode; some Mali-G57 configurations have community-reported D3D11 paths | Driver extension gaps, translation overhead, game-specific renderer behavior |
| 3 | Default D3D12 | VKD3D-Proton to Vulkan | Original default rendering path | Highest driver/extension and memory burden; community Mali support is inconsistent |

SteamDB records the experimental launch options `-force -d3d11` and `-force -vulkan`:
- https://steamdb.info/app/1645820/config/

The developer's pinned troubleshooting post also documents DirectX launch arguments:
- https://steamcommunity.com/app/1645820/discussions/1/506208224013197978/

## Controlled test sequence

1. Establish the stock r49p1 driver as the baseline. Do not begin by replacing the device's graphics driver.
2. Confirm the compatibility container can enumerate the host Vulkan device and initialize a basic Vulkan workload.
3. Launch SurrounDead with `-force -vulkan`.
4. If Vulkan RHI fails, test the experimental D3D11 mode with a conservative DXVK build or WineD3D.
5. Test the default D3D12 path only after the other two modes; use VKD3D-Proton only if the driver advertises required capabilities.
6. Start with a low container resolution (for example 800×450) and conservative graphics settings. This reduces pixel work but does not reduce all world/asset memory.
7. Record whether the game reaches the menu, loads into the world, renders the environment and UI, handles input/audio, saves, and reloads.
8. Only call it playable after a repeatable sustained session, not just a splash screen.

## Pass/fail definitions

- **P0 — container startup:** Winlator and its Wine environment start.
- **P1 — renderer startup:** the selected Vulkan/D3D mode creates a working renderer.
- **P2 — game boot:** SurrounDead reaches its main menu.
- **P3 — world load:** a save/world loads and the player can move.
- **P4 — gameplay loop:** movement, inventory, combat, loot and save/load work.
- **P5 — sustained playability:** repeatable gameplay without OOM termination, renderer reset, or persistent severe thermal throttling.

A pass at one level does not imply the next level passes.

## Resource budget warning

The Steam store lists 8 GB RAM as the PC minimum. The target phone has 3 GB physical RAM, and Android/Winlator also need memory. Lowering resolution and quality cannot shrink all CPU-side game data, world state, shaders, or runtime allocations. Out-of-memory termination is a major risk even if the renderer initializes.

## Current evidence quality

- Official hardware specs: high confidence for published POCO C71 configuration.
- Arm GPU feature matrix: high confidence for Mali-G57 architecture capabilities, not a specific phone driver.
- POCO C71 r49p1 validation record: community test evidence for basic Vulkan behavior, not a game benchmark.
- SurrounDead DX11/Vulkan launch options: SteamDB metadata and developer troubleshooting post.
- SurrounDead running on Winlator/Mali-G57: **no verified public evidence found**.

## Legal and distribution note

Use only a game installation and files that the user is authorized to use. Do not commit, redistribute or bundle the Windows game executable, proprietary assets or modified game packages in this repository.
