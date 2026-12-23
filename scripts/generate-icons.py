"""Regenerate Mindy's app icons (src-tauri/icons) and a contact sheet.

The contact sheet (16-48 px at 8x, light and dark backgrounds) is written to build/icon-preview.png,
which is git-ignored; it is only for checking the small sizes by eye.

Usage: python scripts/generate-icons.py   (needs Pillow)

Every size is drawn on its own grid: all geometry of the tile and the M glyph
is snapped to whole pixels, so vertical edges never land on half pixels.
Small sizes (<=40) use a full-bleed tile, a heavier M and arcs fitted to it,
so the tray and taskbar icon is still the Mindy mark.
"""
from pathlib import Path
from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "src-tauri" / "icons"
SS = 8  # supersampling factor (geometry is snapped to final pixels first)
TILE_TOP_LEFT, TILE_BOTTOM_RIGHT = (14, 165, 164), (8, 108, 106)  # tile gradient: Mindy teal #0EA5A4 -> #086C6A
LEFT_ARC, RIGHT_ARC = (37, 99, 235), (96, 150, 255)  # left: brand blue #2563EB (visible on the teal tile); right: light blue #6096FF
WHITE = (255, 255, 255)                 # the M and the highlight ring
RING_ALPHA = 46                         # ~18% white inner highlight ring (sizes <= 48)
ICO_SIZES = [16, 20, 24, 30, 32, 36, 40, 48, 64, 72, 96, 128, 256]


def layout(n):
    """Pixel-snapped geometry for size n."""
    r = lambda v: int(round(v))
    if n <= 40:
        # Small sizes: full-bleed tile and a heavier M, lowered to leave room
        # for the two arcs. Without the arcs the icon is not the Mindy mark.
        m = 0 if n <= 32 else 1
        sw = 2 if n <= 20 else 3 if n <= 30 else 4
        L = r(n * 0.14); R = n - L
        T = r(n * 0.42); B = r(n * 0.82)
        arcs = True; cap = False
    else:
        m = max(1, r(n * 0.01))
        sw = max(5, r(n * 0.06))
        L = r(n * 0.22); R = n - L
        T = r(n * 0.37); B = r(n * 0.64)
        arcs = True; cap = n >= 64
    if (R - L - 2 * sw) % 2:  # keep the centre vertex symmetric
        R -= 1
    return dict(m=m, sw=sw, L=L, R=R, T=T, B=B, arcs=arcs, cap=cap,
                rad=n * (0.2 if n <= 32 else 0.22))


def bezier(p0, p1, p2, steps=40):
    pts = []
    for i in range(steps + 1):
        t = i / steps
        pts.append(((1-t)**2*p0[0] + 2*(1-t)*t*p1[0] + t*t*p2[0],
                    (1-t)**2*p0[1] + 2*(1-t)*t*p1[1] + t*t*p2[1]))
    return pts


