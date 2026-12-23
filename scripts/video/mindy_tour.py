#!/usr/bin/env python3
"""Mindy ~48s product-tour video builder using Cinetic Studio.

Generates original 48 kHz stereo score + tactile UI foley, renders 1920x1080
Rec.709 progressive H.264 picture, masters audio via two-pass EBU R128
(-14.5 LUFS) with stage.finish, and exports:
  - site/video/mindy-tour.mp4 (<= 10 MB, faststart)
  - site/video/mindy-tour-poster.png (1920x1080, optimized <= 300 KB)
"""

from __future__ import annotations

import argparse
import json
import math
import shutil
import subprocess as sp
import sys
import wave
from pathlib import Path

import cv2 as cv
import numpy as np
import skia as sk

CINETIC_SCRIPTS = Path("/tmp/cinetic/skills/cinetic-studio/scripts")
if str(CINETIC_SCRIPTS) not in sys.path:
    sys.path.insert(0, str(CINETIC_SCRIPTS))

import fx  # noqa: E402
import lettering  # noqa: E402
import stage  # noqa: E402

REPO_ROOT = Path(__file__).resolve().parents[2]
PLATES_DIR = Path("/tmp/mindy-capture/video-plates")
META_PATH = PLATES_DIR / "plates_meta.json"
ICON_PATH = REPO_ROOT / "src-tauri" / "icons" / "128x128@2x.png"
FONT_REG = "/usr/share/fonts/cantarell/Cantarell-Regular.otf"
FONT_BOLD = "/usr/share/fonts/cantarell/Cantarell-Bold.otf"

SCRATCH_DIR = Path("/tmp/mindy-film")
OUT_MP4 = REPO_ROOT / "site" / "video" / "mindy-tour.mp4"
OUT_POSTER = REPO_ROOT / "site" / "video" / "mindy-tour-poster.png"

WIDTH, HEIGHT = 1920, 1080
FPS = 30
DURATION_S = 48.0

# Window geometry inside 1920x1080 frame (below caption band, exact 16:10)
WIN_W, WIN_H = 1408, 880
WIN_X, WIN_Y = (WIDTH - WIN_W) // 2, 162  # 256, 162 -> bottom 1042
WIN_RADIUS = 16
REST_SCALE = WIN_W / 2880.0  # ~0.48889

# Brand palette (sRGB)
BG_RGB = np.array([244, 247, 248], dtype=np.uint8)  # #F4F7F8
INK_HEX = 0xFF111820
TEAL_HEX = 0xFF0A7F7D
TEAL_RGB = (10, 127, 125)
BLUE_RGB = (29, 99, 220)


# ---------------------------------------------------------------------------
# Audio synthesis (48 kHz stereo score + tactile foley cues)
# ---------------------------------------------------------------------------

def _write_wav_float32(path: Path, stereo: np.ndarray, rate: int = 48000) -> None:
    """Write 16-bit PCM WAV from float32 stereo array in [-1, 1]."""
    path.parent.mkdir(parents=True, exist_ok=True)
    pcm = np.rint(np.clip(stereo, -1.0, 1.0) * 32767.0).astype("<i2")
    with wave.open(str(path), "wb") as wf:
        wf.setnchannels(2)
        wf.setsampwidth(2)
        wf.setframerate(rate)
        wf.writeframes(pcm.tobytes())


