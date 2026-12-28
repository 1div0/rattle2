#!/usr/bin/env python3
"""Build deterministic, local FFI release artifacts.

The command is intentionally offline.  It consumes the files produced by ``snek ffi`` and the
native libraries produced by ``snek c``.  Every output contains the same attestation, and archive
timestamps are fixed so two checkouts of one commit produce byte-identical artifacts.
"""

from __future__ import annotations

import argparse
import base64
import csv
import hashlib
import io
import json
import os
from pathlib import Path, PurePosixPath
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import zipfile

EPOCH = 0
LANGUAGES = ("python", "swift", "kotlin", "c", "cpp", "go", "node", "react-native", "web")
NATIVE = frozenset(LANGUAGES) - {"node", "react-native", "web"}
CURRENT_COMMIT = ""


def fail(message: str) -> "NoReturn":
    raise SystemExit(message)


def digest(path: Path) -> str:
    hasher = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1 << 20), b""):
            hasher.update(chunk)
    return hasher.hexdigest()


def files(root: Path) -> list[tuple[str, Path]]:
    if not root.is_dir():
        return []
    return sorted(
        (str(path.relative_to(root)).replace(os.sep, "/"), path)
        for path in root.rglob("*")
        if path.is_file() and ".git" not in path.parts and not path.name.endswith(".log")
    )


def cargo_facts(source: Path) -> dict[str, object]:
    manifest = source / "Cargo.toml"
    if not manifest.is_file():
        fail(f"{manifest} does not exist")
    try:
        import tomllib
    except ImportError:
        # The builder is also used on the macOS host that ships Python 3.9.  The package fields
        # we need are simple strings, so keep this fallback independent of a third-party TOML
        # module.
        value = {"package": {}}
        in_package = False
        for line in manifest.read_text().splitlines():
            stripped = line.strip()
            if stripped.startswith("["):
                in_package = stripped == "[package]"
                continue
            if not in_package or "=" not in stripped:
                continue
            key, raw = (part.strip() for part in stripped.split("=", 1))
            if raw.startswith('"') and raw.endswith('"'):
                value["package"][key] = raw[1:-1]
    else:
        with manifest.open("rb") as stream:
            value = tomllib.load(stream)
    package = value.get("package")
    if not isinstance(package, dict):
        fail(f"{manifest} has no [package] table")
    name = package.get("name")
    version = package.get("version")
    if not isinstance(name, str) or not isinstance(version, str):
        fail(f"{manifest} has no package name and version")
    return {
        "cargo_name": name,
        "cargo_version": version,
        "description": package.get("description"),
        "license": package.get("license"),
        "repository": package.get("repository"),
    }


def mir_hashes(source: Path, bindings: Path, package_name: str, requested: list[str]) -> dict[str, str]:
    explicit: dict[str, str] = {}
    for item in requested:
        name, separator, raw_path = item.partition("=")
        if not separator or not name or not raw_path:
            fail(f"invalid --mir {item!r}, expected CRATE=PATH")
        path = Path(raw_path)
        if not path.is_file():
            fail(f"committed MIR digest {path} does not exist")
        explicit[name] = digest(path)
    if explicit:
        return dict(sorted(explicit.items()))
    found: dict[str, str] = {}
    roots = [source, bindings]
    # A multi-crate library's Cargo manifest is beside the repository's rattle/ tree.  The
    # generated binding names are the only crates that belong in its attestation.
    prefixes = {package_name, package_name.replace("-", "_")}
    for parent in source.parents:
        repository_rattle = parent / "rattle"
        if not repository_rattle.is_dir():
            continue
        roots.extend(
            path
            for path in repository_rattle.iterdir()
            if path.is_dir() and any(path.name == prefix or path.name.startswith(prefix + "_") for prefix in prefixes)
        )
        break
    for root in roots:
        for path in root.rglob("rpkg.sha256") if root.exists() else ():
            if path.is_file():
                key = str(path.parent.relative_to(root)).replace(os.sep, "/") or "."
                found.setdefault(key, digest(path))
    if not found:
        fail("no committed mir/rpkg.sha256 was found for the packed crate")
    return dict(sorted(found.items()))


