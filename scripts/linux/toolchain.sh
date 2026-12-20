# Sourced by build-linux.sh. Keep target tools off PATH so Cargo build scripts
# and Vulkan's shader generator continue to compile for the Mac.
export RUST_TARGET=x86_64-unknown-linux-gnu
tools="$WORK/toolchain"
mkdir -p "$tools"
RUST_SYSROOT=$(rustc --print sysroot)
export RUST_SYSROOT
if [[ ! -d "$RUST_SYSROOT/lib/rustlib/$RUST_TARGET/lib" ]]; then
    # A custom Rust installation may lack rustup entirely. Use the matching
    # standard library privately, without changing the system toolchain.
    if [[ $(rustc --version) != "rustc 1.95.0 "* ]]; then
        echo "Install the matching Linux standard library with 'rustup target add $RUST_TARGET' or use Rust 1.95.0." >&2
        exit 1
    fi
    std="rust-std-1.95.0-$RUST_TARGET"
    fetch "$std.tar.xz" "https://static.rust-lang.org/dist/$std.tar.xz" \
        047ea7098803d3500fa1072e9cee5392697e21525559e4458128a2bf874aa382
    unpack "$std.tar.xz" "$tools/$std"
    RUST_SYSROOT="$tools/$std/rust-std-$RUST_TARGET"
fi

zig="zig-aarch64-macos-0.15.2"
fetch "$zig.tar.xz" "https://ziglang.org/download/0.15.2/$zig.tar.xz" \
    3cc2bab367e185cdfb27501c4b30b1b0653c28d9f73df8dc91488e66ece5fa6b
unpack "$zig.tar.xz" "$tools/$zig"
export ZIG="$tools/$zig/zig" ZIG_GLOBAL_CACHE_DIR="$WORK/zig-cache" ZIG_LOCAL_CACHE_DIR="$WORK/zig-local-cache"
for cross_tool in cc c++ ar ranlib; do
    ln -sf "$PWD/scripts/linux/zig-tool.sh" "$tools/$cross_tool"
done
export CC="$tools/cc" CXX="$tools/c++" AR="$tools/ar" RANLIB="$tools/ranlib"
