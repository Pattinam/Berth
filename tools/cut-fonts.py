#!/usr/bin/env python3
"""Cuts the still fonts that berth carries out of the variable Archivo.

    python3 tools/cut-fonts.py design/fonts/archivo.woff2 assets/fonts

GPUI on Linux takes one file for each weight. The widths of the name and of the big figures become families of
their own, `Archivo Sign` and `Archivo Close`, for GPUI cannot ask for a width. Neither may be called by a word such as
Wide: Windows takes that for a width of Archivo, and finds no family of the name. The letters are not changed.
It needs fontTools and brotli (Debian and Ubuntu: python3-fonttools python3-brotli).
"""

import sys
from pathlib import Path

from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

# family, style, weight, width, the weight it is asked for by
CUTS = [
    ("Archivo", "Regular", 400, 100, 400),
    ("Archivo", "Medium", 540, 100, 500),
    ("Archivo", "SemiBold", 620, 100, 600),
    ("Archivo", "Bold", 700, 100, 700),
    ("Archivo Sign", "Bold", 760, 112, 700),
    ("Archivo Close", "Bold", 680, 92, 700),
]


def cut(source: Path, out: Path, family: str, style: str, weight: int, width: int, asked: int) -> Path:
    font = instancer.instantiateVariableFont(TTFont(source), {"wght": weight, "wdth": width})
    names = font["name"]
    for record in list(names.names):
        if record.nameID in (16, 17, 21, 22, 25):
            names.removeNames(nameID=record.nameID)
    plain = style in ("Regular", "Bold")
    postscript = f"{family}-{style}".replace(" ", "")
    for number, text in {
        1: family if plain else f"{family} {style}",
        2: style if plain else "Regular",
        3: postscript,
        4: f"{family} {style}",
        6: postscript,
        16: family,
        17: style,
    }.items():
        names.setName(text, number, 3, 1, 0x409)
        names.setName(text, number, 1, 0, 0)
    font["OS/2"].usWeightClass = asked
    font["OS/2"].usWidthClass = 5
    if "STAT" in font:
        del font["STAT"]
    font.flavor = None
    path = out / f"{postscript}.ttf"
    font.save(path)
    return path


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    source, out = map(Path, sys.argv[1:])
    out.mkdir(parents=True, exist_ok=True)
    for one in CUTS:
        print(cut(source, out, *one))
