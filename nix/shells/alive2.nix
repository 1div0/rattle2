{ pkgs }:
let
  # `v23.0`, the newest that builds with LLVM 23: the next commit that matters, 2fbdde96, is for LLVM 24.
  release = (pkgs.alive2.override { inherit (pkgs.llvmPackages_23) llvm; }).overrideAttrs {
    version = "23.0";
    src = pkgs.fetchFromGitHub {
      owner = "AliveToolkit";
      repo = "alive2";
      rev = "a68009c9e81575bdcc249d3cc534514a76112221";
      hash = "sha256-Aaktd78j9lwcme8HS6+Ex1vL9++V71q2vt1hYMVMsCI=";
    };
  };
  # HEAD of 2026-12-29, with the LLVM 24 that it needs taken back out.
  head = release.overrideAttrs {
    version = "23.0-unstable-2026-12-29";
    src = pkgs.fetchFromGitHub {
      owner = "AliveToolkit";
      repo = "alive2";
      rev = "b263a0c9fb828e2b1903868b042dd570054c75c5";
      hash = "sha256-gerRvQspn8/ZJupsTQPGW867jAhTggQB1y/N9ZH1mW0=";
    };
    patches = [ ../../mir2llvm-tv/alive2/llvm23.patch ];
    ninjaFlags = [ "alive-tv" ];
    installPhase = "install -Dm755 alive-tv -t $out/bin";
  };
in
{
  # Upstream Alive2 against the LLVM that `mir2llvm` writes text for: ALIVE2_RELEASE and ALIVE2_HEAD are its two `alive-tv`.
  alive2 = pkgs.mkShellNoCC {
    ALIVE2_RELEASE = "${release}/bin/alive-tv";
    ALIVE2_HEAD = "${head}/bin/alive-tv";
  };
}
