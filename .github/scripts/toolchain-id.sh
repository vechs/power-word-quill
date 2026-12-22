#!/bin/bash
# Cache native binaries only across matching compiler and SDK installations.
set -euo pipefail
rustc -vV
cmake --version
case "$RUNNER_OS" in
    macOS)
        xcodebuild -version
        xcrun --sdk macosx --show-sdk-build-version
        clang --version
        ;;
    Linux)
        cc --version
        glslc --version
        ;;
    Windows)
        vswhere='/c/Program Files (x86)/Microsoft Visual Studio/Installer/vswhere.exe'
        "$vswhere" -latest -products '*' -property installationVersion
        ls -1 '/c/Program Files (x86)/Windows Kits/10/Include/'
        ;;
    *) exit 2 ;;
esac
