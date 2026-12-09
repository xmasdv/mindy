#!/usr/bin/env python3
"""Generate Mindy branding assets using only the Python standard library."""

import argparse
import hashlib
import json
import math
import struct
import zlib
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
SOURCE_DIR = ROOT / "assets" / "brand-production"
BRAND_DIR = ROOT / "overlay" / "comm" / "mail" / "branding" / "mindy"
NAVY = (5, 27, 64, 255)
RAIL = (6, 24, 48, 255)
TEAL = (14, 165, 164, 255)
BLUE = (37, 99, 235, 255)
WHITE = (255, 255, 255, 255)
TRANSPARENT = (0, 0, 0, 0)
SCALE = 4

MASTER_SVG = """<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512" fill="none">
  <title>Mindy provisional logo option 01</title>
  <desc>An M-shaped envelope below separate teal and blue expressive curves.</desc>
  <path d="M96 336V196L256 320L416 196V336" stroke="#051B40" stroke-width="36" stroke-linecap="round" stroke-linejoin="round"/>
  <path d="M88 112Q160 118 224 198" stroke="#0EA5A4" stroke-width="30" stroke-linecap="round"/>
  <path d="M288 198Q352 118 424 112" stroke="#2563EB" stroke-width="30" stroke-linecap="round"/>
</svg>
"""

WORDMARK_SVG = """<svg xmlns="http://www.w3.org/2000/svg" width="512" height="160" viewBox="0 0 512 160" fill="none">
  <title>Mindy wordmark</title>
  <g stroke="#051B40" stroke-width="18" stroke-linecap="round" stroke-linejoin="round">
    <path d="M24 126V38L64 90L104 38V126"/>
    <path d="M142 68V126M142 38V40"/>
    <path d="M184 126V68M184 88Q198 66 220 70Q240 74 240 98V126"/>
    <path d="M326 38V126M326 82Q310 66 288 70Q262 76 262 98Q262 122 288 128Q310 132 326 114"/>
    <path d="M354 70L386 126L418 70M386 126Q376 146 356 146"/>
  </g>
</svg>
"""


def canvas(width, height, color=TRANSPARENT):
    return [list(color) for _ in range(width * height)]


def blend(pixels, width, x, y, color):
    if x < 0 or y < 0 or x >= width or y >= len(pixels) // width:
        return
    destination = pixels[y * width + x]
    alpha = color[3] / 255
    inverse = 1 - alpha
    destination[:] = [
        round(color[channel] * alpha + destination[channel] * inverse)
        for channel in range(3)
    ] + [round(color[3] + destination[3] * inverse)]


def segment(pixels, width, a, b, radius, color):
    ax, ay = a
    bx, by = b
    dx, dy = bx - ax, by - ay
    length_squared = dx * dx + dy * dy
    x0, x1 = math.floor(min(ax, bx) - radius), math.ceil(max(ax, bx) + radius)
    y0, y1 = math.floor(min(ay, by) - radius), math.ceil(max(ay, by) + radius)
    for y in range(y0, y1 + 1):
        for x in range(x0, x1 + 1):
            t = 0 if not length_squared else max(
                0, min(1, ((x - ax) * dx + (y - ay) * dy) / length_squared)
            )
            if (x - ax - t * dx) ** 2 + (y - ay - t * dy) ** 2 <= radius**2:
                blend(pixels, width, x, y, color)


def path(pixels, width, points, stroke, color):
    for start, end in zip(points, points[1:]):
        segment(pixels, width, start, end, stroke / 2, color)


def mark(size, inverse=False, background=TRANSPARENT):
    dimension = size * SCALE
    pixels = canvas(dimension, dimension, background)
    factor = dimension / 512
    project = lambda point: (point[0] * factor, point[1] * factor)
    path(
        pixels,
        dimension,
        [project(point) for point in ((96, 336), (96, 196), (256, 320), (416, 196), (416, 336))],
        36 * factor,
        WHITE if inverse else NAVY,
    )
    left = [
        project(((1 - t) ** 2 * 88 + 2 * (1 - t) * t * 160 + t * t * 224,
                 (1 - t) ** 2 * 112 + 2 * (1 - t) * t * 118 + t * t * 198))
        for t in (step / 32 for step in range(33))
    ]
    right = [
        project(((1 - t) ** 2 * 288 + 2 * (1 - t) * t * 352 + t * t * 424,
                 (1 - t) ** 2 * 198 + 2 * (1 - t) * t * 118 + t * t * 112))
        for t in (step / 32 for step in range(33))
    ]
    path(pixels, dimension, left, 30 * factor, TEAL)
    path(pixels, dimension, right, 30 * factor, BLUE)
    return downsample(pixels, dimension, size, size)


def downsample(pixels, source_width, width, height):
    output = canvas(width, height)
    for y in range(height):
        for x in range(width):
            samples = [
                pixels[(y * SCALE + sy) * source_width + x * SCALE + sx]
                for sy in range(SCALE)
                for sx in range(SCALE)
            ]
            output[y * width + x] = [
                sum(sample[channel] for sample in samples) // len(samples)
                for channel in range(4)
            ]
    return output


