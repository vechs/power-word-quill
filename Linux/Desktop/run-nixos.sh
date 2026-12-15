#!/usr/bin/env nix-shell
#!nix-shell -i bash -p bash
set -euo pipefail

app_dir=$(cd "$(dirname "$0")" && pwd)
binary="$app_dir/call-notes-desktop"
if [[ ! -x "$binary" ]]; then
    echo "Place this launcher beside the call-notes-desktop binary." >&2
    exit 1
fi

loader=${NIX_LD:-}
if [[ ! -x "$loader" && -r /proc/$$/maps ]]; then
    while IFS= read -r mapping; do
        actual=${mapping##* }
        if [[ "$actual" == */ld-linux-x86-64.so.2 && -x "$actual" ]]; then
            loader=$actual
            break
        fi
    done < "/proc/$$/maps"
fi

if [[ ! -x "$loader" ]]; then
    echo "Could not find the system's amd64 glibc loader. Set NIX_LD to its path." >&2
    exit 1
fi

runtime_paths="$(dirname "$loader")${NIX_LD_LIBRARY_PATH:+:$NIX_LD_LIBRARY_PATH}${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}:/run/opengl-driver/lib"
if [[ -d "$app_dir/lib" ]]; then
    runtime_paths="$app_dir/lib:$runtime_paths"
fi
if [[ -e /run/current-system ]] && command -v nix-store >/dev/null; then
    if store_paths=$(nix-store --query --requisites /run/current-system 2>/dev/null); then
        while IFS= read -r store_path; do
            lib="$store_path/lib"
            if [[ -e "$lib/libwayland-client.so.0" || -e "$lib/libwayland-cursor.so.0" || \
                  -e "$lib/libvulkan.so.1" || -e "$lib/libEGL.so.1" || -e "$lib/libpipewire-0.3.so.0" ]]; then
                runtime_paths+=":$lib"
            fi
            if [[ -x "$store_path/bin/pw-record" && -x "$store_path/bin/pw-dump" ]]; then
                export PATH="$PATH:$store_path/bin"
            fi
        done <<< "$store_paths"
    fi
fi

if [[ -d /run/opengl-driver/share ]]; then
    export XDG_DATA_DIRS="/run/opengl-driver/share:${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"
fi

egl_vendor_dir=/run/opengl-driver/share/glvnd/egl_vendor.d
if [[ -d "$egl_vendor_dir" && ! ${__EGL_VENDOR_LIBRARY_FILENAMES+x} && ! ${__EGL_VENDOR_LIBRARY_DIRS+x} ]]; then
    export __EGL_VENDOR_LIBRARY_DIRS="$egl_vendor_dir:/etc/glvnd/egl_vendor.d:/usr/share/glvnd/egl_vendor.d"
fi

compose_dir="$app_dir/share/X11/locale"
if [[ ! ${XLOCALEDIR+x} && ! -r /usr/share/X11/locale/compose.dir && -r "$compose_dir/compose.dir" ]]; then
    export XLOCALEDIR="$compose_dir"
fi

export CALL_NOTES_LINUX_LOADER="$loader"
export CALL_NOTES_LINUX_LIBRARY_PATH="$runtime_paths"
exec "$loader" --library-path "$runtime_paths" "$binary" "$@"
