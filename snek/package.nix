# Bundle the pinned runner sources and the tools used by standalone snek.
{
  lib,
  makeRustPlatform,
  makeBinaryWrapper,
  pkg-config,
  zstd,
  rust-bin,
  binaryen,
  llvmPackages_23,
  curl,
  git,
  gnutar,
  python3,
  version,
}:
let
  toolchain = (lib.importTOML ../rust-toolchain.toml).toolchain.channel;
  rust = rust-bin.stable.${toolchain}.minimal;
in
(makeRustPlatform {
  cargo = rust;
  rustc = rust;
}).buildRustPackage
  {
    pname = "snek";
    inherit version;
    # Cargo reads the manifest of every member of the workspace, and wants the sources that it names.
    src = lib.fileset.toSource {
      root = ../.;
      fileset = lib.fileset.unions [
        (lib.fileset.fileFilter (it: it.hasExt "rs" || it.name == "Cargo.toml") ../.)
        ../Cargo.lock
        ../mir2llvm
        ../mir2rs
        # Its hash is in `snek`, once there.
        (lib.fileset.maybeMissing ../mir2rs-rt)
        ../rattle-ir
        ../rattle-lower
        ../rattle/corpus/join
        ../rattle/cpython
        ../rattle/cpython_glue
        ../rattle/cpython_raw
        ../rattle/cpython_values
        ../rattle/ffi_free
        ../rattle/ffi_parked
        ../rattle/ffi_runtime
        ../rattle/history
        ../rattle/jni_raw
        ../rattle/interpret
        ../rattle/lines
        ../rattle/mirtext
        ../rattle/napi_raw
        ../rattle/napi_values
        ../rattle/hosted/pack.py
        ../rattle/hosted/compiler.py
        ../rattle/hosted/make.py
        ../rattle/hosted/src
        ../rattle/interpret.sh
        ../rattle/steps.py
        ../rattle/record
        ../rattle/sha256
        ../rattle/snek_key
        ../rattle/snek_ledger
        ../rattle/snek_plan
        ../rattle/snek_builds
        ../rattle/snek_schedule
        ../rattle/snek_standing
        ../rattle/snek_runner

        ../snek
        ../snek-ffi
        ../snek-release
        ../snek-ts
        ../snek.toml
      ];
    };
    cargoLock.lockFile = ../Cargo.lock;
    cargoBuildFlags = [
      "-p"
      "snek"
    ];
    env.SNEK_VERSION = version;
    # `just ci` tests it.
    doCheck = false;
    nativeBuildInputs = [
      makeBinaryWrapper
      pkg-config
    ];
    # Where nixpkgs has `zstd-sys` look.
    buildInputs = [ zstd ];
    # Prefer the user's own tools.
    postInstall = ''
      wrapProgram "$out/bin/snek" \
      --set MIR2LLVM_CLANG ${llvmPackages_23.clang-unwrapped}/bin/clang \
        --prefix PATH : ${
          lib.makeBinPath [
            binaryen
            llvmPackages_23.clang
            llvmPackages_23.llvm
            llvmPackages_23.lld
          ]
        } \
        --suffix PATH : ${
          lib.makeBinPath [
            curl
            git
            gnutar
            python3
          ]
        }
    '';
    meta = {
      description = "Checks and proves crates of Rattle, and translates what is proven";
      homepage = "https://github.com/kixel-ai/rattle2";
      license = with lib.licenses; [
        mit
        asl20
      ];
      mainProgram = "snek";
      platforms = lib.platforms.unix;
    };
  }
