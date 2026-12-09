# Legal and distribution boundaries

This repository is an independent technical research/bootstrap project. It does not include SurrounDead source code, executables, extracted assets, or other proprietary game data.

## Allowed project direction

- Write original Android/Kotlin/Java/C++ code.
- Use public technical metadata and official engine/platform documentation.
- Build independent test applications and original test assets.
- Document compatibility findings and reproducible tests.
- Use game files only in ways authorized by the applicable license and law.
- Request an authorized Android build, source access, or technical cooperation from the game's rights holder.

## Do not do without explicit authorization

- Commit or distribute SurrounDead executables, extracted game assets, proprietary source, modified game packages, or proprietary SDKs.
- Publish a repackaged copy of the Windows game as an Android APK.
- Assume purchasing the Steam game grants redistribution or porting rights.
- Bypass access controls or technical protection measures.
- Treat reverse engineering as automatically permitted; applicable exceptions vary by jurisdiction and purpose.

## Unreal Engine

Unreal Engine is separately governed by Epic's license terms. A project must comply with the applicable Unreal Engine EULA and distribution requirements. The game's license and Epic's engine license are distinct obligations.

References:
- https://www.unrealengine.com/en-US/eula/unreal
- https://store.steampowered.com/subscriber_agreement/

## Third-party compatibility runtime

A Windows compatibility stack may include Wine, Box64, Mesa/PanVK/Vortek, DXVK, VKD3D-Proton, WineD3D, a wrapper and a Linux userland. Each component has its own license and provenance. A frontend repository's license does not automatically cover the components it bundles.

The Winlator Mali project lists component licenses including Wine/Proton (LGPL v2.1+), Box64 (MIT), FEX-Emu (MIT), Mesa (MIT/LGPL), DXVK (zlib/libpng), VKD3D (LGPL v2.1), ZeroFG (Apache 2.0 / BSD 3-Clause), and AOSP (Apache 2.0). PanVK's repository identifies its driver project and Mesa base as MIT-licensed. These are project-level descriptions, not a substitute for auditing the exact versions and transitive packages we would ship.

Before bundling any runtime:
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

PanPlay is now the leading runtime-base candidate because it already combines Wine/Proton, FEX, DXVK, VKD3D-Proton, a built-in X server and PanVK. Its own app code is MIT, but its built-in Winlator X server remains LGPL-2.1 and each bundled component keeps its own license. Its bundled Bionic root filesystem is described as mixed-license and the published notice says no single complete upstream source manifest is available; that is a release-blocking audit gap if we redistribute it. PanPlay also uses targetSdk 28 for Wine execution compatibility, which requires review for modern Android distribution.\n\nWinlator Mali 1.2.1 is marked as its final release; DXML is a separate developing project and is not yet treated as a stable dependency.

The current project uses community configuration documentation as technical research only; it does not copy Winlator runtime binaries or game files.

This document is an engineering policy, not legal advice. Before distributing a derivative or modified game build, obtain permission from the relevant rights holders and review the current license terms.
