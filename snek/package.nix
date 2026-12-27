# `snek` for any repository: the executable, which has our scripts in it, with the programs that it starts.
{
  lib,
  makeRustPlatform,
  makeBinaryWrapper,
  pkg-config,
  zstd,
  rust-bin,
  binaryen,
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
        ../flake.lock
        ../flake.nix
        ../nix/shells/default.nix
        ../mir2llvm
        ../mir2rs
        ../mir2wasmgc
        # Its hash is in `snek`, once there.
        (lib.fileset.maybeMissing ../mir2rs-rt)
        ../rattle-ir
        ../rattle-lower
        ../rattle-typed
        ../rattle/corpus/join
        ../rattle/cpython
        ../rattle/cpython_glue
        ../rattle/cpython_raw
        ../rattle/cpython_values
        ../rattle/ffi_free
        ../rattle/ffi_parked
        ../rattle/ffi_runtime
        ../rattle/history
        ../rattle/interpret
        ../rattle/interpret.sh
        ../rattle/lines
        ../rattle/mirtext
        ../rattle/print.sh
        ../rattle/record
        ../rattle/steps.py
        ../snek
        ../snek-ffi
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
    # The user's own come first, but for the sandbox, whose version is ours.
    postInstall = ''
      wrapProgram "$out/bin/snek" \
        --suffix PATH : ${
          lib.makeBinPath [
            curl
            git
            gnutar
            python3
            binaryen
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
