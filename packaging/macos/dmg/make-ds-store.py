#!/usr/bin/env python3
"""Writes DS_Store, the layout of the Mac disk image's window, from the numbers below.

Finder reads a window's look from a file named .DS_Store in the folder it shows. The one beside
this script is made once, committed, and copied into every image by scripts/macos-dmg.sh, so a
release needs neither this script nor its two packages, and no Finder on anyone's screen. Run it
again only when a number moves, with the packages in a throwaway folder:

    python3 -m venv /tmp/ds-store
    /tmp/ds-store/bin/pip install ds_store==1.3.4 mac_alias==2.2.4
    /tmp/ds-store/bin/python packaging/macos/dmg/make-ds-store.py packaging/macos/dmg/DS_Store

The same numbers always give the same file. The picture is background.png and background@2x.png,
which scripts/macos-dmg.sh joins into .background/background.tiff; PLACES are its two screens.
"""
import datetime
import sys

from ds_store import DSStore
from mac_alias import Alias
from mac_alias.alias import ALIAS_FIXED_DISK, ALIAS_KIND_FILE, TargetInfo, VolumeInfo

# The design's numbers, in points from the top left of the window's inside.
INSIDE = (640, 400)
ICON = 128
LABEL = 13
PLACES = {"SoftPresenter.app": (176, 178), "Applications": (464, 178)}

# Finder keeps the window's size with its title bar: 28 points on macOS 11 and 12. On macOS 27 it
# is 32, which hides the picture's last 4; with 32 here, older ones would show a strip of its plain
# background under the picture.
TITLE_BAR = 28
# Where the window opens: points from the left and the bottom of the screen.
CORNER = (400, 340)

# The picture's place in the image: the same names scripts/macos-dmg.sh gives them.
VOLUME, FOLDER, PICTURE = "SoftPresenter", ".background", "background.tiff"


def picture():
    """The reference to the picture. Written from the names alone, never from a file on this
    computer: the volume's dates and the files' numbers differ in every image, so macOS must find
    the picture by the volume's name and the path on it. It does, also when another volume called
    SoftPresenter is open and this one is mounted as "SoftPresenter 1", but only for a reference
    to a fixed disk: to an ejectable one, it wants the volume's date to match too. With two of
    these images open, the second's reference leads to the first's picture, the same one unless
    it changed between them."""
    never = datetime.datetime(2000, 1, 1, tzinfo=datetime.timezone.utc)
    volume = VolumeInfo(VOLUME, never, b"H+", ALIAS_FIXED_DISK, 0, b"\0\0")
    volume.posix_path = f"/Volumes/{VOLUME}"
    target = TargetInfo(ALIAS_KIND_FILE, PICTURE, 0, 0, never, b"\0\0\0\0", b"\0\0\0\0")
    target.folder_name = FOLDER
    target.posix_path = f"/{FOLDER}/{PICTURE}"
    target.carbon_path = f"{VOLUME}:{FOLDER}:\0{PICTURE}"
    return Alias(volume=volume, target=target).to_bytes()


window = {
    "WindowBounds": "{{%d, %d}, {%d, %d}}" % (*CORNER, INSIDE[0], INSIDE[1] + TITLE_BAR),
    "ShowToolbar": False,
    "ShowSidebar": False,
    "ShowStatusBar": False,
    "ShowPathbar": False,
    "ShowTabView": False,
    "ContainerShowSidebar": False,
    "PreviewPaneVisibility": False,
    "SidebarWidth": 0,
}
icons = {
    "viewOptionsVersion": 1,
    "arrangeBy": "none",
    "iconSize": float(ICON),
    "textSize": float(LABEL),
    "labelOnBottom": True,
    "showIconPreview": True,
    "showItemInfo": False,
    "gridSpacing": 100.0,
    "gridOffsetX": 0.0,
    "gridOffsetY": 0.0,
    "backgroundType": 2,
    "backgroundColorRed": 1.0,
    "backgroundColorGreen": 1.0,
    "backgroundColorBlue": 1.0,
    "backgroundImageAlias": picture(),
}

with DSStore.open(sys.argv[1], "w+") as store:
    store["."]["bwsp"] = window
    store["."]["icvp"] = icons
    store["."]["icvl"] = ("type", b"icnv")
    store["."]["vSrn"] = ("long", 1)
    for name, place in PLACES.items():
        store[name]["Iloc"] = place
