# Security Policy

Mindy handles account credentials and renders untrusted inbound email, so security reports are taken seriously and handled privately.

## Reporting a vulnerability

**Do not open a public issue, discussion or pull request for a suspected vulnerability.**

Use GitHub's private vulnerability reporting:

1. Go to the [Security tab](https://github.com/xmasdv/mindy/security) of the repository.
2. Choose **Report a vulnerability**, or open the [private advisory form](https://github.com/xmasdv/mindy/security/advisories/new) directly.
3. Describe the issue, affected version or commit, reproduction steps, and impact.

If the form is unavailable, contact the maintainer [@xmasdv](https://github.com/xmasdv) through the contact options on their GitHub profile and ask for a private channel. Do not include exploit details in any public message.

Please never include real credentials, tokens, mailbox content or personal data in a report. Use throwaway accounts and redacted samples.

### What to expect

This is a small volunteer project, so these are goals, not guarantees:

- Acknowledgement of your report within about 5 days.
- An assessment and a plan, or a request for more information, within about 14 days.
- A fix and coordinated disclosure through a GitHub security advisory once a fix is available. Reporters are credited unless they prefer otherwise.

Please allow a reasonable period for a fix before public disclosure.

## Supported versions

Mindy is an early preview. Only the latest published release and the `main` branch receive security fixes.

| Version | Supported |
|---|---|
| `main` | Yes |
| Latest preview release | Yes |
| Older previews | No: upgrade to the latest |

## Scope

In scope:

- The sanitizer and message rendering (`sanitize.rs`, `css.rs`, the sandboxed message frame, the CSP): script execution, remote content loading without consent, tracking, or escaping the frame.
- Credential handling: keychain access, OAuth (PKCE, loopback redirect, `state` checking), token leakage into logs, errors or files.
- Leaking mail data to disk, or to any destination other than the user's own mail servers.
- Sending from the wrong account or identity, or replaying operations that must not run twice (move, delete, append).
- File write paths (attachment save, `.eml` export) and the attachment picker.
- The updater trust chain (public key validation, HTTPS endpoint requirement, signature verification, explicit install).
- Tauri capability and command exposure.
- Build and release workflows in `.github/workflows` (for example secret exposure).

Out of scope:

- Findings that require a compromised operating system, malware already running as the user, or physical access to an unlocked session.
- Weaknesses in the user's mail provider or server configuration.
- The Google OAuth desktop client secret being extractable from a build: it is not confidential in Google's model for installed apps.
- Windows SmartScreen warnings for the unsigned preview (a known gap, see the [roadmap](docs/ROADMAP.md)).
- Denial of service through extremely large mailboxes without a security impact.
- Social engineering of maintainers, and automated scanner output without a demonstrated impact.
- Vulnerabilities in third-party dependencies that do not affect Mindy; report those upstream (we do track advisories through Dependabot).

## Known gaps

The threat model, controls, invariants and known gaps are documented in [docs/SECURITY.md](docs/SECURITY.md). Notably: no code signing yet, limited live-server testing, and no external audit.

## Safe harbor

Good-faith research that follows this policy, avoids privacy violations and service disruption, and uses only your own accounts will not be pursued by the maintainers.
