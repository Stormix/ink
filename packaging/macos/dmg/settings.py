"""Layout of Ink's disk image, for dmgbuild. Pass -Dapp=PATH/Ink.app."""

files = [defines["app"]]
symlinks = {"Applications": "/Applications"}
format = "UDZO"

# dmgbuild adds background@2x.png from the same folder.
background = "packaging/macos/dmg/background.png"
# Finder counts the title bar as part of the window.
window_rect = ((200, 200), (760, 528))
default_view = "icon-view"
icon_size = 128
# Finder draws names in black or white with the system's appearance. The grey pills in the
# background are a shade that either one can be read on.
text_size = 14
icon_locations = {"Ink.app": (210, 244), "Applications": (550, 244)}
