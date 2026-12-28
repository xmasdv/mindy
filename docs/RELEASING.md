# Releases and updates

Releases are built by [`.github/workflows/release.yml`](../.github/workflows/release.yml) when a version tag such as `v1.0.0` is pushed. The workflow first runs the `windows` job to verify the tag, run the same gates as CI (frontend tests, type-check, `npm run lint`, `cargo fmt --check`, `cargo clippy --locked -- -D warnings`, `cargo test --locked`), build the signed Windows NSIS installer (`.exe`), and create the **draft release**. After `windows` succeeds, the `linux` job builds the signed Linux `.AppImage` and `.deb` packages on `ubuntu-22.04` (providing a glibc 2.35 baseline for broad AppImage compatibility) and attaches them to the same draft release, merging `linux-x86_64` into `latest.json`. After `windows` and `linux` succeed, the `macos` job builds the universal macOS bundle (`--target universal-apple-darwin`) on `macos-latest` (Apple Silicon), attaches the `.dmg` and updater `.app.tar.gz` + `.sig` to the same draft release, and merges `darwin-aarch64` and `darwin-x86_64` into `latest.json`. Running `macos` after `linux` avoids concurrent writes to `latest.json`. The workflow fails, rather than producing a weaker release, when:

- the tag is not `vMAJOR.MINOR.PATCH` or differs from the version in `package.json`, `src-tauri/Cargo.toml` or `src-tauri/tauri.conf.json`;
- `CHANGELOG.md` has no entry for that version or its heading still has the `YYYY-MM-DD` placeholder (set the release date before tagging);
- `MINDY_UPDATE_PUBLIC_KEY` or `MINDY_UPDATE_ENDPOINT` is missing;
- the finished draft does not contain exactly one Windows `.exe` with its `.sig`, one Linux `.AppImage` with its `.sig`, one Linux `.deb`, one macOS `.dmg`, one macOS `.app.tar.gz` with its `.sig`, and a `latest.json` listing `windows-x86_64`, `linux-x86_64`, `darwin-aarch64`, and `darwin-x86_64`.

The maintainer then reviews the draft, adds release notes and publishes it. All signing jobs use no package cache and do not persist checkout credentials.

The Windows installer is not Authenticode-signed, so Windows SmartScreen may warn before installing. The macOS `.dmg` and `.app` are ad-hoc signed (`signingIdentity: "-"` in [`src-tauri/tauri.macos.conf.json`](../src-tauri/tauri.macos.conf.json)) without an Apple Developer certificate or notarization, so macOS Gatekeeper requires authorizing the app on first launch. Both OS-level prompts are separate from Tauri update signing (`TAURI_SIGNING_PRIVATE_KEY`), which signs the `.exe`, `.AppImage`, and `.app.tar.gz` updater artifacts.

**macOS runner note:** GitHub-hosted `macos-latest` runners can queue for a long time before starting, and the universal build compiles both `aarch64-apple-darwin` and `x86_64-apple-darwin` targets, so release runs take longer to finish than Windows/Linux alone.

## How updates work

Mindy checks `https://github.com/xmasdv/mindy/releases/latest/download/latest.json` at startup, silently every 6 hours (and on window focus if at least 6 hours have elapsed since the last check, managed by `src/lib/update-notice.ts` in the main window only), and on demand from **Settings → Updates**. When a newer version is listed, Mindy shows a discreet update notice in the main window's title bar (plus a once-per-version toast) and installs the update only after the user opens **Settings → Updates**, selects **Install**, and confirms. Before installing, the updater verifies the installer's signature against the public key embedded in the app. A network or signature error leaves the current installation unchanged.

Because the endpoint uses GitHub's `releases/latest`, which ignores prereleases, update-enabled releases are published as regular releases, not prereleases.

A build without a trusted public key and HTTPS endpoint never checks for or installs updates. Copies installed before update support was enabled (v0.1.0) must be updated once by running the new installer manually.

## Signing configuration

The repository holds:

| Name | Kind | Purpose |
| --- | --- | --- |
| `TAURI_SIGNING_PRIVATE_KEY` | Actions secret | Signs updater artifacts during the release build |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Actions secret | Unlocks the private key |
| `MINDY_UPDATE_PUBLIC_KEY` | Actions variable | Public key embedded in the app; verifies updates |
| `MINDY_UPDATE_ENDPOINT` | Actions variable | HTTPS URL of `latest.json` |
| `MINDY_MICROSOFT_CLIENT_ID` | Actions variable (optional) | Public Microsoft Entra multi-tenant client ID for Sign in with Microsoft (personal Outlook.com/Hotmail/Live and Microsoft 365 work/school accounts); unset leaves the button hidden |
| `MINDY_GOOGLE_CLIENT_ID` | Actions variable (optional) | Public Google desktop OAuth client ID for Sign in with Google; unset leaves the button hidden |
| `MINDY_GOOGLE_CLIENT_SECRET` | Actions secret (optional) | Google desktop OAuth client secret paired with `MINDY_GOOGLE_CLIENT_ID`; unset leaves the button hidden |

