# Mindy Product Tour Video (`mindy-tour.mp4`)

Source project for Mindy's 48-second live-demo product walkthrough video (`site/video/mindy-tour.mp4` and `site/video/mindy-tour-poster.png`), recorded from the live Mindy app in Docker Playwright and directed/mastered with **Cinetic Studio** (`stage.py`, `fx.py`, `lettering.py`, `tempo.py`, `review.py`).

## Files

- `record_demo.mjs` — Playwright live-demo recorder with smooth eased SVG cursor + Mindy-teal click ripple overlay, capturing 5 interactive clips (`1440x900`, `reducedMotion: 'no-preference'`) and exact click/keystroke timestamps (`events.json`).
- `mindy_tour.py` — Cinetic Studio scene compositing the 5 live clips (plus 2x theme plates for the `fx.bands` sweep), dynamic `stage.Pose` camera push-ins, HarfBuzz/Skia chapter captions (`fx.rack`), `fx.spill` highlights, 48 kHz stereo score + event-synced click/keystroke/chime foley, and `stage.render` + `stage.finish` pipeline.
- `edit.json` — Structured 6-beat timeline (`48.0 s`, `30 fps`, `1920x1080`, `120 BPM`).

## Rebuild Commands

1. Record the 5 live interactive clips against `vite dev --host 127.0.0.1 --port 5207 --strictPort` in Docker Playwright and extract 30 fps PNG frames to `/tmp/mindy-film/clip_frames/`:

```bash
docker run --rm --network host --security-opt label=disable \
  -v "$PWD:/work:rw" -v /tmp/mindy-film:/out \
  mcr.microsoft.com/playwright:v1.66.0-noble \
  node /work/scripts/video/record_demo.mjs
```

2. Composite, score, master, and export `site/video/mindy-tour.mp4` + `site/video/mindy-tour-poster.png`:

```bash
export PATH="/tmp/cinetic-venv/bin:$PATH"
python scripts/video/mindy_tour.py
```

Intermediate clips, extracted frames, cache, and audio stems are written to `/tmp/mindy-film/` (outside the repository).

## Verification

```bash
export PATH="/tmp/cinetic-venv/bin:$PATH"
ffprobe -v error -show_format -show_streams -of json site/video/mindy-tour.mp4
python /tmp/cinetic/skills/cinetic-studio/scripts/tempo.py site/video/mindy-tour.mp4 --out /tmp/mindy-film/pace-v2.json --tail 1.5
python /tmp/cinetic/skills/cinetic-studio/scripts/review.py site/video/mindy-tour.mp4 --web --fps 30 --seconds 48 --size 1920x1080 --cues /tmp/mindy-film/cues.json --out /tmp/mindy-film/review-v2
```

## Provenance & Credits

- **Live Demo Clips**: Recorded from Mindy's real web preview (`record_demo.mjs`) with sample data and animated cursor overlay.
- **Theme Plates**: Captured at `2880x1800` @ 2x (`/tmp/mindy-capture/video-plates/v12_theme_{light,dark,aire,brisa}.png`).
- **Brand Mark**: `src-tauri/icons/128x128@2x.png`.
- **Typography**: Cantarell (`Cantarell-Regular.otf`, `Cantarell-Bold.otf`).
- **Audio**: 100% original 48 kHz stereo score and event-synced UI foley synthesized directly in `mindy_tour.py` (mastered via two-pass EBU R128 at `-14.5 LUFS` target / `-14.4 LUFS` measured, `-3.2 dBTP`).
