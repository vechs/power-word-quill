#!/usr/bin/env bash
# Local Apple Silicon simulator only. Never select a signing team or upload.
set -euo pipefail
cd "$(dirname "$0")/.."
sdk="$(xcrun --sdk iphonesimulator --show-sdk-path)"
target=aarch64-apple-ios-sim
out="$PWD/target/ios"
app="$out/QuillReader.app"
export IPHONEOS_DEPLOYMENT_TARGET=17.0
cargo rustc --locked --manifest-path crates/quill_mobile/Cargo.toml --lib \
    --crate-type staticlib --target "$target" --target-dir "$out"
mkdir -p "$app"
cp platform/ios/Info.plist "$app/"
xcrun --sdk iphonesimulator swiftc -parse-as-library -sdk "$sdk" \
    -target arm64-apple-ios17.0-simulator -import-objc-header platform/ios/Bridge.h \
    platform/ios/Reader.swift "$out/$target/debug/libquill_mobile.a" \
    -lc++ -framework UIKit -framework Foundation -framework Metal -framework MetalKit \
    -framework CoreText -framework CoreGraphics -framework CoreFoundation -framework QuartzCore \
    -framework Security -framework SystemConfiguration -framework UniformTypeIdentifiers \
    -framework AudioToolbox -framework AVFoundation -framework CoreMedia -o "$app/QuillReader"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
printf '%s\n' "$app"
