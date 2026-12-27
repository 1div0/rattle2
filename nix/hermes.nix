# Hermes at the tag that React Native 0.88.1 pins, built for the host, as nixpkgs has none: `just snek-ffi-javascript` runs the module
# of JSI in it without a device. It is laid out as a checkout with its `build`.
{ pkgs }:
pkgs.stdenv.mkDerivation {
  pname = "hermes";
  version = "260318099.0.5";
  src = pkgs.fetchFromGitHub {
    owner = "facebook";
    repo = "hermes";
    tag = "hermes-v260318099.0.5";
    hash = "sha256-OJb3UDHxvoN9euDgpsWb+OO8VSLzxq6CLZw4Vr942hk=";
  };
  nativeBuildInputs = [
    pkgs.cmake
    pkgs.ninja
    pkgs.python3
  ];
  buildInputs = [ pkgs.icu ];
  cmakeFlags = [
    "-DCMAKE_BUILD_TYPE=Release"
    "-DHERMES_ENABLE_TEST_SUITE=OFF"
  ];
  ninjaFlags = [ "hermesvm" ];
  installPhase = ''
    mkdir -p $out/build/lib
    cp -r ../API ../public ../include $out/
    cp -r lib/config $out/build/lib/
    cp lib/libhermesvm${pkgs.stdenv.hostPlatform.extensions.sharedLibrary} $out/build/lib/
  '';
}