def composite(target, target_width, source, source_width, x_offset, y_offset):
    for y in range(len(source) // source_width):
        for x in range(source_width):
            blend(target, target_width, x + x_offset, y + y_offset, source[y * source_width + x])


def png(width, height, pixels):
    signature = b"\x89PNG\r\n\x1a\n"
    chunk = lambda name, data: struct.pack(">I", len(data)) + name + data + struct.pack(">I", zlib.crc32(name + data) & 0xFFFFFFFF)
    rows = b"".join(b"\0" + bytes(sum(pixels[y * width:(y + 1) * width], [])) for y in range(height))
    return signature + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(rows, 9)) + chunk(b"IEND", b"")


def ico(images):
    header = struct.pack("<HHH", 0, 1, len(images))
    offset = 6 + 16 * len(images)
    entries, payload = [], b""
    for size, data in images:
        entries.append(struct.pack("<BBBBHHII", size if size < 256 else 0, size if size < 256 else 0, 0, 0, 1, 32, len(data), offset))
        payload += data
        offset += len(data)
    return header + b"".join(entries) + payload


def bmp(width, height, pixels):
    rows = b"".join(bytes(sum(([p[2], p[1], p[0], p[3]] for p in pixels[y * width:(y + 1) * width]), [])) for y in reversed(range(height)))
    return b"BM" + struct.pack("<IHHI", 54 + len(rows), 0, 0, 54) + struct.pack("<IiiHHIIiiII", 40, width, height, 1, 32, 0, len(rows), 2835, 2835, 0, 0) + rows


def wizard(width, height, rtl=False, watermark=False):
    pixels = canvas(width, height, RAIL if watermark else WHITE)
    size = 112 if watermark else 48
    logo = mark(size, inverse=watermark)
    x = (width - size) // 2 if watermark else (8 if rtl else width - size - 8)
    y = 24 if watermark else (height - size) // 2
    composite(pixels, width, logo, size, x, y)
    return bmp(width, height, pixels)


def outputs():
    generated = {
        SOURCE_DIR / "mindy-mark.svg": MASTER_SVG.encode(),
        SOURCE_DIR / "mindy-wordmark.svg": WORDMARK_SVG.encode(),
        BRAND_DIR / "content" / "about-logo.svg": MASTER_SVG.encode(),
        BRAND_DIR / "content" / "about-wordmark.svg": WORDMARK_SVG.encode(),
        BRAND_DIR / "content" / "logo-gradient.svg": MASTER_SVG.encode(),
    }
    pngs = {}
    for size in (16, 22, 24, 32, 48, 64, 128, 256):
        pngs[size] = png(size, size, mark(size))
        generated[BRAND_DIR / f"default{size}.png"] = pngs[size]
    for filename in ("messengerWindow.ico", "newmail.ico", "writeMessage.ico", "addressbook.ico"):
        generated[BRAND_DIR / filename] = ico([(size, pngs[size]) for size in (16, 24, 32, 48, 64, 128, 256)])
    for filename, size in (("VisualElements_70.png", 126), ("VisualElements_150.png", 270)):
        generated[BRAND_DIR / filename] = png(size, size, mark(size, inverse=True))
    generated[BRAND_DIR / "content" / "about-logo.png"] = png(192, 192, mark(192))
    generated[BRAND_DIR / "content" / "about-logo@2x.png"] = png(384, 384, mark(384))
    about = canvas(300, 236)
    composite(about, 300, mark(220), 220, 40, 8)
    generated[BRAND_DIR / "content" / "about.png"] = png(300, 236, about)
    generated[BRAND_DIR / "wizHeader.bmp"] = wizard(150, 57)
    generated[BRAND_DIR / "wizHeaderRTL.bmp"] = wizard(150, 57, rtl=True)
    generated[BRAND_DIR / "wizWatermark.bmp"] = wizard(164, 314, watermark=True)
    manifest = {
        str(path.relative_to(ROOT)).replace("\\", "/"): hashlib.sha256(data).hexdigest()
        for path, data in sorted(generated.items(), key=lambda item: str(item[0]))
    }
    generated[SOURCE_DIR / "generated-assets.json"] = (json.dumps(manifest, indent=2) + "\n").encode()
    return generated


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    mismatches = []
    for destination, data in outputs().items():
        if args.check:
            if not destination.is_file() or destination.read_bytes() != data:
                mismatches.append(str(destination.relative_to(ROOT)))
        else:
            destination.parent.mkdir(parents=True, exist_ok=True)
            destination.write_bytes(data)
    if mismatches:
        raise SystemExit("generated branding assets differ: " + ", ".join(mismatches))
    print("Mindy brand assets: PASS" if args.check else "Mindy brand assets: generated")


if __name__ == "__main__":
    main()
