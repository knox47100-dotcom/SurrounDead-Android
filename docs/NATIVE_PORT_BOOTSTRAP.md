# Native port bootstrap — first implementation milestone

## What is being built

The first code milestone is a **read-only Unreal package reconnaissance tool**. Before implementing an engine adapter, we need a reliable inventory of what the user's local SurrounDead copy actually contains. The tool does not modify the game folder and does not redistribute game files.

## Why this comes first

SurrounDead's current 0.8 branch upgraded to Unreal Engine 5.6. An Android-native build normally requires an Android-capable Unreal project, Android toolchain, and platform-cooked assets. A Windows Shipping folder is not automatically a project that can be recompiled for Android.

The scanner classifies the supplied folder as one of:
- \`project_or_source_indicators_found\`
- \`packaged_windows_build_only_detected\`
- \`insufficient_evidence\`

It reports project descriptors, build-version metadata, Win64 executables, Pak files, IoStore containers, loose Unreal assets, and Android shared libraries. It does not unpack, decrypt, patch, or rewrite any asset.

## Run

\`\`\`bash
python scripts/inspect_unreal_package.py "/path/to/SurrounDead"
\`\`\`

Optional full Pak hashes (may take time):

\`\`\`bash
python scripts/inspect_unreal_package.py "/path/to/SurrounDead" --sha256 --output surroundead-inventory.json
\`\`\`

## Scope and limits

This tool is not the game port and does not make Windows binaries executable on Android. It gives the project a reproducible evidence-based input for choosing the next engineering path. It deliberately does not attempt to bypass encryption or DRM.

## Next engineering gate

After the inventory is reviewed:
1. Confirm exact UE build metadata and package layout.
2. Determine whether Android-ready cooked assets or a project/source tree are present.
3. Prototype a native Android asset-loading/rendering path only for data formats that can lawfully and technically be consumed.
4. If the folder is only a Windows Shipping build, estimate the engine/gameplay systems that would need reconstruction before promising playable compatibility.
