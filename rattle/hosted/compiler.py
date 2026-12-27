"""Inside sandbox.sh, turn export-compiler-mir.sh's /export into hosted packages in /out.

The first time, /tools has x86-64 join and hosted_mir. Their own packages let ARM do the same job thereafter.
"""

import shutil
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, "/ours")
import steps
from hosted import make as hosted
from lines import make as lines

LIBRARY = ",".join(steps.standard_library(Path("library")))


def compile_mir(name, root, dependencies, export):
    """Reuse exactly the interfaces that compiled the other crates."""
    words = ["--crate-name", name, "--library-crates", LIBRARY]
    for dep in dependencies:
        words.extend(["--interface", export / f"{dep}.interface", "--codegen-interface", export / f"{dep}.codegen-interface"])
    path = Path(f"/tmp/{name}.mir")
    steps.rattle("mir", path, *words, root)
    return path


def package(name, files, join, hosted_mir, out):
    whole = Path("/tmp/whole")
    subprocess.run([join, whole, name, *files], check=True)
    with (out / f"{name}.hosted.json").open("wb") as file:
        subprocess.run([hosted_mir, whole, f"{name}::main", "os::thread_local::destroy_all"], stdout=file, check=True)


def main(export=Path("/export"), out=Path("/out"), join=Path("/tools/join"), hosted_mir=Path("/tools/hosted_mir")):
    subprocess.run(["sha256sum", "--check", "--quiet", "SHA256SUMS"], cwd=export, check=True)
    crates = {}
    for line in (export / "crates").read_text().splitlines():
        name, _, *deps = line.split()
        crates[name] = deps
    files = {name: export / f"{name}.mir" for name in crates}
    package("rattle", files.values(), join, hosted_mir, out)
    shutil.copyfile(export / "antt.shims", out / "antt.shims")

    # The same direct dependencies as steps.make_on_compiler and lines/make.py.
    common = "core std codegen object base encoding interpreter limits mir resolve syntax types mir_library file_header"
    programs = {
        "join": ("/ours/corpus/join/src/main.rt", common),
        "hosted_mir": (hosted.sources(), "core std foreign mir_library codegen object base encoding limits mir"),
        "mirtext": ("/ours/mirtext/src/main.rt", common),
        "interpret": ("/ours/interpret/src/main.rt", common),
        "lines": ("/ours/lines/src/main.rt", "core std base codegen driver encoding engine files limits mir mir_library object pool resolve syntax"),
    }
    for name, (root, uses) in programs.items():
        deps = uses.split()
        needed = set(deps)
        for crate in reversed(crates):
            if crate in needed:
                needed.update(crates[crate])
        inputs = {it: files[it] for it in crates if it in needed}
        if name == "lines":
            inputs["lower"] = compile_mir("lower", lines.marked(Path("/tmp/lower")), crates["lower"], export)
        package(name, [*inputs.values(), compile_mir(name, root, deps, export)], join, hosted_mir, out)


if __name__ == "__main__":
    main()
