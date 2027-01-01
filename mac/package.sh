#!/usr/bin/env bash
# Builds the Mac app for both kinds of Mac and packs it as out/Mixamo-Downloader-Sorter-<version>-mac.zip. Runs on a Mac.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
export MACOSX_DEPLOYMENT_TARGET=11.0
for kind in aarch64 x86_64; do
  cargo build --release --locked -p mds-mac --target "$kind-apple-darwin"
done
mkdir -p out
box=$(mktemp -d)
app="$box/Mixamo Downloader Sorter.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
lipo -create -output "$app/Contents/MacOS/MixamoDownloaderSorter" target/{aarch64,x86_64}-apple-darwin/release/MixamoDownloaderSorter-mac
sed "s/@VERSION@/$version/" mac/Info.plist > "$app/Contents/Info.plist"
cp LICENSE THIRD-PARTY-NOTICES.md "$app/Contents/Resources/"
# The icon in every size a Mac asks for, made from the one picture.
mkdir "$box/icon.iconset"
for size in 16 32 128 256; do
  sips -z $size $size shared/window/assets/icon.png --out "$box/icon.iconset/icon_${size}x${size}.png" >/dev/null
  sips -z $((size * 2)) $((size * 2)) shared/window/assets/icon.png --out "$box/icon.iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns -o "$app/Contents/Resources/icon.icns" "$box/icon.iconset"
# Signed without a paid Apple account. A Mac still asks about it the first time, but it does run.
codesign --force --sign - "$app"
codesign --verify --strict "$app"
file="out/Mixamo-Downloader-Sorter-$version-mac.zip"
rm -f "$file"
ditto -c -k --keepParent "$app" "$file"
rm -r "${box:?}"
