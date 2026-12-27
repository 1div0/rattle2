{
  pkgs,
  nixpkgs,
  self,
  system,
}:
let
  # Android's SDK with a system whose pages have 16 KiB. Whoever opens one of these shells accepts that SDK's licence.
  sdk =
    more:
    let
      own = import nixpkgs {
        inherit system;
        config = {
          allowUnfree = true;
          android_sdk.accept_license = true;
        };
      };
      made = own.androidenv.composeAndroidPackages (
        {
          platformVersions = [ "36" ];
          abiVersions = [ (if pkgs.stdenv.hostPlatform.isAarch64 then "arm64-v8a" else "x86_64") ];
          systemImageTypes = [ "google_apis_ps16k" ];
          includeEmulator = true;
          includeSystemImages = true;
        }
        // more
      );
    in
    "${made.androidsdk}/libexec/android-sdk";
in
{
  # Android's emulator, for `just android`, several GB of it.
  android = self.devShells.${system}.platforms.overrideAttrs {
    ANDROID_HOME = sdk { };
  };
  # What React Native 0.88.1 builds an app with, for `just snek-ffi-app`: more GB of that SDK, or on a Mac what it needs beside Xcode.
  react-native =
    if pkgs.stdenv.hostPlatform.isDarwin then
      pkgs.mkShellNoCC {
        packages = [
          pkgs.cocoapods
          pkgs.jq
          pkgs.nodejs_24
        ];
      }
    else
      self.devShells.${system}.platforms.overrideAttrs (old: {
        nativeBuildInputs = old.nativeBuildInputs ++ [ pkgs.jdk17 ];
        JAVA_HOME = pkgs.jdk17.home;
        ANDROID_HOME = sdk {
          platformVersions = [
            "36"
            "37.0"
          ];
          buildToolsVersions = [ "37.0.0" ];
          includeNDK = true;
          ndkVersions = [ "27.1.12297006" ];
          cmakeVersions = [ "3.22.1" ];
        };
      });
}
