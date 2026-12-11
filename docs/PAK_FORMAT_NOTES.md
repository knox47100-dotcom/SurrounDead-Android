# Unreal Pak footer format notes

## Purpose and scope

This note documents the read-only footer parser implemented in translator/src/pak_probe.rs and mirrored by Android's PakFooterProbe.kt. It is a bounded metadata parser only. It does not parse the index, decrypt data, decompress files, verify the index SHA-1, extract files or mount a virtual filesystem.

## On-disk layout used by the parser

Unreal Pak footer fields are little-endian. The serialized footer is not always simply the 44-byte common record followed by an encryption flag. For known versions, the optional encryption key GUID and encrypted-index flag precede the magic; newer versions append compression-method names and, for version 9, a frozen-index flag.

| Pak version | Prefix before magic | Fields after common 44 bytes | Total bytes |
|---|---:|---|---:|
| 1–3 | none | none | 44 |
| 4–6 | encrypted-index flag (1) | none | 45 |
| 7 | key GUID (16), encrypted flag (1) | none | 61 |
| 8A | key GUID (16), encrypted flag (1) | four 32-byte method names | 189 |
| 8B | key GUID (16), encrypted flag (1) | five 32-byte method names | 221 |
| 9 | key GUID (16), encrypted flag (1) | frozen flag (1), five 32-byte names | 222 |
| 10–11 | key GUID (16), encrypted flag (1) | five 32-byte method names | 221 |

Version 8 has two known serialized layouts. The parser tries both known sizes and accepts only a layout consistent with the version field. Unknown versions and noncanonical boolean bytes fail closed.

The common 44-byte record is magic (4 bytes), version (4), index offset (8), index size (8), and index SHA-1 (20). The magic value is 0x5A6F12E1.

For versions before 8, the parser reports historical default compression method names Zlib, Gzip, and Oodle. For version 8 and later it reports serialized ASCII method names. This is metadata only; a listed name does not mean a decoder is present or supported.

## Validation performed

- Caller-provided tail window must end exactly at EOF and be no larger than 1 MiB.
- Candidate footer must fit entirely in the supplied window and end exactly at the physical EOF; embedded/stale footer-like byte sequences earlier in the tail are rejected.
- Only known version/layout combinations are accepted.
- Encryption and frozen-index flags must be canonical 0 or 1.
- Index offset and size must be nonnegative/nonzero and their checked sum must remain before the footer and within the file.
- Compression method names must be printable ASCII followed only by zero padding.
- Rust and Kotlin unit tests use synthetic files for versions 3, 6, 7, both version-8 layouts, 9, 10 and 11, plus malformed flags, bounds, overflows, unknown versions and invalid name padding.

## Latest hardening

- The Rust and Kotlin parsers now test only the candidate whose serialized layout ends at the physical end of the file. They no longer scan earlier positions in the tail, which could mistake arbitrary payload bytes for an embedded footer.
- Synthetic regression tests were added in both implementations using a valid-looking footer followed by trailing bytes; the expected result is rejection.
- These changes are source-level only until the Rust and Android test suites run successfully.

## Important unresolved questions

1. The user's actual Pak files have not yet been read by a successful Android build. No real file has been confirmed to use any of these layouts.
2. The exact Unreal Pak version and version-8 subversion of the game remain unknown.
3. The index format may include additional version-specific structures, encrypted indexes, path-hash indexes or other features. No index parser is implemented.
4. IoStore containers, if present in a complete game folder, need a separate format investigation.

## References

- UEViewer Pak format declarations: https://github.com/gildor2/UEViewer/blob/master/Unreal/FileSystem/UnArchivePak.h
- UEViewer Pak footer and index reader: https://github.com/gildor2/UEViewer/blob/master/Unreal/FileSystem/UnArchivePak.cpp
- Unreal Pak format overview and version-size table: https://reverseengineering.wiki/index.php/Format%3AUnreal_Engine_pak_file
- Epic FPakInfo API documentation: https://dev.epicgames.com/documentation/unreal-engine/API/Runtime/PakFile/FPakInfo?application_version=5.8

These references document format structure; they do not establish compatibility with the user's game files.


## Confirmed on the user's POCO C71 — SurrounDead package (2026-12-10)

The user's on-device read-only report confirms that both supplied archives have structurally valid version-11 footers. The Android SAF scanner examined 272 documents across 66 folders with zero read errors. The two real files are:

| File | Size | Version | Index offset | Index size | Encrypted index | Footer offset | Declared methods |
|---|---:|---:|---:|---:|---|---:|---|
| `SurrounDead-Windows.pak` | 1,614,785,687 | 11 | 1,612,702,484 | 679,834 | no | 1,614,785,466 | Oodle |
| `CrashReportClient.pak` | 6,610,107 | 11 | 6,493,832 | 24,793 | no | 6,609,886 | Zlib |

Both GUID fields are all zero. Version 11 is the FNV64 bug-fix format and uses the UE4.25+ primary index with path-hash and full-directory index descriptors. The primary index SHA-1 and secondary index hashes have **not yet been checked** against the actual bytes. Oodle is only a declared codec name; this report does not show that an Oodle decoder is present.

## Next bounded parser stage

A Kotlin-only diagnostic stage has been added for the primary v11 index header. It reads at most 1 MiB from the declared index range, verifies the footer SHA-1, parses the FString mount point, entry count, path-hash seed, optional secondary-index descriptors, encoded-entry byte count and non-encoded-file count, and requires exact byte consumption. It does not decode encoded entry records, read secondary index regions, list file paths, decompress assets, or mount a VFS. Non-zero non-encoded-file counts are rejected until that table is implemented.

The first actual-device run of this new probe is still required. Automated Android unit tests are now included in the Android workflow so malformed/truncated index fixtures and SHA-1 mismatches are exercised before a new diagnostics APK is accepted.
