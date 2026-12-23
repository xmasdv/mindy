#!/usr/bin/env python3
"""Mindy ~48s live-demo product-tour video builder using Cinetic Studio.

Composites 5 live-recorded interactive Playwright demo clips (animated cursor,
clicks, hovers, live character-by-character typing in Reply & Search, context
menu, Undo toast, 5s Undo Send countdown, Contact Card) plus 2x theme plates
for the kinetic theme sweep, synced with 48 kHz stereo score + event-locked
tactile UI foley and mastered via two-pass EBU R128 (-14.5 LUFS).

Exports:
  - site/video/mindy-tour.mp4 (1920x1080, 30 fps, Rec.709, <= 10 MB, faststart)
  - site/video/mindy-tour-poster.png (1920x1080, <= 300 KB)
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
CLIPS_DIR = Path("/tmp/mindy-film/clips")
CLIP_FRAMES_DIR = Path("/tmp/mindy-film/clip_frames")
EVENTS_PATH = CLIPS_DIR / "events.json"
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
REST_SCALE_2X = WIN_W / 2880.0
REST_SCALE_1X = WIN_W / 1440.0

# Brand palette (sRGB)
BG_RGB = np.array([244, 247, 248], dtype=np.uint8)  # #F4F7F8
INK_HEX = 0xFF111820
TEAL_HEX = 0xFF0A7F7D
TEAL_RGB = (10, 127, 125)
BLUE_RGB = (29, 99, 220)

# Beat-to-clip time mapping: (beat_start_s, beat_end_s, clip_name, clip_span_s)
BEAT_CLIPS = [
    (0.0, 8.0, "clip1_unified", 9.20),
    (8.0, 16.0, "clip2_organize", 9.50),
    (16.0, 24.0, "clip3_privacy", 7.30),
    (24.0, 32.0, "clip4_reply", 9.00),
    (32.0, 40.0, "clip5_search_contacts", 7.55),
]


# ---------------------------------------------------------------------------
# Audio synthesis (48 kHz stereo score + event-synced tactile foley)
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


def build_audio_assets(audio_dir: Path, events_map: dict) -> tuple[Path, list[stage.Cue], list[tuple]]:
    """Synthesize warm 120 BPM score and event-locked UI click/keystroke/chime foley."""
    rate = stage.RATE  # 48000
    total_s = DURATION_S + 0.5
    n = round(total_s * rate)

    chords = [
        [261.63, 329.63, 392.00, 493.88, 587.33],  # Cmaj9
        [220.00, 261.63, 329.63, 392.00, 493.88],  # Am9
        [174.61, 220.00, 261.63, 329.63, 392.00],  # Fmaj9
        [196.00, 246.94, 293.66, 329.63, 392.00],  # G6
    ]
    bed = np.zeros((n, 2), dtype=np.float64)
    rng = np.random.default_rng(42)
    bar_len = 2.0

    for bar_idx in range(24):
        t0 = bar_idx * bar_len
        if t0 >= 46.5:
            break
        chord = chords[bar_idx % 4] if bar_idx < 22 else chords[0]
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

        pattern = [0, 2, 4, 1, 3, 2, 4, 0]
        for step_idx in range(8):
            nt = t0 + step_idx * 0.25
            if nt >= 45.8 or (bar_idx >= 22 and step_idx > 2):
                continue
            freq = chord[pattern[step_idx] % len(chord)]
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

    fade_start = round(45.5 * rate)
    fade_end = round(47.7 * rate)
    bed[fade_start:fade_end] *= np.linspace(1.0, 0.0, fade_end - fade_start)[:, None]
    bed[fade_end:] = 0.0

    bed_path = audio_dir / "score_bed.wav"
    _write_wav_float32(bed_path, bed, rate)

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

    # 2. Crisp soft laptop keystroke tick
    key_n = round(0.06 * rate)
    kt = np.arange(key_n, dtype=np.float64) / rate - 0.015
    knoise = rng.normal(0, 1, key_n)
    k_bp = np.convolve(knoise, np.ones(10) / 10.0, mode="same") - np.convolve(knoise, np.ones(45) / 45.0, mode="same")
    key_sig = np.where(
        kt >= 0,
        (0.55 * np.sin(2 * np.pi * 1250 * kt) * np.exp(-kt / 0.003) + 0.45 * k_bp * np.exp(-kt / 0.004)),
        0.0,
    )
    key_path = sfx_dir / "key_tick.wav"
    _write_wav_float32(key_path, np.column_stack([key_sig, key_sig]) * 0.45, rate)

    # 3. Gentle warm chime (Undo / Send / Contact Card)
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

    # 4. Crisp air swish (transitions & theme bands)
    swish_n = round(0.30 * rate)
    st = np.arange(swish_n, dtype=np.float64) / rate - 0.06
    noise = rng.normal(0, 1, swish_n)
    bp = np.convolve(noise, np.ones(18) / 18.0, mode="same") - np.convolve(noise, np.ones(90) / 90.0, mode="same")
    swish = bp * np.exp(-((st / 0.045) ** 2)) * 0.7
    swish_path = sfx_dir / "air_swish.wav"
    _write_wav_float32(swish_path, np.column_stack([swish, swish]), rate)

    def f(sec: float) -> int:
        return round(sec * FPS)

    cues: list[stage.Cue] = []
    # Map every real recorded click & keystroke from events.json to video timeline
    for b_start, b_end, clip_name, clip_span in BEAT_CLIPS:
        b_dur = b_end - b_start
        scale_t = b_dur / clip_span
        for ev in events_map.get(clip_name, {}).get("events", []):
            if ev["type"] in ("click", "key"):
                vt = b_start + ev["t"] * scale_t
                if b_start <= vt < b_end - 0.05:
                    is_chime = ev["label"] in ("undo_click", "send_click", "open_contact_card")
                    if is_chime:
                        cues.append(stage.Cue(str(chime_path), f(vt), 25.0, 0.0, 0.28, -14.5, ev["label"]))
                    else:
                        cues.append(stage.Cue(str(click_path), f(vt), 25.0, 0.0, 0.09, -14.0, ev["label"]))
            elif ev["type"] == "type":
                # Emit subtle tactile keystroke ticks (every 2nd char for clean non-machine-gun rhythm)
                for idx, kt_s in enumerate(ev.get("keyTimes", [])):
                    if idx % 2 != 0:
                        continue
                    vt = b_start + kt_s * scale_t
                    if b_start <= vt < b_end - 0.05:
                        cues.append(stage.Cue(str(key_path), f(vt), 15.0, 0.0, 0.05, -19.5, f"{ev['label']}_{idx}"))

    # Transition swishes & final lockup chime
    cues.extend([
        stage.Cue(str(swish_path), f(40.45), 60.0, 0.0, 0.28, -15.5, "bands_dark"),
        stage.Cue(str(swish_path), f(41.60), 60.0, 0.0, 0.28, -15.5, "bands_aire"),
        stage.Cue(str(swish_path), f(42.75), 60.0, 0.0, 0.28, -15.5, "bands_brisa"),
        stage.Cue(str(chime_path), f(44.85), 25.0, 0.0, 0.28, -15.0, "lockup_arrive"),
    ])
    return bed_path, cues, []


# ---------------------------------------------------------------------------
# Visual assets, clip frame loader, and pose sampler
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
    """Warp 2880x1800 plate into 1408x880 window using closest INTER_AREA mip."""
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


def sample_clip_frame(rgb_1x: np.ndarray, pose: stage.Pose) -> np.ndarray:
    """Warp 1440x900 live clip frame into 1408x880 window."""
    co, si = math.cos(pose.angle) * pose.scale, math.sin(pose.angle) * pose.scale
    mat = np.array([[co, -si, pose.x], [si, co, pose.y]], dtype=np.float32)
    interp = cv.INTER_CUBIC if pose.scale > 1.02 else cv.INTER_AREA
    return cv.warpAffine(
        rgb_1x,
        mat,
        (WIN_W, WIN_H),
        flags=interp,
        borderMode=cv.BORDER_REPLICATE,
    )


def make_background_and_window_mask() -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Pre-render airy #F4F7F8 studio background, window drop shadow, and rounded alpha."""
    bg = np.empty((HEIGHT, WIDTH, 3), dtype=np.float32)
    bg[:, :] = BG_RGB.astype(np.float32)
    yy, xx = np.mgrid[0:HEIGHT, 0:WIDTH]
    dist2 = ((xx - WIDTH * 0.5) / (WIDTH * 0.55)) ** 2 + ((yy - HEIGHT * 0.55) / (HEIGHT * 0.55)) ** 2
    lift = np.exp(-dist2 * 1.4)[..., None] * 6.0
    bg = np.clip(bg + lift, 0, 255).astype(np.uint8)

    ss = 4
    mask_hi = np.zeros((WIN_H * ss, WIN_W * ss), dtype=np.uint8)
    r = WIN_RADIUS * ss
    cv.rectangle(mask_hi, (r, 0), (WIN_W * ss - r, WIN_H * ss), 255, -1)
    cv.rectangle(mask_hi, (0, r), (WIN_W * ss, WIN_H * ss - r), 255, -1)
    for cx, cy in ((r, r), (WIN_W * ss - r, r), (r, WIN_H * ss - r), (WIN_W * ss - r, WIN_H * ss - r)):
        cv.circle(mask_hi, (cx, cy), r, 255, -1)
    win_alpha = cv.resize(mask_hi, (WIN_W, WIN_H), interpolation=cv.INTER_AREA).astype(np.float32) / 255.0

    shadow_pad = np.zeros((HEIGHT, WIDTH), dtype=np.float32)
    shadow_pad[WIN_Y : WIN_Y + WIN_H, WIN_X : WIN_X + WIN_W] = win_alpha
    s1 = cv.GaussianBlur(np.roll(shadow_pad, 14, axis=0), (0, 0), 22.0) * 0.14
    s2 = cv.GaussianBlur(np.roll(shadow_pad, 4, axis=0), (0, 0), 6.0) * 0.08
    shadow = np.clip(s1 + s2, 0.0, 0.25)[..., None]
    bg_shadowed = np.rint(bg.astype(np.float32) * (1.0 - shadow) + 17.0 * shadow * 0.15).clip(0, 255).astype(np.uint8)
    border = np.clip(win_alpha - cv.erode(win_alpha, np.ones((3, 3), np.float32)), 0, 1) * 0.22
    return bg_shadowed, win_alpha, border


