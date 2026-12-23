# Mindy Product Tour Video (`mindy-tour.mp4`)

Source project for Mindy's 56-second full-bleed 16:9 live-demo product walkthrough video (`site/video/mindy-tour.mp4` and `site/video/mindy-tour-poster.png`), captured as lossless `2560x1440` (`1280x720 @ 2x`) PNG frames from the live Mindy app in Docker Playwright and directed/mastered with **Cinetic Studio** (`stage.py`, `fx.py`, `lettering.py`, `tempo.py`, `review.py`).

## Files

- `record_demo.mjs` — Playwright live-demo recorder with smooth eased SVG cursor + Mindy-teal click ripple overlay, capturing 6 interactive clips and 4 theme plates as lossless `2560x1440` (`1280x720 @ 2x`) PNGs (`reducedMotion: 'no-preference'`) plus exact click/keystroke timestamps (`events.json`).
- `mindy_tour.py` — Cinetic Studio scene compositing the 6 live clips and 4 theme plates edge-to-edge onto `1920x1080` (zero wasted margins), with sleek dark frosted floating corner caption cards, subtle Retina-headroom camera push-ins, `fx.spill` highlights, 48 kHz stereo score + event-synced click/keystroke/chime foley, and `stage.render` (`crf=17`) + `stage.finish` pipeline.
- `edit.json` — Structured 7-beat timeline (`56.0 s`, `30 fps`, `1920x1080`, `120 BPM`).

## Rebuild Commands

1. Capture the 6 live interactive clips and 4 theme plates (`2560x1440` PNGs) against `vite dev --host 127.0.0.1 --port 5207 --strictPort` in Docker Playwright:

```bash
docker run --rm --network host --security-opt label=disable \
  -v "$PWD:/work:rw" -v /tmp/mindy-film:/out \
  mcr.microsoft.com/playwright:v1.66.0-noble \
  node /work/scripts/video/record_demo.mjs
```

2. Composite, score, master, and export `site/video/mindy-tour.mp4` + `site/video/mindy-tour-poster.png`:

```bash
export PATH="/tmp/cinetic-venv/bin:$PATH"
python scripts/video/mindy_tour.py --crf 17
```

Intermediate frames, cache, and audio stems are written to `/tmp/mindy-film/` (outside the repository).

## Verification

```bash
export PATH="/tmp/cinetic-venv/bin:$PATH"
ffprobe -v error -show_format -show_streams -of json site/video/mindy-tour.mp4
python /tmp/cinetic/skills/cinetic-studio/scripts/tempo.py site/video/mindy-tour.mp4 --out /tmp/mindy-film/pace-v3.json --tail 1.5
python /tmp/cinetic/skills/cinetic-studio/scripts/review.py site/video/mindy-tour.mp4 --web --fps 30 --seconds 56 --size 1920x1080 --cues /tmp/mindy-film/cues.json --out /tmp/mindy-film/review-v3
```

## Provenance & Credits

- **Live Demo Clips & Theme Plates**: Captured from Mindy's real web preview (`record_demo.mjs`) at `2560x1440` lossless PNG with sample data and animated cursor overlay.
- **Brand Mark**: `src-tauri/icons/128x128@2x.png`.
- **Typography**: Cantarell (`Cantarell-Regular.otf`, `Cantarell-Bold.otf`).
- **Audio**: 100% original 48 kHz stereo score and event-synced UI foley synthesized directly in `mindy_tour.py` (mastered via two-pass EBU R128 at `-14.5 LUFS` target).
