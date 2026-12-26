#!/usr/bin/env python3
"""Generate high-contrast EN & ES 1920x1080 video thumbnail posters for Mindy's tour video."""
from pathlib import Path
import cv2
import numpy as np
import skia as sk

ROOT = Path(__file__).resolve().parents[2]
OUT_DIR = ROOT / "site" / "video"
SHOTS_DIR = ROOT / "site" / "shots" / "features"
ICON_PATH = ROOT / "src-tauri" / "icons" / "128x128@2x.png"

FONT_EXTRABOLD = "/usr/share/fonts/cantarell/Cantarell-ExtraBold.otf"
FONT_BOLD = "/usr/share/fonts/cantarell/Cantarell-Bold.otf"
FONT_REG = "/usr/share/fonts/cantarell/Cantarell-Regular.otf"

COPY = {
    "en": {
        "eyebrow": "MINDY  ·  1:18 LIVE DEMO",
        "lines": ["All your email.", "Fast and simple.", "See it live."],
        "pills": ["Unified inbox", "Rules & signatures", "Move across accounts", "5s Undo Send"],
        "cta": "Watch the demo",
        "dur": "1:18",
        "badge_top": "Undo send in 5 seconds",
        "badge_bot_title": "Move across accounts",
        "badge_bot_sub": "Ada → Grace  ·  1 click",
        "ui_shot": "unified-en-dark.png",
        "ui_shot_sub": "reply-en-dark.png",
    },
    "es": {
        "eyebrow": "MINDY  ·  DEMO EN VIVO · 1:18",
        "lines": ["Todo tu correo.", "Simple y rápido.", "Míralo en vivo."],
        "pills": ["Bandeja unificada", "Reglas y firmas", "Mover entre cuentas", "Deshacer envío"],
        "cta": "Ver la demo",
        "dur": "1:18",
        "badge_top": "Deshacer envío en 5 s",
        "badge_bot_title": "Mover entre cuentas",
        "badge_bot_sub": "Ada → Grace  ·  1 clic",
        "ui_shot": "unified-es-dark.png",
        "ui_shot_sub": "reply-es-dark.png",
    },
}


def load_skia_image(path: Path) -> sk.Image:
    raw = cv2.imread(str(path), cv2.IMREAD_UNCHANGED)
    if raw is None:
        raise FileNotFoundError(path)
    if raw.ndim == 2:
        rgba = cv2.cvtColor(raw, cv2.COLOR_GRAY2RGBA)
    elif raw.shape[2] == 3:
        rgba = cv2.cvtColor(raw, cv2.COLOR_BGR2RGBA)
    else:
        rgba = cv2.cvtColor(raw, cv2.COLOR_BGRA2RGBA)
    return sk.Image.fromarray(np.ascontiguousarray(rgba), colorType=sk.kRGBA_8888_ColorType)


def draw_rounded_image(canvas: sk.Canvas, img: sk.Image, rect: sk.Rect, radius: float, shadow_alpha: int = 160, border_color=None):
    rr = sk.RRect.MakeRectXY(rect, radius, radius)
    # Soft cinematic drop shadow
    sh = sk.Paint(AntiAlias=True, Color=sk.ColorSetARGB(shadow_alpha, 0, 0, 0))
    sh.setMaskFilter(sk.MaskFilter.MakeBlur(sk.BlurStyle.kNormal_BlurStyle, 28))
    canvas.drawRRect(rr.makeOffset(0, 18), sh)

    canvas.save()
    canvas.clipRRect(rr, doAntiAlias=True)
    # Scale-cover into rect cleanly
    iw, ih = img.width(), img.height()
    rw, rh = rect.width(), rect.height()
    scale = max(rw / iw, rh / ih)
    dw, dh = iw * scale, ih * scale
    dx = rect.left()
    dy = rect.top()
    dst = sk.Rect.MakeXYWH(dx, dy, dw, dh)
    canvas.drawImageRect(
        img,
        dst,
        sk.SamplingOptions(sk.FilterMode.kLinear, sk.MipmapMode.kLinear),
        sk.Paint(AntiAlias=True),
    )
    canvas.restore()

    if border_color is not None:
        bp = sk.Paint(AntiAlias=True, Color=border_color, Style=sk.Paint.kStroke_Style, StrokeWidth=2.0)
        canvas.drawRRect(rr, bp)


