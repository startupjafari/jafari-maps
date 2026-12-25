"""Adds characters to the two fonts of the map, from the files of
@fontsource-variable/inter (OFL-1.1). The version must be that of the fonts here.

    pip install fonttools brotli
    python3 fonts.py <node_modules/@fontsource-variable/inter/files>

The engine reads outlines and advances only. A name with a character that is
not here is not drawn (`Fonts::can_draw`), and the label falls back to another
language: so the Latin letters names of places are written with belong here.
"""

import sys
import tempfile
from pathlib import Path

from fontTools.merge import Merger
from fontTools.subset import Options, Subsetter
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

# African letters, pinyin, Romanian and Baltic; the apostrophes of Hawaiian
# and Uzbek; romanised Arabic and Indic; Vietnamese; the dong.
RANGES = """
0181 0186 0189-018A 018E-0190 0192-0194 0196-0199 019D 01A0-01A1 01AF-01B0 01B2-01B4
01CD-01DC 01E6-01EB 01F4-01F5 01F8-01F9 021E-021F 0226-0233
0253-0254 0256-0257 025B 0260 0263 0268-0269 0272 0289 028B
02BB-02BC 0308-0309 0323 1E00-1E9B 1EA0-1EF9 20AB
"""
PARTS = ["latin", "latin-ext", "vietnamese"]
KEEP = {"GlyphOrder", "OS/2", "cmap", "glyf", "head", "hhea", "hmtx", "loca", "maxp", "name", "post"}


def main(files: Path) -> None:
    want = set()
    for r in RANGES.split():
        a, _, b = r.partition("-")
        want.update(range(int(a, 16), int(b or a, 16) + 1))
    for name, weight in [("Medium", 500), ("SemiBold", 650)]:
        out = Path(__file__).with_name(f"Inter-{name}-subset.ttf")
        old = TTFont(out)
        left = want - set(old.getBestCmap())
        if not left:
            continue
        parts = [str(out)]
        with tempfile.TemporaryDirectory() as tmp:
            for part in PARTS:
                font = TTFont(files / f"inter-{part}-wght-normal.woff2")
                assert font["name"].getDebugName(5) == old["name"].getDebugName(5), "another version of Inter"
                here = left & set(font.getBestCmap())
                left -= here
                font = instantiateVariableFont(font, {"wght": weight})
                s = Subsetter(Options(hinting=False, layout_features=[], notdef_outline=True, name_IDs=["*"]))
                s.populate(unicodes=here)
                s.subset(font)
                for tag in set(font.keys()) - KEEP:
                    del font[tag]
                font.flavor = None
                parts.append(f"{tmp}/{part}.ttf")
                font.save(parts[-1])
            font = Merger().merge(parts)
        font["post"].formatType = 3.0
        font.save(out)
        print(out.name, len(font.getBestCmap()), "characters,", out.stat().st_size, "bytes; not in the source:", *(f"{c:04X}" for c in sorted(left)))


main(Path(sys.argv[1]))
