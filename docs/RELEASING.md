# Releases and updates

Releases are built by [`.github/workflows/release.yml`](../.github/workflows/release.yml) when a version tag such as `v0.1.1` is pushed. The workflow runs the backend tests, builds the Windows NSIS installer and attaches it to a **draft release**. The maintainer reviews the draft, adds release notes and publishes it.

The Windows installer is not Authenticode-signed, so Windows SmartScreen may warn before installing. This is separate from update signing, described below.

## How updates work

Mindy checks `https://github.com/xmasdv/mindy/releases/latest/download/latest.json` at startup and from **Settings → Updates**. When a newer version is listed, Mindy shows it and installs it only after the user selects **Install** and confirms. Before installing, the updater verifies the installer's signature against the public key embedded in the app. A network or signature error leaves the current installation unchanged.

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

When both variables are set, the workflow overlays `bundle.createUpdaterArtifacts` and the updater plugin configuration at build time (`src-tauri/gen/updater.conf.json`); the checked-in base configuration intentionally has neither. `tauri-action` then uploads the signed installer, its `.sig` file and `latest.json`. Without the variables, the workflow builds an installer without update support.

The private key never enters the repository or build logs. The maintainer keeps an offline backup. **If the private key is lost, installed copies cannot accept further updates**; users would need to install a new build with a new public key manually. If it is compromised, rotate the key the same way and announce it.

## Publishing checklist

1. Bump the version in `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock` and `src-tauri/tauri.conf.json`, and update `CHANGELOG.md`.
2. Merge to `main` and run the [installer smoke test](INSTALLER-TESTING.md).
3. Push the tag: `git tag -a vX.Y.Z -m "Mindy X.Y.Z" && git push origin vX.Y.Z`.
4. Review the draft release: the installer, its `.sig` file and `latest.json` (version, `windows-x86_64` URL and signature).
5. Add release notes and publish it as a regular release.

## Related documents

[Overview](../README.md) | [Architecture: updater trust](ARCHITECTURE.md#updater-trust) | [Installer testing](INSTALLER-TESTING.md) | [Security policy](../SECURITY.md) | [Changelog](../CHANGELOG.md) | [Contributing](../CONTRIBUTING.md)