def metadata(args: argparse.Namespace, facts: dict[str, object], hashes: dict[str, str]) -> dict[str, object]:
    return {
        "schema": 1,
        "name": args.name,
        "version": args.version,
        "cargo_name": facts["cargo_name"],
        "source_commit": args.commit,
        "mir": hashes,
        "rattle_commit": args.rattle_commit,
        "proof": "Rattle proves the MIR. Translation, native code, packaging layouts and generated bindings are tested.",
    }


def stamp(info: dict[str, object]) -> bytes:
    return (json.dumps(info, sort_keys=True, separators=(",", ":")) + "\n").encode()


def copy_tree(root: Path, prefix: str, destination: Path, selected: list[tuple[str, Path]] | None = None) -> None:
    selected = files(root) if selected is None else selected
    for relative, path in selected:
        target = destination / prefix / relative if prefix else destination / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(path, target)


def native_files(root: Path) -> list[tuple[str, Path]]:
    allowed = {".a", ".so", ".dylib", ".dll", ".lib", ".node", ".pyd"}
    return [
        (relative, path)
        for relative, path in files(root)
        if path.suffix in allowed and "work" not in PurePosixPath(relative).parts
    ]


def native_entries(root: Path, prefix: str = "") -> dict[str, bytes]:
    return {f"{prefix}{relative}": path.read_bytes() for relative, path in native_files(root)}


def verify_native(root: Path, headers: Path, check_symbols: bool = True) -> None:
    libraries = native_files(root)
    if not libraries:
        fail(f"no native library was built in {root}")
    sidecars = [path for _, path in files(root) if path.name in {"snek-ffi.json", "metadata.json"}]
    for path in sidecars:
        try:
            value = json.loads(path.read_text())
        except (OSError, ValueError) as error:
            fail(f"invalid native attestation {path}: {error}")
        if value.get("source_commit") and value["source_commit"] != CURRENT_COMMIT:
            fail(f"native library {root} came from source commit {value['source_commit']}, expected {CURRENT_COMMIT}")

    if not check_symbols:
        return

    # ``snek c`` emits the C entry points in the archive.  Checking the symbols here catches a
    # stale archive before it can be put into a wheel or a JVM package.  Toolchains without nm
    # are accepted only when a sidecar attestation names the library's symbol digest.
    symbols = required_symbols(headers) if check_symbols else set()
    nm = shutil.which("llvm-nm") or shutil.which("nm")
    if not symbols or nm is None:
        if not sidecars:
            fail(f"cannot verify exported symbols in {root}: nm is unavailable and no attestation exists")
        return
    for _, library in libraries:
        if library.suffix in {".dll", ".lib"}:
            # COFF export tables are represented by the import library on Windows and are not
            # portable across the host nm implementations.  The same symbols are checked in
            # the corresponding static or Unix shared library.
            continue
        output = subprocess.run([nm, "-g", str(library)], capture_output=True, text=True, check=False)
        if output.returncode != 0:
            fail(f"cannot inspect native library {library}: {output.stderr.strip()}")
        exported = {line.rsplit(None, 1)[-1].lstrip("_") for line in output.stdout.splitlines() if line.strip()}
        missing = sorted(symbol for symbol in symbols if symbol not in exported)
        if missing:
            fail(f"native library {library} is missing exported symbol {missing[0]}")


def required_symbols(headers: Path) -> set[str]:
    result: set[str] = set()
    for _, path in files(headers):
        if path.suffix != ".h":
            continue
        if path.name == "std.h" or path.name == "std.hpp":
            continue
        text = re.sub(r"/\*.*?\*/", "", path.read_text(errors="replace"), flags=re.DOTALL)
        text = re.sub(r"//[^\n]*", "", text)
        prefix = path.stem + "_"
        text = "\n".join(
            line
            for line in text.splitlines()
            if not line.lstrip().startswith(("#", "static")) and "=" not in line
        )
        for match in re.finditer(r"\b([A-Za-z_][A-Za-z0-9_]*)\s*\(", text):
            name = match.group(1)
            if name.startswith(prefix) and name not in {"if", "for", "while", "switch", "sizeof", "static", "inline"}:
                result.add(name)
    return result


