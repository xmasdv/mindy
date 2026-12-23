#!/usr/bin/env python3
"""Mindy 56s full-bleed 16:9 live-demo product-tour video builder using Cinetic Studio.

Composites 6 lossless 2560x1440 (1280x720 @ 2x) live-recorded interactive
Playwright demo clips + 4 full-bleed 2560x1440 theme plates edge-to-edge onto
1920x1080 (zero wasted margins), with sleek floating corner caption cards,
subtle Retina-headroom camera push-ins, synced 48 kHz stereo score + foley,
and two-pass EBU R128 mastering (-14.5 LUFS).

Exports:
  - site/video/mindy-tour.mp4 (1920x1080, 30 fps, Rec.709, <= 15 MB, faststart)
  - site/video/mindy-tour-poster.png (1920x1080, <= 350 KB)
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
HD_FRAMES_DIR = Path("/tmp/mindy-film/hd_frames")
EVENTS_PATH = HD_FRAMES_DIR / "events.json"
THEMES_DIR = HD_FRAMES_DIR / "themes"
ICON_PATH = REPO_ROOT / "src-tauri" / "icons" / "128x128@2x.png"
FONT_REG = "/usr/share/fonts/cantarell/Cantarell-Regular.otf"
FONT_BOLD = "/usr/share/fonts/cantarell/Cantarell-Bold.otf"

SCRATCH_DIR = Path("/tmp/mindy-film")
OUT_MP4 = REPO_ROOT / "site" / "video" / "mindy-tour.mp4"
OUT_POSTER = REPO_ROOT / "site" / "video" / "mindy-tour-poster.png"

WIDTH, HEIGHT = 1920, 1080
SRC_W, SRC_H = 2560, 1440
REST_SCALE = WIDTH / SRC_W  # 0.75 -> exact 1:1 edge-to-edge full-bleed 16:9
FPS = 30
DURATION_S = 56.0

# Brand palette (sRGB)
INK_HEX = 0xFF111820
TEAL_HEX = 0xFF0A7F7D
TEAL_RGB = (10, 127, 125)
BLUE_RGB = (29, 99, 220)

# Beat-to-clip mapping: (beat_start_s, beat_end_s, clip_name)
BEAT_CLIPS = [
    (0.0, 7.0, "clip1_unified"),
    (7.0, 15.0, "clip2_cross_move"),
    (15.0, 23.0, "clip3_rules"),
    (23.0, 32.0, "clip4_signatures_reply"),
    (32.0, 39.0, "clip5_privacy"),
    (39.0, 47.0, "clip6_search_contacts"),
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


def build_audio_assets(audio_dir: Path, events_data: dict) -> tuple[Path, list[stage.Cue], list[tuple]]:
    """Synthesize warm 120 BPM score (56s) and event-locked UI click/keystroke/chime foley."""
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

    for bar_idx in range(28):
        t0 = bar_idx * bar_len
        if t0 >= 54.4:
            break
        chord = chords[bar_idx % 4] if bar_idx < 26 else chords[0]
        if bar_idx % 2 == 0:
            dur = 4.2 if bar_idx < 26 else 2.8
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
            if nt >= 53.6 or (bar_idx >= 26 and step_idx > 2):
                continue
            freq = chord[pattern[step_idx] % len(chord)]
            if step_idx in (2, 6) and bar_idx % 4 in (1, 3):
                freq *= 2.0
            i0 = round(nt * rate)
            dur_n = 0.75 if bar_idx < 26 else 1.4
            i1 = min(n, round((nt + dur_n) * rate))
            lt = np.arange(i1 - i0, dtype=np.float64) / rate
            attack = 1.0 - np.exp(-lt / 0.006)
            decay = np.exp(-lt / (0.28 if bar_idx < 26 else 0.55))
            tone = (
                0.78 * np.sin(2 * np.pi * freq * lt)
                + 0.18 * np.sin(2 * np.pi * freq * 2.0 * lt) * np.exp(-lt / 0.08)
                + 0.04 * np.sin(2 * np.pi * freq * 3.0 * lt) * np.exp(-lt / 0.04)
            ) * attack * decay * (0.085 if step_idx % 2 == 0 else 0.055)
            pan = 0.32 * math.sin(step_idx * 0.9 + bar_idx)
            bed[i0:i1, 0] += tone * math.sqrt(0.5 * (1 - pan))
            bed[i0:i1, 1] += tone * math.sqrt(0.5 * (1 + pan))

    roots = [130.81, 110.00, 87.31, 98.00]
    for bar_idx in range(27):
        t0 = bar_idx * bar_len
        if t0 >= 53.8:
            break
        freq = roots[bar_idx % 4] if bar_idx < 26 else roots[0]
        i0 = round(t0 * rate)
        dur_b = 1.9 if bar_idx < 26 else 1.8
        i1 = min(n, round((t0 + dur_b) * rate))
        lt = np.arange(i1 - i0, dtype=np.float64) / rate
        env = (1.0 - np.exp(-lt / 0.02)) * np.exp(-lt / 0.9)
        sub = np.sin(2 * np.pi * freq * lt) * env * 0.09
        bed[i0:i1, 0] += sub
        bed[i0:i1, 1] += sub

    fade_start = round(53.3 * rate)
    fade_end = round(55.6 * rate)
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

    # 3. Gentle warm chime (Undo / Save / Send / Contact Card / Lockup)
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

    # 4. Crisp air swish (theme bands)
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
    clips_map = events_data.get("clips", {})
    chime_labels = {"undo_click", "save_rule", "sig_done", "send_click", "open_contact_card"}

    for b_start, b_end, clip_name in BEAT_CLIPS:
        clip_info = clips_map.get(clip_name, {})
        clip_span = max(0.1, float(clip_info.get("duration_s", b_end - b_start)))
        scale_t = (b_end - b_start) / clip_span
        for ev in clip_info.get("events", []):
            if ev["type"] in ("click", "key"):
                vt = b_start + ev["t"] * scale_t
                if b_start <= vt < b_end - 0.05:
                    if ev["label"] in chime_labels:
                        cues.append(stage.Cue(str(chime_path), f(vt), 25.0, 0.0, 0.28, -14.5, ev["label"]))
                    else:
                        cues.append(stage.Cue(str(click_path), f(vt), 25.0, 0.0, 0.09, -14.0, ev["label"]))
            elif ev["type"] == "type":
                for idx, kt_s in enumerate(ev.get("keyTimes", [])):
                    if idx % 2 != 0:
                        continue
                    vt = b_start + kt_s * scale_t
                    if b_start <= vt < b_end - 0.05:
                        cues.append(stage.Cue(str(key_path), f(vt), 15.0, 0.0, 0.05, -19.5, f"{ev['label']}_{idx}"))

    cues.extend([
        stage.Cue(str(swish_path), f(47.45), 60.0, 0.0, 0.28, -15.5, "bands_dark"),
        stage.Cue(str(swish_path), f(48.75), 60.0, 0.0, 0.28, -15.5, "bands_aire"),
        stage.Cue(str(swish_path), f(50.05), 60.0, 0.0, 0.28, -15.5, "bands_brisa"),
        stage.Cue(str(chime_path), f(52.85), 25.0, 0.0, 0.28, -15.0, "lockup_arrive"),
    ])
    return bed_path, cues, []


# ---------------------------------------------------------------------------
# Visual helpers: full-bleed 2560x1440 sampler & floating corner caption cards
# ---------------------------------------------------------------------------

def load_rgb(path: Path) -> np.ndarray:
    bgr = cv.imread(str(path), cv.IMREAD_COLOR)
    if bgr is None:
        raise FileNotFoundError(path)
    return cv.cvtColor(bgr, cv.COLOR_BGR2RGB)


def sample_2x_fullbleed(rgb_2x: np.ndarray, pose: stage.Pose) -> np.ndarray:
    """Warp 2560x1440 2x source directly onto 1920x1080 full-bleed canvas."""
    co, si = math.cos(pose.angle) * pose.scale, math.sin(pose.angle) * pose.scale
    mat = np.array([[co, -si, pose.x], [si, co, pose.y]], dtype=np.float32)
    interp = cv.INTER_AREA if pose.scale < 0.98 else cv.INTER_LINEAR
    return cv.warpAffine(
        rgb_2x,
        mat,
        (WIDTH, HEIGHT),
        flags=interp,
        borderMode=cv.BORDER_REPLICATE,
    )


def render_floating_card(title: str, subtitle: str) -> tuple[np.ndarray, int, int]:
    """Render sleek dark frosted floating caption card as premultiplied RGBA patch."""
    pad = 18
    title_run = lettering.shape(FONT_BOLD, title)
    sub_run = lettering.shape(FONT_REG, subtitle)
    title_size = 26
    sub_size = 16.5

    # Measure natural widths
    t_placed = title_run.place(title_size, 0, 0, align=0.0)
    s_placed = sub_run.place(sub_size, 0, 0, align=0.0)
    t_w = t_placed.path.getBounds().width()
    s_w = s_placed.path.getBounds().width()

    card_w = int(max(360, min(520, math.ceil(max(t_w, s_w) + 52))))
    card_h = 84
    surf_w = card_w + pad * 2
    surf_h = card_h + pad * 2

    surf = sk.Surface(surf_w, surf_h)
    canvas = surf.getCanvas()
    canvas.clear(0x00000000)

    rrect = sk.RRect.MakeRectXY(sk.Rect.MakeXYWH(pad, pad, card_w, card_h), 14, 14)

    # Soft drop shadow
    shadow_paint = sk.Paint(
        AntiAlias=True,
        Color=0x58000000,
        ImageFilter=sk.ImageFilters.Blur(10.0, 10.0),
    )
    canvas.save()
    canvas.translate(0, 5)
    canvas.drawRRect(rrect, shadow_paint)
    canvas.restore()

    # Frosted dark obsidian body (#111820 @ 91% alpha)
    body_paint = sk.Paint(AntiAlias=True, Color=0xE8111820)
    canvas.drawRRect(rrect, body_paint)

    # Subtle 1px light border
    border_paint = sk.Paint(
        AntiAlias=True,
        Color=0x30FFFFFF,
        Style=sk.Paint.kStroke_Style,
        StrokeWidth=1.2,
    )
    canvas.drawRRect(rrect, border_paint)

    # Crisp Mindy teal accent bar on left
    bar_rect = sk.RRect.MakeRectXY(sk.Rect.MakeXYWH(pad + 14, pad + 16, 4.5, card_h - 32), 2.25, 2.25)
    canvas.drawRRect(bar_rect, sk.Paint(AntiAlias=True, Color=TEAL_HEX))

    # Title + Subtitle
    t_shape = title_run.place(title_size, pad + 30, pad + 35, align=0.0)
    s_shape = sub_run.place(sub_size, pad + 30, pad + 62, align=0.0)
    canvas.drawPath(t_shape.path, sk.Paint(AntiAlias=True, Color=0xFFFFFFFF))
    canvas.drawPath(s_shape.path, sk.Paint(AntiAlias=True, Color=0xFFCBD5E1))

    img = surf.makeImageSnapshot()
    arr = np.asarray(img.toarray(colorType=sk.kRGBA_8888_ColorType, alphaType=sk.kPremul_AlphaType)).copy()
    return arr, surf_w, surf_h


def card_xy(corner: str, surf_w: int, surf_h: int) -> tuple[int, int]:
    """Return (x, y) top-left position on 1920x1080 canvas for a floating card."""
    margin_x = 16  # accounts for 18px shadow pad -> 34px visual margin from edge
    margin_y = 14
    if corner == "bottom-right":
        return WIDTH - surf_w - margin_x, HEIGHT - surf_h - margin_y
    if corner == "top-right":
        return WIDTH - surf_w - margin_x, margin_y
    if corner == "top-left":
        return margin_x, margin_y
    # bottom-left
    return margin_x, HEIGHT - surf_h - margin_y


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


def box_mask_2x(box: dict, pad: int = 10) -> np.ndarray:
    """Create a 2560x1440 float32 mask from a 1280x720 DOM boundingBox."""
    m = np.zeros((SRC_H, SRC_W), dtype=np.float32)
    x0 = max(0, round((box["x"] - pad) * 2))
    y0 = max(0, round((box["y"] - pad) * 2))
    x1 = min(SRC_W, round((box["x"] + box["width"] + pad) * 2))
    y1 = min(SRC_H, round((box["y"] + box["height"] + pad) * 2))
    m[y0:y1, x0:x1] = 1.0
    return m


# ---------------------------------------------------------------------------
# Scene builder
# ---------------------------------------------------------------------------

class MindyTourScene:
    def __init__(self) -> None:
        self.events_data = json.loads(EVENTS_PATH.read_text(encoding="utf8"))
        self.boxes = self.events_data.get("boxes", {})

        self.clip_paths: dict[str, list[Path]] = {}
        for _, _, clip_name in BEAT_CLIPS:
            paths = sorted((HD_FRAMES_DIR / clip_name).glob("frame_*.png"))
            if not paths:
                raise FileNotFoundError(f"No frames in {HD_FRAMES_DIR / clip_name}")
            self.clip_paths[clip_name] = paths
        self._frame_cache: dict[tuple[str, int], np.ndarray] = {}

        # Load full-bleed 2560x1440 theme plates
        self.themes = {
            name: load_rgb(THEMES_DIR / f"theme_{name}.png")
            for name in ("light", "dark", "aire", "brisa")
        }

        # Floating corner caption cards
        card_specs = [
            (0.0, 7.0, "All accounts, one inbox", "Unified inbox, account badges & Favorites", "bottom-right"),
            (7.0, 15.0, "Move across accounts & undo", "Pick any account folder or press Undo", "top-right"),
            (15.0, 23.0, "Create automatic rules", "Sort incoming mail by sender or subject", "bottom-left"),
            (23.0, 32.0, "Custom signatures & safe reply", "Per-account signatures & 5s Undo Send", "bottom-left"),
            (32.0, 39.0, "Privacy you can see", "Verified senders, blocked images & trackers", "bottom-left"),
            (39.0, 47.0, "Global search & private contacts", "Instant cross-account search & local cards", "bottom-left"),
            (47.0, 52.8, "Made for your desk", "Light, Dark, Aire & Brisa themes", "bottom-left"),
        ]
        self.cards: list[tuple[float, float, np.ndarray, tuple[int, int]]] = []
        for t0, t1, title, sub, corner in card_specs:
            patch, sw, sh = render_floating_card(title, sub)
            self.cards.append((t0, t1, patch, card_xy(corner, sw, sh)))

        self.lockup = render_lockup_plate()

        # Full-bleed 2560x1440 -> 1920x1080 rest pose (scale = 0.75)
        self.pose_rest = stage.Pose.focus((1280, 720), (WIDTH / 2, HEIGHT / 2), scale=REST_SCALE)

        # Subtle Retina-headroom push-ins (0.86..0.96 <= 1.0 native 2560x1440!)
        self.pose_b1_badges = stage.Pose.focus((760, 480), (WIDTH / 2, HEIGHT / 2), scale=0.92)
        self.pose_b2_menu = stage.Pose.focus((920, 660), (WIDTH / 2, HEIGHT / 2), scale=0.90)
        self.pose_b3_rules = stage.Pose.focus((1280, 700), (WIDTH / 2, HEIGHT / 2), scale=0.88)
        self.pose_b4_sig = stage.Pose.focus((1280, 680), (WIDTH / 2, HEIGHT / 2), scale=0.88)
        self.pose_b4_reply = stage.Pose.focus((1700, 620), (WIDTH * 0.56, HEIGHT * 0.48), scale=0.90)
        self.pose_b5_privacy = stage.Pose.focus((1760, 480), (WIDTH * 0.56, HEIGHT * 0.44), scale=0.94)
        self.pose_b6_contact = stage.Pose.focus((1360, 500), (WIDTH * 0.52, HEIGHT * 0.46), scale=0.90)

        tracker_box = self.boxes.get("tracker_note", {"x": 660, "y": 277, "width": 588, "height": 27})
        self.mask_tracker = self._warp_mask_2x(box_mask_2x(tracker_box, pad=10), self.pose_b5_privacy)

        self.band_cuts = [int(HEIGHT * 0.24), int(HEIGHT * 0.50), int(HEIGHT * 0.76)]

    def _get_clip_frame(self, clip_name: str, t_local: float, beat_dur: float) -> np.ndarray:
        paths = self.clip_paths[clip_name]
        u = max(0.0, min(1.0, t_local / beat_dur))
        idx = max(0, min(len(paths) - 1, round(u * (len(paths) - 1))))
        key = (clip_name, idx)
        if key not in self._frame_cache:
            if len(self._frame_cache) > 64:
                self._frame_cache.clear()
            self._frame_cache[key] = load_rgb(paths[idx])
        return self._frame_cache[key]

    def _warp_mask_2x(self, mask_2x: np.ndarray, pose: stage.Pose) -> np.ndarray:
        mat = np.array([[pose.scale, 0, pose.x], [0, pose.scale, pose.y]], dtype=np.float32)
        return cv.warpAffine(mask_2x, mat, (WIDTH, HEIGHT), flags=cv.INTER_LINEAR, borderMode=cv.BORDER_CONSTANT)

    @staticmethod
    def _lerp_pose(a: stage.Pose, b: stage.Pose, p: float) -> stage.Pose:
        return stage.Pose(
            x=stage.mix(a.x, b.x, p),
            y=stage.mix(a.y, b.y, p),
            scale=stage.zoom(a.scale, b.scale, p),
        )

    def _render_base(self, t: float) -> np.ndarray:
        """Render full-bleed 1920x1080 base frame."""
        # Beat 1: 0.00 - 7.00s (All accounts, one inbox)
        if t < 7.00:
            if t < 1.20:
                pose = self.pose_rest
            elif t < 2.20:
                pose = self._lerp_pose(self.pose_rest, self.pose_b1_badges, stage.travel(t, 1.20, 2.20))
            elif t < 4.20:
                pose = self.pose_b1_badges
            elif t < 5.20:
                pose = self._lerp_pose(self.pose_b1_badges, self.pose_rest, stage.travel(t, 4.20, 5.20))
            else:
                pose = self.pose_rest
            return sample_2x_fullbleed(self._get_clip_frame("clip1_unified", t, 7.00), pose)

        # Beat 2: 7.00 - 15.00s (Move across accounts & undo)
        if t < 15.00:
            if t < 9.20:
                pose = self.pose_rest
            elif t < 10.10:
                pose = self._lerp_pose(self.pose_rest, self.pose_b2_menu, stage.travel(t, 9.20, 10.10))
            elif t < 12.60:
                pose = self.pose_b2_menu
            elif t < 13.50:
                pose = self._lerp_pose(self.pose_b2_menu, self.pose_rest, stage.travel(t, 12.60, 13.50))
            else:
                pose = self.pose_rest
            return sample_2x_fullbleed(self._get_clip_frame("clip2_cross_move", t - 7.00, 8.00), pose)

        # Beat 3: 15.00 - 23.00s (Create automatic rules)
        if t < 23.00:
            if t < 16.50:
                pose = self.pose_rest
            elif t < 17.50:
                pose = self._lerp_pose(self.pose_rest, self.pose_b3_rules, stage.travel(t, 16.50, 17.50))
            elif t < 21.80:
                pose = self.pose_b3_rules
            else:
                pose = self._lerp_pose(self.pose_b3_rules, self.pose_rest, stage.travel(t, 21.80, 22.80))
            return sample_2x_fullbleed(self._get_clip_frame("clip3_rules", t - 15.00, 8.00), pose)

        # Beat 4: 23.00 - 32.00s (Custom signatures & safe reply)
        if t < 32.00:
            if t < 24.40:
                pose = self.pose_rest
            elif t < 25.30:
                pose = self._lerp_pose(self.pose_rest, self.pose_b4_sig, stage.travel(t, 24.40, 25.30))
            elif t < 27.90:
                pose = self.pose_b4_sig
            elif t < 28.80:
                pose = self._lerp_pose(self.pose_b4_sig, self.pose_b4_reply, stage.travel(t, 27.90, 28.80))
            elif t < 30.60:
                pose = self.pose_b4_reply
            else:
                pose = self._lerp_pose(self.pose_b4_reply, self.pose_rest, stage.travel(t, 30.60, 31.60))
            return sample_2x_fullbleed(self._get_clip_frame("clip4_signatures_reply", t - 23.00, 9.00), pose)

        # Beat 5: 32.00 - 39.00s (Privacy you can see)
        if t < 39.00:
            if t < 33.40:
                pose = self.pose_rest
            elif t < 34.70:
                pose = self._lerp_pose(self.pose_rest, self.pose_b5_privacy, stage.travel(t, 33.40, 34.70))
            else:
                pose = self.pose_b5_privacy
            img = sample_2x_fullbleed(self._get_clip_frame("clip5_privacy", t - 32.00, 7.00), pose)
            if 35.10 < t < 38.60:
                gain = 0.65 * math.sin(math.pi * stage.phase(t, 35.10, 38.60))
                img = fx.spill(img, self.mask_tracker, TEAL_RGB, radius=42, gain=gain)
            return img

        # Beat 6: 39.00 - 47.00s (Global search & private contacts)
        if t < 47.00:
            if t < 43.20:
                pose = self.pose_rest
            elif t < 44.30:
                pose = self._lerp_pose(self.pose_rest, self.pose_b6_contact, stage.travel(t, 43.20, 44.30))
            else:
                pose = self.pose_b6_contact
            return sample_2x_fullbleed(self._get_clip_frame("clip6_search_contacts", t - 39.00, 8.00), pose)

        # Beat 7: 47.00 - 52.80s (Full-bleed 16:9 kinetic fx.bands theme sweep)
        if t < 47.45:
            return sample_2x_fullbleed(self.themes["light"], self.pose_rest)
        if t < 48.35:
            u = stage.phase(t, 47.45, 48.35)
            a = sample_2x_fullbleed(self.themes["light"], self.pose_rest)
            b = sample_2x_fullbleed(self.themes["dark"], self.pose_rest)
            return fx.bands(a, b, u, cuts=self.band_cuts, order=[0.4, 0.0, 0.3, 0.9], lag=0.42, blur=24, direction=-1)
        if t < 48.75:
            return sample_2x_fullbleed(self.themes["dark"], self.pose_rest)
        if t < 49.65:
            u = stage.phase(t, 48.75, 49.65)
            a = sample_2x_fullbleed(self.themes["dark"], self.pose_rest)
            b = sample_2x_fullbleed(self.themes["aire"], self.pose_rest)
            return fx.bands(a, b, u, cuts=self.band_cuts, order=[0.9, 0.3, 0.0, 0.4], lag=0.42, blur=24, direction=1)
        if t < 50.05:
            return sample_2x_fullbleed(self.themes["aire"], self.pose_rest)
        if t < 50.95:
            u = stage.phase(t, 50.05, 50.95)
            a = sample_2x_fullbleed(self.themes["aire"], self.pose_rest)
            b = sample_2x_fullbleed(self.themes["brisa"], self.pose_rest)
            return fx.bands(a, b, u, cuts=self.band_cuts, order=[0.4, 0.0, 0.3, 0.9], lag=0.42, blur=24, direction=-1)
        return sample_2x_fullbleed(self.themes["brisa"], self.pose_rest)

    def __call__(self, t: float, frame_idx: int) -> np.ndarray:
        if t >= 54.10:
            return self.lockup

        canvas = self._render_base(t)

        # Overlay sleek floating corner caption card
        for t0, t1, patch, (cx, cy) in self.cards:
            if t0 <= t < t1:
                if t - t0 < 0.36:
                    p = stage.phase(t, t0, t0 + 0.36)
                    active_patch = fx.rack(patch, p, shift=(0, 14), sigma=4.0)
                elif t1 - t < 0.22:
                    p = 1.0 - stage.phase(t, t1 - 0.22, t1)
                    active_patch = fx.rack(patch, p, shift=(0, 8), sigma=2.5)
                else:
                    active_patch = patch
                canvas = fx.over(canvas, active_patch, (cx, cy))
                break

        if t >= 52.80:
            p = stage.travel(t, 52.80, 54.10)
            if p < 1.0:
                canvas = cv.addWeighted(canvas, 1.0 - p, self.lockup, p, 0)
            else:
                return self.lockup

        return canvas


# ---------------------------------------------------------------------------
# CLI & main
# ---------------------------------------------------------------------------

def make_poster(scene: MindyTourScene, out_path: Path) -> None:
    """Save crisp full-bleed 1920x1080 hero poster frame (t=3.5s) <= 350 KB."""
    out_path.parent.mkdir(parents=True, exist_ok=True)
    frame_rgb = scene(3.5, round(3.5 * FPS))
    frame_bgr = cv.cvtColor(frame_rgb, cv.COLOR_RGB2BGR)
    cv.imwrite(str(out_path), frame_bgr, [cv.IMWRITE_PNG_COMPRESSION, 9])
    if out_path.stat().st_size > 350_000:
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
    parser = argparse.ArgumentParser(description="Render Mindy full-bleed 16:9 product-tour video.")
    parser.add_argument("--bench", action="store_true", help="Render 1s benchmark only and exit.")
    parser.add_argument("--crf", type=int, default=17, help="H.264 CRF (default 17).")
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

    cuts = [round(s * FPS) for s in (0.0, 7.0, 15.0, 23.0, 32.0, 39.0, 47.0)]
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
        inputs=[Path(__file__), EVENTS_PATH, ICON_PATH],
        revision=f"crf{args.crf}-v3-fullbleed",
        chunk=240,
    )

    bed_path, cues, ducks = build_audio_assets(SCRATCH_DIR / "audio", scene.events_data)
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
