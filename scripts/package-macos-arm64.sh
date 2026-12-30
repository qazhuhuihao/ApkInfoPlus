#!/usr/bin/env bash
# 使用 Command Line Tools 构建带 Quick Look 的本地 ARM64 应用，不安装或注册。
set -euo pipefail
cd "$(dirname "$0")/.."
out_dir="${1:-dist}"
mkdir -p "$out_dir"
out="$(cd "$out_dir" && pwd)/APK Info Plus.app"
if [[ -e "$out" || -L "$out" ]]; then
    echo "已存在 ${out}，请先移走旧包或指定其他输出目录。" >&2
    exit 1
fi

rules=crates/core/assets/libchecker
if [[ ! -s "$rules/rules.zip" || ! -s "$rules/LICENSE" ]]; then
    echo "请先运行 python3 scripts/sync-libchecker-rules.py" >&2
    exit 1
fi
target=aarch64-apple-darwin
version=$(python3 -IB -c 'import tomllib; print(tomllib.load(open("Cargo.toml","rb"))["workspace"]["package"]["version"])')
host_id=$(plutil -extract CFBundleIdentifier raw packaging/macos/Info.plist)
export MACOSX_DEPLOYMENT_TARGET
MACOSX_DEPLOYMENT_TARGET=$(plutil -extract LSMinimumSystemVersion raw packaging/macos/Info.plist)
build_dir="${CARGO_TARGET_DIR:-$PWD/target}"
release="$build_dir/$target/release"
cache="$build_dir/swift-module-cache"
cargo build --locked --release -p apkinfoplus -p apkinfo-ffi --target "$target"
[[ "$(lipo -archs "$release/apkinfoplus")" == arm64 ]]

work=$(mktemp -d "$build_dir/package-arm64.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
app="$work/APK Info Plus.app"
res="$app/Contents/Resources"
mkdir -p "$app/Contents/MacOS" "$res" "$work/AppIcon.iconset"
cp "$release/apkinfoplus" "$app/Contents/MacOS/"
sed "s/@VERSION@/$version/g" packaging/macos/Info.plist > "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist" packaging/macos/QuickLook.entitlements
printf 'APPL????' > "$app/Contents/PkgInfo"
cp LICENSE "$res/"
cp "$rules/LICENSE" "$res/LICENSE-LibChecker-Rules.txt"

build_extension() {
    local kind=$1 title=$2 principal=$3
    local name="APK$title"
    local contents="$app/Contents/PlugIns/$name.appex/Contents"
    local info="$contents/Info.plist" attrs=NSExtension.NSExtensionAttributes
    mkdir -p "$contents/MacOS"
    sed -e "s/@NAME@/$name/g" -e "s/@TITLE@/$title/g" -e "s/@CLASS@/$principal/g" \
        -e "s/@HOST_ID@/$host_id/g" -e "s/@KIND@/$kind/g" -e "s/@VERSION@/$version/g" \
        -e "s/@MIN_OS@/$MACOSX_DEPLOYMENT_TARGET/g" packaging/macos/QuickLook.plist > "$info"
    if [[ $kind == preview ]]; then
        plutil -insert "$attrs.QLIsDataBasedPreview" -bool false "$info"
    else
        plutil -insert "$attrs.QLThumbnailMinimumDimension" -integer 0 "$info"
    fi
    plutil -lint "$info"
    xcrun --sdk macosx swiftc -swift-version 6 -O -application-extension -warnings-as-errors \
        -target "arm64-apple-macosx$MACOSX_DEPLOYMENT_TARGET" -module-name "$name" \
        -module-cache-path "$cache" -I crates/apkinfo-ffi/include \
        macos/Shared/*.swift "macos/$name/"*.swift "$release/libapkinfo_ffi.a" -liconv \
        -Xlinker -dead_strip -Xlinker -e -Xlinker _NSExtensionMain -o "$contents/MacOS/$name"
    [[ "$(lipo -archs "$contents/MacOS/$name")" == arm64 ]]
    # 在签名前移除扩展的本地符号，保留动态链接所需的外部符号。
    xcrun strip -x "$contents/MacOS/$name"
    codesign --force --sign - --timestamp=none --entitlements packaging/macos/QuickLook.entitlements \
        "$app/Contents/PlugIns/$name.appex"
}

build_extension preview Preview APKPreviewViewController
build_extension thumbnail Thumbnail APKThumbnailProvider
xcrun swift -module-cache-path "$cache" packaging/macos/AppIcon.swift \
    crates/app/assets/icon.png "$work/AppIcon.iconset"
iconutil -c icns "$work/AppIcon.iconset" -o "$res/AppIcon.icns"
codesign --force --sign - --timestamp=none "$app"
codesign --verify --deep --strict --verbose=2 "$app"
mv -n "$app" "$out"
[[ ! -e "$app" ]]
echo "$out"
