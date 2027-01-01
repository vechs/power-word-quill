#!/usr/bin/env bash
# Exercise the local debug build only. The application itself is never replaced.
set -euo pipefail
cd "$(dirname "$0")/../.."
serial=${1:-}
if [[ ! $serial =~ ^(emulator-[0-9]+|127\.0\.0\.1:[0-9]+)$ ]]; then
    echo "Provide the serial of a disposable QuillSynthetic Android emulator." >&2
    exit 2
fi
adb=(adb -s "$serial")
getprop() { "${adb[@]}" shell getprop "$1" | tr -d '\r'; }
if [[ $(getprop ro.kernel.qemu) != 1 || $(getprop ro.boot.qemu.avd_name) != QuillSynthetic ]]; then
    echo "Use only the QuillSynthetic Android emulator." >&2
    exit 2
fi
if [[ -n ${JAVA_HOME:-} ]]; then export PATH="$JAVA_HOME/bin:$PATH"; fi
sdk=${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}
tools=${ANDROID_BUILD_TOOLS:-"$sdk/build-tools/35.0.0"}
platform="$sdk/platforms/android-35/android.jar"
key="$PWD/.build/android/prototype-debug.p12"
if [[ ! -f $key || ! -f $platform || ! -x $tools/d8 ]]; then
    echo "First build and install the local Android debug APK. See docs/development/android.md." >&2
    exit 2
fi

package=local.powerwordquill.accesscheck
if "${adb[@]}" shell pm path "$package" | grep -q '^package:'; then
    echo "An instrumentation package is already installed. Use a fresh test emulator." >&2
    exit 2
fi

work=$(mktemp -d "$PWD/.build/android/access.XXXXXXXX")
installed=0
cleanup() {
    if [[ $installed == 1 ]]; then "${adb[@]}" uninstall "$package" >/dev/null; fi
    rm -rf "$work"
}
trap cleanup EXIT
mkdir "$work/classes"
javac --release 11 -encoding UTF-8 -classpath "$platform" -d "$work/classes" \
    platform/android/java/{RecordingPlayer,MarkdownBar}.java tests/android/accessibility/*.java
"$tools/d8" --min-api 26 --lib "$platform" --output "$work" \
    "$work"/classes/local/powerwordquill/accesscheck/*.class "$work"/classes/dev/gpui/mobile/{PlaybackCheck,MarkdownCheck}.class
"$tools/aapt2" link --manifest tests/android/accessibility/AndroidManifest.xml \
    -I "$platform" -o "$work/base.apk"
(cd "$work" && zip -q -0 base.apk classes.dex)
"$tools/zipalign" -f 4 "$work/base.apk" "$work/aligned.apk"
"$tools/apksigner" sign --ks "$key" --ks-pass pass:android --v4-signing-enabled false \
    --out "$work/test.apk" "$work/aligned.apk"
"${adb[@]}" install "$work/test.apk"
installed=1
result=$("${adb[@]}" shell am instrument -w "$package/.ReaderCheck")
printf '%s\n' "$result"
grep -q '^INSTRUMENTATION_RESULT: result=PASS' <<<"$result"

# UIAutomator unregisters immediately after inspecting the GPUI tree. A
# queued AccessKit event must not crash the reader when the last client leaves.
reader=local.powerwordquill.prototype
"${adb[@]}" shell am start -W -n "$reader/dev.gpui.mobile.QuillActivity" >/dev/null
pid=$("${adb[@]}" shell pidof "$reader" | tr -d '\r')
[[ -n $pid ]]
for attempt in 1 2 3; do
    "${adb[@]}" shell uiautomator dump /dev/null >/dev/null
    sleep 1
    if [[ $("${adb[@]}" shell pidof "$reader" | tr -d '\r') != "$pid" ]]; then
        echo "Reader exited after accessibility service disconnect $attempt" >&2
        exit 1
    fi
done