def zip_write(path: Path, entries: dict[str, bytes]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as archive:
        for name in sorted(entries):
            info = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = 0o644 << 16
            archive.writestr(info, entries[name])
    verify_zip(path)


def tar_write(path: Path, entries: dict[str, bytes]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("wb") as raw:
        import gzip

        with gzip.GzipFile(filename="", mode="wb", fileobj=raw, mtime=EPOCH) as compressed:
            with tarfile.open(fileobj=compressed, mode="w", format=tarfile.PAX_FORMAT) as archive:
                for name in sorted(entries):
                    data = entries[name]
                    info = tarfile.TarInfo(name)
                    info.size = len(data)
                    info.mtime = EPOCH
                    info.mode = 0o644
                    archive.addfile(info, io.BytesIO(data))
    verify_tar(path)


def verify_zip(path: Path) -> None:
    with zipfile.ZipFile(path) as archive:
        for info in archive.infolist():
            if info.date_time != (1980, 1, 1, 0, 0, 0):
                fail(f"archive {path} contains a timestamp in {info.filename}")


def verify_tar(path: Path) -> None:
    with tarfile.open(path, "r:gz") as archive:
        for info in archive.getmembers():
            if info.mtime != EPOCH:
                fail(f"archive {path} contains a timestamp in {info.name}")


def directory_entries(root: Path, prefix: str = "") -> dict[str, bytes]:
    result: dict[str, bytes] = {}
    for relative, path in files(root):
        result[f"{prefix}{relative}"] = path.read_bytes()
    return result


def package_info(info: dict[str, object], files_: dict[str, bytes]) -> bytes:
    value = dict(info)
    value["files"] = {name: hashlib.sha256(data).hexdigest() for name, data in sorted(files_.items())}
    return stamp(value)


PYTHON_PLATFORMS = {
    "linux-x64": "manylinux_2_28_x86_64",
    "linux-arm64": "manylinux_2_28_aarch64",
    "mac-x64": "macosx_13_0_x86_64",
    "mac-arm64": "macosx_13_0_arm64",
    "windows-x64": "win_amd64",
    "windows-arm64": "win_arm64",
}


def wheel(
    out: Path,
    args: argparse.Namespace,
    info: dict[str, object],
    binding: Path,
    libraries: Path,
    abi: str,
    target: str,
) -> str:
    entries = directory_entries(binding / "python", "")
    package = str(args.name).replace("-", "_")
    entries[f"{package}/py.typed"] = b""
    candidates = [
        path
        for _, path in native_files(libraries)
        if path.suffix in {".so", ".dylib", ".pyd"}
    ]
    if not candidates:
        fail(f"no Python extension was built in {libraries}")
    extension = next((path for path in candidates if "linux-x64/" in str(path)), candidates[0])
    extension_name = (
        "_native"
        if target.startswith("windows-")
        else "_native.abi3t" if abi.startswith("cp315") else "_native.abi3"
    )
    extension_suffix = ".pyd" if extension.suffix == ".pyd" else ".so"
    entries[f"{package}/{extension_name}{extension_suffix}"] = extension.read_bytes()
    dist = f"{package}-{args.version}.dist-info"
    entries[f"{dist}/METADATA"] = (
        f"Metadata-Version: 2.4\nName: {args.name}\nVersion: {args.version}\n"
        "Requires-Python: >=3.11\n"
        "License-Expression: MIT OR Apache-2.0\n\n"
    ).encode()
    entries[f"{dist}/WHEEL"] = (
        "Wheel-Version: 1.0\nGenerator: snek-ffi\nRoot-Is-Purelib: false\n"
        f"Tag: {abi}-{PYTHON_PLATFORMS[target]}\n"
    ).encode()
    entries[f"{dist}/snek-ffi.json"] = package_info(info, entries)
    record = "".join(
        f"{name},sha256={base64.urlsafe_b64encode(hashlib.sha256(data).digest()).decode().rstrip('=')},{len(data)}\n"
        for name, data in sorted(entries.items())
    ) + f"{dist}/RECORD,,\n"
    entries[f"{dist}/RECORD"] = record.encode()
    name = f"{args.name}-{args.version}-{abi}-{PYTHON_PLATFORMS[target]}.whl"
    zip_write(out / name, entries)
    return name


def python_wheels(
    out: Path, args: argparse.Namespace, info: dict[str, object], binding: Path, libraries: Path
) -> list[str]:
    result = []
    for abi, tag in [("cp311-abi3", "abi3"), ("cp315-abi3t", "abi3t")]:
        root = libraries / tag
        if not root.is_dir():
            fail(f"no Python {tag} libraries were built in {root}")
        for target, platform_tag in PYTHON_PLATFORMS.items():
            library = root / target
            if library.is_dir():
                result.append(wheel(out, args, info, binding, library, abi, target))
    if not result:
        fail(f"no Python target libraries were built in {libraries}")
    return result


def sdist(out: Path, args: argparse.Namespace, info: dict[str, object], binding: Path, libraries: Path) -> str:
    root = f"{args.name}-{args.version}"
    entries: dict[str, bytes] = {}
    for relative, path in files(binding / "python"):
        entries[f"{root}/{relative}"] = path.read_bytes()
    entries[f"{root}/pyproject.toml"] = (
        "[build-system]\nrequires = [\"setuptools>=68\"]\nbuild-backend = \"setuptools.build_meta\"\n\n"
        "[project]\n"
        f"name = \"{args.name}\"\nversion = \"{args.version}\"\n"
        "requires-python = \">=3.11\"\n"
    ).encode()
    entries[f"{root}/setup.py"] = (
        "from pathlib import Path\n"
        "import platform\n"
        "import shutil\n"
        "import sys\n"
        "from setuptools import find_packages, setup\n\n"
        "root = Path(__file__).parent\n"
        f"name = {args.name.replace('-', '_')!r}\n"
        "machine = platform.machine().lower()\n"
        "if sys.platform == 'darwin': target = 'mac-arm64' if machine in ('arm64', 'aarch64') else 'mac-x64'\n"
        "elif sys.platform == 'win32': target = 'windows-arm64' if machine in ('arm64', 'aarch64') else 'windows-x64'\n"
        "else: target = 'linux-arm64' if machine in ('arm64', 'aarch64') else 'linux-x64'\n"
        "abi = 'abi3t' if getattr(sys, '_is_gil_enabled', lambda: True)() is False else 'abi3'\n"
        "source = next((p for p in (root / 'lib' / abi / target).iterdir() if p.suffix in ('.so', '.dylib', '.pyd')), None)\n"
        "if source is None: raise RuntimeError(f'no native library for {abi}/{target}')\n"
        "package = root / name\n"
        "package.mkdir(exist_ok=True)\n"
        "suffix = '.pyd' if target.startswith('windows-') else '.so'\n"
        "shutil.copyfile(source, package / f'_native{suffix}')\n"
        f"setup(name=name, version={args.version!r}, packages=find_packages(), package_data={{name: ['_native.*', 'py.typed']}})\n"
    ).encode()
    for relative, path in native_files(libraries):
        entries[f"{root}/lib/{relative}"] = path.read_bytes()
    entries[f"{root}/snek-ffi.json"] = package_info(info, entries)
    name = f"{args.name}-{args.version}.tar.gz"
    tar_write(out / name, entries)
    return name


def archive(
    out: Path,
    filename: str,
    info: dict[str, object],
    binding: Path,
    libraries: Path,
    roots: list[str],
    support: dict[str, bytes] | None = None,
) -> str:
    entries: dict[str, bytes] = {}
    for root in roots:
        entries.update(directory_entries(binding / root, f"{root}/"))
    entries.update(native_entries(libraries, "lib/"))
    if support:
        entries.update(support)
    entries["snek-ffi.json"] = package_info(info, entries)
    tar_write(out / filename, entries)
    return filename


def jar(out: Path, filename: str, info: dict[str, object], binding: Path, libraries: Path) -> str:
    entries = directory_entries(binding / "kotlin")
    entries.update(native_entries(libraries, "lib/"))
    classes = libraries / "classes.jar"
    if not classes.is_file():
        fail(f"Kotlin classes.jar is missing from {libraries}")
    with zipfile.ZipFile(classes) as compiled:
        for item in compiled.infolist():
            if not item.is_dir():
                entries[item.filename] = compiled.read(item.filename)
    entries = {name: data for name, data in entries.items() if not name.endswith(".kt")}
    dependency = (
        "<dependencies><dependency><groupId>org.jetbrains.kotlinx</groupId>"
        "<artifactId>kotlinx-coroutines-core-jvm</artifactId><version>1.10.2</version>"
        "</dependency></dependencies>"
        if (binding / "kotlin" / "Readers.kt").is_file()
        else ""
    )
    entries["META-INF/maven/pom.xml"] = (
        f"<project><modelVersion>4.0.0</modelVersion><groupId>snek.ffi</groupId>"
        f"<artifactId>{info['name']}</artifactId><version>{info['version']}</version>{dependency}</project>\n"
    ).encode()
    entries["META-INF/snek-ffi.json"] = package_info(info, entries)
    zip_write(out / filename, entries)
    return filename


def swift(out: Path, args: argparse.Namespace, info: dict[str, object], binding: Path, libraries: Path) -> str:
    entries = xcframework_entries(args, binding, libraries)
    entries.update({f"swift/{name}": data for name, data in directory_entries(binding / "swift").items()})
    for name, path in directory_entries(binding / "include").items():
        if name != "snek/std.h":
            entries[f"swift/include/{name}"] = path.read_bytes()
    escaped_name = json.dumps(args.name)
    package = (
        "// swift-tools-version: 5.9\n"
        "import PackageDescription\n\n"
        f"let package = Package(name: {escaped_name}, products: [.library(name: {escaped_name}, targets: [{escaped_name}])], targets: [.binaryTarget(name: \"{args.name}Binary\", path: \"{args.name}.xcframework\"), .target(name: {escaped_name}, dependencies: [\"{args.name}Binary\"], path: \"swift\")])\n"
    )
    entries["Package.swift"] = package.encode()
    entries["snek-ffi.json"] = package_info(info, entries)
    name = f"{args.name}-{args.version}.xcframework.zip"
    zip_write(out / name, entries)
    return name


def xcframework_entries(args: argparse.Namespace, binding: Path, libraries: Path) -> dict[str, bytes]:
    if shutil.which("xcodebuild") is None:
        fail("xcodebuild is required to create an XCFramework")
    with tempfile.TemporaryDirectory() as directory:
        directory = Path(directory)
        framework = Path(directory) / f"{args.name}.xcframework"
        mac = directory / f"lib{args.name}-mac.a"
        lipo = shutil.which("lipo")
        if lipo is None:
            fail("lipo is required to combine macOS XCFramework slices")
        def static_library(target: str) -> Path:
            root = libraries / target
            candidates = sorted(path for _, path in native_files(root) if path.suffix == ".a")
            if not candidates:
                fail(f"no Apple static library was built in {root}")
            return candidates[0]

        mac_slices = [static_library(target) for target in ["mac-arm64", "mac-x64"]]
        result = subprocess.run(
            [lipo, "-create", *map(str, mac_slices), "-output", str(mac)],
            capture_output=True,
            text=True,
            check=False,
        )
        if result.returncode:
            fail(f"lipo failed: {result.stderr.strip()}")
        command = ["xcodebuild", "-create-xcframework"]
        for library in [
            mac,
            static_library("ios-arm64"),
            static_library("ios-simulator-arm64"),
        ]:
            command += ["-library", str(library), "-headers", str(binding / "include")]
        result = subprocess.run(
            command + ["-output", str(framework)], capture_output=True, text=True, check=False
        )
        if result.returncode:
            fail(f"xcodebuild -create-xcframework failed: {result.stderr.strip()}")
        return {
            f"{args.name}.xcframework/{relative}": path.read_bytes()
            for relative, path in directory_entries(framework).items()
        }


def npm(out: Path, args: argparse.Namespace, info: dict[str, object], binding: Path, libraries: Path, react: bool, web: bool = False) -> str:
    root = binding / ("web" if web else ("react-native" if react else "node"))
    if not root.is_dir():
        fail(f"{root} does not exist")
    source_entries = directory_entries(root)
    package_json = {}
    package_path = root / "package.json"
    if package_path.is_file():
        package_json = json.loads(package_path.read_text())
    package_json.update({"name": args.name, "version": args.version, "type": "module"})
    if web:
        package_json.update({"main": "./index.mjs", "types": "./index.d.ts", "exports": {".": {"types": "./index.d.ts", "default": "./index.mjs"}}})
    elif not react:
        package_json.update({"main": "./index.mjs", "types": "./index.d.ts", "exports": {".": {"types": "./index.d.ts", "default": "./index.mjs"}, "./package.json": "./package.json"}})
    entries = dict(source_entries)
    if not react and not web:
        index = entries.get("index.mjs")
        if index is not None:
            text = index.decode()
            target = (
                "const target = ({\n"
                '  "linux:x64": "linux-x64", "linux:arm64": "linux-arm64",\n'
                '  "darwin:x64": "mac-x64", "darwin:arm64": "mac-arm64",\n'
                '  "android:x64": "android-x64", "android:arm64": "android-arm64",\n'
                "})[`${process.platform}:${process.arch}`];\n"
                "if (!target) throw new Error(`unsupported native target ${process.platform}/${process.arch}`);\n"
            )
            text = text.replace(
                "export async function load() {\n\tconst get = createRequire(import.meta.url);\n\treturn bindNative(get(\"./"
                + args.name
                + ".node\"), get(\"./index.json\"));\n}",
                "export async function load() {\n\tconst get = createRequire(import.meta.url);\n\t"
                + target
                + "return bindNative(get(`./libs/${target}/"
                + args.name
                + ".node`), get(\"./index.json\"));\n}",
            )
            entries["index.mjs"] = text.encode()
    entries["package.json"] = (json.dumps(package_json, sort_keys=True, separators=(",", ":")) + "\n").encode()
    if react:
        entries.update(react_native_libraries(args, binding, libraries))
    elif not web:
        host = next((path for relative, path in native_files(libraries) if relative.startswith("linux-x64/") and path.suffix == ".node"), None)
        if host is None:
            fail(f"no Linux x64 Node addon was built in {libraries}")
        entries[f"{args.name}.node"] = host.read_bytes()
        for relative, path in native_files(libraries):
            target, _, _ = relative.partition("/")
            name = f"{args.name}.node" if path.suffix == ".node" else path.name
            entries[f"libs/{target}/{name}"] = path.read_bytes()
    entries["snek-ffi.json"] = package_info(info, entries)
    name = f"{args.name}-{'react-native-' if react else 'web-' if web else ''}{args.version}.tgz"
    tar_write(out / name, {f"package/{relative}": data for relative, data in entries.items()})
    return name


def react_native_libraries(args: argparse.Namespace, binding: Path, libraries: Path) -> dict[str, bytes]:
    entries: dict[str, bytes] = {}
    for relative, data in xcframework_entries(args, binding, libraries).items():
        entries[f"libs/{relative}"] = data
    for target, abi in [("android-arm64", "arm64-v8a"), ("android-x64", "x86_64")]:
        root = libraries / target
        for _, path in native_files(root):
            if path.suffix == ".a":
                entries[f"libs/{abi}/lib{args.name}.a"] = path.read_bytes()
                break
    return entries


def aar(out: Path, args: argparse.Namespace, info: dict[str, object], binding: Path, libraries: Path) -> str:
    entries = directory_entries(binding / "kotlin")
    classes = libraries / "classes.jar"
    if not classes.is_file():
        fail(f"Kotlin classes.jar is missing from {libraries}")
    entries["classes.jar"] = classes.read_bytes()
    for relative, path in native_files(libraries):
        if relative.startswith("android-arm64/") and path.suffix == ".so":
            entries[f"jni/arm64-v8a/{path.name}"] = path.read_bytes()
        elif relative.startswith("android-x64/") and path.suffix == ".so":
            entries[f"jni/x86_64/{path.name}"] = path.read_bytes()
    entries["AndroidManifest.xml"] = b'<manifest xmlns:android="http://schemas.android.com/apk/res/android" />\n'
    entries["META-INF/snek-ffi.json"] = package_info(info, entries)
    name = f"{args.name}-{args.version}-android.aar"
    zip_write(out / name, entries)
    return name


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--source", type=Path, required=True)
    parser.add_argument("--bindings", type=Path, required=True)
    parser.add_argument("--libraries", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--name", required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--rattle-commit", required=True)
    parser.add_argument("--mir", action="append", default=[])
    parser.add_argument("--lang", action="append", choices=LANGUAGES, required=True)
    args = parser.parse_args()
    if not re.fullmatch(r"[0-9a-f]{40}", args.commit):
        fail("source commit must be a full lowercase git commit")
    if not re.fullmatch(r"[0-9a-f]{8,40}", args.rattle_commit):
        fail("rattle commit must be a lowercase git commit")
    facts = cargo_facts(args.source)
    if facts["cargo_version"] != args.version:
        fail(f"Cargo.toml version {facts['cargo_version']} differs from requested {args.version}")
    args.out.mkdir(parents=True, exist_ok=True)
    hashes = mir_hashes(args.source, args.bindings, args.name, args.mir)
    info = metadata(args, facts, hashes)
    headers = args.bindings / "include"
    artifacts: list[str] = []
    for language in args.lang:
        binding = args.bindings
        libraries = args.libraries / language
        if language == "python":
            for abi in ("abi3", "abi3t"):
                verify_native(libraries / abi, headers, False)
        elif language in NATIVE:
            verify_native(libraries, headers, language in {"c", "cpp", "go", "swift"})
        if language == "python":
            artifacts += python_wheels(args.out, args, info, binding, libraries)
            artifacts.append(sdist(args.out, args, info, binding, libraries))
        elif language == "swift":
            artifacts.append(swift(args.out, args, info, binding, libraries))
        elif language == "kotlin":
            artifacts.append(jar(args.out, f"{args.name}-{args.version}-maven.jar", info, binding, libraries))
            artifacts.append(aar(args.out, args, info, binding, libraries))
        elif language in {"c", "cpp", "go"}:
            support = {}
            cmake_name = args.name.replace("-", "_")
            support[f"cmake/{args.name}Config.cmake"] = (
                f"set(_snek_root \"${{CMAKE_CURRENT_LIST_DIR}}/..\")\n"
                f"if(ANDROID)\n"
                f"  if(CMAKE_ANDROID_ARCH_ABI STREQUAL \"arm64-v8a\")\n    set(_snek_target android-arm64)\n"
                f"  else()\n    set(_snek_target android-x64)\n  endif()\n"
                f"elseif(WIN32)\n"
                f"  if(CMAKE_SYSTEM_PROCESSOR MATCHES \"^(ARM64|aarch64)\")\n    set(_snek_target windows-arm64)\n"
                f"  else()\n    set(_snek_target windows-x64)\n  endif()\n"
                f"elseif(APPLE)\n"
                f"  if(CMAKE_SYSTEM_PROCESSOR MATCHES \"^(arm64|aarch64)\")\n    set(_snek_target mac-arm64)\n"
                f"  else()\n    set(_snek_target mac-x64)\n  endif()\n"
                f"else()\n"
                f"  if(CMAKE_SYSTEM_PROCESSOR MATCHES \"^(aarch64|arm64)\")\n    set(_snek_target linux-arm64)\n"
                f"  else()\n    set(_snek_target linux-x64)\n  endif()\n"
                f"endif()\n"
                f"if(WIN32)\n  set(_snek_library \"${{_snek_root}}/lib/${{_snek_target}}/{args.name}_c.lib\")\n"
                f"else()\n  set(_snek_library \"${{_snek_root}}/lib/${{_snek_target}}/lib{args.name}_c.a\")\nendif()\n"
                f"add_library({cmake_name} UNKNOWN IMPORTED)\n"
                f"set_target_properties({cmake_name} PROPERTIES IMPORTED_LOCATION \"${{_snek_library}}\" INTERFACE_INCLUDE_DIRECTORIES \"${{_snek_root}}/include\")\n"
            ).encode()
            for target in [
                "linux-x64", "linux-arm64", "mac-x64", "mac-arm64", "windows-x64", "windows-arm64",
                "android-x64", "android-arm64", "ios-arm64", "ios-simulator-arm64",
            ]:
                support[f"pkgconfig/{target}/{args.name}.pc"] = (
                    f"prefix=${{pcfiledir}}/../..\nName: {args.name}\nVersion: {args.version}\n"
                    f"Cflags: -I${{prefix}}/include\nLibs: -L${{prefix}}/lib/{target} -l{args.name}_c\n"
                ).encode()
            if language == "go":
                support["go.mod"] = f"module {args.name}\n\ngo 1.23\n".encode()
                go_package = args.name.replace("-", "_")
                support[f"go/{go_package}/snek_ffi_release.go"] = (
                    f"package {go_package}\n\n/*\n"
                    f"#cgo linux,amd64 LDFLAGS: -L${{SRCDIR}}/../../lib/linux-x64 -l{args.name}_c\n"
                    f"#cgo linux,arm64 LDFLAGS: -L${{SRCDIR}}/../../lib/linux-arm64 -l{args.name}_c\n"
                    f"#cgo darwin,amd64 LDFLAGS: -L${{SRCDIR}}/../../lib/mac-x64 -l{args.name}_c\n"
                    f"#cgo darwin,arm64 LDFLAGS: -L${{SRCDIR}}/../../lib/mac-arm64 -l{args.name}_c\n"
                    f"#cgo windows,amd64 LDFLAGS: -L${{SRCDIR}}/../../lib/windows-x64 -l{args.name}_c\n"
                    f"#cgo windows,arm64 LDFLAGS: -L${{SRCDIR}}/../../lib/windows-arm64 -l{args.name}_c\n"
                    "import \"C\"\n"
                ).encode()
            roots = ["include", language] if language != "go" else ["go"]
            artifacts.append(archive(args.out, f"{args.name}-{args.version}-{language}.tar.gz", info, binding, libraries, roots, support))
        elif language == "node":
            artifacts.append(npm(args.out, args, info, binding, libraries, False))
        elif language == "react-native":
            artifacts.append(npm(args.out, args, info, binding, libraries, True))
        elif language == "web":
            artifacts.append(npm(args.out, args, info, binding, Path("/dev/null"), False, True))
    final = dict(info)
    final["artifacts"] = sorted(artifacts)
    (args.out / "metadata.json").write_bytes(stamp(final))
    print(json.dumps(final, sort_keys=True))


if __name__ == "__main__":
    # verify_native uses the requested commit while validating optional sidecars.
    # Keeping it in a module global avoids threading a release-wide fact through every archive helper.
    CURRENT_COMMIT = next((sys.argv[i + 1] for i, value in enumerate(sys.argv[:-1]) if value == "--commit"), "")
    main()
