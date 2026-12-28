#!/usr/bin/env python3
"""Focused checks for the release builder's fail-closed and reproducible parts."""

import importlib.util
import io
import json
from pathlib import Path
import tarfile
import tempfile
import unittest
from types import SimpleNamespace
from unittest import mock
import zipfile


HERE = Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location("ffi_release_package", HERE / "package.py")
assert SPEC and SPEC.loader
PACKAGE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(PACKAGE)
PACKAGE.CURRENT_COMMIT = "a" * 40


class PackageTests(unittest.TestCase):
    def test_timestamped_archive_is_refused(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "bad.tar.gz"
            with path.open("wb") as stream:
                import gzip

                with gzip.GzipFile(fileobj=stream, mode="wb", mtime=0) as compressed:
                    with tarfile.open(fileobj=compressed, mode="w") as archive:
                        item = tarfile.TarInfo("file")
                        item.size = 1
                        item.mtime = 1
                        archive.addfile(item, io.BytesIO(b"x"))
            with self.assertRaises(SystemExit):
                PACKAGE.verify_tar(path)

    def test_missing_exported_symbol_is_refused(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "lib.a").write_bytes(b"archive")
            headers = root / "include"
            headers.mkdir()
            (headers / "demo.h").write_text("void demo_required(void);\n")
            completed = mock.Mock(returncode=0, stdout="00000000 T another\n", stderr="")
            with mock.patch.object(PACKAGE.shutil, "which", return_value="nm"), mock.patch.object(
                PACKAGE.subprocess, "run", return_value=completed
            ):
                with self.assertRaisesRegex(SystemExit, "missing exported symbol demo_required"):
                    PACKAGE.verify_native(root, headers)

    def test_stale_library_attestation_is_refused(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "lib.a").write_bytes(b"archive")
            (root / "metadata.json").write_text(json.dumps({"source_commit": "b" * 40}))
            with self.assertRaisesRegex(SystemExit, "came from source commit"):
                PACKAGE.verify_native(root, root / "include")

    def test_archive_bytes_are_reproducible(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            first = root / "one.tar.gz"
            second = root / "two.tar.gz"
            entries = {"b": b"2", "a": b"1"}
            PACKAGE.tar_write(first, entries)
            PACKAGE.tar_write(second, entries)
            self.assertEqual(first.read_bytes(), second.read_bytes())

    def test_macos_wheel_uses_importable_extension_suffix(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            binding = root / "bindings"
            package = binding / "python" / "demo"
            package.mkdir(parents=True)
            (package / "__init__.py").write_text("from ._native import value\n")
            target = root / "libraries" / "mac-arm64"
            target.mkdir(parents=True)
            (target / "libdemo_py.dylib").write_bytes(b"native")
            out = root / "out"
            args = SimpleNamespace(name="demo", version="1.0.0")
            PACKAGE.wheel(
                out,
                args,
                {"schema": 1, "name": "demo", "version": "1.0.0"},
                binding,
                target,
                "cp311-abi3",
                "mac-arm64",
            )
            archive = next(out.glob("*.whl"))
            with zipfile.ZipFile(archive) as value:
                names = value.namelist()
                self.assertIn("demo/_native.abi3.so", names)
                self.assertNotIn("demo/_native.abi3.dylib", names)

    def test_npm_archive_has_a_single_package_root(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            binding = root / "bindings" / "node"
            binding.mkdir(parents=True)
            (binding / "index.mjs").write_text("export {};\n")
            (binding / "index.d.ts").write_text("export {};\n")
            libraries = root / "libraries" / "linux-x64"
            libraries.mkdir(parents=True)
            (libraries / "demo.node").write_bytes(b"addon")
            out = root / "out"
            args = SimpleNamespace(name="demo", version="1.0.0")
            PACKAGE.npm(
                out,
                args,
                {"schema": 1, "name": "demo", "version": "1.0.0"},
                root / "bindings",
                root / "libraries",
                False,
            )
            archive = next(out.glob("*.tgz"))
            with tarfile.open(archive, "r:gz") as value:
                names = [item.name for item in value.getmembers()]
                self.assertTrue(names)
                self.assertTrue(all(name.startswith("package/") for name in names))
                self.assertIn("package/package.json", names)
                self.assertIn("package/demo.node", names)


if __name__ == "__main__":
    unittest.main()
