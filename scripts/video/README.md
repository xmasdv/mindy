# Mindy Product Tour Video (`mindy-tour.mp4`)

Source project for Mindy's 48-second product walkthrough video (`site/video/mindy-tour.mp4` and `site/video/mindy-tour-poster.png`), built with **Cinetic Studio** (`stage.py`, `fx.py`, `lettering.py`, `tempo.py`, `review.py`).

## Files

- `mindy_tour.py` — Main Cinetic scene, mipmapped UI plate sampler, kinetic chapter captions (`fx.rack`), contact highlights (`fx.spill`), seam & theme transitions (`fx.split`, `fx.bands`), original 48 kHz stereo score/foley synthesis, and `stage.render` + `stage.finish` pipeline.
- `edit.json` — Structured 6-beat timeline (`48.0 s`, `30 fps`, `1920x1080`, `120 BPM`).

## Rebuild Command

```bash
export PATH="/tmp/cinetic-venv/bin:$PATH"
python scripts/video/mindy_tour.py
```

Intermediate cache and audio stems are written to `/tmp/mindy-film/` (outside the repository).

## Verification

```bash
export PATH="/tmp/cinetic-venv/bin:$PATH"
ffprobe -v error -show_format -show_streams -of json site/video/mindy-tour.mp4
python /tmp/cinetic/skills/cinetic-studio/scripts/tempo.py site/video/mindy-tour.mp4 --out /tmp/mindy-film/pace.json --tail 1.5
python /tmp/cinetic/skills/cinetic-studio/scripts/review.py site/video/mindy-tour.mp4 --web --fps 30 --seconds 48 --size 1920x1080 --cues /tmp/mindy-film/cues.json --out /tmp/mindy-film/review
```

## Provenance & Credits

- **UI Plates**: Captured from Mindy's real web preview (`/tmp/mindy-capture/video-plates/v01_unified.png` – `v15_theme_brisa.png`, `2880x1800` @ 2x) with sample data.
- **Brand Mark**: `src-tauri/icons/128x128@2x.png`.
- **Typography**: Cantarell (`Cantarell-Regular.otf`, `Cantarell-Bold.otf`).
- **Audio**: 100% original 48 kHz stereo score and tactile UI foley synthesized directly in `mindy_tour.py` (no third-party audio samples; mastered via two-pass EBU R128 at `-14.5 LUFS` target / `-14.4 LUFS` measured, `-2.7 dBTP`).
