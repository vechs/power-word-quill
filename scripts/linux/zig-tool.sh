#!/bin/bash
# Invoked through cc, c++, ar and ranlib symlinks in the target tool directory.
set -eo pipefail
tool=${0##*/}
case "$tool" in
    ar)
        # Zig's linker cannot read Meson's thin archives.
        mode=${1//T/}
        shift
        exec "$ZIG" ar "$mode" "$@" ;;
    ranlib) exec "$ZIG" ranlib "$@" ;;
    cc|c++)
        # Clang's informational queries expect a triple without Zig's
        # glibc suffix. All compilation and linking use the baseline below.
        if (( $# == 1 )); then
            case "$1" in
                -v|--version|-dumpmachine|-dumpversion|-print-target-triple|-print-search-dirs|-print-prog-name=*)
                    exec "$ZIG" "$tool" -target x86_64-linux-gnu "$1" ;;
            esac
        fi
        args=()
        for arg; do
            # cc-rs supplies its own triple without the glibc version.
            case "$arg" in --target=*) ;; *) args+=("$arg") ;; esac
        done
        exec "$ZIG" "$tool" -target x86_64-linux-gnu.2.28 "${args[@]}" ;;
    *) echo "Unknown cross tool: $tool" >&2; exit 2 ;;
esac
