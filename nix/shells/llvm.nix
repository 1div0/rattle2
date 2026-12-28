{
  pkgs,
  lib,
  isLinux,
}:
let
  llvm = pkgs.llvmPackages_23;
  cpu = pkgs.stdenv.hostPlatform.parsed.cpu.name;
  # Without the `cc` that would take the place of the other shell's.
  tools = pkgs.runCommand "llvm-tools" { } ''
    mkdir -p "$out/bin"
    ln -s ${llvm.clang}/bin/clang ${lib.getBin llvm.llvm}/bin/{dsymutil,opt,llc,llvm-ar,llvm-dlltool,llvm-dwarfdump,llvm-link,llvm-lto2,llvm-nm,llvm-objcopy,llvm-objdump,llvm-pdbutil,llvm-readobj,llvm-size,llvm-strip,llvm-symbolizer} "$out/bin"
    # They link for each target, and need nothing else of it.
    ln -s ${lib.getBin llvm.lld}/bin/{ld.lld,ld64.lld,lld-link,wasm-ld} "$out/bin"
  '';
  # For another target than this host.
  MIR2LLVM_CLANG = "${lib.getBin llvm.clang-unwrapped}/bin/clang";
  # The hosted runtime allocation fixture uses the same pinned mimalloc object
  # as the bootstrap shell. It is a test input, never a default application
  # allocator.
  mimalloc =
    if isLinux then
      pkgs.runCommand "mir2llvm-mimalloc" { } ''
        mkdir -p "$out"
        ${MIR2LLVM_CLANG} -target ${cpu}-unknown-linux-musl -O3 -std=c17 -DNDEBUG -DMI_MALLOC_OVERRIDE -fno-builtin-malloc \
          -nostdlibinc -isystem ${lib.getDev pkgs.musl}/include -I ${pkgs.mimalloc.src}/include \
          -c ${pkgs.mimalloc.src}/src/static.c -o "$out/malloc.o"
      ''
    else
      null;
in
{
  # `mir2llvm` writes text for just this LLVM, which has the version of rustc's own. `just llvm` and `just llvm-bench` use this shell.
  llvm = pkgs.mkShellNoCC (
    {
      packages = [
        tools
      ]
      ++ lib.optionals isLinux [
        pkgs.perf
        pkgs.time
      ];
      inherit MIR2LLVM_CLANG;
    }
    // lib.optionalAttrs isLinux {
      MIR2LLVM_TEST_ALLOCATOR = "${mimalloc}/malloc.o";
    }
  );
}
// lib.optionalAttrs isLinux {
  # What `rattle/stdlib.sh` builds the ARM64 compiler and its tools with, so that they run on any Linux. It is for use in the general
  # shell, as `llvm` is.
  bootstrap =
    let
      inherit ((lib.importTOML ../../rust-toolchain.toml).toolchain) channel;
    in
    pkgs.mkShellNoCC {
      packages = [
        tools
        (pkgs.rust-bin.stable.${channel}.minimal.override { targets = [ "${cpu}-unknown-linux-musl" ]; })
      ];
      inherit MIR2LLVM_CLANG;
      # For `--musl` of `mir2llvm/examples/hosted.rs`.
      MIR2LLVM_MUSL = pkgs.runCommand "musl-root" { } ''
        mkdir -p "$out/lib"
        ln -s ${lib.getDev pkgs.musl}/include "$out"
        ln -s ${lib.getLib pkgs.musl}/lib/{crt1.o,crti.o,crtn.o,libc.a} "$out/lib"
        ln -s ${llvm.compiler-rt}/lib/linux/libclang_rt.builtins-${cpu}.a "$out/lib/libclang_rt.builtins.a"
        # In place of musl's own `malloc`, whose one lock all threads wait for: the contracts of `core` took 6 times as long with it.
        ${MIR2LLVM_CLANG} -target ${cpu}-unknown-linux-musl -O3 -std=c17 -DNDEBUG -DMI_MALLOC_OVERRIDE -fno-builtin-malloc \
          -nostdlibinc -isystem "$out/include" -I ${pkgs.mimalloc.src}/include -c ${pkgs.mimalloc.src}/src/static.c -o "$out/lib/malloc.o"
        install -m 644 ${pkgs.mimalloc.src}/LICENSE "$out/LICENSE-MIMALLOC"
      '';
    };
}
