#!/usr/bin/env bash
# 只构建 ARM64 静态库。传 --test 时同时编译 Swift 调用方并验收指定样本。
set -euo pipefail
cd "$(dirname "$0")/.."

target=aarch64-apple-darwin
export MACOSX_DEPLOYMENT_TARGET
MACOSX_DEPLOYMENT_TARGET=$(plutil -extract LSMinimumSystemVersion raw packaging/macos/Info.plist)
build_dir="${CARGO_TARGET_DIR:-$PWD/target}"
library="$build_dir/$target/release/libapkinfo_ffi.a"

cargo build --locked --release --target "$target" -p apkinfo-ffi
[[ "$(lipo -archs "$library")" == arm64 ]]
printf '%s\n' "$library"

if [[ "${1:-}" == --test ]]; then
    shift
    tests="$build_dir/$target/release/bridge-tests"
    xcrun --sdk macosx swiftc -swift-version 6 -O -application-extension -warnings-as-errors \
        -target "arm64-apple-macosx$MACOSX_DEPLOYMENT_TARGET" \
        -module-cache-path "$build_dir/swift-module-cache" \
        -I crates/apkinfo-ffi/include macos/Shared/*.swift \
        macos/APKPreview/*.swift macos/APKThumbnail/*.swift macos/Tests/*.swift \
        "$library" -liconv -Xlinker -dead_strip -o "$tests"
    "$tests" "$@"
fi
