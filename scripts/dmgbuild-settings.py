# dmgbuild settings for the Azimuth macOS installer DMG.
#
# Usage:
#   dmgbuild -s scripts/dmgbuild-settings.py \
#     -D app=target/aarch64-apple-darwin/release/bundle/macos/Azimuth.app \
#     "Azimuth" Azimuth-0.1.0-macos-arm64.dmg

import os
from pathlib import Path

ROOT = Path(defines.get("root", os.getcwd())).resolve()  # noqa: F821

app_path = defines.get("app")  # noqa: F821
if not app_path:
    raise RuntimeError("Pass -D app=/path/to/Azimuth.app to dmgbuild")

app_path = os.path.abspath(app_path)
app_name = os.path.basename(app_path)

format = "UDZO"
filesystem = "HFS+"

files = [app_path]
symlinks = {"Applications": "/Applications"}

# Custom volume icon in Finder & Desktop
icon = str(ROOT / "apps/desktop/src-tauri/icons/icon.icns")

# Retina (1x + 2x) multi-resolution TIFF background
background = str(ROOT / "assets/dmg-background.tiff")

# Window geometry & chrome (660x400 content + 28px macOS titlebar)
window_rect = ((220, 140), (660, 428))
default_view = "icon-view"
show_status_bar = False
show_tab_view = False
show_toolbar = False
show_pathbar = False
show_sidebar = False
sidebar_width = 180

# Icon sizing & coordinates aligned with assets/dmg-background.tiff
arrange_by = None
grid_offset = (0, 0)
grid_spacing = 100
scroll_position = (0, 0)
label_pos = "bottom"
text_size = 13
icon_size = 112

icon_locations = {
    app_name: (165, 182),
    "Applications": (415, 182),
}
