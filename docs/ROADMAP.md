# Mindy Roadmap

Phases are ordered by dependency, not dates. Items in later phases are intentions, not commitments. Want to help with any of these? Open an issue with the matching template first; see [CONTRIBUTING.md](../CONTRIBUTING.md).

| Phase | Status | Theme |
|---|---|---|
| 1.0 | Current | Usable, safe-by-default, always-online multi-account IMAP client |
| 2. Hardening | Next (1.1: code-signing certificate) | Trust, distribution and real-world testing |
| 3. Next features | In progress | Contacts (address book and import ship in the next release; online sync next), Google Calendar, more providers |
| 4. Later | Ideas | Unscheduled |

## Released in 1.0

Implemented and documented in the [user guide](USER_GUIDE.md):

- **Accounts:** generic IMAP/SMTP password accounts and Gmail OAuth (PKCE loopback, XOAUTH2); credentials in the OS credential store; server autodiscovery; edit, delete and reorder accounts in Settings → Accounts.
- **Reading:** folder tree with unread badges, unified **All inboxes** (Unread, Flagged, search across accounts, with an account chip), paged lists, previews for every message type, server-side search, a sanitized reader that uses the full pane width, newsletter-safe CSS, reply inside the reader.
- **Folders:** create, rename, move, delete, empty and **Mark all as read**; Trash, Junk, Drafts, Sent and Archive recognized in many languages and mappable per account.
- **Writing:** rich-text composer with HTML and plain-text parts, attachments (25 MB), forwards with original attachments, server drafts, undo send, in-memory recipient suggestions, several HTML signatures with inline images and sender identities (aliases).
- **Triage:** multi-select, drag to folders (also across accounts), archive, **Report spam / Not spam**, move, delete with confirmation before any permanent delete, and message rules applied by Mindy while it is open.
- **Safety:** remote images blocked by default (never in Junk), trusted senders honored only for messages the server verified, warning before deceptive links, attachment name cleaning, risky-type confirmation and Windows security scanning of saved files, sender brand logos (BIMI and site icon) for verified senders only.
- **Notifications:** IMAP IDLE Windows toasts with Reply, Flag and Delete, an unread badge on the taskbar icon, and clicking one opens the message.
- **Local data:** optional encrypted header index so folders open instantly (headers only, erasable).
- **Look and language:** light, dark, system and Brisa themes; English and Español (Latinoamérica); keyboard presets.
- **Distribution:** server certificates checked with the Windows certificate store; signed updater (official releases check for updates and install only after you confirm); Windows installer built by CI (not yet Authenticode-signed).
- **Print / Save PDF** and `.eml` export.

## Phase 2: Hardening

- **Live-server testing** against Gmail, Fastmail, iCloud, Outlook IMAP and self-hosted servers (Dovecot, Cyrus) and fixes for protocol edge cases. Community help with unusual servers is especially valuable.
- **Signed releases:** Windows Authenticode signing so SmartScreen stops warning (see [RELEASING.md](RELEASING.md)).
- **macOS and Linux builds** in CI and official bundles (today they can be built from source but the repository only configures the Windows NSIS target and CI runs on Windows).
- Independent external review of the security-sensitive modules.
- **AMSI pre-scan** of saved attachments (1.0 hands files to the Windows Attachment Manager; the AMSI pre-scan was deferred).

## Phase 3: Next

- **Google verification** of Sign in with Google (submitted December 2026). Sign in again, Cancel and clear sign-in errors shipped in 1.3.2.
- **Google Calendar** (view and respond to invitations, basic agenda) via Google OAuth.
- **Contacts first (2.0, plan [#236](https://github.com/xmasdv/mindy/issues/236)):** the owner moved contacts ahead of the other 2.0 work.
  1. **Address book** ([#229](https://github.com/xmasdv/mindy/issues/229)), **done for the next release:** a Contacts window (button next to Compose, Ctrl+K), contact cards from any name, write/call/Teams/Meet/WhatsApp actions, favorites, groups, photos, recipient suggestions; stored locally, encrypted, erasable and exportable to vCard.
  2. **Import** ([#230](https://github.com/xmasdv/mindy/issues/230)): vCard and Google/Outlook CSV with duplicate handling, **done for the next release**. Still planned: Thunderbird profiles and addresses collected from Sent.
  3. **Online contacts** ([#231](https://github.com/xmasdv/mindy/issues/231)): Google Contacts, Microsoft contacts and CardDAV (iCloud, Fastmail, Nextcloud), read-only at first. Google Contacts waits for the current Google verification, because it adds a new permission that Google reviews again.
- **Microsoft OAuth** (Outlook, Microsoft 365).
- Richer unified views (other folders) and conversation threading, subject to design review.

Google Calendar and Google Contacts need new Google permissions, each reviewed by Google (see [PRODUCT.md](PRODUCT.md#known-limits)).

## Phase 4: Later

- Keyboard-first command palette.
- Additional UI languages (requires a catalog design change, see [TRANSLATING.md](TRANSLATING.md#adding-a-new-language)).
- Offline reading of message bodies, **only** with an explicit privacy design and opt-in.
- CalDAV for non-Google calendars, if there is demand.

## Not planned

- Telemetry or analytics of any kind.
- Local storage of message bodies or attachments.
- AI features (out of scope, see [PRODUCT.md](PRODUCT.md)).

## How to influence the roadmap

Open a [feature request](https://github.com/xmasdv/mindy/issues/new/choose) that starts with the user problem. If one already exists, do not add "+1" comments: maintainers close duplicates into the original and carry over any new evidence they contain. Maintainers triage requests against [PRODUCT.md](PRODUCT.md).

## Related documents

[Product](PRODUCT.md) | [Architecture](ARCHITECTURE.md) | [Security](SECURITY.md) | [Releasing](RELEASING.md) | [Contributing](../CONTRIBUTING.md)
