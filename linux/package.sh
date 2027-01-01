#!/usr/bin/env bash
# Builds the Linux program and packs it as out/Mixamo-Downloader-Sorter-<version>-linux.tar.gz.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
cargo build --release --locked -p mds-linux
mkdir -p out
box=$(mktemp -d)
mkdir "$box/Mixamo Downloader Sorter"
install -m 755 target/release/MixamoDownloaderSorter-linux "$box/Mixamo Downloader Sorter/MixamoDownloaderSorter"
install -m 644 LICENSE THIRD-PARTY-NOTICES.md "$box/Mixamo Downloader Sorter/"
tar -czf "out/Mixamo-Downloader-Sorter-$version-linux.tar.gz" -C "$box" --owner=0 --group=0 "Mixamo Downloader Sorter"
rm -r "${box:?}"
