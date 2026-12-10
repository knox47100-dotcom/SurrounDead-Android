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
PROJECT_SUFFIXES = {".uproject"}
SOURCE_MARKERS = {"Source", "Config", "Plugins", "Intermediate", "Build"}
GAME_EXTENSIONS = {".pak", ".utoc", ".ucas", ".uasset", ".umap", ".ubulk", ".uexp"}
EXECUTABLE_SUFFIXES = {".exe", ".dll"}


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


def inspect(root: Path, include_hashes: bool = False) -> dict[str, Any]:
    root = root.resolve()
    if not root.is_dir():
        raise NotADirectoryError(str(root))

    files: list[Path] = []
    for current, dirs, names in os.walk(root, followlinks=False):
        dirs[:] = [name for name in dirs if name not in {".git", ".gradle", "Saved", "DerivedDataCache"}]
        base = Path(current)
        files.extend(base / name for name in names)

    def rel(path: Path) -> str:
        return path.relative_to(root).as_posix()

    projects = [p for p in files if p.suffix.lower() in PROJECT_SUFFIXES]
    build_versions = [
        p for p in files
        if p.name.lower() == "build.version" and
        ("engine/build" in rel(p).lower() or rel(p).lower() == "build.version")
    ]
    version_data = next((read_build_version(p) for p in build_versions if read_build_version(p)), None)

    buckets: dict[str, list[Path]] = {
        "executables": [], "pak": [], "containers": [], "loose_assets": [],
        "android_native_libraries": [], "source_indicators": [],
    }
    for path in files:
        suffix = path.suffix.lower()
        low = rel(path).lower()
        if suffix == ".exe":
            buckets["executables"].append(path)
        elif suffix == ".pak":
            buckets["pak"].append(path)
        elif suffix in {".utoc", ".ucas"}:
            buckets["containers"].append(path)
        elif suffix in {".uasset", ".umap", ".ubulk", ".uexp"}:
            buckets["loose_assets"].append(path)
        elif suffix == ".so":
            buckets["android_native_libraries"].append(path)
        if path.name in SOURCE_MARKERS or suffix in {".uproject", ".uplugin", ".target.cs"}:
            buckets["source_indicators"].append(path)

    source_tree_markers = [
        rel(p) for p in files
        if p.name in {"Build.cs", "Target.cs"} or p.suffix.lower() in {".uproject", ".uplugin"}
    ]
    win64_exes = [rel(p) for p in buckets["executables"] if "win64" in rel(p).lower()]
    pak_details = [
        {
            "path": rel(p),
            "size_bytes": p.stat().st_size,
            "standard_footer_magic_found": has_pak_footer_magic(p),
            **({"sha256": sha256_file(p)} if include_hashes else {}),
        }
        for p in buckets["pak"]
    ]

    packaged_windows = bool(buckets["executables"] and (buckets["pak"] or buckets["containers"]))
    project_available = bool(projects or source_tree_markers)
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
        "source_tree_indicators": source_tree_markers[:200],
        "windows_executables": [rel(p) for p in buckets["executables"]],
        "win64_executables": win64_exes,
        "pak_files": pak_details,
        "io_store_containers": [
            {"path": rel(p), "size_bytes": p.stat().st_size}
            for p in buckets["containers"]
        ],
        "loose_unreal_assets": [
            {"path": rel(p), "size_bytes": p.stat().st_size}
            for p in buckets["loose_assets"][:500]
        ],
        "android_shared_libraries": [rel(p) for p in buckets["android_native_libraries"]],
        "file_count": len(files),
        "notes": [
            "This is a structural inventory, not a game decompiler.",
            "A .pak/.utoc/.ucas file is not an Unreal project or Android build target.",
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
