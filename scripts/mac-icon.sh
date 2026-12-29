#!/bin/sh
# Compiles assets/mac/icon.icon, which Apple's Icon Composer can edit, into the files the app
# needs. Only needed after changing the icon, and needs Xcode 26 or newer.
set -eu
cd "$(dirname "$0")/../assets/mac"
xcrun actool "$PWD/icon.icon" --compile "$PWD" --app-icon icon --platform macosx \
    --minimum-deployment-target 11.0 --output-partial-info-plist "$(mktemp)" \
    --errors --warnings >/dev/null
echo "Made assets/mac/Assets.car and assets/mac/icon.icns"
