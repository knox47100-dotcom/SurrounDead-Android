# Mali-G57 compatibility route: POCO C71

**Purpose:** prioritize the most plausible local Windows-compatibility route for the original SurrounDead on the POCO C71.  
**Status:** evidence-backed experiment plan. No SurrounDead launch on this phone has been verified.

## Why this changes our priorities

The POCO C71's public device validation record identifies its stock Mali-G57 driver as **r49p1**. A public Winlator Mali fork documents a Vortek + DXVK path for Mali-G57 and newer GPUs, and also states a minimum of Mali-G52 with driver 49.x for its Vortek configurations.

That is a much closer match to the POCO C71 than a generic claim that “Mali might work”. It gives us a concrete candidate configuration to test first. It does **not** prove that the POCO C71 firmware exposes every required Vulkan extension, that the game renderer is compatible, or that 3 GB RAM is sufficient.

Evidence:
- POCO C71 Vulkan validation record: https://fauxvkdb.canonspike.com/report/3820
- Winlator Mali fork and its Vortek/DXVK configuration notes: https://github.com/celeste411/winlator_mali
- Winlator Mali fork with Mali-focused releases and notes: https://github.com/ar37-rs/winlator_mali
- Winlator upstream describes Wine + Box86/Box64 and experimental Vortek support: https://github.com/brunodev85/winlator

## Recommended experiment order

The game exposes an experimental DirectX 11 launch option. The Windows compatibility stack can translate Direct3D 11 through DXVK or WineD3D. Keep each combination separate so failures are diagnosable.

| Order | SurrounDead launch mode | Graphics driver / wrapper | Reason |
|---|---|---|---|
| A | `-force -d3d11` | Vortek + DXVK | Strongest specific public Mali-G57 match; DXVK translates D3D11 to Vulkan |
| B | `-force -d3d11` | Vortek + WineD3D Vulkan renderer | Alternative translation path if DXVK fails |
| C | `-force -d3d11` | Vortek + WineD3D OpenGL renderer | Fallback that may avoid a failing Vulkan translation path, with potential performance cost |
| D | `-force -vulkan` | Wine Vulkan loader / host Vulkan | Separate Unreal Vulkan RHI test; do not combine conceptually with DXVK |
| E | Default DirectX 12 | VKD3D-Proton | Last candidate because it adds a demanding D3D12 translation path and extension requirements |

SurrounDead launch modes are recorded in SteamDB and developer troubleshooting material:
- https://steamdb.info/app/1645820/config/
- https://steamcommunity.com/app/1645820/discussions/1/506208224013197978/

## First-pass configuration hypotheses

These are per-container experiment settings, not instructions to change the Android system driver.

- Start with the stock device driver. Do not flash or replace a system GPU driver.
- Begin with a low window/render resolution such as 800×450. This reduces pixel workload but cannot eliminate game-world and CPU-side memory requirements.
- Use one graphics wrapper at a time. DXVK and WineD3D are alternatives, not settings to stack on top of each other.
- The Mali fork documents a Vortek configuration option to hide `VK_EXT_extended_dynamic_state` for missing-texture issues on some Mali drivers. Treat this as a controlled fallback only if texture corruption appears; do not disable extensions blindly.
- The fork also lists Box64 and Wine environment variables as troubleshooting options. Change one variable per test and keep a record so improvements can be attributed correctly.
- Keep overlays disabled for the first boot attempt; overlays consume resources and can complicate renderer debugging.
- Preserve a known-good container profile before changing runtime or driver settings.

## What to verify at each stage

1. **Container:** Wine desktop / shell opens without crash.
2. **GPU detection:** runtime reports the expected Mali/Vulkan device rather than a software renderer.
3. **Renderer creation:** DXVK or WineD3D initializes without missing Vulkan functions or device-lost errors.
4. **Game startup:** SurrounDead process starts and reaches the title screen.
5. **World load:** world and player load; environment and UI render correctly.
6. **Input/audio:** touch or mapped controller input, audio and camera work.
7. **Gameplay:** movement, inventory, combat, loot and save/load work.
8. **Sustained stability:** repeatable session without out-of-memory termination, severe corruption or thermal shutdown.

A title screen alone is not a successful port. We need a repeatable playable session.

## Critical remaining blocker: memory

The POCO C71 has a 3 GB physical RAM configuration. SurrounDead's PC minimum lists 8 GB RAM. Windows compatibility adds Wine, Box64, graphics translation, caches and the Android host. A successful Vulkan/DXVK initialization may still be followed by an out-of-memory kill during world loading.

Therefore:
- keep runtime and shader caches bounded;
- avoid duplicate copies of game data;
- do not load optional overlays;
- use the lowest practical initial resolution;
- measure Android available memory and app process PSS/RSS;
- distinguish renderer failure from low-memory process termination.

## Evidence labels

- **Documented match:** public Mali fork says Vortek supports Mali-G57 and/or Mali-G52 with 49.x drivers; public POCO C71 record reports Mali-G57 r49p1.
- **Not yet tested:** the exact POCO C71 firmware with this fork/runtime configuration.
- **Not yet demonstrated:** SurrounDead running on any of these combinations.
- **Not guaranteed:** playable frame rate, stable world load, or acceptable thermal behavior.

This plan improves our test priority. It does not justify advertising compatibility until the original game has passed the stages above.
