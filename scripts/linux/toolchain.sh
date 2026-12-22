# Sourced by build-linux.sh. Keep target tools off PATH so Cargo build scripts
# and Vulkan's shader generator continue to compile for the build host.
tools="$WORK/toolchain"
mkdir -p "$tools"
RUST_SYSROOT=$(rustc --print sysroot)
export RUST_SYSROOT
if [[ ! -d "$RUST_SYSROOT/lib/rustlib/$RUST_TARGET/lib" ]]; then
    # A custom Rust installation may lack rustup entirely. Use the matching
    # standard library privately, without changing the system toolchain.
    if [[ $(rustc --version) != "rustc 1.100.0 "* ]]; then
        echo "Install the matching Linux standard library with 'rustup target add $RUST_TARGET' or use Rust 1.100.0." >&2
        exit 1
    fi
    std="rust-std-1.100.0-$RUST_TARGET"
    case "$ARCH" in
        amd64) hash=4591b6486594ded52ecd6135db95bf9355bbd3ca7a380888b141528bbcf9a5d4 ;;
        arm64) hash=c73f62fbe5d837f9807ed9e0076575dd8d3475c79af2b30e3570d328e6713f8f ;;
    esac
    fetch "$std.tar.xz" "https://static.rust-lang.org/dist/$std.tar.xz" \
        "$hash"
    unpack "$std.tar.xz" "$tools/$std"
    RUST_SYSROOT="$tools/$std/rust-std-$RUST_TARGET"
fi

case "$BUILD_HOST" in
    macos-arm64) zig_host=aarch64-macos; hash=3cc2bab367e185cdfb27501c4b30b1b0653c28d9f73df8dc91488e66ece5fa6b ;;
    linux-amd64) zig_host=x86_64-linux; hash=02aa270f183da276e5b5920b1dac44a63f1a49e55050ebde3aecc9eb82f93239 ;;
    linux-arm64) zig_host=aarch64-linux; hash=958ed7d1e00d0ea76590d27666efbf7a932281b3d7ba0c6b01b0ff26498f667f ;;
esac
zig="zig-$zig_host-0.15.2"
fetch "$zig.tar.xz" "https://ziglang.org/download/0.15.2/$zig.tar.xz" "$hash"
unpack "$zig.tar.xz" "$tools/$zig"
export ZIG="$tools/$zig/zig" ZIG_GLOBAL_CACHE_DIR="$WORK/zig-cache" ZIG_LOCAL_CACHE_DIR="$WORK/zig-local-cache"
for cross_tool in cc c++ ar ranlib; do
    ln -sf "$PWD/scripts/linux/zig-tool.sh" "$tools/$cross_tool"
done
export CC="$tools/cc" CXX="$tools/c++" AR="$tools/ar" RANLIB="$tools/ranlib"
