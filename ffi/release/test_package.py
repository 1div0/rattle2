#!/usr/bin/env python3
"""Focused checks for the release builder's fail-closed and reproducible parts."""

import importlib.util
import io
import json
from pathlib import Path
import plistlib
import struct
import sys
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
COMMIT = "a" * 40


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

    def attested(self, root, name="linux-x64/libdemo_c.a", **changed):
        """A folder with one library, as `snek ffi pack` leaves it."""
        library = root / name
        library.parent.mkdir(parents=True, exist_ok=True)
        library.write_bytes(b"archive")
        said = {"source_commit": COMMIT, "crate": "demo_c", "mir": "m", "files": {name: PACKAGE.digest(library)}}
        (root / "snek-ffi.json").write_text(json.dumps({**said, **changed}))
        return library

    def test_missing_exported_symbol_is_refused(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.attested(root)
            headers = root / "include"
            headers.mkdir()
            (headers / "demo.h").write_text("void demo_required(void);\n")
            for listing, is_there in [("00000000 T another\n", False), ("00000000 T _demo_required\n", True)]:
                completed = mock.Mock(returncode=0, stdout=listing, stderr="")
                with mock.patch.object(PACKAGE.shutil, "which", return_value="llvm-nm"), mock.patch.object(
                    PACKAGE.subprocess, "run", return_value=completed
                ) as run:
                    if is_there:
                        PACKAGE.verify_native(root, COMMIT, {"demo_c": "m"}, headers)
                    else:
                        with self.assertRaisesRegex(SystemExit, "missing exported symbol demo_required"):
                            PACKAGE.verify_native(root, COMMIT, {"demo_c": "m"}, headers)
                    # What the library only calls is no export.
                    self.assertIn("--defined-only", run.call_args.args[0])

    def test_stale_library_is_refused(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            check = lambda: PACKAGE.verify_native(root, COMMIT, {"demo_c": "m"}, None)
            self.attested(root)
            check()
            self.attested(root, source_commit="b" * 40)
            with self.assertRaisesRegex(SystemExit, "came from source commit"):
                check()
            self.attested(root, mir="another")
            with self.assertRaisesRegex(SystemExit, "came from other MIR"):
                check()
            self.attested(root).write_bytes(b"an older one")
            with self.assertRaisesRegex(SystemExit, "isn't the one that was built"):
                check()
            (root / "snek-ffi.json").unlink()
            with self.assertRaisesRegex(SystemExit, "has no snek-ffi.json"):
                check()

    def test_stale_library_never_gets_into_a_wheel(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source, mir = root / "source", root / "rpkg.sha256"
            source.mkdir()
            (source / "Cargo.toml").write_text('[package]\nname = "demo"\nversion = "1.0.0"\n')
            mir.write_text("mir")
            for abi in ("abi3", "abi3t"):
                name = "linux-x64/libdemo_py.so"
                self.attested(root / "libraries/python" / abi, name, crate="demo_py", mir=PACKAGE.digest(mir))
            command = f"package.py --source {source} --bindings {root} --libraries {root}/libraries --out {root}/out --name demo"
            command += f" --version 1.0.0 --commit {COMMIT} --rattle-commit 12345678 --mir demo_py={mir} --lang python"
            (root / "libraries/python/abi3t/linux-x64/libdemo_py.so").write_bytes(b"an older one")
            with mock.patch.object(sys, "argv", command.split()):
                with self.assertRaisesRegex(SystemExit, "isn't the one that was built"):
                    PACKAGE.main()
            self.assertEqual(list((root / "out").glob("*.whl")), [])

    def test_xcframework_names_what_it_has(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "include/snek").mkdir(parents=True)
            for name in ("demo.h", "demo.hpp", "snek/std.h"):
                (root / "include" / name).write_text(name)
            for target in ("mac-arm64", "mac-x64", "ios-arm64", "ios-simulator-arm64"):
                library = root / "libraries" / target / "libdemo_c.a"
                library.parent.mkdir(parents=True)
                library.write_text(target)
            entries, targets = PACKAGE.xcframework(SimpleNamespace(name="demo"), root, root / "libraries")
            self.assertEqual(targets, ["ios-arm64", "ios-simulator-arm64", "mac-arm64", "mac-x64"])
            slices = plistlib.loads(entries["Info.plist"])["AvailableLibraries"]
            self.assertEqual(len(slices), 3)
            for it in slices:
                folder = it["LibraryIdentifier"]
                self.assertIn(f"{folder}/{it['LibraryPath']}", entries)
                headers = f"{folder}/{it['HeadersPath']}/C_demo"
                self.assertIn('header "demo.h"', entries[f"{headers}/module.modulemap"].decode())
                self.assertIn(f"{headers}/demo.h", entries)
                self.assertIn(f"{headers}/snek/std.h", entries)
                self.assertNotIn(f"{headers}/demo.hpp", entries)
            both = entries["macos-arm64_x86_64/libdemo.a"]
            for i, wanted in enumerate((b"mac-arm64", b"mac-x64")):
                at, size = struct.unpack_from(">II", both, 8 + 20 * i + 8)
                self.assertEqual(both[at : at + size], wanted)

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
            source = (HERE / "../../snek-ffi/src/native/node.mjs").read_text()
            (binding / "index.mjs").write_text(source.replace("NAME", "demo"))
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
                self.assertIn("package/libs/linux-x64/demo.node", names)
                index = value.extractfile("package/index.mjs").read().decode()
                self.assertIn("get(`./libs/${target}/demo.node`)", index)
            (binding / "index.mjs").write_text("export {};\n")
            with self.assertRaisesRegex(SystemExit, "doesn't load its addon"):
                PACKAGE.npm(out, args, {}, root / "bindings", root / "libraries", False)


if __name__ == "__main__":
    unittest.main()
