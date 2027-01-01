#!/usr/bin/env bash
# Builds the Windows program on Linux and packs it as out/Mixamo-Downloader-Sorter-<version>-windows.zip.
# It needs the package gcc-mingw-w64-x86-64. The same code gives the very same program, so a build can be compared with
# the one the checks have opened.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
home=${CARGO_HOME:-$HOME/.cargo}
export RUSTFLAGS="--remap-path-prefix=$home=cargo --remap-path-prefix=$PWD=code -C link-arg=-Wl,--no-insert-timestamp"
cargo build --release --locked -p mds-windows --target x86_64-pc-windows-gnu
mkdir -p out
box=$(mktemp -d)
mkdir "$box/Mixamo Downloader Sorter"
cp target/x86_64-pc-windows-gnu/release/MixamoDownloaderSorter.exe "$box/Mixamo Downloader Sorter/Mixamo Downloader Sorter.exe"
cp LICENSE "$box/Mixamo Downloader Sorter/LICENSE.txt"
cp THIRD-PARTY-NOTICES.md "$box/Mixamo Downloader Sorter/"
file="$PWD/out/Mixamo-Downloader-Sorter-$version-windows.zip"
rm -f "$file"
(cd "$box" && zip -qr "$file" "Mixamo Downloader Sorter" && sha256sum */*.exe)
rm -r "${box:?}"
