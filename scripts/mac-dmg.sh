#!/bin/sh
# Builds the disk image that people download, with Orbit.app next to the Applications folder.
# Needs pipx, which gets the program that lays out the window.
set -eu
cd "$(dirname "$0")/.."
scripts/mac-app.sh
image="target/release/Orbit-Music-$(scripts/version.sh)-mac-arm64.dmg"
rm -f "$image"
pipx run --spec dmgbuild==2.0.0 dmgbuild -s assets/mac/dmg.py "Orbit Music" "$image"
hdiutil verify -quiet "$image"
echo "Built $image"
