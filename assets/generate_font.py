#!/usr/bin/env python3
"""Offline atlas generator; not part of the application or its dependencies.

Requires freetype-py. Usage:
  python assets/generate_font.py RobotoCondensed.ttf DejaVuSansMono.ttf
Primary: google/fonts ofl/robotocondensed/RobotoCondensed[wght].ttf (regular).
Fallback: DejaVu Sans Mono. Both licenses are in THIRD-PARTY-NOTICES.
The existing map supplies the supported fallback codepoints. Output is packed 4-bit grayscale coverage (two pixels/byte).
"""
from pathlib import Path
import struct
import sys
import freetype

assets = Path(__file__).resolve().parent
primary = freetype.Face(sys.argv[1])
primary.set_pixel_sizes(0, 14)
fallback = freetype.Face(sys.argv[2])
fallback.set_pixel_sizes(0, 12)
old = (assets / 'font.map').read_bytes()
codes = {record[0] for record in struct.iter_unpack('>IIBBBbbBxx', old)}
codes.update(code for code, _ in primary.get_chars()
             if 32 <= code <= 0x10ffff and not 0x7f <= code < 0xa0)
bits = bytearray()
metrics = bytearray()
flags = freetype.FT_LOAD_RENDER | freetype.FT_LOAD_TARGET_LIGHT
for code in sorted(codes):
    face = primary if primary.get_char_index(code) else fallback
    face.load_char(chr(code), flags)
    glyph = face.glyph
    bitmap = glyph.bitmap
    advance = max(0, round(glyph.advance.x / 64))
    width, height = bitmap.width, bitmap.rows
    left, top = glyph.bitmap_left, 12 - glyph.bitmap_top
    pitch = (width + 1) // 2
    offset = len(bits)
    for row in range(height):
        start = row * abs(bitmap.pitch)
        values = bitmap.buffer[start:start + width]
        for col in range(0, width, 2):
            high = (values[col] * 15 + 127) // 255
            low = (values[col + 1] * 15 + 127) // 255 if col + 1 < width else 0
            bits.append(high << 4 | low)
    metrics.extend(struct.pack('>IIBBBbbBxx', code, offset, advance,
                               width, height, left, top, pitch))
(assets / 'font.bits').write_bytes(bits)
(assets / 'font.map').write_bytes(metrics)
print(f'{len(codes)} glyphs; {len(bits)} bitmap + {len(metrics)} metric bytes')