def build_audio_assets(audio_dir: Path) -> tuple[Path, list[stage.Cue], list[tuple]]:
    """Synthesize warm 120 BPM electric-piano/marimba score and tactile UI foley."""
    rate = stage.RATE  # 48000
    total_s = DURATION_S + 0.5
    n = round(total_s * rate)
    t = np.arange(n, dtype=np.float64) / rate

    # Warm ambient progression in C major (120 BPM -> 2.0s per bar, 8.0s per 4-bar phrase)
    # Chords: Cmaj9 -> Am9 -> Fmaj9 -> G6sus4
    chords = [
        [261.63, 329.63, 392.00, 493.88, 587.33],  # Cmaj9
        [220.00, 261.63, 329.63, 392.00, 493.88],  # Am9
        [174.61, 220.00, 261.63, 329.63, 392.00],  # Fmaj9
        [196.00, 246.94, 293.66, 329.63, 392.00],  # G6
    ]
    # Final resolution chord on Cmaj9 at 44.8s -> fades out cleanly by 47.7s
    bed = np.zeros((n, 2), dtype=np.float64)

    # Soft harmonic pad + gentle marimba/electric-piano plucks on 8th/quarter notes
    rng = np.random.default_rng(42)
    bar_len = 2.0
    for bar_idx in range(24):  # 48s = 24 bars at 120 BPM
        t0 = bar_idx * bar_len
        if t0 >= 46.5:
            break
        chord = chords[bar_idx % 4] if bar_idx < 22 else chords[0]
        # Warm pad swell per 2-bar group
        if bar_idx % 2 == 0:
            dur = 4.2 if bar_idx < 22 else 2.8
            i0 = round(t0 * rate)
            i1 = min(n, round((t0 + dur) * rate))
            lt = np.arange(i1 - i0, dtype=np.float64) / rate
            env = np.sin(np.pi * np.clip(lt / dur, 0, 1)) ** 1.4
            for k, freq in enumerate(chord[:4]):
                pan = -0.25 + 0.5 * (k / 3.0)
                sig = (
                    0.55 * np.sin(2 * np.pi * freq * lt)
                    + 0.12 * np.sin(2 * np.pi * freq * 2.0 * lt)
                ) * env * 0.045
                bed[i0:i1, 0] += sig * (0.5 - 0.5 * pan)
                bed[i0:i1, 1] += sig * (0.5 + 0.5 * pan)

        # Gentle marimba/EP arpeggio notes (4 eighth-ish pulses per bar)
        pattern = [0, 2, 4, 1, 3, 2, 4, 0]
        for step_idx in range(8):
            nt = t0 + step_idx * 0.25
            if nt >= 45.8:
                break
            if bar_idx >= 22 and step_idx > 2:
                continue
            freq = chord[pattern[step_idx] % len(chord)]
            # Octave lift on beat 1 & 3 of subtle bars
            if step_idx in (2, 6) and bar_idx % 4 in (1, 3):
                freq *= 2.0
            i0 = round(nt * rate)
            dur_n = 0.75 if bar_idx < 22 else 1.4
            i1 = min(n, round((nt + dur_n) * rate))
            lt = np.arange(i1 - i0, dtype=np.float64) / rate
            attack = 1.0 - np.exp(-lt / 0.006)
            decay = np.exp(-lt / (0.28 if bar_idx < 22 else 0.55))
            tone = (
                0.78 * np.sin(2 * np.pi * freq * lt)
                + 0.18 * np.sin(2 * np.pi * freq * 2.0 * lt) * np.exp(-lt / 0.08)
                + 0.04 * np.sin(2 * np.pi * freq * 3.0 * lt) * np.exp(-lt / 0.04)
            ) * attack * decay * (0.085 if step_idx % 2 == 0 else 0.055)
            pan = 0.32 * math.sin(step_idx * 0.9 + bar_idx)
            bed[i0:i1, 0] += tone * math.sqrt(0.5 * (1 - pan))
            bed[i0:i1, 1] += tone * math.sqrt(0.5 * (1 + pan))

    # Very subtle warm sub-bass root on bar starts
    roots = [130.81, 110.00, 87.31, 98.00]
    for bar_idx in range(23):
        t0 = bar_idx * bar_len
        if t0 >= 46.0:
            break
        freq = roots[bar_idx % 4] if bar_idx < 22 else roots[0]
        i0 = round(t0 * rate)
        dur_b = 1.9 if bar_idx < 22 else 1.8
        i1 = min(n, round((t0 + dur_b) * rate))
        lt = np.arange(i1 - i0, dtype=np.float64) / rate
        env = (1.0 - np.exp(-lt / 0.02)) * np.exp(-lt / 0.9)
        sub = np.sin(2 * np.pi * freq * lt) * env * 0.09
        bed[i0:i1, 0] += sub
        bed[i0:i1, 1] += sub

    # Clean fade-out before stationary end hold (46.5..47.8s)
    fade_start = round(45.5 * rate)
    fade_end = round(47.7 * rate)
    bed[fade_start:fade_end] *= np.linspace(1.0, 0.0, fade_end - fade_start)[:, None]
    bed[fade_end:] = 0.0

    bed_path = audio_dir / "score_bed.wav"
    _write_wav_float32(bed_path, bed, rate)

    # Foley SFX takes (with 25ms lead-in so Cue hit_ms=25 is exact)
    sfx_dir = audio_dir / "sfx"
    sfx_dir.mkdir(parents=True, exist_ok=True)

    # 1. Soft tactile UI click
    click_n = round(0.10 * rate)
    ct = np.arange(click_n, dtype=np.float64) / rate - 0.025
    click = np.where(
        ct >= 0,
        (
            0.65 * np.sin(2 * np.pi * 1650 * ct) * np.exp(-ct / 0.005)
            + 0.35 * np.sin(2 * np.pi * 820 * ct) * np.exp(-ct / 0.011)
        ),
        0.0,
    )
    click_path = sfx_dir / "ui_click.wav"
    _write_wav_float32(click_path, np.column_stack([click, click]) * 0.65, rate)

    # 2. Gentle warm chime (Undo / Send / Privacy)
    chime_n = round(0.32 * rate)
    cht = np.arange(chime_n, dtype=np.float64) / rate - 0.025
    chime = np.where(
        cht >= 0,
        (
            0.55 * np.sin(2 * np.pi * 1046.5 * cht) * np.exp(-cht / 0.08)
            + 0.45 * np.sin(2 * np.pi * 1567.98 * cht) * np.exp(-cht / 0.06)
        ) * (1.0 - np.exp(-np.maximum(cht, 0) / 0.003)),
        0.0,
    )
    chime_path = sfx_dir / "ui_chime.wav"
    _write_wav_float32(chime_path, np.column_stack([chime, chime]) * 0.55, rate)

    # 3. Crisp air swish (for fx.split and fx.bands)
    swish_n = round(0.30 * rate)
    st = np.arange(swish_n, dtype=np.float64) / rate - 0.06
    noise = rng.normal(0, 1, swish_n)
    # Band-limited soft swoosh via simple moving average difference
    kernel_lp = np.ones(18) / 18.0
    kernel_hp = np.ones(90) / 90.0
    bp = np.convolve(noise, kernel_lp, mode="same") - np.convolve(noise, kernel_hp, mode="same")
    env_sw = np.exp(-((st / 0.045) ** 2))
    swish = bp * env_sw * 0.7
    swish_path = sfx_dir / "air_swish.wav"
    _write_wav_float32(swish_path, np.column_stack([swish, swish]), rate)

    def f(sec: float) -> int:
        return round(sec * FPS)

    cues = [
        stage.Cue(str(click_path), f(5.20), 25.0, 0.0, 0.09, -15.0, "cut_flagged"),
        stage.Cue(str(click_path), f(8.00), 25.0, 0.0, 0.09, -14.0, "beat2_multiselect"),
        stage.Cue(str(click_path), f(9.80), 25.0, 0.0, 0.09, -14.0, "context_menu"),
        stage.Cue(str(click_path), f(12.00), 25.0, 0.0, 0.09, -14.0, "archive_undo_toast"),
        stage.Cue(str(chime_path), f(14.20), 25.0, 0.0, 0.28, -14.0, "ctrl_z_restore"),
        stage.Cue(str(click_path), f(16.00), 25.0, 0.0, 0.09, -14.5, "beat3_privacy"),
        stage.Cue(str(chime_path), f(19.20), 25.0, 0.0, 0.28, -16.0, "tracker_highlight"),
        stage.Cue(str(click_path), f(24.00), 25.0, 0.0, 0.09, -14.5, "beat4_reply"),
        stage.Cue(str(chime_path), f(28.00), 25.0, 0.0, 0.28, -14.5, "undo_send_pill"),
        stage.Cue(str(click_path), f(32.00), 25.0, 0.0, 0.09, -14.5, "beat5_search"),
        stage.Cue(str(swish_path), f(35.85), 60.0, 0.0, 0.28, -15.0, "split_contact_card"),
        stage.Cue(str(swish_path), f(40.45), 60.0, 0.0, 0.28, -15.5, "bands_dark"),
        stage.Cue(str(swish_path), f(41.60), 60.0, 0.0, 0.28, -15.5, "bands_aire"),
        stage.Cue(str(swish_path), f(42.75), 60.0, 0.0, 0.28, -15.5, "bands_brisa"),
        stage.Cue(str(chime_path), f(44.85), 25.0, 0.0, 0.28, -15.0, "lockup_arrive"),
    ]
    ducks = []
    return bed_path, cues, ducks


