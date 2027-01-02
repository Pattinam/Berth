#!/usr/bin/env python3
"""Makes assets/desktop/berth.ico, the icon of berth on Windows, from berth-tile.svg. It needs ImageMagick."""

import pathlib
import struct
import subprocess
import tempfile

HERE = pathlib.Path(__file__).resolve().parent.parent / "assets/desktop"
SIZES = [16, 20, 24, 32, 40, 48, 64, 256]

# A Mac wants room around the tile. On Windows it would only make the icon smaller than its neighbors.
svg = (HERE / "berth-tile.svg").read_text()
assert 'viewBox="0 0 1024 1024"' in svg
svg = svg.replace('viewBox="0 0 1024 1024"', 'viewBox="92 92 840 840" width="1024" height="1024"')

pictures = []
with tempfile.TemporaryDirectory() as folder:
    tile = pathlib.Path(folder) / "tile.svg"
    tile.write_text(svg)
    for size in SIZES:
        # Drawn at its own size, and not made smaller from a large one.
        draw = ["magick", "-background", "none", "-density", str(96 * size / 1024), str(tile)]
        draw += ["-resize", f"{size}x{size}", "-strip", "png32:-"]
        pictures.append(subprocess.run(draw, check=True, capture_output=True).stdout)

head, at = struct.pack("<HHH", 0, 1, len(SIZES)), 6 + 16 * len(SIZES)
for size, png in zip(SIZES, pictures):
    head += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(png), at)
    at += len(png)
(HERE / "berth.ico").write_bytes(head + b"".join(pictures))
