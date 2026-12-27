#!/bin/sh
set -eu
exec cc -std=gnu17 -O2 -Wall -Wextra -Werror -pthread -o "$1" tests/image/rattle/snek_runner/process.c tests/image/.tmp/proofs/snek_runner.foreign/imports.o
