# Website deployment (Cloudflare Workers)

`site/` is published as an assets-only Cloudflare Worker named `mindy-site`, configured by
`wrangler.jsonc` at the repository root, at `mindy.email` and `www.mindy.email`. The Worker has no script; Cloudflare serves
the files in `site/` directly. Headers come from `site/_headers`.

Pages and media in `site/`:
- `/` (`site/index.html`) and `/es/` (`site/es/index.html`) — main landing page (EN/ES) with self-hosted tour video in `site/video/mindy-tour.mp4` (+ `mindy-tour-poster-{en,es}.png`)
- `/features` (`site/features.html`) and `/es/features` (`site/es/features.html`) — detailed user-facing feature overview with cropped captures in `site/shots/features/`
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
from a laptop or from GitHub Actions. The old GitHub Pages workflow (`.github/workflows/pages.yml`) stays
until the DNS switch is done.

## Local checks

```bash
npx --yes wrangler@latest deploy --dry-run --config wrangler.jsonc
npx --yes wrangler@latest dev --config wrangler.jsonc --ip 127.0.0.1 --port 8788
```

`dry-run` needs no credentials. `dev` serves on http://127.0.0.1:8788.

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
7. Optional: set **build watch paths** to `site/**` and `wrangler.jsonc` so unrelated pushes do not trigger a build.

Every push to `main` then deploys the site.

## Custom domains

`wrangler.jsonc` declares `mindy.email` and `www.mindy.email` with `custom_domain: true`. On deploy,
Cloudflare creates the DNS records and certificates automatically when the zone is in the same Cloudflare
account.

Before the first deploy with the custom domains:

- Remove any existing **A, AAAA or CNAME** records for `mindy.email` and `www` in the DNS panel. A conflicting
  record makes the custom domain fail to attach. This includes the records that point to GitHub Pages.
- Do not remove `.github/workflows/pages.yml` until the DNS switch is complete.
