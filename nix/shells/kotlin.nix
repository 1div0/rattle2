{ pkgs }:
{
  # Android and its system image stay in the opt-in android shell.
  kotlin = pkgs.mkShellNoCC {
    packages = [
      pkgs.jdk21
      pkgs.kotlin
    ];
    JAVA_HOME = pkgs.jdk21.home;
    COROUTINES = "${pkgs.kotlin}/lib/kotlinx-coroutines-core-jvm.jar";
    KOTLIN_STDLIB = "${pkgs.kotlin}/lib/kotlin-stdlib.jar";
  };
}
