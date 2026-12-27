"""make.py

Runs in the sandbox, and compiles /ours/hosted into /proofs/hosted_mir. It is `rattle/mirtext` but for its `main`, and has the
compiler's own reader of what a crate says of its foreign functions. `rattle/steps.py` can't make it, as an edit there or in
`rattle/mirtext` would print the MIR of all proven crates again.
"""

import re
import shutil
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, "/ours")
import steps

USES = ["compiler/backend/abi/ffi/foreign", "compiler/backend/bodies:mir_library", "compiler/backend/codegen"]
USES += ["compiler/backend/object", "compiler/base", "compiler/encoding", "compiler/limits", "compiler/mir"]
# The modules of `rattle/mirtext` that write MIR.
SHARED = ["json", "names", "print"]


def sources():
    source = Path("/tmp/hosted/src")
    shutil.copytree("/ours/hosted/src", source)
    for name in SHARED:
        shutil.copyfile(f"/ours/mirtext/src/{name}.rt", source / f"{name}.rt")
    return source / "main.rt"


def main():
    root = sources()
    script = """
        source bootstrap/steps.sh
        for label; do crates "$label"; done | awk '!seen[$0]++' | while read -r crate; do
            echo "$(name "$crate") $(root "$crate")" $(for dep in $(dependencies "$crate"); do name "$dep"; done)
        done"""
    command = ["bash", "-euo", "pipefail", "-c", script, "bash", *USES, "library/std"]
    listed = subprocess.run(command, check=True, capture_output=True, text=True).stdout
    crates = []
    for line in listed.splitlines():
        crate, *rest = line.split()
        if crate == "table_listings":
            # Only AnTT can print its source, which the standard library's bundle has.
            rest.insert(0, str(steps.STDLIB / "listings.rt"))
        crates.append(f"{crate}={','.join(rest)}")
    uses = [re.split("[/:]", it)[-1] for it in USES]
    crates.append(f"hosted_mir={root},core,std,{','.join(uses)}")
    library = ",".join(steps.standard_library(Path("library")))
    steps.rattle("build", steps.PROOFS / "hosted_mir", "--unproved", "-O3", "--crate-name", "hosted_mir", "--library-crates", library, *crates)


if __name__ == "__main__":
    main()
