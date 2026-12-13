"""Generate the small, original TrueType fixture used by the Rust tests."""
from pathlib import Path

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib.tables._c_m_a_p import CmapSubtable


def rectangle(width):
    pen = TTGlyphPen(None)
    if width:
        pen.moveTo((50, 0))
        pen.lineTo((50 + width, 0))
        pen.lineTo((50 + width, 700))
        pen.lineTo((50, 700))
        pen.closePath()
    return pen.glyph()


cmap = {32: "space", 65: "latin", 0x3042: "ruby_a", 0x3055: "ruby_sa", 0x671D: "morning", 0x8FBB: "crossing"}
widths = {".notdef": 0, "space": 0, "latin": 300, "ruby_a": 400, "ruby_sa": 450,
          "morning": 500, "crossing": 550, "crossing_variant": 700}
builder = FontBuilder(1000, isTTF=True)
builder.font.recalcTimestamp = False
builder.font["head"].created = 3800000000
builder.font["head"].modified = 3800000000
builder.setupGlyphOrder(list(widths))
builder.setupCharacterMap(cmap)
uvs = CmapSubtable.newSubtable(14)
uvs.platformID = 0
uvs.platEncID = 5
uvs.language = 0xFF
uvs.cmap = {}
uvs.uvsDict = {0xE0100: [(0x8FBB, "crossing_variant")], 0xE0101: [(0x8FBB, None)]}
builder.font["cmap"].tables.append(uvs)
builder.setupGlyf({name: rectangle(width) for name, width in widths.items()})
builder.setupHorizontalMetrics({name: (width + 150, 50) for name, width in widths.items()})
builder.setupHorizontalHeader(ascent=900, descent=-100)
builder.setupNameTable({"familyName": "Sorane Fixture", "styleName": "Regular", "version": "Version 1.0",
                        "copyright": "Copyright (c) 2026 Masanori Kusunoki"})
builder.setupOS2(sTypoAscender=900, sTypoDescender=-100, usWinAscent=900, usWinDescent=100)
builder.setupPost()
builder.save(Path(__file__).with_name("sorane-fixture.ttf"))