Setting up the Google Cloud project, the consent screen and Google's verification is described in [GOOGLE_OAUTH.md](GOOGLE_OAUTH.md).

**Microsoft Entra ID app registration (`MINDY_MICROSOFT_CLIENT_ID`):** register a single **multi-tenant** public client application in Microsoft Entra ID choosing *"Accounts in any organizational directory (Any Microsoft Entra ID tenant - Multitenant) and personal Microsoft accounts"*, with **Public client/native (mobile & desktop)** redirect URI `http://localhost` (no port, no trailing slash, and **no client secret** — Mindy uses PKCE), and delegated permissions `IMAP.AccessAsUser.All`, `SMTP.Send`, `offline_access`, `openid`, `profile`, and `email`. Completing optional Microsoft **Publisher verification** (via Microsoft Partner Center / MPN ID) removes the "unverified publisher" consent notice in strict enterprise tenants; without it, sign-in still works but tenant admins may need to approve the app once.

The two updater variables are required for a tag build; the OAuth variables are optional (when unset, GitHub Actions passes an empty string, which Mindy treats as unconfigured so the corresponding sign-in button stays hidden). The workflow overlays `bundle.createUpdaterArtifacts` and the updater plugin configuration at build time (`src-tauri/gen/updater.conf.json`); the checked-in base configuration intentionally has neither. `tauri-action` then uploads the signed installer, its `.sig` file and `latest.json`.

The private key never enters the repository or build logs. The maintainer keeps an offline backup. **If the private key is lost, installed copies cannot accept further updates**; users would need to install a new build with a new public key manually. If it is compromised, rotate the key the same way and announce it.

## Publishing checklist

1. Make sure CI is green on the commit to release (a tag must never point at a red commit). Bump the version in `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock` and `src-tauri/tauri.conf.json`, and in `CHANGELOG.md` replace the `YYYY-MM-DD` placeholder of that version with the release date.
2. Merge to `main` and run the [installer smoke test](INSTALLER-TESTING.md).
3. Push the tag: `git tag -a v1.0.0 -m "Mindy 1.0.0" && git push origin v1.0.0` (replace `1.0.0` with the version).
4. Review the draft release: the Windows `.exe` and its `.sig`, the Linux `.AppImage` and its `.sig`, the Linux `.deb`, the macOS `.dmg`, the macOS `.app.tar.gz` and its `.sig`, and `latest.json` (version, `windows-x86_64`, `linux-x86_64`, `darwin-aarch64`, and `darwin-x86_64` URLs and signatures). On the first release built with a new platform job, compare `latest.json`'s existing platform entries (`url`, `signature`, and `version`) directly against the assets in that same draft before publishing — subsequent jobs rewrite `latest.json`, and installed clients read it, so a wrong entry would break their updates.
   - **`tauri-action` 1.0 note**: the workflow uses `uploadUpdaterJson: true`, which emits GitHub API asset URLs (`https://api.github.com/repos/.../releases/assets/<id>`) in `latest.json`. In addition, `releaseDraft: true` fails if a non-draft release already exists for that tag. Before publishing the first release built with `tauri-action` 1.0, validate the draft's `latest.json` and update flow against an installed `1.0` client.
5. Add release notes from `docs/release-notes/` and publish it as a regular release (not a prerelease).
6. Only after the new release is published and verified as latest, delete superseded releases if wanted. Publish first, delete after, so `releases/latest` never points at nothing. Keep the git tags.
7. After the new release is published, update the pinned version and release metadata across the website files (`site/index.html`, `site/download.html`, `site/download.js`, `site/features.html`, `site/llms.txt`, and `scripts/build-site-es.mjs`), then run `node scripts/build-site-es.mjs` to regenerate all static Spanish pages under `site/es/*.html` so both English and Spanish pages and no-JavaScript download links point to the new release.

## Website

The public website (`site/`, served at `https://mindy.email/`) is published by **Cloudflare Workers Builds** from the root [`wrangler.jsonc`](../wrangler.jsonc) on every push to `main`. Every path except `/video/*` is served directly as a static asset; `/video/*` routes first (`run_worker_first: ["/video/*"]`) through [`worker/index.js`](../worker/index.js) to serve `206 Partial Content` byte ranges for Safari/iOS video playback. Static Spanish pages in `site/es/` are generated locally with `node scripts/build-site-es.mjs`. Setup, local verification, and Cloudflare dashboard settings are documented in [WEBSITE.md](WEBSITE.md). Updating the website files and regenerated `site/es/*.html` pages (step 7 above) publishes the new download links on push to `main`.

## Immutable releases

Enable **immutable releases** in the repository settings: once published, a release's assets and tag can no longer be changed or replaced. Fix a bad release with a new version, never by editing it. Because the draft is edited before it is published, review every asset before publishing.

## Related documents

[Overview](../README.md) | [Architecture: updater trust](ARCHITECTURE.md#updater-trust) | [Installer testing](INSTALLER-TESTING.md) | [Security policy](../SECURITY.md) | [Changelog](../CHANGELOG.md) | [Contributing](../CONTRIBUTING.md)
