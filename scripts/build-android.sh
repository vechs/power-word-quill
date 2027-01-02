#!/usr/bin/env bash
# Standalone Android companion. No Android tools are needed for desktop builds.
set -euo pipefail
cd "$(dirname "$0")/.."

sdk=${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}
: "${sdk:?Set ANDROID_HOME to your Android SDK directory}"
ndk=${ANDROID_NDK_HOME:-"$sdk/ndk/28.2.13676358"}
tools=${ANDROID_BUILD_TOOLS:-"$sdk/build-tools/35.0.0"}
platform="$sdk/platforms/android-35/android.jar"
case "$(uname -s)" in
    Darwin) host=darwin-x86_64 ;;
    Linux) host=linux-x86_64 ;;
    *) echo "Use macOS or Linux with the Android NDK." >&2; exit 1 ;;
esac
toolchain="$ndk/toolchains/llvm/prebuilt/$host/bin"
export CC_aarch64_linux_android="$toolchain/aarch64-linux-android26-clang"
export CXX_aarch64_linux_android="$toolchain/aarch64-linux-android26-clang++"
export AR_aarch64_linux_android="$toolchain/llvm-ar"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CC_aarch64_linux_android"
if [[ ! -x "$CC_aarch64_linux_android" || ! -x "$tools/aapt2" || ! -f "$platform" ]]; then
    echo "Install Android SDK platform 35, build tools 35.0.0 and NDK r28c. See docs/development/android.md." >&2
    exit 1
fi
if [[ -n ${JAVA_HOME:-} ]]; then export PATH="$JAVA_HOME/bin:$PATH"; fi
for program in cargo python3 javac java keytool zip curl; do
    command -v "$program" >/dev/null || { echo "Missing $program" >&2; exit 1; }
done

# A release build produces an aligned, unsigned APK. Only the signing job
# receives the persistent key. Local prototypes retain their debug identity.
link_args=(--manifest platform/android/AndroidManifest.xml)
if [[ -n ${PWQ_ANDROID_RELEASE_VERSION:-} ]]; then
    code=$(python3 scripts/android-version.py "$PWQ_ANDROID_RELEASE_VERSION")
    link_args+=(--replace-version --version-name "$PWQ_ANDROID_RELEASE_VERSION" --version-code "$code")
fi

target=aarch64-linux-android
out="$PWD/dist/android-arm64"
cache="$PWD/.build/android"
mkdir -p "$cache" "$out"
work=$(mktemp -d "$cache/package.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
manifest=crates/quill_mobile/Cargo.toml
export CARGO_TARGET_DIR="$cache/target"
cargo build --locked --manifest-path "$manifest" --target "$target" --release
# Locate the Java bridge from the *same pinned revision* as the Rust code.
bridge=$(cargo metadata --locked --format-version 1 --manifest-path "$manifest" --filter-platform "$target" |
    python3 -c 'import json, pathlib, sys
dep, = (p for p in json.load(sys.stdin)["packages"] if p["name"] == "gpui-mobile")
print(pathlib.Path(dep["manifest_path"]).parent / "src/android/java/dev/gpui/mobile/GpuiInputActivity.java")')
mkdir -p "$work/classes" "$work/lib/arm64-v8a"
so="$work/lib/arm64-v8a/libquill_mobile.so"
"$toolchain/llvm-strip" --strip-unneeded -o "$so" "$CARGO_TARGET_DIR/$target/release/libquill_mobile.so"
"$toolchain/llvm-nm" --dynamic --defined-only "$so" > "$work/exports"
grep -q ' ANativeActivity_onCreate$' "$work/exports" || { echo "Missing Android activity entry point" >&2; exit 1; }

# Local QR decoding only. No Play Services or external scanner receives the invitation.
source scripts/downloads.sh
DOWNLOADS="$cache"
zxing_path=com/google/zxing/core/3.5.4/core-3.5.4.jar
fetch zxing-core-3.5.4.jar "https://repo.maven.apache.org/maven2/$zxing_path" \
    71de5d89341b5fcf5dd89da7f44e84d825d0e084cdf3ec77c9abe26b0f0ceb13 \
    "https://maven-central.storage-download.googleapis.com/maven2/$zxing_path"
decoder="$cache/zxing-core-3.5.4.jar"
javac --release 11 -encoding UTF-8 -classpath "$platform:$decoder" -d "$work/classes" \
    "$bridge" "$(dirname "$bridge")/GpuiPlatformView.java" platform/android/java/*.java
"$tools/d8" --min-api 26 --lib "$platform" --output "$work" "$decoder" "$work/classes/dev/gpui/mobile/"*.class
python3 scripts/package-rust-licenses.py "$work/assets/notices" "$target"
{
    echo 'ZXing Core 3.5.4, ZXing Authors, https://github.com/zxing/zxing'
    cat vendor/gpui/LICENSE-APACHE
} > "$work/assets/notices/ZXing.txt"
"$tools/aapt2" compile --dir platform/android/res -o "$work/res.zip"
"$tools/aapt2" link "${link_args[@]}" -I "$platform" -A "$work/assets" -o "$work/base.apk" "$work/res.zip"
(cd "$work" && zip -q -0 base.apk classes.dex lib/arm64-v8a/libquill_mobile.so)
"$tools/zipalign" -P 16 -f 4 "$work/base.apk" "$work/aligned.apk"

if [[ -n ${PWQ_ANDROID_RELEASE_VERSION:-} ]]; then
    mv -f "$work/aligned.apk" "$out/unsigned.apk"
    exit 0
fi

# Local testing only. Preserve the debug key for subsequent adb install -r.
key="$cache/prototype-debug.p12"
if [[ ! -f "$key" ]]; then
    keytool -genkeypair -keystore "$key" -storetype PKCS12 -alias androiddebugkey \
        -storepass android -keypass android -dname 'CN=PWQ Android Prototype' \
        -keyalg RSA -keysize 2048 -validity 10000
fi
"$tools/apksigner" sign --ks "$key" --ks-pass pass:android --v4-signing-enabled false \
    --out "$work/signed.apk" "$work/aligned.apk"
"$tools/apksigner" verify --verbose "$work/signed.apk"
"$tools/zipalign" -c -P 16 4 "$work/signed.apk"
mv -f "$work/signed.apk" "$out/PowerWordQuill-prototype.apk"
echo "Built $out/PowerWordQuill-prototype.apk (local debug signature)"
