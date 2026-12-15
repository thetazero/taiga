"""Makes font.woff2 of the game's letters, which are those of the font8x8 crate: python3 font.py path/to/font8x8/src/legacy.rs

Takes fonttools and brotli."""

import re
import sys

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen

# How many units a pixel of a letter is, and how many of those a letter takes.
PIXEL, SIZE = 128, 8
# Of the rows, how many are over the line that letters stand on.
ABOVE = 7

source = open(sys.argv[1]).read()


def letters(name):
    table = source.split(f"pub const {name}:")[1].split("= [", 1)[1].split("\n];")[0]
    for line in table.replace("NOTHING_TO_DISPLAY", "0x00," * SIZE).splitlines():
        if bits := re.findall(r"0x[0-9A-Fa-f]{2}", line):
            yield [int(b, 16) for b in bits]


def draw(rows):
    pen = TTGlyphPen(None)
    for y, bits in enumerate(rows):
        x = 0
        while x < SIZE:
            length = 0
            while x + length < SIZE and bits >> (x + length) & 1:
                length += 1
            if length:
                left, right = x * PIXEL, (x + length) * PIXEL
                top, bottom = (ABOVE - y) * PIXEL, (ABOVE - y - 1) * PIXEL
                pen.moveTo((left, bottom))
                for corner in (left, top), (right, top), (right, bottom):
                    pen.lineTo(corner)
                pen.closePath()
            x += max(length, 1)
    return pen.glyph()


basic, latin = list(letters("BASIC_LEGACY")), list(letters("LATIN_LEGACY"))
assert (len(basic), len(latin)) == (128, 96)
all_of_them = {code: basic[code] for code in range(0x20, 0x7F)} | {0xA0 + i: rows for i, rows in enumerate(latin)}
glyphs = {".notdef": draw([0] * 8)} | {f"u{code:04X}": draw(rows) for code, rows in all_of_them.items()}

font = FontBuilder(PIXEL * SIZE, isTTF=True)
font.setupGlyphOrder(list(glyphs))
font.setupCharacterMap({code: f"u{code:04X}" for code in all_of_them})
font.setupGlyf(glyphs)
font.setupHorizontalMetrics({name: (PIXEL * SIZE, font.font["glyf"][name].xMin if font.font["glyf"][name].numberOfContours else 0) for name in glyphs})
font.setupHorizontalHeader(ascent=ABOVE * PIXEL, descent=-PIXEL)
font.setupNameTable({"familyName": "taiga", "styleName": "Regular"})
font.setupOS2(sTypoAscender=ABOVE * PIXEL, sTypoDescender=-PIXEL, sTypoLineGap=0, usWinAscent=ABOVE * PIXEL, usWinDescent=PIXEL)
font.setupPost()
font.font.flavor = "woff2"
font.save("font.woff2")
