# Hosted Linux programs

Use `mir2llvm::hosted::translate` with a program from `rattle_ir::pkg::program`, the path to its lowered `fn() -> u8` entry and the target options.
Include `os::thread_local::destroy_all` among the roots passed to `mirtext program` for programs with thread-local drops.
Compile `mir2llvm::hosted::RUNTIME` as a separate C23 object with the Linux target's headers.
Link it with the translated object, the ordinary runtime, pthreads and libm.

Run the following from the repository root on x86-64 Linux to generate the unproved fixture, compare the native binary and interpreter output, and run the translation with and without AddressSanitizer.

```sh
nix develop --command quest gate mir2llvm/tests/hosted/generate.sh
nix develop .#llvm --command quest gate mir2llvm/tests/hosted/run.sh
```

Copy the resulting `.tmp/hosted.json` to the same relative path on AArch64 Linux and run the second command there.
The interpreter models the thread and time part. The full fixture uses the native Rattle binary as its reference because the interpreter lacks filesystem and affinity calls.
The native binary at the pinned revision prints the worker drop only. The hosted process also checks the main thread's drop at exit.

`just llvm hosted` runs the separate Linux ABI and pthread checks included in `just ci`.
Rattle proofs cover MIR only. All checks here are tests.
