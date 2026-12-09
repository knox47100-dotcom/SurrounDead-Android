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

This document is an engineering policy, not legal advice. Before distributing a derivative or modified game build, obtain permission from the relevant rights holders and review the current license terms.

## Third-party compatibility runtime

A Windows compatibility stack may include Wine, Box64, Mesa/Vortek/PanVK, DXVK, VKD3D-Proton, WineD3D and a Linux userland. Each component has its own license and provenance. A frontend repository's license does not automatically cover the components it bundles.

Do not bundle, copy or redistribute runtime binaries until the exact versions, transitive dependencies, notices, source-code obligations and trademark restrictions have been audited. See `docs/THIRD_PARTY_RUNTIME_AUDIT.md`.

The current project uses community configuration documentation as technical research only; it does not copy Winlator runtime binaries or game files.
