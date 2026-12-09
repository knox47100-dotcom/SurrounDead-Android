# Third-party runtime and license audit

**Status:** planning only. No Winlator, Wine, Box64, Mesa, DXVK or VKD3D binaries have been copied into this repository or APK.

## Why this audit exists

A Windows compatibility runtime is not one library. It is a stack of separately developed components with separate licenses, build requirements, notices and security/update responsibilities. The Android app must not bundle a community runtime simply because its UI or GitHub repository is open source.

The Mali-focused Winlator fork is useful as a hardware-configuration reference. Its repository declares an MIT license, but that does not automatically relicense or replace the licenses of Wine, Box64, graphics drivers, translation layers or other bundled components.

## Candidate runtime components

| Component | Role in the compatibility stack | License / provenance gate |
|---|---|---|
| Winlator / Mali-oriented frontend | Android container setup, UI and runtime orchestration reference | Audit the exact fork revision, modifications, bundled source and notices before copying or linking code |
| Wine | Windows API compatibility layer | Verify the exact Wine revision, LGPL obligations, source offer and modification notices |
| Box64 | Translates x86_64 userspace instructions for ARM64 | Verify exact revision/license, build flags and third-party code |
| Mesa / Vortek / PanVK | Graphics driver / Vulkan implementation paths for supported Mali hardware | Identify exact driver project, commit, license, redistribution permissions and device compatibility |
| DXVK | Direct3D 9/10/11 to Vulkan translation | Verify exact version/license, notices and compatibility |
| VKD3D-Proton | Direct3D 12 to Vulkan translation | Verify exact version/license, notices and compatibility |
| WineD3D | Direct3D translation via OpenGL or Vulkan paths depending on build | Verify Wine version and associated license obligations |
| Root filesystem / Linux userland | Runtime libraries and tools inside container | Track every package, package source, license and security update |

## Required audit before bundling

1. Pin each dependency to an immutable version or commit.
2. Record upstream URL, author, exact license text, modifications and build instructions.
3. Identify transitive dependencies and all notices.
4. Confirm source-code distribution / written-offer obligations where applicable.
5. Confirm trademark and branding permissions; do not reuse Winlator branding or logos.
6. Build from source in a reproducible pipeline where feasible.
7. Generate an SBOM and include third-party notices in the app.
8. Establish a security update policy for Wine, graphics drivers and container packages.
9. Keep proprietary SurrounDead game files outside the runtime package.
10. Have the final distribution model reviewed before publishing an APK.

## Integration options

### Option A — use an installed compatible runtime
The app could eventually act as a game-specific front end for a separately installed runtime if a stable, documented integration mechanism exists. Do not depend on private intents or undocumented paths.

### Option B — build a managed runtime
The app could manage a legally assembled Wine/Box64/graphics stack with explicit dependency manifests, checksums, storage quotas and update controls. This offers a more unified experience but has substantial engineering and maintenance cost.

### Option C — fork or embed an existing Android frontend
This may reduce initial implementation work, but requires full license compliance, upstream tracking, security maintenance and permission to use any branding. The fork's repository license alone is not enough to clear every binary it packages.

## Current decision

Use the Mali-focused Winlator fork as a **technical reference for a test matrix**, not as a binary dependency yet. First prove the D3D11/Vortek/DXVK path on the exact device, then decide whether an external runtime integration or a managed runtime is viable.

No third-party runtime package should be advertised as part of SurrounDead-Android until the exact dependency set, licenses, reproducible build and update mechanism are established.
