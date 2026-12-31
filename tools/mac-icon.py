#!/usr/bin/env python3
"""Makes assets/desktop/berth.icns, the icon of berth on a Mac, from berth-tile.svg. It needs ImageMagick."""

import pathlib
import struct
import subprocess

HERE = pathlib.Path(__file__).resolve().parent.parent / "assets/desktop"
# The names that the format has for its sizes; those with two are for screens with twice the dots.
KINDS = {32: [b"ic11"], 64: [b"ic12"], 128: [b"ic07"], 256: [b"ic08", b"ic13"], 512: [b"ic09", b"ic14"], 1024: [b"ic10"]}

parts = b""
for size, names in KINDS.items():
    # Drawn at its own size, and not made smaller from a large one.
    draw = ["magick", "-background", "none", "-density", str(96 * size / 1024), str(HERE / "berth-tile.svg")]
    png = subprocess.run([*draw, "-resize", f"{size}x{size}", "-strip", "png:-"], check=True, capture_output=True).stdout
    for name in names:
        parts += name + struct.pack(">I", len(png) + 8) + png
(HERE / "berth.icns").write_bytes(b"icns" + struct.pack(">I", len(parts) + 8) + parts)
