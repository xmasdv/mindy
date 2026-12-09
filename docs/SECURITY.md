# Mindy Security Model

Mindy handles mailbox content and account credentials while rendering untrusted inbound email. Security constraints apply before convenience features.

> **Status:** early MVP preview. This document describes implemented controls and known gaps; it is not a certification or audit claim.

## Assets

- Account credentials: passwords, app passwords, OAuth refresh and access tokens.
- Mailbox content: headers, bodies, and attachments, held only in memory.
- Sender identity: which account sends a message.

## Untrusted inputs

- Every inbound message: headers, HTML, links, attachments.
- Server and network responses.
- The OAuth redirect request on the loopback port.

## Controls

| Threat | Control |
|---|---|
| Malicious HTML or script in mail | HTML is sanitized in Rust with an `ammonia` allowlist (`sanitize.rs`); rendered in an iframe sandboxed without `allow-scripts` |
| Tracking pixels, remote content | Remote resources are stripped, and the app CSP allows only local sources (`img-src 'self' data: blob:`), so opening a message contacts no third party |
| Credential theft from disk | Passwords and refresh tokens live in the OS credential store (`keychain.rs`); `accounts.json` holds only server settings |
| Secrets in logs | Credential types redact secrets from `Debug` output |
| OAuth code interception | PKCE (S256), loopback redirect bound to `127.0.0.1`, `state` checked before the code is accepted |
| Transport eavesdropping | TLS for IMAP and SMTP via rustls |
| Arbitrary file writes | Attachments are saved only to a path the user picks in the native save dialog |
| Wrong-account sending | Compose is bound to the selected account; send uses that account's SMTP settings |
| Telemetry | None. Mindy makes no network calls except to the user's mail servers and Google sign-in |

## Invariants

- Messages are never persisted: no body or header cache on disk.
- Rendering content never grants access to Tauri commands or application APIs.
- Failures fail closed: sanitizer or connection errors show an error, not unsanitized content.
- Operations that must not run twice (move, delete, append to Sent) are never replayed after a connection drop.

## Known gaps

- No code signing yet; Windows builds are unsigned.
- Gmail OAuth runs in Google testing mode (see [PRODUCT.md](PRODUCT.md#known-limits)).
- The Google OAuth client secret for a desktop app is not confidential by Google's model; do not treat it as a secret store.
- Limited live-server testing; no external security audit.

## Security review checklist

- [ ] Attacker-controlled inputs and trust boundaries identified.
- [ ] New content paths go through the sanitizer and CSP.
- [ ] No secret reaches logs, errors, or disk outside the keychain.
- [ ] No new network destination or telemetry.
- [ ] Destructive operations are not replayed on reconnect.

## Reporting a vulnerability

**Do not file a public issue or discussion for a suspected vulnerability.** Use GitHub's [private vulnerability reporting form](https://github.com/xmasdv/mindy/security/advisories/new) as the primary channel. If it is unavailable, email [christian@becominds.com](mailto:christian@becominds.com) privately. Do not post exploit details, credentials, mailbox data, tokens, or personal information publicly.

Acknowledgement targets, disclosure timelines, and supported versions are not yet defined and will be set before wider distribution.

## Related documents

[Overview](../README.md) | [Product](PRODUCT.md) | [Architecture](ARCHITECTURE.md) | [Roadmap](ROADMAP.md) | [Contributing](../CONTRIBUTING.md)
