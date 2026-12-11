#!/usr/bin/env python3
"""Read-only inventory of an Unreal Engine game folder.

This tool never edits, extracts, renames, or deletes game files. It reports
whether the supplied folder looks like a packaged Windows build or contains
the project/source structure needed for a native Unreal Android build.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import struct
from pathlib import Path
from typing import Any

PAK_MAGIC = 0x5A6F12E1
UTOC_MAGIC = b"-==--==--==--==-"
UTOC_HEADER_SIZE = 144
MAX_UTOC_ENTRIES = 4_000_000
MAX_UTOC_BLOCKS = 4_000_000
GAME_EXTENSIONS = {".pak", ".utoc", ".ucas", ".uasset", ".umap", ".ubulk", ".uexp"}
EXECUTABLE_SUFFIXES = {".exe", ".dll"}
SOURCE_CODE_SUFFIXES = {".c", ".cc", ".cpp", ".h", ".hh", ".hpp", ".inl", ".cs"}


def sha256_file(path: Path, chunk_size: int = 1024 * 1024) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(chunk_size), b""):
            digest.update(chunk)
    return digest.hexdigest()


def read_build_version(path: Path) -> dict[str, Any] | None:
    try:
        value = json.loads(path.read_text(encoding="utf-8-sig"))
    except (OSError, UnicodeError, json.JSONDecodeError):
        return None
    if not isinstance(value, dict):
        return None
    keys = ("MajorVersion", "MinorVersion", "PatchVersion", "Changelist", "BranchName")
    return {key: value[key] for key in keys if key in value}


def has_pak_footer_magic(path: Path) -> bool:
    """Detect the standard Unreal Pak footer magic without parsing/extracting it."""
    try:
        size = path.stat().st_size
        if size < 4:
            return False
        with path.open("rb") as stream:
            stream.seek(max(0, size - 4096))
            tail = stream.read(4096)
        return struct.pack("<I", PAK_MAGIC) in tail
    except OSError:
        return False



def inspect_iostore_header(path: Path) -> dict[str, Any]:
    """Read only the fixed 144-byte IoStore TOC header; never reads UCAS payloads."""
    try:
        with path.open("rb") as stream:
            header = stream.read(UTOC_HEADER_SIZE)
        size = path.stat().st_size
    except OSError as exc:
        return {"path": path.name, "valid_header": False, "error": type(exc).__name__}
    result: dict[str, Any] = {"path": path.name, "size_bytes": size, "valid_header": False}
    if len(header) != UTOC_HEADER_SIZE:
        result["error"] = "truncated_header"
        return result
    if header[:16] != UTOC_MAGIC:
        result["error"] = "bad_magic"
        return result

    version = header[16]
    header_size, entries, blocks, block_entry_size, method_count, method_len, block_size, dir_size, partitions = struct.unpack_from("<9I", header, 20)
    flags = header[80]
    encryption_method = header[81]
    perfect_hash_count = struct.unpack_from("<I", header, 84)[0]
    partition_size = struct.unpack_from("<Q", header, 88)[0]
    overflow_count = struct.unpack_from("<I", header, 96)[0]
    problems = []
    if not 1 <= version <= 10:
        problems.append("unsupported_version")
    if header_size != UTOC_HEADER_SIZE:
        problems.append("invalid_header_size")
    if block_entry_size != 12:
        problems.append("invalid_compressed_block_entry_size")
    if entries > MAX_UTOC_ENTRIES:
        problems.append("entry_count_exceeds_limit")
    if blocks > MAX_UTOC_BLOCKS:
        problems.append("compressed_block_count_exceeds_limit")
    if method_count > 64 or method_len > 64 or (method_count and method_len == 0):
        problems.append("invalid_compression_method_table")
    if block_size == 0:
        problems.append("invalid_compression_block_size")
    if flags & ~0x1F:
        problems.append("unknown_container_flags")
    if dir_size > 256 * 1024 * 1024:
        problems.append("directory_index_exceeds_limit")
    if version >= 3 and (partitions == 0 or partition_size == 0):
        problems.append("invalid_partition_metadata")
    if version < 4 and perfect_hash_count:
        problems.append("unexpected_perfect_hash_count")
    if version < 5 and overflow_count:
        problems.append("unexpected_hash_overflow_count")
    if version < 10 and encryption_method:
        problems.append("unexpected_encryption_method")
    if version >= 10 and encryption_method > 2:
        problems.append("unknown_encryption_method")

    result.update({
        "valid_header": not problems,
        "version": version,
        "entry_count": entries,
        "compressed_block_count": blocks,
        "compression_block_size": block_size,
        "compression_method_name_count": method_count,
        "directory_index_size": dir_size,
        "partition_count": partitions if version >= 3 else 1,
        "partition_size": partition_size if version >= 3 else None,
        "container_flags": flags,
        "encrypted": bool(flags & 0x02),
        "signed": bool(flags & 0x04),
        "indexed": bool(flags & 0x08),
        "encryption_method": encryption_method if version >= 10 else 0,
        "problems": problems,
        "inspection_scope": "fixed_header_only",
    })
    return result


def inspect(root: Path, include_hashes: bool = False) -> dict[str, Any]:
    root = root.resolve()
    if not root.is_dir():
        raise NotADirectoryError(str(root))

    files: list[Path] = []
    directories: list[Path] = []
    for current, dirs, names in os.walk(root, followlinks=False):
        dirs[:] = [name for name in dirs if name not in {".git", ".gradle", "Saved", "DerivedDataCache"}]
        base = Path(current)
        directories.extend(base / name for name in dirs)
        files.extend(base / name for name in names)

    def rel(path: Path) -> str:
        return path.relative_to(root).as_posix()

    projects = [p for p in files if p.suffix.lower() == ".uproject"]
    plugin_descriptors = [p for p in files if p.suffix.lower() == ".uplugin"]
    build_scripts = [
        p for p in files
        if p.name.lower() == "build.cs" or p.name.lower().endswith(".target.cs")
    ]
    source_dirs = [p for p in directories if p.name.lower() == "source"]
    source_code_files = [p for p in files if p.suffix.lower() in SOURCE_CODE_SUFFIXES]
    source_code_ancestors = {
        parent
        for source_file in source_code_files
        for parent in source_file.parents
    }
    source_tree_markers = (
        [rel(p) for p in projects]
        + [rel(p) for p in plugin_descriptors]
        + [rel(p) for p in build_scripts]
        + [
            rel(directory)
            for directory in source_dirs
            if directory in source_code_ancestors
        ]
    )
    # A Source directory counts only when it actually contains source files.
    source_tree_markers = list(dict.fromkeys(source_tree_markers))

    build_versions = [
        p for p in files
        if p.name.lower() == "build.version"
        and ("engine/build" in rel(p).lower() or rel(p).lower() == "build.version")
    ]
    version_data = next((read_build_version(p) for p in build_versions if read_build_version(p)), None)

    executables = [p for p in files if p.suffix.lower() == ".exe"]
    pak_files = [p for p in files if p.suffix.lower() == ".pak"]
    containers = [p for p in files if p.suffix.lower() in {".utoc", ".ucas"}]
    utoc_files = [p for p in files if p.suffix.lower() == ".utoc"]
    ucas_files = [p for p in files if p.suffix.lower() == ".ucas"]
    loose_assets = [p for p in files if p.suffix.lower() in {".uasset", ".umap", ".ubulk", ".uexp"}]
    android_libraries = [p for p in files if p.suffix.lower() == ".so"]

    win64_exes = [rel(p) for p in executables if "win64" in rel(p).lower()]
    pak_details = [
        {
            "path": rel(p),
            "size_bytes": p.stat().st_size,
            "standard_footer_magic_found": has_pak_footer_magic(p),
            **({"sha256": sha256_file(p)} if include_hashes else {}),
        }
        for p in pak_files
    ]

    packaged_windows = bool(executables and (pak_files or containers))
    project_available = bool(source_tree_markers)
    if project_available:
        assessment = "project_or_source_indicators_found"
    elif packaged_windows:
        assessment = "packaged_windows_build_only_detected"
    else:
        assessment = "insufficient_evidence"

    return {
        "root": str(root),
        "read_only": True,
        "assessment": assessment,
        "engine_build_version": version_data,
        "project_descriptors": [rel(p) for p in projects],
        "plugin_descriptors": [rel(p) for p in plugin_descriptors],
        "source_tree_indicators": source_tree_markers[:200],
        "source_code_files": [rel(p) for p in source_code_files[:500]],
        "windows_executables": [rel(p) for p in executables],
        "win64_executables": win64_exes,
        "pak_files": pak_details,
        "io_store_containers": [
            {"path": rel(p), "size_bytes": p.stat().st_size}
            for p in containers
        ],
        "io_store_toc_headers": [
            {**inspect_iostore_header(p), "path": rel(p)}
            for p in utoc_files[:200]
        ],
        "io_store_pairs": [
            {
                "utoc": rel(toc),
                "ucas_candidates": [
                    rel(data) for data in ucas_files
                    if data.parent == toc.parent
                    and (data.stem == toc.stem or data.stem.startswith(toc.stem + "_s"))
                ],
            }
            for toc in utoc_files[:200]
        ],
        "loose_unreal_assets": [
            {"path": rel(p), "size_bytes": p.stat().st_size}
            for p in loose_assets[:500]
        ],
        "android_shared_libraries": [rel(p) for p in android_libraries],
        "file_count": len(files),
        "directory_count": len(directories),
        "notes": [
            "This is a structural inventory, not a game decompiler.",
            "A .pak/.utoc/.ucas file is not an Unreal project or Android build target.",
            "A Source directory is reported only when source-code files are present.",
            "No game content is extracted, modified, or redistributed.",
            "Absence of source indicators does not prove source code does not exist elsewhere.",
        ],
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("game_folder", type=Path, help="Root folder of the user's own game copy")
    parser.add_argument("--sha256", action="store_true", help="Hash Pak files (can take time)")
    parser.add_argument("--output", type=Path, help="Write JSON report to this separate path")
    args = parser.parse_args()

    report = inspect(args.game_folder, include_hashes=args.sha256)
    rendered = json.dumps(report, indent=2, ensure_ascii=False)
    if args.output:
        args.output.write_text(rendered + "\n", encoding="utf-8")
    print(rendered)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
