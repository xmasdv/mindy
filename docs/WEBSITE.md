# Website deployment (Cloudflare Workers)

`site/` is live at `https://mindy.email/`, published as a Cloudflare Worker named `mindy-site` and configured by
`wrangler.jsonc` at the repository root. `www.mindy.email` redirects `301` to the apex `https://mindy.email/`
via Cloudflare Redirect Rules. Response headers come from `site/_headers`.

Every path except `/video/*` is served directly as a free static-asset request without invoking a script.
Requests to `/video/*` are routed first (`run_worker_first: ["/video/*"]`) to the minimal Worker script
in `worker/index.js`, which fetches the file from `env.ASSETS` and serves `206 Partial Content` byte ranges.
Cloudflare Workers static assets ignore the `Range` header and always return `200 OK`
([Cloudflare Range requests limitation](https://developers.cloudflare.com/workers/static-assets/billing-and-limitations/#range-requests)),
which breaks video playback and seeking in Safari and iOS browsers. Because `run_worker_first` only matches
`/video/*`, only `/video/*` requests count as Worker invocations; all other paths remain free static-asset requests.

Pages and media in `site/`:
- `/` (`site/index.html`) and `/es/` (`site/es/index.html`) — main landing page (EN/ES) with a 2-column hero and a dedicated `#tour` video section right below it using the self-hosted tour video in `site/video/mindy-tour.mp4`. Video posters exist in both `.png` (`site/video/mindy-tour-poster-{en,es}.png`, used for Open Graph / Twitter cards) and `.webp` (`site/video/mindy-tour-poster-{en,es}.webp`, used for `<video poster>`).
- Screenshots: all landing-page and feature screenshots are WebP under `site/shots/` and `site/shots/features/` (in light and dark variants for EN and ES).
- Theme: light mode is always the default; `site/theme.js` applies a saved dark preference before first paint (`localStorage` key `mindy-theme`), and the header toggle switches between light and dark styles + screenshots across all pages.
- `/features` (`site/features.html`) and `/es/features` (`site/es/features.html`) — detailed user-facing feature overview with cropped WebP captures in `site/shots/features/`
- `/download` (`site/download.html`) and `/es/download` (`site/es/download.html`) — OS-aware downloads
- `/privacy` (`site/privacy.html`) and `/es/privacy` (`site/es/privacy.html`) — privacy policy
- `site/robots.txt`, `site/sitemap.xml`, `site/llms.txt` — crawler directives, multilingual sitemap (`hreflang`), and AI-readable product summary

## Spanish static routes & SEO

Static Spanish pages in `site/es/` are generated from the 4 English HTML files and the `ES` dictionary in `site/download.js` using a zero-dependency Node script:

```bash
node scripts/build-site-es.mjs
```

Whenever you edit copy, links, or `ES` translations in `site/*.html` or `site/download.js`, re-run `node scripts/build-site-es.mjs` and commit the updated `site/es/*.html` files. Each page includes canonical URLs, reciprocal `hreflang` (`en`, `es`, `x-default`), Open Graph / Twitter cards, and localized Schema.org JSON-LD (`SoftwareApplication`, `FAQPage`, `VideoObject`, `WebPage`, `BreadcrumbList`). Root `/` always serves English `200 OK` without auto-redirecting; clicking `EN` / `ES` navigates between `/` and `/es/`.

Deployment is done by **Cloudflare Workers Builds**, connected to this repository. Nothing is deployed
from a laptop or from GitHub Actions.

## Local checks

```bash
npx --yes wrangler@latest deploy --dry-run --config wrangler.jsonc
npx --yes wrangler@latest dev --config wrangler.jsonc --ip 127.0.0.1 --port 8788
```

`dry-run` needs no credentials. `dev` serves on http://127.0.0.1:8788.

To verify `/video/*` byte-range support locally:

```bash
curl -s -D - -H "Range: bytes=0-1" -o /dev/null http://127.0.0.1:8788/video/mindy-tour.mp4
# Expect: HTTP/1.1 206 Partial Content, Content-Range: bytes 0-1/..., Accept-Ranges: bytes
```

## Workers Builds setup (one-time, Cloudflare dashboard)

Workers & Pages → Create → Import a repository, or open the `mindy-site` Worker → Settings → Builds:

1. **Repository:** connect GitHub repository `xmasdv/mindy`.
2. **Production branch:** `main`.
3. **Root directory:** leave empty (repository root). A Worker connected with root directory `web` or with an
   auto-detected framework build publishes the wrong thing (the app's browser preview), so check this first.
4. **Build command:** leave empty. The site has no build step.
5. **Deploy command:** `npx wrangler deploy` (the default).
6. **Preview builds (non-production branches):** enable them. The default Preview command
   (`npx wrangler preview`) creates a preview URL for each PR branch without promoting it to production.
7. Optional: set **build watch paths** to `site/**`, `worker/**` and `wrangler.jsonc` so unrelated pushes do not trigger a build.

Every push to `main` then deploys the site.

## Custom domains

`wrangler.jsonc` declares `mindy.email` and `www.mindy.email` with `custom_domain: true`. Both domains are
live on Cloudflare Workers, with `https://mindy.email/` serving the site and a Cloudflare Redirect Rule
issuing a `301` redirect from `www.mindy.email` to the apex `https://mindy.email/` (preserving path and query).

When re-attaching or migrating custom domains in a Cloudflare zone, remove any conflicting **A, AAAA, or CNAME**
records for the hostname first so Cloudflare Workers can manage the DNS record and TLS certificate automatically.
