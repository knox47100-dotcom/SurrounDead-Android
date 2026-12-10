import json
import tempfile
import unittest
from pathlib import Path

from scripts.inspect_unreal_package import inspect, has_pak_footer_magic, PAK_MAGIC


class UnrealPackageInspectorTests(unittest.TestCase):
    def test_detects_packaged_windows_layout_without_mutating_files(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            exe = root / "SurrounDead" / "Binaries" / "Win64" / "SurrounDead-Win64-Shipping.exe"
            pak = root / "SurrounDead" / "Content" / "Paks" / "pakchunk0-Windows.pak"
            exe.parent.mkdir(parents=True)
            pak.parent.mkdir(parents=True)
            exe.write_bytes(b"MZ" + b"\0" * 30)
            pak.write_bytes(b"game-data" + PAK_MAGIC.to_bytes(4, "little"))
            before = (exe.read_bytes(), pak.read_bytes())

            report = inspect(root)

            self.assertEqual(report["assessment"], "packaged_windows_build_only_detected")
            self.assertEqual(len(report["windows_executables"]), 1)
            self.assertTrue(report["pak_files"][0]["standard_footer_magic_found"])
            self.assertEqual((exe.read_bytes(), pak.read_bytes()), before)

    def test_detects_project_descriptor(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "Example.uproject").write_text("{}", encoding="utf-8")
            report = inspect(root)
            self.assertEqual(report["assessment"], "project_or_source_indicators_found")
            self.assertEqual(report["project_descriptors"], ["Example.uproject"])

    def test_rejects_non_directory(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "file"
            path.write_text("x", encoding="utf-8")
            with self.assertRaises(NotADirectoryError):
                inspect(path)


if __name__ == "__main__":
    unittest.main()
