# What is in the disk image and how its window looks, for dmgbuild.
files = ["target/release/Orbit.app"]
symlinks = {"Applications": "/Applications"}
icon = "assets/mac/icon.icns"

# scripts/mac-dmg-art.py draws it, and the places of the icons belong to it. dmg@2x.png is for
# sharper screens.
background = "assets/mac/dmg.png"
window_rect = ((200, 200), (680, 468))
icon_locations = {"Orbit.app": (170, 232), "Applications": (510, 232)}
icon_size = 128
text_size = 13
default_view = "icon-view"
show_toolbar = False
show_sidebar = False
show_status_bar = False
show_pathbar = False
show_tab_view = False

format = "ULFO"