def render_poster(lang: str) -> Path:
    cfg = COPY[lang]
    W, H = 1920, 1080
    surf = sk.Surface(W, H)
    c = surf.getCanvas()

    # 1. Atmospheric dark obsidian-teal background
    bg_grad = sk.GradientShader.MakeLinear(
        [(0, 0), (W, H)],
        [sk.ColorSetRGB(8, 17, 22), sk.ColorSetRGB(11, 25, 31), sk.ColorSetRGB(7, 15, 20)],
        [0.0, 0.55, 1.0],
    )
    c.drawRect(sk.Rect.MakeWH(W, H), sk.Paint(Shader=bg_grad))

    # Teal & brand-blue ambient studio spotlights
    glow_teal = sk.GradientShader.MakeRadial(
        (1340, 480),
        760,
        [sk.ColorSetARGB(125, 14, 165, 164), sk.ColorSetARGB(40, 10, 127, 125), sk.ColorSetARGB(0, 8, 17, 22)],
        [0.0, 0.45, 1.0],
    )
    c.drawRect(sk.Rect.MakeWH(W, H), sk.Paint(Shader=glow_teal))

    glow_blue = sk.GradientShader.MakeRadial(
        (260, 920),
        560,
        [sk.ColorSetARGB(70, 29, 99, 220), sk.ColorSetARGB(0, 8, 17, 22)],
        [0.0, 1.0],
    )
    c.drawRect(sk.Rect.MakeWH(W, H), sk.Paint(Shader=glow_blue))

    # Subtle dot grid texture on left for editorial depth
    dot_p = sk.Paint(AntiAlias=True, Color=sk.ColorSetARGB(22, 148, 226, 220))
    for gx in range(48, 920, 44):
        for gy in range(48, H - 40, 44):
            c.drawCircle(gx, gy, 1.4, dot_p)

    # Fonts
    tf_xb = sk.Typeface.MakeFromFile(FONT_EXTRABOLD)
    tf_b = sk.Typeface.MakeFromFile(FONT_BOLD)
    tf_r = sk.Typeface.MakeFromFile(FONT_REG)

    f_eye = sk.Font(tf_b, 22)
    f_h1 = sk.Font(tf_xb, 86)
    f_pill = sk.Font(tf_b, 24)
    f_cta = sk.Font(tf_b, 30)
    f_dur = sk.Font(tf_b, 22)
    f_badge_t = sk.Font(tf_b, 24)
    f_badge_s = sk.Font(tf_r, 19)
    for f in (f_eye, f_h1, f_pill, f_cta, f_dur, f_badge_t, f_badge_s):
        f.setEdging(sk.Font.Edging.kSubpixelAntiAlias)

    # 2. Right side: Layered crisp 2x Retina Mindy UI showcase
    ui_main = load_skia_image(SHOTS_DIR / cfg["ui_shot"])
    ui_sub = load_skia_image(SHOTS_DIR / cfg["ui_shot_sub"])

    # Back tilted card (Privacy reader)
    c.save()
    c.translate(1480, 310)
    c.rotate(3.2)
    c.translate(-1480, -310)
    draw_rounded_image(
        c,
        ui_sub,
        sk.Rect.MakeXYWH(1080, 95, 810, 455),
        22,
        shadow_alpha=145,
        border_color=sk.ColorSetARGB(90, 94, 234, 212),
    )
    c.restore()

    # Front hero card (Unified inbox with colored Ada/Grace badges)
    c.save()
    c.translate(1390, 620)
    c.rotate(-2.2)
    c.translate(-1390, -620)
    draw_rounded_image(
        c,
        ui_main,
        sk.Rect.MakeXYWH(935, 295, 920, 650),
        24,
        shadow_alpha=190,
        border_color=sk.ColorSetARGB(130, 45, 212, 191),
    )
    c.restore()

    # Floating high-contrast callout badge 1 (top-right: Trackers blocked)
    b1_text = cfg["badge_top"]
    b1_w = f_badge_t.measureText(b1_text) + 74
    b1_rect = sk.Rect.MakeXYWH(1856 - b1_w, 66, b1_w, 62)
    b1_rr = sk.RRect.MakeRectXY(b1_rect, 31, 31)
    sh1 = sk.Paint(AntiAlias=True, Color=sk.ColorSetARGB(140, 0, 0, 0))
    sh1.setMaskFilter(sk.MaskFilter.MakeBlur(sk.BlurStyle.kNormal_BlurStyle, 14))
    c.drawRRect(b1_rr.makeOffset(0, 8), sh1)
    c.drawRRect(b1_rr, sk.Paint(AntiAlias=True, Color=sk.ColorSetARGB(242, 15, 32, 38)))
    c.drawRRect(b1_rr, sk.Paint(AntiAlias=True, Color=sk.ColorSetARGB(210, 45, 212, 191), Style=sk.Paint.kStroke_Style, StrokeWidth=2.0))
    # Green/teal check circle
    cx1, cy1 = b1_rect.left() + 30, b1_rect.centerY()
    c.drawCircle(cx1, cy1, 13, sk.Paint(AntiAlias=True, Color=sk.ColorSetRGB(16, 185, 129)))
    chk = sk.Path()
    chk.moveTo(cx1 - 6, cy1)
    chk.lineTo(cx1 - 1.5, cy1 + 4.5)
    chk.lineTo(cx1 + 6.5, cy1 - 4.5)
    c.drawPath(chk, sk.Paint(AntiAlias=True, Color=sk.ColorWHITE, Style=sk.Paint.kStroke_Style, StrokeWidth=2.8, StrokeCap=sk.Paint.kRound_Cap, StrokeJoin=sk.Paint.kRound_Join))
    c.drawString(b1_text, b1_rect.left() + 54, b1_rect.centerY() + 8, f_badge_t, sk.Paint(AntiAlias=True, Color=sk.ColorSetRGB(240, 253, 250)))

    # Floating callout badge 2 (bottom-right: Cross-account move)
    b2_rect = sk.Rect.MakeXYWH(1420, 888, 436, 98)
    b2_rr = sk.RRect.MakeRectXY(b2_rect, 20, 20)
    c.drawRRect(b2_rr.makeOffset(0, 10), sh1)
    c.drawRRect(b2_rr, sk.Paint(AntiAlias=True, Color=sk.ColorSetARGB(244, 15, 26, 34)))
    c.drawRRect(b2_rr, sk.Paint(AntiAlias=True, Color=sk.ColorSetARGB(150, 148, 163, 184), Style=sk.Paint.kStroke_Style, StrokeWidth=1.5))
    # Pink & purple mini pills representing Ada -> Grace
    c.drawRRect(sk.RRect.MakeRectXY(sk.Rect.MakeXYWH(b2_rect.left() + 20, b2_rect.top() + 20, 14, 58), 7, 7), sk.Paint(AntiAlias=True, Color=sk.ColorSetRGB(14, 165, 164)))
    c.drawString(cfg["badge_bot_title"], b2_rect.left() + 50, b2_rect.top() + 45, f_badge_t, sk.Paint(AntiAlias=True, Color=sk.ColorWHITE))
    # Colored dots + subtitle
    c.drawCircle(b2_rect.left() + 58, b2_rect.top() + 73, 6, sk.Paint(AntiAlias=True, Color=sk.ColorSetRGB(219, 39, 119)))
    c.drawCircle(b2_rect.left() + 74, b2_rect.top() + 73, 6, sk.Paint(AntiAlias=True, Color=sk.ColorSetRGB(139, 92, 246)))
    c.drawString(cfg["badge_bot_sub"], b2_rect.left() + 92, b2_rect.top() + 79, f_badge_s, sk.Paint(AntiAlias=True, Color=sk.ColorSetRGB(186, 214, 218)))

    # 3. Left column: Editorial brand + punchy hook + proof pills + play CTA
    lx = 92
    # Brand icon + eyebrow pill
    icon_img = load_skia_image(ICON_PATH)
    icon_rect = sk.Rect.MakeXYWH(lx, 110, 62, 62)
    draw_rounded_image(c, icon_img, icon_rect, 15, shadow_alpha=90)

    eye_text = cfg["eyebrow"]
    eye_w = f_eye.measureText(eye_text) + 46
    eye_rect = sk.Rect.MakeXYWH(lx + 78, 117, eye_w, 48)
    eye_rr = sk.RRect.MakeRectXY(eye_rect, 24, 24)
    c.drawRRect(eye_rr, sk.Paint(AntiAlias=True, Color=sk.ColorSetARGB(45, 45, 212, 191)))
    c.drawRRect(eye_rr, sk.Paint(AntiAlias=True, Color=sk.ColorSetARGB(130, 45, 212, 191), Style=sk.Paint.kStroke_Style, StrokeWidth=1.5))
    c.drawString(eye_text, eye_rect.left() + 23, eye_rect.centerY() + 8, f_eye, sk.Paint(AntiAlias=True, Color=sk.ColorSetRGB(153, 246, 228)))

    # 3-line bold display headline
    y_h1 = 294
    for idx, line in enumerate(cfg["lines"]):
        col = sk.ColorSetRGB(45, 212, 191) if idx == 2 else sk.ColorSetRGB(248, 250, 252)
        c.drawString(line, lx, y_h1 + idx * 106, f_h1, sk.Paint(AntiAlias=True, Color=col))

    # 4 feature proof pills (2x2 clean grid)
    py_start = 602
    px = lx
    row_y = py_start
    for i, label in enumerate(cfg["pills"]):
        pw = f_pill.measureText(label) + 48
        if i == 2:
            px = lx
            row_y += 66
        pr = sk.Rect.MakeXYWH(px, row_y, pw, 50)
        prr = sk.RRect.MakeRectXY(pr, 25, 25)
        c.drawRRect(prr, sk.Paint(AntiAlias=True, Color=sk.ColorSetARGB(220, 22, 36, 44)))
        c.drawRRect(prr, sk.Paint(AntiAlias=True, Color=sk.ColorSetARGB(85, 148, 163, 184), Style=sk.Paint.kStroke_Style, StrokeWidth=1.4))
        c.drawCircle(pr.left() + 20, pr.centerY(), 4.5, sk.Paint(AntiAlias=True, Color=sk.ColorSetRGB(45, 212, 191)))
        c.drawString(label, pr.left() + 34, pr.centerY() + 8, f_pill, sk.Paint(AntiAlias=True, Color=sk.ColorSetRGB(226, 236, 240)))
        px += pw + 16

    # Big vibrant Mindy-teal Play CTA pill
    cta_y = 796
    cta_w = f_cta.measureText(cfg["cta"]) + 188
    cta_rect = sk.Rect.MakeXYWH(lx, cta_y, cta_w, 84)
    cta_rr = sk.RRect.MakeRectXY(cta_rect, 42, 42)
    cta_glow = sk.Paint(AntiAlias=True, Color=sk.ColorSetARGB(115, 14, 165, 164))
    cta_glow.setMaskFilter(sk.MaskFilter.MakeBlur(sk.BlurStyle.kNormal_BlurStyle, 22))
    c.drawRRect(cta_rr.makeOffset(0, 8), cta_glow)
    cta_grad = sk.GradientShader.MakeLinear(
        [(cta_rect.left(), cta_rect.top()), (cta_rect.right(), cta_rect.bottom())],
        [sk.ColorSetRGB(14, 165, 164), sk.ColorSetRGB(10, 127, 125)],
    )
    c.drawRRect(cta_rr, sk.Paint(AntiAlias=True, Shader=cta_grad))

    # Crisp white play circle + triangle
    pcx, pcy = cta_rect.left() + 44, cta_rect.centerY()
    c.drawCircle(pcx, pcy, 24, sk.Paint(AntiAlias=True, Color=sk.ColorWHITE))
    tri = sk.Path()
    tri.moveTo(pcx - 6, pcy - 10)
    tri.lineTo(pcx + 11, pcy)
    tri.lineTo(pcx - 6, pcy + 10)
    tri.close()
    c.drawPath(tri, sk.Paint(AntiAlias=True, Color=sk.ColorSetRGB(10, 127, 125)))

    c.drawString(cfg["cta"], cta_rect.left() + 84, cta_rect.centerY() + 10, f_cta, sk.Paint(AntiAlias=True, Color=sk.ColorWHITE))

    # Duration pill inside CTA
    dur_rect = sk.Rect.MakeXYWH(cta_rect.right() - 84, cta_rect.centerY() - 19, 66, 38)
    c.drawRRect(sk.RRect.MakeRectXY(dur_rect, 19, 19), sk.Paint(AntiAlias=True, Color=sk.ColorSetARGB(65, 0, 0, 0)))
    dw = f_dur.measureText(cfg["dur"])
    c.drawString(cfg["dur"], dur_rect.centerX() - dw / 2, dur_rect.centerY() + 7, f_dur, sk.Paint(AntiAlias=True, Color=sk.ColorSetRGB(240, 253, 250)))

    # Save PNG cleanly
    rgba = surf.makeImageSnapshot().toarray(colorType=sk.kRGBA_8888_ColorType)
    bgr = cv2.cvtColor(rgba, cv2.COLOR_RGBA2BGR)
    out = OUT_DIR / f"mindy-tour-poster-{lang}.png"
    cv2.imwrite(str(out), bgr, [cv2.IMWRITE_PNG_COMPRESSION, 9])
    print(f"Wrote {out} ({out.stat().st_size / 1024:.1f} KB)")
    return out


if __name__ == "__main__":
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    for language in ("en", "es"):
        render_poster(language)
