# shellcheck shell=bash
# Shared by the standalone and read-only /proc/sys tests. The caller owns $work.
# shellcheck disable=SC2154
# Exercise the actual proof commands without bwrap or Nix.
unset SNEK_RATTLE_ROOT
if command -v bwrap >/dev/null || command -v nix >/dev/null; then
    PATH=$(python3 -I - "$work" <<'PYTHON'
import os, pathlib, sys
paths = []
for index, folder in enumerate(os.get_exec_path()):
    source = pathlib.Path(folder).absolute()
    if any((source / name).exists() for name in ("bwrap", "nix")):
        target = pathlib.Path(sys.argv[1]) / f"bin{index}"
        target.mkdir()
        for entry in source.iterdir():
            if entry.name not in ("bwrap", "nix"):
                (target / entry.name).symlink_to(entry)
        source = target
    paths.append(str(source))
print(os.pathsep.join(paths))
PYTHON
	)
	export PATH
fi
if command -v bwrap >/dev/null || command -v nix >/dev/null; then echo "unexpected proof dependency on PATH" >&2; exit 1; fi
