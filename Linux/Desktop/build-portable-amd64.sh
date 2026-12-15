#!/bin/bash
set -euo pipefail

if [[ $# != 1 ]]; then
    echo "Usage: bash build-portable-amd64.sh <directory containing the static amd64 libraries>" >&2
    exit 2
fi

static_libs=$(cd "$1" && pwd)
desktop=$(cd "$(dirname "$0")" && pwd)
workspace=$(cd "$desktop/../.." && pwd)
target_dir=${CARGO_TARGET_DIR:-"$workspace/.build/linux-desktop-portable"}
mkdir -p "$target_dir"
target_dir=$(cd "$target_dir" && pwd)

libraries=(xkbcommon fontconfig freetype expat png16 bz2 brotlidec brotlicommon z)
archives=()
for library in "${libraries[@]}"; do
    if [[ ! -f "$static_libs/lib$library.a" ]]; then
        echo "Missing lib$library.a in $static_libs" >&2
        exit 1
    fi
    if [[ -e "$static_libs/lib$library.so" ]]; then
        echo "Use a directory containing only the static archives for the portable build." >&2
        exit 1
    fi
    archives+=("$static_libs/lib$library.a")
done

# Give Cargo a different pkg-config path when a native archive changes.
if command -v sha256sum >/dev/null; then
    hash=(sha256sum)
else
    hash=(shasum -a 256)
fi
archive_id=$("${hash[@]}" "${archives[@]}" | "${hash[@]}" | awk '{print $1}')
pkgconfig="$target_dir/static-pkgconfig/$archive_id"
mkdir -p "$pkgconfig"

cat > "$pkgconfig/fontconfig.pc" <<EOF
Name: Fontconfig
Description: Fontconfig and its static libraries for Call Notes
Version: 2.14.1
Libs: -L"$static_libs" -lfontconfig
Libs.private: -lfreetype -lexpat -lpng16 -lbz2 -lbrotlidec -lbrotlicommon -lz
EOF

# The xkbcommon Rust crate declares a dynamic link. Pass the selected archive
# explicitly so the linker never resolves that name to a system shared library.
export CALL_NOTES_DESKTOP_LINKER=${CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER:-cc}
export CALL_NOTES_DESKTOP_XKB_ARCHIVE="$static_libs/libxkbcommon.a"
cat > "$target_dir/call-notes-static-linker" <<'EOF'
#!/bin/bash
set -euo pipefail
link_args=()
for arg in "$@"; do
    if [[ "$arg" == -lxkbcommon ]]; then
        link_args+=("$CALL_NOTES_DESKTOP_XKB_ARCHIVE")
    else
        link_args+=("$arg")
    fi
done
exec "$CALL_NOTES_DESKTOP_LINKER" '-Wl,-rpath,$ORIGIN/lib' "${link_args[@]}"
EOF
chmod +x "$target_dir/call-notes-static-linker"
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="$target_dir/call-notes-static-linker"
export PKG_CONFIG_ALLOW_CROSS_x86_64_unknown_linux_gnu=1
export PKG_CONFIG_LIBDIR_x86_64_unknown_linux_gnu="$pkgconfig"
export PKG_CONFIG_PATH_x86_64_unknown_linux_gnu=
export FONTCONFIG_STATIC=1
unset RUST_FONTCONFIG_DLOPEN

features=()
if [[ -n "${CALL_NOTES_WHISPER_LIB_DIR:-}" ]]; then
    features=(--features live-whisper)
fi

"${CARGO:-cargo}" build --locked --release --manifest-path "$desktop/Cargo.toml" "${features[@]}" \
    --target x86_64-unknown-linux-gnu --target-dir "$target_dir"