def render_caption_patch(text: str) -> np.ndarray:
    """Render centered chapter caption as a padded premultiplied RGBA patch (1920x180)."""
    run = lettering.caption(FONT_REG, text, frame=(WIDTH, HEIGHT), size=50, y=0.116)
    surf = sk.Surface(WIDTH, 180)
    canvas = surf.getCanvas()
    canvas.clear(0x00000000)
    canvas.translate(0, -35)
    canvas.drawPath(run.path, sk.Paint(AntiAlias=True, Color=INK_HEX))
    img = surf.makeImageSnapshot()
    return np.asarray(img.toarray(colorType=sk.kRGBA_8888_ColorType, alphaType=sk.kPremul_AlphaType)).copy()


def render_lockup_plate() -> np.ndarray:
    """Render optically centered Mindy lockup on #F4F7F8 (1920x1080 RGB)."""
    surf = sk.Surface(WIDTH, HEIGHT)
    canvas = surf.getCanvas()
    canvas.clear(0xFFF4F7F8)

    icon_bgr = cv.imread(str(ICON_PATH), cv.IMREAD_UNCHANGED)
    icon_rgba = cv.cvtColor(icon_bgr, cv.COLOR_BGRA2RGBA)
    icon_res = cv.resize(icon_rgba, (164, 164), interpolation=cv.INTER_AREA)
    sk_icon = sk.Image.fromarray(icon_res, colorType=sk.kRGBA_8888_ColorType)

    word = lettering.shape(FONT_BOLD, "Mindy").place(76, WIDTH / 2, HEIGHT * 0.54, align=0.5, center_ink=True)
    sub = lettering.shape(FONT_REG, "mindy.email").place(34, WIDTH / 2, HEIGHT * 0.615, align=0.5, center_ink=True)

    canvas.drawImage(sk_icon, WIDTH / 2 - 82, HEIGHT * 0.33)
    canvas.drawPath(word.path, sk.Paint(AntiAlias=True, Color=INK_HEX))
    canvas.drawPath(sub.path, sk.Paint(AntiAlias=True, Color=TEAL_HEX))

    img = surf.makeImageSnapshot()
    arr = np.asarray(img.toarray(colorType=sk.kRGBA_8888_ColorType, alphaType=sk.kUnpremul_AlphaType))
    return arr[..., :3].copy()


