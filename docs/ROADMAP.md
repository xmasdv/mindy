# Mindy Roadmap

Phases are ordered by dependency, not dates. Items in later phases are intentions, not commitments.

| Phase | Status | Theme |
|---|---|---|
| 1. MVP preview | Now | Usable always-online IMAP client |
| 2. Hardening | Next | Trust and distribution |
| 3. Next features | Planned | Broader accounts and live updates |
| 4. Later | Ideas | Unscheduled |

## Phase 1: MVP preview (now)

- Generic IMAP/SMTP password accounts and Gmail OAuth.
- Folders, paged list, server search, sanitized reader, compose/reply/forward, flags, move, delete, attachment save.
- Unsigned Windows preview.

## Phase 2: Hardening

- Test against live servers (Gmail, Fastmail, iCloud, Outlook IMAP, self-hosted) and fix protocol edge cases.
- Complete Google OAuth verification to lift the 100-user and 7-day limits.
- Windows code signing.
- Auto-update with signed artifacts.

## Phase 3: Next

- Microsoft OAuth (Outlook, Microsoft 365).
- Unified inbox across accounts.
- New-mail notifications using IMAP IDLE.
- Remote image opt-in per sender.
- macOS and Linux builds.

## Phase 4: Later

- Keyboard-first command palette and shortcuts.
- Optional offline cache, only with an explicit privacy design.
- Calendar and contacts, if user demand justifies them.

## Related documents

[Product](PRODUCT.md) | [Architecture](ARCHITECTURE.md) | [Security](SECURITY.md) | [Contributing](../CONTRIBUTING.md)
