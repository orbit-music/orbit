#!/bin/sh
# Installs Orbit Music for you only, so it needs no password. With --uninstall, removes it again.
set -eu
cd "$(dirname "$0")"
id=com.krixiup.orbit-music
data=${XDG_DATA_HOME:-$HOME/.local/share}
program=$HOME/.local/bin/orbit-music
entry=$data/applications/$id.desktop
icon=$data/icons/hicolor/512x512/apps/$id.png

if [ "${1:-}" = --uninstall ]; then
    rm -f "$program" "$entry" "$icon"
    echo "Removed Orbit Music. Your settings are still in ~/.config/orbit-music."
    exit
fi

mkdir -p "$(dirname "$program")" "$(dirname "$entry")" "$(dirname "$icon")"
install -m 755 orbit-music "$program"
install -m 644 icon.png "$icon"
# The whole path, because ~/.local/bin is not always searched for programs.
sed "s|^Exec=.*|Exec=\"$program\"|" $id.desktop > "$entry"
echo "Installed Orbit Music. It is in your app menu."