def box_mask_1x(box: dict, pad: int = 8) -> np.ndarray:
    """Create a 1440x900 float32 mask for a 1x metadata box."""
    m = np.zeros((900, 1440), dtype=np.float32)
    x0 = max(0, round(box["x"]) - pad)
    y0 = max(0, round(box["y"]) - pad)
    x1 = min(1440, round(box["x"] + box["width"]) + pad)
    y1 = min(900, round(box["y"] + box["height"]) + pad)
    m[y0:y1, x0:x1] = 1.0
    return m


# ---------------------------------------------------------------------------
# Scene builder
# ---------------------------------------------------------------------------

class MindyTourScene:
    def __init__(self) -> None:
        self.meta = json.loads(META_PATH.read_text(encoding="utf8"))["boxes"]
        self.events = json.loads(EVENTS_PATH.read_text(encoding="utf8"))

        # Load sorted frame paths per live clip
        self.clip_paths: dict[str, list[Path]] = {}
        for _, _, clip_name, _ in BEAT_CLIPS:
            paths = sorted((CLIP_FRAMES_DIR / clip_name).glob("frame_*.png"))
            if not paths:
                raise FileNotFoundError(f"No frames in {CLIP_FRAMES_DIR / clip_name}")
            self.clip_paths[clip_name] = paths
        self._frame_cache: dict[tuple[str, int], np.ndarray] = {}

        # Load 2x theme plates for Beat 6 kinetic fx.bands sweep
        self.theme_plates = {
            name: load_plate_mips(PLATES_DIR / name)
            for name in ("v12_theme_light.png", "v13_theme_dark.png", "v14_theme_aire.png", "v15_theme_brisa.png")
        }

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

        # Poses for 2x theme plates (Beat 6)
        self.pose_rest_2x = stage.Pose.focus((1440, 900), (WIN_W / 2, WIN_H / 2), scale=REST_SCALE_2X)
        # Poses for 1x live clips (1440x900)
        self.pose_rest_1x = stage.Pose.focus((720, 450), (WIN_W / 2, WIN_H / 2), scale=REST_SCALE_1X)

        # Beat 1 poses (All inboxes + account badges)
        self.pose_b1_badges = stage.Pose.focus((380, 260), (WIN_W / 2, WIN_H / 2), scale=1.26)

        # Beat 2 poses (Multi-select -> Context menu -> Undo toast -> Restored)
        self.pose_b2_list = stage.Pose.focus((430, 260), (WIN_W / 2, WIN_H / 2), scale=1.18)
        self.pose_b2_ctx = stage.Pose.focus((490, 380), (WIN_W / 2, WIN_H / 2), scale=1.28)
        self.pose_b2_undo = stage.Pose.focus((720, 720), (WIN_W / 2, WIN_H * 0.56), scale=1.32)

        # Beat 3 poses (Privacy header: verified badge + blocked images + 3 trackers)
        self.pose_b3_privacy = stage.Pose.focus((980, 220), (WIN_W / 2, WIN_H * 0.45), scale=1.36)
        self.mask_tracker = self._warp_mask_1x(box_mask_1x(self.meta["tracker_note"], pad=8), self.pose_b3_privacy)

        # Beat 4 poses (Toolbar Reply -> Inline composer typing -> Send -> Undo Send countdown)
        self.pose_b4_toolbar = stage.Pose.focus((860, 180), (WIN_W / 2, WIN_H * 0.40), scale=1.18)
        self.pose_b4_reply = stage.Pose.focus((940, 240), (WIN_W / 2, WIN_H * 0.46), scale=1.34)
        self.pose_b4_undo_send = stage.Pose.focus((720, 770), (WIN_W / 2, WIN_H * 0.58), scale=1.42)
        self.mask_undo_send = self._warp_mask_1x(box_mask_1x(self.meta["undo_send_pill"], pad=10), self.pose_b4_undo_send)

        # Beat 5 poses (Search bar typing "planning" -> Results -> Contact Card)
        self.pose_b5_search = stage.Pose.focus((450, 180), (WIN_W / 2, WIN_H * 0.42), scale=1.34)
        self.pose_b5_results = stage.Pose.focus((580, 260), (WIN_W / 2, WIN_H / 2), scale=1.14)
        self.pose_b5_contact = stage.Pose.focus((740, 230), (WIN_W / 2, WIN_H * 0.46), scale=1.36)

        self.band_cuts = [int(WIN_H * 0.24), int(WIN_H * 0.50), int(WIN_H * 0.76)]

    def _get_clip_frame(self, clip_name: str, clip_t: float) -> np.ndarray:
        paths = self.clip_paths[clip_name]
        idx = max(0, min(len(paths) - 1, round(clip_t * FPS)))
        key = (clip_name, idx)
        if key not in self._frame_cache:
            if len(self._frame_cache) > 60:
                self._frame_cache.clear()
            bgr = cv.imread(str(paths[idx]), cv.IMREAD_COLOR)
            if bgr is None:
                raise FileNotFoundError(paths[idx])
            self._frame_cache[key] = cv.cvtColor(bgr, cv.COLOR_BGR2RGB)
        return self._frame_cache[key]

    def _warp_mask_1x(self, mask_1x: np.ndarray, pose: stage.Pose) -> np.ndarray:
        mat = np.array([[pose.scale, 0, pose.x], [0, pose.scale, pose.y]], dtype=np.float32)
        return cv.warpAffine(mask_1x, mat, (WIN_W, WIN_H), flags=cv.INTER_LINEAR, borderMode=cv.BORDER_CONSTANT)

    @staticmethod
    def _lerp_pose(a: stage.Pose, b: stage.Pose, p: float) -> stage.Pose:
        return stage.Pose(
            x=stage.mix(a.x, b.x, p),
            y=stage.mix(a.y, b.y, p),
            scale=stage.zoom(a.scale, b.scale, p),
        )

    def _render_window(self, t: float) -> tuple[np.ndarray, float, float]:
        """Return (1408x880 RGB window image, window_scale_offset, window_y_offset)."""
        win_scale = 1.0
        win_dy = 0.0

        # Beat 1: 0.00 - 8.00s (clip1_unified)
        if t < 8.00:
            clip_t = t * (9.20 / 8.00)
            if t < 1.15:
                s = stage.settle(t, 0.0, 1.05)
                win_scale = 0.93 + 0.07 * s
                win_dy = 24.0 * (1.0 - s)
            if t < 1.50:
                pose = self.pose_rest_1x
            elif t < 2.60:
                pose = self._lerp_pose(self.pose_rest_1x, self.pose_b1_badges, stage.travel(t, 1.50, 2.60))
            elif t < 3.80:
                pose = self.pose_b1_badges
            elif t < 4.90:
                pose = self._lerp_pose(self.pose_b1_badges, self.pose_rest_1x, stage.travel(t, 3.80, 4.90))
            else:
                pose = self.pose_rest_1x
            return sample_clip_frame(self._get_clip_frame("clip1_unified", clip_t), pose), win_scale, win_dy

        # Beat 2: 8.00 - 16.00s (clip2_organize)
        if t < 16.00:
            clip_t = (t - 8.00) * (9.50 / 8.00)
            if t < 8.60:
                pose = self._lerp_pose(self.pose_rest_1x, self.pose_b2_list, stage.travel(t, 8.00, 8.60))
            elif t < 11.40:
                pose = self.pose_b2_list
            elif t < 12.20:
                pose = self._lerp_pose(self.pose_b2_list, self.pose_b2_ctx, stage.travel(t, 11.40, 12.20))
            elif t < 13.20:
                pose = self.pose_b2_ctx
            elif t < 14.00:
                pose = self._lerp_pose(self.pose_b2_ctx, self.pose_b2_undo, stage.travel(t, 13.20, 14.00))
            elif t < 15.20:
                pose = self.pose_b2_undo
            else:
                pose = self._lerp_pose(self.pose_b2_undo, self.pose_rest_1x, stage.travel(t, 15.20, 15.85))
            return sample_clip_frame(self._get_clip_frame("clip2_organize", clip_t), pose), 1.0, 0.0

        # Beat 3: 16.00 - 24.00s (clip3_privacy)
        if t < 24.00:
            clip_t = (t - 16.00) * (7.30 / 8.00)
            if t < 17.30:
                pose = self.pose_rest_1x
            elif t < 18.90:
                pose = self._lerp_pose(self.pose_rest_1x, self.pose_b3_privacy, stage.travel(t, 17.30, 18.90))
            else:
                pose = self.pose_b3_privacy
            img = sample_clip_frame(self._get_clip_frame("clip3_privacy", clip_t), pose)
            if 19.20 < t < 23.20:
                gain = 0.65 * math.sin(math.pi * stage.phase(t, 19.20, 23.20))
                img = fx.spill(img, self.mask_tracker, TEAL_RGB, radius=40, gain=gain)
            return img, 1.0, 0.0

        # Beat 4: 24.00 - 32.00s (clip4_reply)
        if t < 32.00:
            clip_t = (t - 24.00) * (9.00 / 8.00)
            if t < 24.80:
                pose = self._lerp_pose(self.pose_rest_1x, self.pose_b4_toolbar, stage.travel(t, 24.00, 24.80))
            elif t < 25.50:
                pose = self.pose_b4_toolbar
            elif t < 26.50:
                pose = self._lerp_pose(self.pose_b4_toolbar, self.pose_b4_reply, stage.travel(t, 25.50, 26.50))
            elif t < 29.30:
                pose = self.pose_b4_reply
            elif t < 30.00:
                pose = self._lerp_pose(self.pose_b4_reply, self.pose_b4_toolbar, stage.travel(t, 29.30, 30.00))
            elif t < 30.85:
                pose = self._lerp_pose(self.pose_b4_toolbar, self.pose_b4_undo_send, stage.travel(t, 30.10, 30.85))
            else:
                pose = self.pose_b4_undo_send
            img = sample_clip_frame(self._get_clip_frame("clip4_reply", clip_t), pose)
            if 30.70 < t < 31.95:
                gain = 0.55 * math.sin(math.pi * stage.phase(t, 30.70, 31.95))
                img = fx.spill(img, self.mask_undo_send, BLUE_RGB, radius=36, gain=gain)
            return img, 1.0, 0.0

        # Beat 5: 32.00 - 40.00s (clip5_search_contacts)
        if t < 40.00:
            clip_t = (t - 32.00) * (7.55 / 8.00)
            if t < 33.20:
                pose = self._lerp_pose(self.pose_rest_1x, self.pose_b5_search, stage.travel(t, 32.00, 33.20))
            elif t < 35.10:
                pose = self.pose_b5_search
            elif t < 36.10:
                pose = self._lerp_pose(self.pose_b5_search, self.pose_b5_results, stage.travel(t, 35.10, 36.10))
            elif t < 37.40:
                pose = self.pose_b5_results
            elif t < 38.40:
                pose = self._lerp_pose(self.pose_b5_results, self.pose_b5_contact, stage.travel(t, 37.40, 38.40))
            else:
                pose = self.pose_b5_contact
            return sample_clip_frame(self._get_clip_frame("clip5_search_contacts", clip_t), pose), 1.0, 0.0

        # Beat 6: 40.00 - 44.80s (2x Themes kinetic fx.bands sweep)
        if t < 40.40:
            return sample_plate(self.theme_plates["v12_theme_light.png"], self.pose_rest_2x), 1.0, 0.0
        if t < 41.20:
            u = stage.phase(t, 40.40, 41.20)
            a = sample_plate(self.theme_plates["v12_theme_light.png"], self.pose_rest_2x)
            b = sample_plate(self.theme_plates["v13_theme_dark.png"], self.pose_rest_2x)
            return fx.bands(a, b, u, cuts=self.band_cuts, order=[0.4, 0.0, 0.3, 0.9], lag=0.42, blur=22, direction=-1), 1.0, 0.0
        if t < 41.55:
            return sample_plate(self.theme_plates["v13_theme_dark.png"], self.pose_rest_2x), 1.0, 0.0
        if t < 42.35:
            u = stage.phase(t, 41.55, 42.35)
            a = sample_plate(self.theme_plates["v13_theme_dark.png"], self.pose_rest_2x)
            b = sample_plate(self.theme_plates["v14_theme_aire.png"], self.pose_rest_2x)
            return fx.bands(a, b, u, cuts=self.band_cuts, order=[0.9, 0.3, 0.0, 0.4], lag=0.42, blur=22, direction=1), 1.0, 0.0
        if t < 42.70:
            return sample_plate(self.theme_plates["v14_theme_aire.png"], self.pose_rest_2x), 1.0, 0.0
        if t < 43.50:
            u = stage.phase(t, 42.70, 43.50)
            a = sample_plate(self.theme_plates["v14_theme_aire.png"], self.pose_rest_2x)
            b = sample_plate(self.theme_plates["v15_theme_brisa.png"], self.pose_rest_2x)
            return fx.bands(a, b, u, cuts=self.band_cuts, order=[0.4, 0.0, 0.3, 0.9], lag=0.42, blur=22, direction=-1), 1.0, 0.0
        return sample_plate(self.theme_plates["v15_theme_brisa.png"], self.pose_rest_2x), 1.0, 0.0

    def __call__(self, t: float, frame_idx: int) -> np.ndarray:
        if t >= 46.50:
            return self.lockup

        canvas = self.bg.copy()
        if t < 44.80:
            win_img, win_scale, win_dy = self._render_window(t)
            if win_scale == 1.0 and win_dy == 0.0:
                roi = canvas[WIN_Y : WIN_Y + WIN_H, WIN_X : WIN_X + WIN_W]
                comp = (
                    win_img.astype(np.float32) * self.win_alpha_3
                    + roi.astype(np.float32) * (1.0 - self.win_alpha_3)
                )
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

        for t0, t1, patch in self.captions:
            if t0 <= t < t1:
                if t - t0 < 0.36:
                    p = stage.phase(t, t0, t0 + 0.36)
                    active_patch = fx.rack(patch, p, shift=(0, 14), sigma=4.5)
                else:
                    active_patch = patch
                canvas = fx.over(canvas, active_patch, (0, 35))
                break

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
    """Save crisp 1920x1080 hero poster frame (t=3.5s) <= 300 KB."""
    out_path.parent.mkdir(parents=True, exist_ok=True)
    frame_rgb = scene(3.5, round(3.5 * FPS))
    frame_bgr = cv.cvtColor(frame_rgb, cv.COLOR_RGB2BGR)
    cv.imwrite(str(out_path), frame_bgr, [cv.IMWRITE_PNG_COMPRESSION, 9])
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
    parser = argparse.ArgumentParser(description="Render Mindy live-demo product-tour video.")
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

    picture_mp4 = SCRATCH_DIR / "picture.mp4"
    raw_out_mp4 = SCRATCH_DIR / "master_raw.mp4"
    cues_log = SCRATCH_DIR / "cues.json"
    for p in (picture_mp4, raw_out_mp4, cues_log):
        if p.exists():
            p.unlink()

    cuts = [round(s * FPS) for s in (0.0, 8.0, 16.0, 24.0, 32.0, 40.0)]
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
        inputs=[Path(__file__), META_PATH, EVENTS_PATH, ICON_PATH],
        revision=f"crf{args.crf}-v2-live",
        chunk=240,
    )

    bed_path, cues, ducks = build_audio_assets(SCRATCH_DIR / "audio", scene.events)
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