# ---------------------------------------------------------------------------
# Visual assets & mip-mapped plate sampler
# ---------------------------------------------------------------------------

def load_plate_mips(path: Path) -> dict[str, np.ndarray]:
    """Load 2880x1800 plate in RGB and precompute INTER_AREA mip levels."""
    bgr = cv.imread(str(path), cv.IMREAD_COLOR)
    if bgr is None:
        raise FileNotFoundError(path)
    rgb = cv.cvtColor(bgr, cv.COLOR_BGR2RGB)
    h, w = rgb.shape[:2]
    m70 = cv.resize(rgb, (round(w * 0.7071), round(h * 0.7071)), interpolation=cv.INTER_AREA)
    m50 = cv.resize(rgb, (w // 2, h // 2), interpolation=cv.INTER_AREA)
    return {"1.0": rgb, "0.707": m70, "0.5": m50}


def sample_plate(mips: dict[str, np.ndarray], pose: stage.Pose) -> np.ndarray:
    """Warp 2880x1800 plate into 1440x900 window using closest INTER_AREA mip."""
    s = pose.scale
    if s <= 0.505:
        src, ms = mips["0.5"], 0.5
    elif s <= 0.715:
        src, ms = mips["0.707"], 0.7071
    else:
        src, ms = mips["1.0"], 1.0
    rel = s / ms
    co, si = math.cos(pose.angle) * rel, math.sin(pose.angle) * rel
    mat = np.array([[co, -si, pose.x], [si, co, pose.y]], dtype=np.float32)
    return cv.warpAffine(
        src,
        mat,
        (WIN_W, WIN_H),
        flags=cv.INTER_LINEAR,
        borderMode=cv.BORDER_REPLICATE,
    )


def make_background_and_window_mask() -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Pre-render airy #F4F7F8 studio background, window drop shadow, and rounded alpha."""
    bg = np.empty((HEIGHT, WIDTH, 3), dtype=np.float32)
    bg[:, :] = BG_RGB.astype(np.float32)
    # Soft studio light lift behind the window
    yy, xx = np.mgrid[0:HEIGHT, 0:WIDTH]
    dist2 = ((xx - WIDTH * 0.5) / (WIDTH * 0.55)) ** 2 + ((yy - HEIGHT * 0.55) / (HEIGHT * 0.55)) ** 2
    lift = np.exp(-dist2 * 1.4)[..., None] * 6.0
    bg = np.clip(bg + lift, 0, 255).astype(np.uint8)

    # Rounded rectangle mask for 1440x900 window (antialiased via 4x supersample)
    ss = 4
    mask_hi = np.zeros((WIN_H * ss, WIN_W * ss), dtype=np.uint8)
    r = WIN_RADIUS * ss
    cv.rectangle(mask_hi, (r, 0), (WIN_W * ss - r, WIN_H * ss), 255, -1)
    cv.rectangle(mask_hi, (0, r), (WIN_W * ss, WIN_H * ss - r), 255, -1)
    for cx, cy in ((r, r), (WIN_W * ss - r, r), (r, WIN_H * ss - r), (WIN_W * ss - r, WIN_H * ss - r)):
        cv.circle(mask_hi, (cx, cy), r, 255, -1)
    win_alpha = cv.resize(mask_hi, (WIN_W, WIN_H), interpolation=cv.INTER_AREA).astype(np.float32) / 255.0

    # Soft two-layer shadow on background
    shadow_pad = np.zeros((HEIGHT, WIDTH), dtype=np.float32)
    shadow_pad[WIN_Y : WIN_Y + WIN_H, WIN_X : WIN_X + WIN_W] = win_alpha
    s1 = cv.GaussianBlur(np.roll(shadow_pad, 14, axis=0), (0, 0), 22.0) * 0.14
    s2 = cv.GaussianBlur(np.roll(shadow_pad, 4, axis=0), (0, 0), 6.0) * 0.08
    shadow = np.clip(s1 + s2, 0.0, 0.25)[..., None]
    bg_shadowed = np.rint(bg.astype(np.float32) * (1.0 - shadow) + 17.0 * shadow * 0.15).clip(0, 255).astype(np.uint8)

    # 1px crisp border ring around window
    border = np.clip(win_alpha - cv.erode(win_alpha, np.ones((3, 3), np.float32)), 0, 1) * 0.22
    return bg_shadowed, win_alpha, border


def render_caption_patch(text: str) -> np.ndarray:
    """Render centered chapter caption as a padded premultiplied RGBA patch (1920x180)."""
    run = lettering.caption(FONT_REG, text, frame=(WIDTH, HEIGHT), size=50, y=0.116)
    # Place into a 1920x180 surface (y offset 35 -> local center y=90 -> screen y=125)
    surf = sk.Surface(WIDTH, 180)
    canvas = surf.getCanvas()
    canvas.clear(0x00000000)
    canvas.translate(0, -35)
    paint = sk.Paint(AntiAlias=True, Color=INK_HEX)
    canvas.drawPath(run.path, paint)
    img = surf.makeImageSnapshot()
    arr = np.asarray(img.toarray(colorType=sk.kRGBA_8888_ColorType, alphaType=sk.kPremul_AlphaType))
    return arr.copy()


def render_lockup_plate() -> np.ndarray:
    """Render optically centered Mindy lockup on #F4F7F8 (1920x1080 RGB)."""
    surf = sk.Surface(WIDTH, HEIGHT)
    canvas = surf.getCanvas()
    canvas.clear(0xFFF4F7F8)

    # Icon (164x164) + "Mindy" wordmark + "mindy.email" subtitle, optically centered
    icon_bgr = cv.imread(str(ICON_PATH), cv.IMREAD_UNCHANGED)
    icon_rgba = cv.cvtColor(icon_bgr, cv.COLOR_BGRA2RGBA)
    icon_res = cv.resize(icon_rgba, (164, 164), interpolation=cv.INTER_AREA)
    sk_icon = sk.Image.fromarray(icon_res, colorType=sk.kRGBA_8888_ColorType)

    word = lettering.shape(FONT_BOLD, "Mindy").place(76, WIDTH / 2, HEIGHT * 0.54, align=0.5, center_ink=True)
    sub = lettering.shape(FONT_REG, "mindy.email").place(34, WIDTH / 2, HEIGHT * 0.615, align=0.5, center_ink=True)

    # Optical center: icon sits above wordmark
    canvas.drawImage(sk_icon, WIDTH / 2 - 82, HEIGHT * 0.33)
    canvas.drawPath(word.path, sk.Paint(AntiAlias=True, Color=INK_HEX))
    canvas.drawPath(sub.path, sk.Paint(AntiAlias=True, Color=TEAL_HEX))

    img = surf.makeImageSnapshot()
    arr = np.asarray(img.toarray(colorType=sk.kRGBA_8888_ColorType, alphaType=sk.kUnpremul_AlphaType))
    return arr[..., :3].copy()


def box_mask_in_plate(box_1x: dict, pad: int = 8) -> np.ndarray:
    """Create a 2880x1800 float32 mask for a 1x metadata box."""
    m = np.zeros((1800, 2880), dtype=np.float32)
    x0 = max(0, round(box_1x["x"] * 2) - pad)
    y0 = max(0, round(box_1x["y"] * 2) - pad)
    x1 = min(2880, round((box_1x["x"] + box_1x["width"]) * 2) + pad)
    y1 = min(1800, round((box_1x["y"] + box_1x["height"]) * 2) + pad)
    m[y0:y1, x0:x1] = 1.0
    return m


# ---------------------------------------------------------------------------
# Scene builder
# ---------------------------------------------------------------------------

class MindyTourScene:
    def __init__(self) -> None:
        self.meta = json.loads(META_PATH.read_text(encoding="utf8"))["boxes"]
        plate_names = [
            "v01_unified.png",
            "v02_flagged.png",
            "v03_multiselect.png",
            "v04_contextmenu.png",
            "v05_moved_undo.png",
            "v06_undone.png",
            "v07_privacy_reader.png",
            "v08_inline_reply.png",
            "v09_undo_send.png",
            "v10_search.png",
            "v11_contact_card.png",
            "v12_theme_light.png",
            "v13_theme_dark.png",
            "v14_theme_aire.png",
            "v15_theme_brisa.png",
        ]
        self.plates = {name: load_plate_mips(PLATES_DIR / name) for name in plate_names}
        self.bg, self.win_alpha, self.win_border = make_background_and_window_mask()
        self.win_alpha_3 = self.win_alpha[..., None]
        self.win_border_3 = self.win_border[..., None]

        self.captions = [
            (0.0, 8.0, render_caption_patch("All accounts, one inbox")),
            (8.0, 16.0, render_caption_patch("Organize in seconds")),
            (16.0, 24.0, render_caption_patch("Privacy you can see")),
            (24.0, 32.0, render_caption_patch("Reply without fear")),
            (32.0, 40.0, render_caption_patch("Find everything & everyone")),
            (40.0, 44.8, render_caption_patch("Made for your desk")),
        ]
        self.lockup = render_lockup_plate()

        # Precompute window-space spill masks for key beats
        self.pose_rest = stage.Pose.focus((1440, 900), (WIN_W / 2, WIN_H / 2), scale=REST_SCALE)

        # Beat 1 badge mask in zoomed pose
        self.pose_badge = stage.Pose.focus((980, 330), (WIN_W / 2, WIN_H * 0.46), scale=0.88)
        m_badge = box_mask_in_plate(self.meta["account_badge"], pad=12)
        self.mask_badge = self._warp_mask(m_badge, self.pose_badge)

        # Beat 2 context menu & undo toast poses
        self.pose_ctx = stage.Pose.focus((1066, 898), (WIN_W / 2, WIN_H * 0.50), scale=0.82)
        self.pose_undo = stage.Pose.focus((1440, 1520), (WIN_W / 2, WIN_H * 0.56), scale=0.86)
        self.mask_undo = self._warp_mask(box_mask_in_plate(self.meta["undo_toast"], pad=10), self.pose_undo)

        # Beat 3 privacy tracker note pose
        self.pose_privacy = stage.Pose.focus((2060, 440), (WIN_W / 2, WIN_H * 0.46), scale=0.84)
        self.mask_tracker = self._warp_mask(box_mask_in_plate(self.meta["tracker_note"], pad=8), self.pose_privacy)

        # Beat 4 inline reply & undo send poses
        self.pose_reply = stage.Pose.focus((2068, 610), (WIN_W / 2, WIN_H * 0.50), scale=0.72)
        self.pose_undo_send = stage.Pose.focus((1440, 1580), (WIN_W / 2, WIN_H * 0.58), scale=0.95)
        self.mask_undo_send = self._warp_mask(box_mask_in_plate(self.meta["undo_send_pill"], pad=10), self.pose_undo_send)

        # Beat 5 search & contact card poses
        self.pose_search_zoom = stage.Pose.focus((1140, 380), (WIN_W / 2, WIN_H * 0.45), scale=0.76)
        self.pose_contact = stage.Pose.focus((1502, 490), (WIN_W / 2, WIN_H * 0.48), scale=0.88)

        # Band cuts for Beat 6 theme sweep (1440x900 window height)
        self.band_cuts = [int(WIN_H * 0.24), int(WIN_H * 0.50), int(WIN_H * 0.76)]

    def _warp_mask(self, mask_2x: np.ndarray, pose: stage.Pose) -> np.ndarray:
        mat = np.array([[pose.scale, 0, pose.x], [0, pose.scale, pose.y]], dtype=np.float32)
        return cv.warpAffine(mask_2x, mat, (WIN_W, WIN_H), flags=cv.INTER_LINEAR, borderMode=cv.BORDER_CONSTANT)

    @staticmethod
    def _lerp_pose(a: stage.Pose, b: stage.Pose, p: float) -> stage.Pose:
        return stage.Pose(
            x=stage.mix(a.x, b.x, p),
            y=stage.mix(a.y, b.y, p),
            scale=stage.zoom(a.scale, b.scale, p),
        )

    def _render_window(self, t: float) -> tuple[np.ndarray, float, float]:
        """Return (1440x900 RGB window image, window_scale_offset, window_y_offset)."""
        win_scale = 1.0
        win_dy = 0.0

        # Beat 1: 0.00 - 8.00s
        if t < 5.20:
            if t < 1.20:
                s = stage.settle(t, 0.0, 1.05)
                win_scale = 0.93 + 0.07 * s
                win_dy = 24.0 * (1.0 - s)
            if t < 1.80:
                pose = self.pose_rest
            elif t < 3.00:
                pose = self._lerp_pose(self.pose_rest, self.pose_badge, stage.travel(t, 1.80, 3.00))
            else:
                pose = self.pose_badge
            img = sample_plate(self.plates["v01_unified.png"], pose)
            if 2.60 < t < 4.70:
                gain = 0.65 * math.sin(math.pi * stage.phase(t, 2.60, 4.70))
                img = fx.spill(img, self.mask_badge, TEAL_RGB, radius=42, gain=gain)
            return img, win_scale, win_dy

        if t < 8.00:
            p = stage.phase(t, 5.20, 8.00)
            pose = stage.Pose.focus((1440, 900), (WIN_W / 2, WIN_H / 2), scale=0.50 + 0.025 * p)
            return sample_plate(self.plates["v02_flagged.png"], pose), 1.0, 0.0

        # Beat 2: 8.00 - 16.00s
        if t < 9.80:
            p = stage.phase(t, 8.00, 9.80)
            pose = stage.Pose.focus((1320, 740), (WIN_W / 2, WIN_H / 2), scale=0.52 + 0.04 * p)
            return sample_plate(self.plates["v03_multiselect.png"], pose), 1.0, 0.0

        if t < 12.00:
            p = stage.travel(t, 9.80, 10.60)
            pose = self._lerp_pose(
                stage.Pose.focus((1200, 820), (WIN_W / 2, WIN_H / 2), scale=0.62),
                self.pose_ctx,
                p,
            )
            return sample_plate(self.plates["v04_contextmenu.png"], pose), 1.0, 0.0

        if t < 14.20:
            p = stage.travel(t, 12.00, 12.75)
            pose = self._lerp_pose(
                stage.Pose.focus((1440, 1300), (WIN_W / 2, WIN_H / 2), scale=0.65),
                self.pose_undo,
                p,
            )
            img = sample_plate(self.plates["v05_moved_undo.png"], pose)
            if 12.50 < t < 14.00:
                gain = 0.60 * math.sin(math.pi * stage.phase(t, 12.50, 14.00))
                img = fx.spill(img, self.mask_undo, TEAL_RGB, radius=38, gain=gain)
            return img, 1.0, 0.0

        if t < 16.00:
            p = stage.arrive(t, 14.20, 15.20)
            pose = stage.Pose.focus((1440, 900), (WIN_W / 2, WIN_H / 2), scale=0.54 - 0.04 * p)
            return sample_plate(self.plates["v06_undone.png"], pose), 1.0, 0.0

        # Beat 3: 16.00 - 24.00s
        if t < 24.00:
            if t < 17.60:
                pose = stage.Pose.focus((1760, 720), (WIN_W / 2, WIN_H / 2), scale=0.56)
            elif t < 19.20:
                pose = self._lerp_pose(
                    stage.Pose.focus((1760, 720), (WIN_W / 2, WIN_H / 2), scale=0.56),
                    self.pose_privacy,
                    stage.travel(t, 17.60, 19.20),
                )
            else:
                pose = self.pose_privacy
            img = sample_plate(self.plates["v07_privacy_reader.png"], pose)
            if 19.20 < t < 22.80:
                gain = 0.72 * math.sin(math.pi * stage.phase(t, 19.20, 22.80))
                img = fx.spill(img, self.mask_tracker, TEAL_RGB, radius=44, gain=gain)
            return img, 1.0, 0.0

        # Beat 4: 24.00 - 32.00s
        if t < 28.00:
            p = stage.travel(t, 24.00, 25.40)
            pose = self._lerp_pose(
                stage.Pose.focus((1880, 660), (WIN_W / 2, WIN_H / 2), scale=0.58),
                self.pose_reply,
                p,
            )
            return sample_plate(self.plates["v08_inline_reply.png"], pose), 1.0, 0.0

        if t < 32.00:
            p = stage.travel(t, 28.00, 28.85)
            pose = self._lerp_pose(
                stage.Pose.focus((1440, 1380), (WIN_W / 2, WIN_H / 2), scale=0.70),
                self.pose_undo_send,
                p,
            )
            img = sample_plate(self.plates["v09_undo_send.png"], pose)
            if 28.60 < t < 31.40:
                gain = 0.65 * math.sin(math.pi * stage.phase(t, 28.60, 31.40))
                img = fx.spill(img, self.mask_undo_send, BLUE_RGB, radius=40, gain=gain)
            return img, 1.0, 0.0

        # Beat 5: 32.00 - 40.00s
        if t < 35.80:
            p = stage.travel(t, 32.40, 34.40)
            pose = self._lerp_pose(self.pose_search_zoom, self.pose_rest, p)
            return sample_plate(self.plates["v10_search.png"], pose), 1.0, 0.0

        if t < 36.25:
            u = stage.phase(t, 35.80, 36.25)
            a = sample_plate(self.plates["v10_search.png"], self.pose_rest)
            b = sample_plate(self.plates["v11_contact_card.png"], self.pose_rest)
            return fx.split(a, b, u, axis="x", pivot=0.45, bend=0.22, roll=0.35), 1.0, 0.0

        if t < 40.00:
            p = stage.travel(t, 36.25, 37.45)
            pose = self._lerp_pose(self.pose_rest, self.pose_contact, p)
            return sample_plate(self.plates["v11_contact_card.png"], pose), 1.0, 0.0

        # Beat 6: 40.00 - 44.80s (Themes sweep)
        if t < 40.40:
            return sample_plate(self.plates["v12_theme_light.png"], self.pose_rest), 1.0, 0.0
        if t < 41.20:
            u = stage.phase(t, 40.40, 41.20)
            a = sample_plate(self.plates["v12_theme_light.png"], self.pose_rest)
            b = sample_plate(self.plates["v13_theme_dark.png"], self.pose_rest)
            return fx.bands(a, b, u, cuts=self.band_cuts, order=[0.4, 0.0, 0.3, 0.9], lag=0.42, blur=22, direction=-1), 1.0, 0.0
        if t < 41.55:
            return sample_plate(self.plates["v13_theme_dark.png"], self.pose_rest), 1.0, 0.0
        if t < 42.35:
            u = stage.phase(t, 41.55, 42.35)
            a = sample_plate(self.plates["v13_theme_dark.png"], self.pose_rest)
            b = sample_plate(self.plates["v14_theme_aire.png"], self.pose_rest)
            return fx.bands(a, b, u, cuts=self.band_cuts, order=[0.9, 0.3, 0.0, 0.4], lag=0.42, blur=22, direction=1), 1.0, 0.0
        if t < 42.70:
            return sample_plate(self.plates["v14_theme_aire.png"], self.pose_rest), 1.0, 0.0
        if t < 43.50:
            u = stage.phase(t, 42.70, 43.50)
            a = sample_plate(self.plates["v14_theme_aire.png"], self.pose_rest)
            b = sample_plate(self.plates["v15_theme_brisa.png"], self.pose_rest)
            return fx.bands(a, b, u, cuts=self.band_cuts, order=[0.4, 0.0, 0.3, 0.9], lag=0.42, blur=22, direction=-1), 1.0, 0.0
        return sample_plate(self.plates["v15_theme_brisa.png"], self.pose_rest), 1.0, 0.0

    def __call__(self, t: float, frame_idx: int) -> np.ndarray:
        # Final 1.50s (46.50..48.00s): completely stationary Mindy lockup
        if t >= 46.50:
            return self.lockup

        # Compose window onto studio background
        canvas = self.bg.copy()
        if t < 44.80:
            win_img, win_scale, win_dy = self._render_window(t)
            if win_scale == 1.0 and win_dy == 0.0:
                roi = canvas[WIN_Y : WIN_Y + WIN_H, WIN_X : WIN_X + WIN_W]
                comp = (
                    win_img.astype(np.float32) * self.win_alpha_3
                    + roi.astype(np.float32) * (1.0 - self.win_alpha_3)
                )
                # Crisp subtle 1px border
                comp = comp * (1.0 - self.win_border_3) + 180.0 * self.win_border_3
                canvas[WIN_Y : WIN_Y + WIN_H, WIN_X : WIN_X + WIN_W] = np.rint(comp).clip(0, 255).astype(np.uint8)
            else:
                sw, sh = round(WIN_W * win_scale), round(WIN_H * win_scale)
                sx = (WIDTH - sw) // 2
                sy = round(WIN_Y + (WIN_H - sh) * 0.5 + win_dy)
                w_small = cv.resize(win_img, (sw, sh), interpolation=cv.INTER_AREA)
                a_small = cv.resize(self.win_alpha, (sw, sh), interpolation=cv.INTER_AREA)[..., None]
                roi = canvas[sy : sy + sh, sx : sx + sw]
                comp = w_small.astype(np.float32) * a_small + roi.astype(np.float32) * (1.0 - a_small)
                canvas[sy : sy + sh, sx : sx + sw] = np.rint(comp).clip(0, 255).astype(np.uint8)

        # Chapter caption with fx.rack arrival
        for t0, t1, patch in self.captions:
            if t0 <= t < t1:
                if t - t0 < 0.36:
                    p = stage.phase(t, t0, t0 + 0.36)
                    active_patch = fx.rack(patch, p, shift=(0, 14), sigma=4.5)
                else:
                    active_patch = patch
                canvas = fx.over(canvas, active_patch, (0, 35))
                break

        # 44.80..46.50s: clean focus transition from Brisa into Mindy lockup
        if t >= 44.80:
            win_img, _, _ = self._render_window(t)
            roi = canvas[WIN_Y : WIN_Y + WIN_H, WIN_X : WIN_X + WIN_W]
            comp = win_img.astype(np.float32) * self.win_alpha_3 + roi.astype(np.float32) * (1.0 - self.win_alpha_3)
            canvas[WIN_Y : WIN_Y + WIN_H, WIN_X : WIN_X + WIN_W] = np.rint(comp).clip(0, 255).astype(np.uint8)
            p = stage.travel(t, 44.80, 46.20)
            if p < 1.0:
                canvas = cv.addWeighted(canvas, 1.0 - p, self.lockup, p, 0)
            else:
                return self.lockup

        return canvas


# ---------------------------------------------------------------------------
# CLI & main
# ---------------------------------------------------------------------------

def make_poster(scene: MindyTourScene, out_path: Path) -> None:
    """Save crisp 1920x1080 hero poster frame (t=3.5s showing badge + caption) <= 300 KB."""
    out_path.parent.mkdir(parents=True, exist_ok=True)
    frame_rgb = scene(3.5, round(3.5 * FPS))
    frame_bgr = cv.cvtColor(frame_rgb, cv.COLOR_RGB2BGR)
    cv.imwrite(str(out_path), frame_bgr, [cv.IMWRITE_PNG_COMPRESSION, 9])
    # Quantize with ffmpeg palette if > 300 KB to keep PNG crisp and compact
    if out_path.stat().st_size > 300_000:
        tmp = out_path.with_suffix(".tmp.png")
        sp.run(
            [
                "ffmpeg",
                "-hide_banner",
                "-v",
                "error",
                "-y",
                "-i",
                str(out_path),
                "-vf",
                "split[s0][s1];[s0]palettegen=max_colors=256:stats_mode=single[p];[s1][p]paletteuse=dither=sierra2_4a",
                str(tmp),
            ],
            check=True,
        )
        tmp.replace(out_path)


def main() -> None:
    parser = argparse.ArgumentParser(description="Render Mindy product-tour video.")
    parser.add_argument("--bench", action="store_true", help="Render 1s benchmark only and exit.")
    parser.add_argument("--crf", type=int, default=21, help="H.264 CRF (default 21).")
    args = parser.parse_args()

    SCRATCH_DIR.mkdir(parents=True, exist_ok=True)
    scene = MindyTourScene()

    if args.bench:
        bench_mp4 = SCRATCH_DIR / "bench_1s.mp4"
        if bench_mp4.exists():
            bench_mp4.unlink()
        import time
        t0 = time.monotonic()
        stage.render(
            scene,
            bench_mp4,
            1.0,
            width=WIDTH,
            height=HEIGHT,
            fps=FPS,
            samples=1,
            crf=args.crf,
            threads=2,
        )
        dt = time.monotonic() - t0
        print(f"Bench 1s ({FPS} frames): {dt:.2f}s -> est full {DURATION_S}s: {dt * DURATION_S:.1f}s")
        return

    # Full render + audio mix + stage.finish
    picture_mp4 = SCRATCH_DIR / "picture.mp4"
    raw_out_mp4 = SCRATCH_DIR / "master_raw.mp4"
    cues_log = SCRATCH_DIR / "cues.json"
    for p in (picture_mp4, raw_out_mp4, cues_log):
        if p.exists():
            p.unlink()

    cuts = [round(s * FPS) for s in (0.0, 5.2, 8.0, 9.8, 12.0, 14.2, 16.0, 24.0, 28.0, 32.0)]
    stage.render(
        scene,
        picture_mp4,
        DURATION_S,
        width=WIDTH,
        height=HEIGHT,
        fps=FPS,
        samples=1,
        crf=args.crf,
        cuts=cuts,
        threads=2,
        cache=SCRATCH_DIR / "cache",
        inputs=[Path(__file__), META_PATH, ICON_PATH],
        revision=f"crf{args.crf}-v1",
        chunk=240,
    )

    bed_path, cues, ducks = build_audio_assets(SCRATCH_DIR / "audio")
    stage.finish(
        picture_mp4,
        raw_out_mp4,
        DURATION_S,
        FPS,
        (str(bed_path), 0.0),
        cues=cues,
        ducks=ducks,
        fade=0.7,
        lufs=-14.5,
        log=cues_log,
    )

    OUT_MP4.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(raw_out_mp4, OUT_MP4)
    make_poster(scene, OUT_POSTER)
    print(f"Delivered: {OUT_MP4} ({OUT_MP4.stat().st_size / (1024*1024):.2f} MB)")
    print(f"Poster:    {OUT_POSTER} ({OUT_POSTER.stat().st_size / 1024:.1f} KB)")


if __name__ == "__main__":
    main()
