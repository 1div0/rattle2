"""pack.py CRATE ROOT FUNCTION...

Runs in the sandbox, and writes what /proofs/hosted_mir makes of a crate with only the standard library below it, whose root is below
/ours, to /proofs/CRATE.hosted.json. The source of its shims goes to /proofs/CRATE.shims.rs. It proves nothing.
"""

import subprocess
import sys
from pathlib import Path

sys.path.insert(0, "/ours")
import steps


def main():
    name, root, *functions = sys.argv[1:]
    library = list(steps.standard_library(Path("library")).values())
    named = ["--crate-name", name, "--library-crates", ",".join(it.name for it in library)]
    source = steps.each("--interface", [it.file("rti") for it in library])
    source += steps.each("--codegen-interface", [it.file("rtc") for it in library]) + [root]
    own = steps.PROOFS / name
    steps.rattle("bodies", f"{own}.rtb", *named, "--export-output", f"{own}.rtg", *source)
    steps.rattle("shims", f"{own}.shims.rs", *named, *source)
    whole = f"{own}.whole"
    bodies = [it.file("rtb") for it in library] + [f"{own}.rtb"]
    subprocess.run([steps.PROOFS / "join", whole, name, *bodies], check=True)
    with open(f"{own}.hosted.json", "wb") as out:
        subprocess.run([steps.PROOFS / "hosted_mir", whole, *functions], check=True, stdout=out)


main()
