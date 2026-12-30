#!/bin/sh
# Builds "Orbit.app", ready to be moved to the Applications folder.
set -eu
cd "$(dirname "$0")/.."
cargo build --release --locked
app="target/release/Orbit.app"
version=$(scripts/version.sh)
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/Orbit "$app/Contents/MacOS/"
cp assets/mac/Assets.car assets/mac/icon.icns "$app/Contents/Resources/"
cp assets/mac/Info.plist "$app/Contents/"
for key in CFBundleShortVersionString CFBundleVersion; do
    plutil -replace $key -string "$version" "$app/Contents/Info.plist"
done
# Finder leaves notes on files, which may not be signed.
xattr -cr "$app"
# Signed for this Mac only. Sharing the app needs an Apple developer certificate.
codesign --force --sign - "$app"
echo "Built $app"
