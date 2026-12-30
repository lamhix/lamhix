from datetime import datetime, timezone
from pathlib import Path

from ds_store import DSStore
from mac_alias import (
    ALIAS_EJECTABLE_DISK,
    ALIAS_KIND_FILE,
    Alias,
    TargetInfo,
    VolumeInfo,
)

VOLUME = "Lamhix"
FOLDER, PICTURE = ".background", "background.tiff"
WIDTH, HEIGHT = 720, 630
ICONS = {"Lamhix.app": (160, 168), "Applications": (560, 168)}

made = datetime(2026, 1, 1, tzinfo=timezone.utc)
picture = Alias(
    volume=VolumeInfo(
        VOLUME, made, b"H+", ALIAS_EJECTABLE_DISK, 0xD02, b"\0\0", posix_path=f"/Volumes/{VOLUME}"
    ),
    target=TargetInfo(
        ALIAS_KIND_FILE,
        PICTURE,
        19,
        20,
        made,
        b"\0\0\0\0",
        b"\0\0\0\0",
        folder_name=FOLDER,
        cnid_path=[19],
        carbon_path=f"{VOLUME}:{FOLDER}:\0{PICTURE}",
        posix_path=f"/{FOLDER}/{PICTURE}",
    ),
)

out = Path(__file__).with_name("DS_Store")
out.unlink(missing_ok=True)
with DSStore.open(str(out), "w+") as store:
    store["."]["vSrn"] = ("long", 1)
    store["."]["bwsp"] = {
        "ContainerShowSidebar": False,
        "PreviewPaneVisibility": False,
        "ShowPathbar": False,
        "ShowSidebar": False,
        "ShowStatusBar": False,
        "ShowTabView": False,
        "ShowToolbar": False,
        "SidebarWidth": 180,
        "WindowBounds": f"{{{{240, 160}}, {{{WIDTH}, {HEIGHT}}}}}",
    }
    store["."]["icvp"] = {
        "arrangeBy": "none",
        "backgroundColorBlue": 1.0,
        "backgroundColorGreen": 1.0,
        "backgroundColorRed": 1.0,
        "backgroundImageAlias": picture.to_bytes(),
        "backgroundType": 2,
        "gridOffsetX": 0.0,
        "gridOffsetY": 0.0,
        "gridSpacing": 100.0,
        "iconSize": 112.0,
        "labelOnBottom": True,
        "scrollPositionX": 0.0,
        "scrollPositionY": 0.0,
        "showIconPreview": False,
        "showItemInfo": False,
        "textSize": 13.0,
        "viewOptionsVersion": 1,
    }
    store["."]["icvl"] = ("type", b"icnv")
    for name, place in ICONS.items():
        store[name]["Iloc"] = place
print(f"Wrote {out}")
