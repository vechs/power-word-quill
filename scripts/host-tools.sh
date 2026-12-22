# Sourced by build.sh. Keep Cargo and rustc on the same host toolchain.
: "${target:?build target is required}"
export CMAKE=${CMAKE:-cmake} CARGO=${CARGO:-cargo}
if [[ "$BUILD_HOST" == macos-* ]] && ! command -v "$CARGO" >/dev/null && [[ "$CARGO" == cargo ]]; then
    export PATH="$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/bin:$PATH"
fi
if command -v "$CARGO" >/dev/null; then
    cargo_bin=$(dirname "$(command -v "$CARGO")")
    export PATH="$cargo_bin:$PATH"
fi
tools=("$CMAKE" "$CARGO" rustc python3 pkg-config cc c++ make curl tar gzip)
if [[ "$BUILD_HOST" == macos-* && ( "$target" == macos-* || "$target" == all ) ]]; then tools+=(swiftc codesign clang); fi
if [[ "$BUILD_HOST" == linux-* ]]; then tools+=(xz); fi
if [[ "$target" == windows-* || "$target" == all ]]; then tools+=(ninja zip unzip); fi
if [[ "$target" == linux-* || "$target" == all ]]; then
    tools+=(ninja glslc)
    if [[ "$BUILD_HOST" == linux-* ]]; then tools+=(ar); fi
fi

# On nix-darwin, use binary substitutes for missing build utilities without
# requiring a profile install or a particular /nix/store path.
if command -v nix >/dev/null; then
    packages=()
    for tool in "${tools[@]}"; do
        if ! command -v "$tool" >/dev/null; then
            case "$tool" in
                cmake|pkg-config|ninja) packages+=("nixpkgs#$tool") ;;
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
        echo "Missing $tool. See 'Build' in README.md for $target prerequisites." >&2
        exit 1
    fi
done
if ! rustc --version | awk -F '[ .]' '$2 > 1 || $3 >= 100 { ok=1 } END { exit !ok }'; then
    echo "GPUI builds require Rust 1.100 or newer." >&2
    exit 1
fi
