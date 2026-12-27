"""pack.py CRATE ROOT FUNCTION...

Runs in the sandbox, and writes what /proofs/hosted_mir makes of a crate with only the standard library below it, whose root is below
/ours, to /proofs/CRATE.hosted.json. The source of its shims goes to /proofs/CRATE.shims.rs. It proves nothing.
"""

import subprocess
import sys
import shutil
from pathlib import Path

sys.path.insert(0, "/ours")
import steps
from hosted import compiler


def main():
    name, root, *functions = sys.argv[1:]
    # Exporting the pinned compiler's own MIR gives this source edit the same complete
    # dependency graph as the bundle build. The old helper package is never reused.
    export = Path("/tmp/compiler-export")
    subprocess.run(
        ["/rattle/rattle/bootstrap/export-compiler-mir.sh", export, "/stdlib/rattle"],
        check=True,
    )
    out = Path("/tmp/hosted-packages")
    out.mkdir()
    compiler.main(export, out, steps.PROOFS / "join", steps.PROOFS / "hosted_mir")
    shutil.copyfile(out / f"{name}.hosted.json", steps.PROOFS / f"{name}.hosted.json")


main()
