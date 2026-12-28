# The WebAssembly of `mir2llvm`.

# Test the web packages of `mir2llvm`, or only the tests with this name.
[group('test')]
[positional-arguments]
web-test *args:
    just llvm-web {{ args }}

# Compare mir2llvm WebAssembly with mir2rs and moq/js. With web, time receive and publish loops through streams and WebCodecs.
[group('bench')]
web-bench *web:
    rattle/snek.sh upstream parity/wire
    nix develop .#llvm --command quest gate mir2llvm/bench/run.py {{ web }}
