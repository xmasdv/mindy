# Website deployment (Cloudflare Workers)

`site/` is published as an assets-only Cloudflare Worker named `mindy-site`, configured by
`web/wrangler.jsonc`, at `mindy.email` and `www.mindy.email`. The Worker has no script; Cloudflare serves
the files in `../site` directly. Headers come from `site/_headers`.

Deployment is done by **Cloudflare Workers Builds**, connected to this repository. Nothing is deployed
from a laptop or from GitHub Actions. The old GitHub Pages workflow (`.github/workflows/pages.yml`) stays
until the DNS switch is done.

## Local checks

```bash
npx --yes wrangler@latest deploy --dry-run --config web/wrangler.jsonc
npx --yes wrangler@latest dev --config web/wrangler.jsonc --ip 127.0.0.1 --port 8788
```

`dry-run` needs no credentials. `dev` serves on http://127.0.0.1:8788.

## Workers Builds setup (one-time, Cloudflare dashboard)

Workers & Pages → Create → Import a repository, or open the `mindy-site` Worker → Settings → Builds:

1. **Repository:** connect GitHub repository `xmasdv/mindy`.
2. **Production branch:** `main`.
3. **Root directory:** `web`. This keeps the Tauri/Svelte npm project out of the build.
4. **Build command:** leave empty.
5. **Deploy command:** `npx wrangler deploy` (the default).
6. **Preview builds (non-production branches):** enable them. The default Preview command
   (`npx wrangler preview`) creates a preview URL for each PR branch without promoting it to production.
7. Optional: set **build watch paths** to `site/**` and `web/**` so unrelated pushes do not trigger a build.

Every push to `main` then deploys the site.

## Custom domains

`web/wrangler.jsonc` declares `mindy.email` and `www.mindy.email` with `custom_domain: true`. On deploy,
Cloudflare creates the DNS records and certificates automatically when the zone is in the same Cloudflare
account.

Before the first deploy with the custom domains:

- Remove any existing **A, AAAA or CNAME** records for `mindy.email` and `www` in the DNS panel. A conflicting
  record makes the custom domain fail to attach. This includes the records that point to GitHub Pages.
- Do not remove `.github/workflows/pages.yml` until the DNS switch is complete.
