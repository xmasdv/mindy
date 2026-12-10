# Mindy Roadmap

Phases are ordered by dependency, not dates. Items in later phases are intentions, not commitments. Want to help with any of these? Open an issue with the matching template first; see [CONTRIBUTING.md](../CONTRIBUTING.md).

| Phase | Status | Theme |
|---|---|---|
| 1. MVP preview | Built | Usable always-online multi-account IMAP client |
| 2. Hardening | Next | Trust, distribution and real-world testing |
| 3. Next features | Planned | Google Calendar and Contacts (with contact photos), more providers |
| 4. Later | Ideas | Unscheduled |

## Phase 1: MVP preview (built)

Implemented and documented in the [user guide](USER_GUIDE.md):

- Generic IMAP/SMTP password accounts and Gmail OAuth (PKCE loopback, XOAUTH2); credentials in the OS credential store.
- Folder tree with unread badges, unified **All inboxes**, paged lists, server-side search, sanitized reader, newsletter-safe CSS.
- Remote images blocked by default, per-message approval and trusted senders.
- Rich-text composer with HTML and plain-text parts, attachments (25 MB), forwards with original attachments; server drafts autosaved to the IMAP Drafts folder.
- Multiple HTML signatures with per-account defaults; sender identities (aliases).
- Undo send (five-second delay), in-memory recipient suggestions.
- Multi-select, drag to folder, archive, junk, move, delete; folder create/rename/delete with protected roles.
- Print / Save PDF and `.eml` export.
- IMAP IDLE desktop notifications; clicking one opens the message.
- Optional encrypted local header index so folders open instantly (headers only, erasable).
- Light, dark and system themes; English and Español (Latinoamérica); keyboard shortcuts.
- Signed updater: official releases since 0.1.1 check for updates and install only after you confirm.
- Unsigned Windows installer built by CI.

## Phase 2: Hardening

- **Live-server testing** against Gmail, Fastmail, iCloud, Outlook IMAP and self-hosted servers (Dovecot, Cyrus) and fixes for protocol edge cases. Community help with unusual servers is especially valuable.
- **Signed releases:** Windows Authenticode signing so SmartScreen stops warning (see [RELEASING.md](RELEASING.md)).
- **Google OAuth verification** to lift the 100-test-user and 7-day refresh-token limits.
- **macOS and Linux builds** in CI and official bundles (today they can be built from source but the repository only configures the Windows NSIS target and CI runs on Windows).
- Run `npm test` in CI (CI currently runs check, build and `cargo test`).
- Native review of the security-sensitive modules before a stable release.
- UIDVALIDITY handling in the background watchers.

## Phase 3: Next

- **Gmail OAuth polish** and account re-authentication prompts when a token expires.
- **Google Calendar** (view and respond to invitations, basic agenda) via Google OAuth.
- **Google Contacts**, including **contact photos**, feeding recipient suggestions and sender avatars. Contacts would be fetched on demand and held in memory, consistent with the always-online model.
- **Microsoft OAuth** (Outlook, Microsoft 365).
- Mark all as read, richer unified views (other folders), and conversation threading, subject to design review.

All Google Calendar and Contacts work depends on a Google Cloud OAuth client and verification for sensitive scopes. See [Gmail testing-mode limits in PRODUCT.md](PRODUCT.md#known-limits).

## Phase 4: Later

- Keyboard-first command palette.
- Additional UI languages (requires a catalog design change, see [TRANSLATING.md](TRANSLATING.md#adding-a-new-language)).
- Offline reading of message bodies, **only** with an explicit privacy design and opt-in.
- CalDAV/CardDAV for non-Google calendars and contacts, if there is demand.

## Not planned

- Telemetry or analytics of any kind.
- Local storage of message bodies or attachments.
- AI features (out of scope, see [PRODUCT.md](PRODUCT.md)).

## How to influence the roadmap

Open a [feature request](https://github.com/xmasdv/mindy/issues/new/choose) that starts with the user problem. If one already exists, do not add "+1" comments: maintainers close duplicates into the original and carry over any new evidence they contain. Maintainers triage requests against [PRODUCT.md](PRODUCT.md).

## Related documents

[Product](PRODUCT.md) | [Architecture](ARCHITECTURE.md) | [Security](SECURITY.md) | [Releasing](RELEASING.md) | [Contributing](../CONTRIBUTING.md)
