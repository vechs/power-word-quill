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
                    exec "$ZIG" "$tool" -target "$MACHINE-linux-gnu" "$1" ;;
            esac
        fi
        args=()
        fix_a53=false
        for arg; do
            case "$arg" in
                --target=*) ;; # cc-rs supplies a triple without the glibc version.
                -Wl,-O1) ;; # Zig 0.15 ignores rustc's deprecated linker flag and warns.
                -Wl,--fix-cortex-a53-843419) fix_a53=true ;;
                *) args+=("$arg") ;;
            esac
        done
        if "$fix_a53"; then
            # Rust requests this CPU erratum fix for Linux arm64. Zig 0.15's
            # driver rejects the flag but its bundled LLD supports it. Reuse
            # Zig's exact CRT and libc selection for these two final links.
            trace=$("$ZIG" "$tool" -target "$MACHINE-linux-gnu.2.28" -### "${args[@]}" 2>&1) || {
                echo "$trace" >&2
                exit 1
            }
            invocation=$(printf '%s\n' "$trace" | grep '^ld.lld ' | tail -1)
            read -r -a linker_args <<< "$invocation"
            exec "$ZIG" "${linker_args[@]}" --fix-cortex-a53-843419
        fi
        exec "$ZIG" "$tool" -target "$MACHINE-linux-gnu.2.28" "${args[@]}" ;;
    *) echo "Unknown cross tool: $tool" >&2; exit 2 ;;
esac
