import json
import tempfile
import unittest
from pathlib import Path

from scripts.inspect_unreal_package import inspect, PAK_MAGIC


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

    def test_detects_source_directory_and_target_build_script_case_insensitively(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            source = root / "Source" / "Game" / "Private"
            source.mkdir(parents=True)
            (source / "Main.cpp").write_text("// source", encoding="utf-8")
            (root / "Game.Target.cs").write_text("// target", encoding="utf-8")

            report = inspect(root)

            self.assertEqual(report["assessment"], "project_or_source_indicators_found")
            self.assertIn("Source", report["source_tree_indicators"])
            self.assertIn("Game.Target.cs", report["source_tree_indicators"])
            self.assertIn("Source/Game/Private/Main.cpp", report["source_code_files"])

    def test_empty_source_folder_is_not_enough_to_claim_source_available(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "Source").mkdir()
            (root / "Config").mkdir()

            report = inspect(root)

            self.assertEqual(report["assessment"], "insufficient_evidence")

    def test_rejects_non_directory(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "file"
            path.write_text("x", encoding="utf-8")
            with self.assertRaises(NotADirectoryError):
                inspect(path)


    def test_inspects_iostore_header_and_pairs_ucas_read_only(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            toc = root / "Content" / "Paks" / "pakchunk0.utoc"
            data = root / "Content" / "Paks" / "pakchunk0.ucas"
            partition = root / "Content" / "Paks" / "pakchunk0_s1.ucas"
            toc.parent.mkdir(parents=True)
            header = bytearray(144)
            header[:16] = b"-==--==--==--==-"
            header[16] = 3
            import struct
            struct.pack_into("<9I", header, 20, 144, 1, 2, 12, 1, 32, 65536, 0, 2)
            struct.pack_into("<Q", header, 88, 1024 * 1024)
            toc.write_bytes(header)
            data.write_bytes(b"data")
            partition.write_bytes(b"partition")
            before = (toc.read_bytes(), data.read_bytes(), partition.read_bytes())

            report = inspect(root)

            self.assertTrue(report["io_store_toc_headers"][0]["valid_header"])
            self.assertEqual(report["io_store_toc_headers"][0]["version"], 3)
            self.assertEqual(
                set(report["io_store_pairs"][0]["ucas_candidates"]),
                {"Content/Paks/pakchunk0.ucas", "Content/Paks/pakchunk0_s1.ucas"},
            )
            self.assertEqual((toc.read_bytes(), data.read_bytes(), partition.read_bytes()), before)

    def test_reports_truncated_or_invalid_iostore_header(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            toc = root / "broken.utoc"
            toc.write_bytes(b"-==--==--==--==-")
            report = inspect(root)
            self.assertFalse(report["io_store_toc_headers"][0]["valid_header"])
            self.assertEqual(report["io_store_toc_headers"][0]["error"], "truncated_header")


if __name__ == "__main__":
    unittest.main()
