# Definitive SurrounDead Android diagnostic report

## Purpose

Collect the missing, game-specific evidence needed to choose a viable Android execution path. This is a read-only diagnostic tool. It must never patch, rename, delete, unpack over, or modify the user's original game files.

## Device facts already captured (POCO C71)

- Android 15 / API 35; ABIs arm64-v8a, armeabi-v7a, armeabi.
- UNISOC T7250-class device; Mali-G57; GLES 3.2; Vulkan 1.3.278.
- Physical RAM reported by OS: 2,788 MiB; available at capture: 1,308 MiB.
- Android low-RAM classification: true; app memory class 128 MiB; large memory class 256 MiB.
- ASTC and ETC2 supported; BC3/DXT5 and BC7 unsupported.
- The previous diagnostic's process PSS value of 32,837 MiB is impossible for this device and must be treated as a units/measurement bug, not a real measurement.

## Required report sections

### 1. Device and Android runtime
- Build fingerprint, manufacturer/model/device, Android release/API, security patch, kernel, ABI list, supported 32/64-bit ABIs.
- CPU ABI and core topology/frequencies where readable; do not require root.
- Total/available RAM in bytes and MiB, low-RAM flag, memory class, large memory class.
- Process PSS/RSS/native heap/Java heap with explicit units and timestamp.
- Storage free/total for the selected volume; filesystem type only if available.
- Thermal status and battery temperature, clearly marked as instantaneous snapshots.
- App exit history for this app via ApplicationExitInfo where supported.

### 2. Graphics and driver
- EGL vendor/version, GL vendor/renderer/version, GL extensions and limits.
- Vulkan instance/device API versions, physical-device name/vendor/device ID, driver ID/name/info/version, device type, queue families, extensions, memory heaps/types, relevant limits.
- Supported texture compression formats: ASTC, ETC2, BCn and other exposed formats.
- Surface formats/present modes and Vulkan swapchain availability when a surface exists.
- Every unavailable field must say unavailable/unsupported, never silently invent a value.

### 3. Game package inventory (Storage Access Framework, read-only)
- Persisted tree URI permission state (never print the URI or private path in the shareable report).
- Relative paths, file sizes, extensions, counts, largest files, total bytes.
- Identify candidate EXE, DLL, PAK, UCAS, UTOC, UASSET, UEXP, UBULK, INI and manifest files.
- Detect Unreal build indicators and version strings from bounded, read-only metadata reads.
- Record hashes (SHA-256) only for relevant executable and manifest files, with an explicit user-visible opt-in due to I/O cost.
- Do not copy game assets, binaries, source code, or proprietary data into logs, crash reports, GitHub, or the diagnostic export.

### 4. Windows PE executable metadata
For each candidate x64 EXE/DLL, read-only parse:
- DOS/PE signatures, machine, PE32+ status, timestamp, image base, entry point, image size, section table and characteristics.
- Imports and delay imports: DLL names and imported symbol names only.
- Exports, TLS directory presence, exception/unwind directory presence, relocations, load-config/CFG flags, subsystem, DLL characteristics.
- CLR header presence, debug directory, resources summary, overlay size, certificate table presence.
- Detect malformed/truncated structures and report parse errors with offsets.
- Do not dump executable code, extract game logic, bypass DRM, or patch files.

### 5. Unreal package metadata
- Pak/IoStore file names/sizes/counts and paired container groups.
- Read-only header/version metadata where format parsing is reliable.
- Engine/build version markers, target platform markers, compression/encryption flags only when positively identified.
- Explicitly distinguish "container detected" from "container successfully parsed".
- Do not decrypt, unpack, or redistribute proprietary assets.

### 6. Reproducibility and export
- JSON report plus concise human-readable TXT/Markdown report.
- Schema version, app version/build, collection timestamp, per-section success/error status.
- Device facts separated from game facts; measured values separated from estimates/targets.
- Redact usernames, absolute paths, tree URIs, serials, Android IDs, IPs, email addresses and account identifiers.
- Export via Android Sharesheet/SAF to user-selected location. No network upload or automatic sharing.
- Include a diagnostic completeness score based only on successfully collected required fields; never label it "port compatibility score".

## Acceptance tests

1. Build and install on Android 15 arm64-v8a.
2. Run without game folder selected and produce device-only report.
3. Select extracted game folder using ACTION_OPEN_DOCUMENT_TREE; persist permission and inventory without modifying files.
4. Identify the actual SurrounDead Shipping EXE and report PE machine/import/sections without crashing on malformed input.
5. Inventory Pak/IoStore containers and distinguish detection from parsing.
6. Export JSON and text report; verify redaction and that no binary/game asset is included.
7. Re-run and compare stable device/PE facts; timestamps and live memory/thermal values may differ.
8. Test no-root operation, low-storage handling, cancellation, revoked URI permissions and very large directory trees.

## Critical engineering rules

- A device report alone cannot establish that SurrounDead will run.
- The game-specific PE/container report is the highest-value next input.
- Never report a PSS value larger than physical RAM without flagging the measurement as invalid.
- Never claim the APK is playable. This APK diagnoses the device and the user's locally selected game package only.
- Do not require the user to re-download game files or send them to a server.