def render(n):
    g = layout(n)
    s = SS if n < 128 else 4
    big = n * s
    # gradient tile
    gs = 64
    grad = Image.new("RGB", (gs, gs))
    px = grad.load()
    for y in range(gs):
        for x in range(gs):
            t = (x + y) / (2 * gs - 2)
            px[x, y] = tuple(round(TILE_TOP_LEFT[i] + (TILE_BOTTOM_RIGHT[i] - TILE_TOP_LEFT[i]) * t) for i in range(3))
    grad = grad.resize((big, big), Image.BILINEAR)
    mask = Image.new("L", (big, big), 0)
    m = g["m"] * s
    ImageDraw.Draw(mask).rounded_rectangle(
        [m, m, big - m - 1, big - m - 1], radius=g["rad"] * s, fill=255)
    img = grad.convert("RGBA")
    img.putalpha(mask)
    if n <= 48:
        inner = Image.new("L", (big, big), 0)
        ImageDraw.Draw(inner).rounded_rectangle(
            [m + s, m + s, big - m - s - 1, big - m - s - 1],
            radius=max(0, g["rad"] * s - s), fill=255)
        ring = Image.composite(Image.new("L", (big, big), 0), mask, inner)
        ring = ring.point(lambda v: v * RING_ALPHA // 255)
        img.paste(Image.new("RGBA", (big, big), WHITE), (0, 0), ring)

    d = ImageDraw.Draw(img)
    L, R, T, B, sw = (g[k] * s for k in ("L", "R", "T", "B", "sw"))
    cx = big // 2
    vy = T + round((B - T) * (0.9 if g['arcs'] else 0.85))  # bottom of the centre vertex
    dw = round(sw * (1.2 if g['arcs'] else 1.5))              # horizontal width of the diagonals
    def rr(box):
        if g["cap"]:
            d.rounded_rectangle(box, radius=sw // 2, fill=WHITE)
            d.rectangle([box[0], box[1], box[2], box[1] + sw], fill=WHITE)  # square top
        else:
            d.rectangle(box, fill=WHITE)
    y0 = T  # flat tops (only the feet are rounded) so diagonals join without nicks
    xl, xr = L, R
    gl = Image.new("L", (big, big), 0)
    gd = ImageDraw.Draw(gl)
    gd.polygon([(xl, y0), (xl + dw, y0), (cx + dw // 2, vy), (cx - dw // 2, vy)], fill=255)
    gd.polygon([(xr, y0), (xr - dw, y0), (cx - dw // 2, vy), (cx + dw // 2, vy)], fill=255)
    gd.rectangle([0, 0, L - 1, big], fill=0)       # clip diagonals to the glyph
    gd.rectangle([R, 0, big, big], fill=0)         # width: no nicks at the joins
    img.paste(Image.new("RGBA", (big, big), WHITE), (0, 0), gl)
    # centre point flat-bottom triangle fill so the vertex is solid
    rr([L, T, L + sw - 1, B - 1])
    rr([R - sw, T, R - 1, B - 1])

    if g["arcs"]:
        if n <= 40:
            # Arcs fitted to the snapped glyph: from above each stem down into the V.
            lw = max(1.5, n * 0.085) * s
            top = max(lw / 2 + s, T - n * 0.22 * s)
            end = T + n * 0.03 * s
            gap = max(lw / 2 + 0.5 * s, n * 0.06 * s)
            curves = ((LEFT_ARC, (L + lw / 2, top), (cx - (cx - L) * 0.4, top), (cx - gap, end)),
                      (RIGHT_ARC, (R - lw / 2, top), (cx + (R - cx) * 0.4, top), (cx + gap, end)))
        else:
            k = big / 512
            lw = max(2 * s, round(24 * k) // s * s)
            curves = tuple((col, *[(a * k, b * k) for a, b in pts]) for col, *pts in (
                (LEFT_ARC, (120, 135), (190, 135), (232, 205)),
                (RIGHT_ARC, (392, 135), (322, 135), (280, 205))))
        for col, p0, p1, p2 in curves:
            for x, y in bezier(p0, p1, p2, steps=200):
                d.ellipse([x - lw / 2, y - lw / 2, x + lw / 2, y + lw / 2], fill=col)
    return img.resize((n, n), Image.LANCZOS if n > 16 else Image.BOX)


def main():
    cache = {}
    get = lambda n: cache.setdefault(n, render(n))
    for name, n in {
        "icon.png": 512, "128x128@2x.png": 256, "128x128.png": 128,
        "64x64.png": 64, "32x32.png": 32, "StoreLogo.png": 50,
        "notification-light.png": 96, "notification-dark.png": 96,
        **{f"Square{k}x{k}Logo.png": k for k in (30, 44, 71, 89, 107, 142, 150, 284, 310)},
    }.items():
        get(n).save(OUT / name)
    frames = [get(n) for n in ICO_SIZES]
    frames[-1].save(OUT / "icon.ico", sizes=[(n, n) for n in ICO_SIZES],
                    append_images=frames[:-1])
    # macOS: 16-512 pt at 1x and 2x (Pillow picks each size from the frames given).
    icns = [get(n) for n in (16, 32, 64, 128, 256, 512)]
    get(1024).save(OUT / "icon.icns", append_images=icns)
    # preview: 16-48 at 8x nearest, light + dark backgrounds
    sizes = [16, 20, 24, 30, 32, 36, 40, 48]
    pad = 16
    wd = sum(n * 8 + pad for n in sizes) + pad
    prev = Image.new("RGB", (wd, 2 * (48 * 8 + 2 * pad)), (243, 243, 243))
    ImageDraw.Draw(prev).rectangle([0, 48 * 8 + 2 * pad, wd, prev.height], fill=(32, 32, 32))
    for row in (0, 1):
        x = pad
        for n in sizes:
            big = get(n).resize((n * 8, n * 8), Image.NEAREST)
            prev.paste(big, (x, row * (48 * 8 + 2 * pad) + pad), big)
            x += n * 8 + pad
    sheet = ROOT / "build" / "icon-preview.png"
    sheet.parent.mkdir(exist_ok=True)
    prev.save(sheet)


if __name__ == "__main__":
    main()
