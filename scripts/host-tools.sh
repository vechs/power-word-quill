# Sourced by build.sh. Keep Cargo and rustc on the same host toolchain.
: "${target:?build target is required}"
export CMAKE=${CMAKE:-cmake} CARGO=${CARGO:-cargo}
if ! command -v "$CARGO" >/dev/null && [[ "$CARGO" == cargo ]]; then
    export PATH="$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/bin:$PATH"
fi
if command -v "$CARGO" >/dev/null; then
    cargo_bin=$(dirname "$(command -v "$CARGO")")
    export PATH="$cargo_bin:$PATH"
fi
has_bison3() {
    bison --version 2>/dev/null | grep -Eq 'GNU Bison.* ([3-9]|[1-9][0-9]+)\.'
}
tools=("$CMAKE" "$CARGO" rustc python3 pkg-config clang make)
if [[ "$target" != linux-amd64 ]]; then tools+=(swiftc codesign); fi
if [[ "$target" != macos-arm64 ]]; then
    tools+=(meson ninja glslc bison)
    if ! has_bison3 && [[ -x /opt/homebrew/opt/bison/bin/bison ]]; then
        export PATH="/opt/homebrew/opt/bison/bin:$PATH"
    fi
fi

# On nix-darwin, use binary substitutes for missing build utilities without
# requiring a profile install or a particular /nix/store path.
if command -v nix >/dev/null; then
    packages=()
    for tool in "${tools[@]}"; do
        if [[ "$tool" == bison ]] && ! has_bison3; then
            packages+=(nixpkgs#bison)
        elif ! command -v "$tool" >/dev/null; then
            case "$tool" in
                cmake|pkg-config|meson|ninja) packages+=("nixpkgs#$tool") ;;
                glslc) packages+=(nixpkgs#shaderc) ;;
            esac
        fi
    done
    if (( ${#packages[@]} )); then
        echo "Resolving host tools with Nix: ${packages[*]}"
        paths=$(nix build --no-link --max-jobs 0 --print-out-paths "${packages[@]}")
        while read -r path; do export PATH="$path/bin:$PATH"; done <<< "$paths"
    fi
fi

for tool in "${tools[@]}"; do
    if ! command -v "$tool" >/dev/null; then
        echo "Missing $tool. See 'Build from source' in README.md for $target prerequisites." >&2
        exit 1
    fi
done
if [[ "$target" != macos-arm64 ]] && ! has_bison3; then
    echo "Linux builds require GNU Bison 3 or newer first in PATH." >&2
    exit 1
fi
if [[ "$target" != macos-arm64 ]] && ! rustc --version | awk -F '[ .]' '$2 > 1 || $3 >= 95 { ok=1 } END { exit !ok }'; then
    echo "Linux builds require Rust 1.95 or newer." >&2
    exit 1
fi
