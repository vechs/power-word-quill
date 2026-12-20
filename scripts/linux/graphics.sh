#!/bin/bash
# Build the Wayland client, EGL dispatch and Vulkan loader for Linux. The
# compositor and graphics drivers themselves still come from the target host.
set -euo pipefail
source scripts/downloads.sh

gfx="$WORK/graphics"
debian=https://deb.debian.org/debian/pool/main
mkdir -p "$gfx"/{target,host} "$PKG"/{lib,licenses,share/X11}
unset PKG_CONFIG_PATH PKG_CONFIG_LIBDIR PKG_CONFIG_SYSROOT_DIR

ffi=libffi-dev_3.4.4-1_amd64.deb
ffi_license=libffi8_3.4.4-1_amd64.deb
compose=libx11-data_1.8.4-2+deb12u2_all.deb
fetch "$ffi" "$debian/libf/libffi/$ffi" 89fb890aee5148f4d308a46cd8980a54fd44135f068f05b38a6ad06800bf6df3
fetch "$ffi_license" "$debian/libf/libffi/$ffi_license" 6d9f6c25c30efccce6d4bceaa48ea86c329a3432abb360a141f76ac223a4c34a
fetch "$compose" "$debian/libx/libx11/$compose" 987a848aeb1c358e4186368871b0526f10bb14c6b53214ab3bf8b69abb830191
unpack_deb "$ffi" "$gfx/$ffi"
unpack_deb "$ffi_license" "$gfx/$ffi_license"
unpack_deb "$compose" "$gfx/$compose"
cp -R "$gfx/$compose/usr/share/X11/locale" "$PKG/share/X11/"
cp "$gfx/$compose/usr/share/doc/libx11-data/copyright" "$PKG/licenses/xorg-compose.txt"
cp "$gfx/$ffi_license/usr/share/doc/libffi8/copyright" "$PKG/licenses/libffi.txt"

# Zig requires a single linker argument for version scripts. Vulkan's
# cross-build also needs actual assembly output for its struct offset parser.
# CMake sets CC to the wrapper during its compiler checks.
export GRAPHICS_TARGET_CC="$CC"
cat > "$gfx/graphics-cc" <<'WRAPPER'
#!/bin/bash
set -eu
args=()
assembly=false
for arg; do
    if [[ $arg == -S ]]; then assembly=true; fi
done
while (( $# )); do
    case "$1" in
        -Wl,--version-script) args+=("-Wl,--version-script=$2"); shift ;;
        -MD|-c) if ! "$assembly"; then args+=("$1"); fi ;;
        -MT|-MF) if ! "$assembly"; then args+=("$1" "$2"); fi; shift ;;
        *) args+=("$1") ;;
    esac
    shift
done
exec "$GRAPHICS_TARGET_CC" "${args[@]}"
WRAPPER
chmod +x "$gfx/graphics-cc"

# The protocol scanner runs on the Mac, using the SDK's Expat. Only the
# cross-compiled client links libffi, statically to avoid a runtime dependency.
cat > "$gfx/host/expat.pc" <<EOF
Name: expat
Description: Expat from macOS SDK
Version: $(awk '/define XML_(MAJOR|MINOR|MICRO)_VERSION / {print $4}' "$(xcrun --show-sdk-path)/usr/include/expat.h" | paste -sd . -)
Libs: -lexpat
EOF
cat > "$gfx/target/libffi.pc" <<EOF
Name: libffi
Description: Static libffi
Version: 3.4.4
Libs: $gfx/$ffi/usr/lib/x86_64-linux-gnu/libffi_pic.a
Cflags: -I$gfx/$ffi/usr/include/x86_64-linux-gnu
EOF
cat > "$gfx/linux.ini" <<EOF
[binaries]
c = '$gfx/graphics-cc'
ar = '$AR'
ranlib = '$RANLIB'
pkg-config = '$(command -v pkg-config)'
[host_machine]
system = 'linux'
cpu_family = 'x86_64'
cpu = 'x86_64'
endian = 'little'
[properties]
needs_exe_wrapper = true
pkg_config_libdir = '$gfx/target'
EOF
cat > "$gfx/mac.ini" <<EOF
[binaries]
c = '/usr/bin/clang'
ar = '/usr/bin/ar'
ranlib = '/usr/bin/ranlib'
pkg-config = '$(command -v pkg-config)'
[built-in options]
pkg_config_path = ['$gfx/host', '$gfx/scanner/lib/pkgconfig']
EOF

fetch wayland_1.26.0.orig.tar.xz "$debian/w/wayland/wayland_1.26.0.orig.tar.xz" \
    64176eaa46e4969903e286f8e5ef8331affc17fdf03ac9b58381d2b23162b7a3
unpack wayland_1.26.0.orig.tar.xz "$gfx/wayland-1.26.0"
wayland=(-Ddocumentation=false -Dtests=false -Ddtd_validation=false --native-file "$gfx/mac.ini")
meson setup "$gfx/scanner-build" "$gfx/wayland-1.26.0" "${wayland[@]}" \
    --prefix "$gfx/scanner" --libdir lib -Dlibraries=false
