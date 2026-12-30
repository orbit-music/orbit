#!/bin/sh
# Builds the two downloads for Linux: a .deb for Debian and Ubuntu, and an AppImage that runs
# everywhere. Needs Debian or Ubuntu itself.
set -eu
cd "$(dirname "$0")/.."
cargo build --release --locked

id=com.krixiup.orbit-music
version=$(scripts/version.sh)
out=$PWD/target/release
work=$out/linux
rm -rf "$work"

# The .deb
deb=$work/deb
install -Dm 755 "$out/Orbit" "$deb/usr/bin/orbit-music"
install -Dm 644 assets/linux/$id.desktop "$deb/usr/share/applications/$id.desktop"
install -Dm 644 assets/linux/icon.png "$deb/usr/share/icons/hicolor/512x512/apps/$id.png"
mkdir -p "$deb/usr/share/doc/orbit-music"
{ printf 'Copyright (C) 2026 Krixiup\n\n'; cat LICENSE; } > "$deb/usr/share/doc/orbit-music/copyright"
chmod 644 "$deb/usr/share/doc/orbit-music/copyright"
strip "$deb/usr/bin/orbit-music"
# Looks up which packages have the libraries it uses, and wants a source package around it.
mkdir "$work/debian"
printf 'Source: orbit-music\n\nPackage: orbit-music\nArchitecture: amd64\n' > "$work/debian/control"
libraries=$(cd "$work" && dpkg-shlibdeps -O deb/usr/bin/orbit-music | sed -n 's/^shlibs:Depends=//p')
mkdir "$deb/DEBIAN"
cat > "$deb/DEBIAN/control" <<END
Package: orbit-music
Version: $version
Architecture: amd64
Maintainer: Orbit Music <https://github.com/orbit-music/orbit>
Homepage: https://github.com/orbit-music/orbit
Section: sound
Priority: optional
Installed-Size: $(du -sk "$deb/usr" | cut -f1)
Depends: $libraries, libvulkan1
Recommends: mesa-vulkan-drivers, gnome-keyring | kwalletmanager
Description: A music client for Spotify
 Plays the music in your Spotify library, with lyrics, a queue and playlists.
END
dpkg-deb --root-owner-group --build "$deb" "$out/Orbit-Music-$version-linux-amd64.deb"

# The AppImage, with the libraries that not every system has
tool=$work/linuxdeploy
curl -fsSL --retry 3 -o "$tool" \
    https://github.com/linuxdeploy/linuxdeploy/releases/download/1-alpha-20251107-1/linuxdeploy-x86_64.AppImage
echo "c20cd71e3a4e3b80c3483cef793cda3f4e990aca14014d23c544ca3ce1270b4d  $tool" | sha256sum --check
chmod +x "$tool"
# The tool is an AppImage too, and runs like this where those cannot be mounted.
export APPIMAGE_EXTRACT_AND_RUN=1
export LDAI_OUTPUT="$out/Orbit-Music-$version-linux-x86_64.AppImage"
"$tool" --appdir "$work/AppDir" --executable "$deb/usr/bin/orbit-music" \
    --desktop-file assets/linux/$id.desktop \
    --icon-file assets/linux/icon.png --icon-filename $id --output appimage
echo "Built the .deb and the AppImage in target/release"
