#!/bin/sh
# Builds a folder with the app and its installer, and packs it as orbit-music-linux.tar.gz.
set -eu
cd "$(dirname "$0")/.."
cargo build --release --locked
folder=target/release/orbit-music
mkdir -p "$folder"
install -m 755 target/release/Orbit "$folder/orbit-music"
install -m 755 assets/linux/install.sh "$folder/"
install -m 644 assets/linux/icon.png assets/linux/com.krixiup.orbit-music.desktop LICENSE "$folder/"
tar -C target/release -czf target/release/orbit-music-linux.tar.gz orbit-music
echo "Built target/release/orbit-music-linux.tar.gz"