ninja -C "$gfx/scanner-build" -j "$BUILD_JOBS" install

cross=(--cross-file "$gfx/linux.ini" --buildtype release --prefix /usr --libdir lib)
# Avoid interposing on a driver that dynamically links its own libffi.
echo '{ local: ffi_*; };' > "$gfx/wayland.map"
meson setup "$gfx/wayland-build" "$gfx/wayland-1.26.0" "${cross[@]}" "${wayland[@]}" \
    -Dscanner=false "-Dc_link_args=-Wl,--version-script=$gfx/wayland.map -Wl,-rpath,\$ORIGIN"
ninja -C "$gfx/wayland-build" -j "$BUILD_JOBS"
cp -L "$gfx/wayland-build"/{src/libwayland-client.so.0,cursor/libwayland-cursor.so.0,egl/libwayland-egl.so.1} "$PKG/lib/"
cp "$gfx/wayland-1.26.0/COPYING" "$PKG/licenses/wayland.txt"

fetch libglvnd_1.7.0.orig.tar.gz "$debian/libg/libglvnd/libglvnd_1.7.0.orig.tar.gz" \
    073e7292788d4d3eeb45ea6c7bdcce9bfdb3b3eef8d7dbd47f2f30dce046ef98
unpack libglvnd_1.7.0.orig.tar.gz "$gfx/libglvnd-1.7.0"
meson setup "$gfx/glvnd-build" "$gfx/libglvnd-1.7.0" "${cross[@]}" --sysconfdir /etc \
    -Dx11=disabled -Dglx=disabled -Degl=true -Dgles1=false -Dgles2=false -Dheaders=false -Dhgl=false \
    "-Dc_link_args=-Wl,-rpath,\$ORIGIN"
ninja -C "$gfx/glvnd-build" -j "$BUILD_JOBS" src/EGL/libEGL.so.1.1.0
cp -L "$gfx/glvnd-build/src"/{EGL/libEGL.so.1,GLdispatch/libGLdispatch.so.0} "$PKG/lib/"
cp "$gfx/libglvnd-1.7.0/README.md" "$PKG/licenses/libglvnd.md"

vk=1.4.341
fetch "Vulkan-Headers-$vk.tar.gz" "https://codeload.github.com/KhronosGroup/Vulkan-Headers/tar.gz/refs/tags/v$vk" \
    8876aad926b2e72bdefddc34885472d5332e2d20aa3ed57313466f0bc982cf3f
fetch "Vulkan-Loader-$vk.tar.gz" "https://codeload.github.com/KhronosGroup/Vulkan-Loader/tar.gz/refs/tags/v$vk" \
    9a8c6f1aace4a03641429a09bc823073f2375abf2d62ac5a4d38c46e732b2d85
unpack "Vulkan-Headers-$vk.tar.gz" "$gfx/Vulkan-Headers-$vk"
unpack "Vulkan-Loader-$vk.tar.gz" "$gfx/Vulkan-Loader-$vk"
CC=/usr/bin/clang CXX=/usr/bin/clang++ "$CMAKE" -G Ninja -S "$gfx/Vulkan-Headers-$vk" -B "$gfx/headers-build" \
    -DCMAKE_INSTALL_PREFIX="$gfx/headers" -DVULKAN_HEADERS_ENABLE_TESTS=OFF -DVULKAN_HEADERS_ENABLE_MODULE=OFF
"$CMAKE" --install "$gfx/headers-build"
ln -sfn "$gfx/headers/include" "$WORK/vulkan-include"

"$CMAKE" -G Ninja -S "$gfx/Vulkan-Loader-$vk" -B "$gfx/vulkan-build" \
    -DCMAKE_SYSTEM_NAME=Linux -DCMAKE_SYSTEM_PROCESSOR=x86_64 -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_C_COMPILER="$gfx/graphics-cc" -DCMAKE_ASM_COMPILER="$gfx/graphics-cc" \
    -DCMAKE_AR="$AR" -DCMAKE_RANLIB="$RANLIB" -DCMAKE_INSTALL_PREFIX=/usr \
    -DVulkanHeaders_DIR="$gfx/headers/share/cmake/VulkanHeaders" \
    -DBUILD_WSI_WAYLAND_SUPPORT=ON -DBUILD_WSI_XCB_SUPPORT=OFF \
    -DBUILD_WSI_XLIB_SUPPORT=OFF -DBUILD_WSI_XLIB_XRANDR_SUPPORT=OFF
"$CMAKE" --build "$gfx/vulkan-build" --parallel "$BUILD_JOBS"
cp -L "$gfx/vulkan-build/loader/libvulkan.so.1" "$PKG/lib/"
cp "$gfx/Vulkan-Loader-$vk/LICENSE.txt" "$PKG/licenses/vulkan-loader.txt"
cat "$gfx/Vulkan-Headers-$vk"/{LICENSE.md,LICENSES/*.txt} > "$PKG/licenses/vulkan-headers.txt"
