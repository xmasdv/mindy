# Releases and updates

The default tag and manually dispatched build produces an **unsigned preview** as a draft prerelease. It requires no updater signing key and has no updater endpoint or public key embedded, so it neither checks for nor installs updates. Windows may display SmartScreen warnings. The optional Google OAuth secrets are independent of updater signing.

## Establish production update trust

Before enabling updates, the release owner must generate a Tauri updater signing key pair using the Tauri CLI (`npm run tauri -- signer generate`) in a secure environment, retain and back up the private key and password outside the repository, and protect access to them. Never commit the private key or publish it in build logs. Configure GitHub Actions secrets `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`; configure repository variables `MINDY_UPDATE_PUBLIC_KEY` (the complete Tauri public key text) and `MINDY_UPDATE_ENDPOINT` (an HTTPS URL without credentials). The embedded public key is a trust anchor: verify it out of band before distributing a build. A lost or compromised key requires a separately distributed trusted installer and a key-rotation plan.

A manually dispatched workflow with `signed_updates` enabled builds signed updater artifacts and creates a draft prerelease. This is separate from the default unsigned preview; do not enable it until the endpoint, public key and secrets are provisioned. The workflow overlays `bundle.createUpdaterArtifacts` and the updater plugin configuration at build time; the checked-in base configuration intentionally has neither. The updater verifies the artifact signature against the embedded key before installation. Signing updater artifacts is distinct from Windows Authenticode signing.

## Release metadata and promotion

Publish an HTTPS updater manifest at the configured endpoint only after reviewing the draft release and its signed artifacts. Tauri static metadata uses `version`, `notes`, `pub_date`, and `platforms`; for Windows NSIS the platform key is `windows-x86_64`, with `url` pointing to the signed installer and `signature` containing the complete text from its `.sig` file. The version must be newer than the installed app and consistent with the Tauri and package versions. The endpoint must serve the correct manifest for the intended channel; never point production clients at unsigned preview artifacts. Keep artifact URLs and metadata available over HTTPS, and verify signature, platform, version, URL, and release notes before promotion. Tauri action can produce `latest.json` alongside signed updater artifacts; review its contents rather than assuming a draft is ready for production.

Users can check in Settings; startup also checks only when a trusted key and HTTPS endpoint are embedded. An available update is not downloaded or installed until the user selects Install and confirms. Network or signature errors leave the current installation unchanged. Exercise the signed release end-to-end in an isolated test environment with test keys before production; this repository does not contain production keys.

## Related documents

[Overview](../README.md) | [Architecture: updater trust](ARCHITECTURE.md#updater-trust) | [Installer testing](INSTALLER-TESTING.md) | [Security policy](../SECURITY.md) | [Roadmap: signed releases](ROADMAP.md) | [Changelog](../CHANGELOG.md) | [Contributing](../CONTRIBUTING.md)
