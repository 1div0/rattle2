#!/usr/bin/env python3
"""Focused checks for the release builder's fail-closed and reproducible parts."""

import importlib.util
import io
import json
from pathlib import Path
import tarfile
import tempfile
import unittest
from unittest import mock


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


if __name__ == "__main__":
    unittest.main()
