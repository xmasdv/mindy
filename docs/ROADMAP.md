# Mindy Roadmap

Phases are ordered by dependency, not dates. Items in later phases are intentions, not commitments. Want to help with any of these? Open an issue with the matching template first; see [CONTRIBUTING.md](../CONTRIBUTING.md).

| Phase | Status | Theme |
|---|---|---|
| 1.7.1 / upcoming 1.8.0 | Current | Usable, safe-by-default, always-online multi-account IMAP client |
| 2. Hardening | Next (code-signing certificates) | Trust, distribution and real-world testing |
| 3. Next features | In progress | Online contact sync, Google Calendar, richer unified views |
| 4. Later | Ideas | Unscheduled |

## Released through 1.7.1 (and merged for upcoming 1.8.0)

Implemented and documented in the [user guide](USER_GUIDE.md):

- **Accounts:** generic IMAP/SMTP password accounts, Gmail OAuth (PKCE loopback, XOAUTH2), personal Microsoft OAuth (Outlook.com, Hotmail, Live, shipped in 1.1.0), and Microsoft 365 work and school OAuth ([#226](https://github.com/xmasdv/mindy/issues/226), shipped in 1.6.0); credentials in the OS credential store; server autodiscovery; edit, delete and reorder accounts in Settings → Accounts; **Sign in again** for expired or revoked OAuth tokens, plus automatic OAuth dual-clock recovery after hibernation ([#334](https://github.com/xmasdv/mindy/issues/334), upcoming 1.8.0).
- **Reading:** folder tree with unread badges, collapsible sidebar (`Ctrl+\`), unified **All inboxes** (Unread, Flagged, search across accounts, with an account chip), paged lists, previews for every message type, server-side search, optional **Conversations** ([#211](https://github.com/xmasdv/mindy/issues/211), shipped in 1.5.0), standalone message windows (double-click), a sanitized reader that uses the full pane width with an adaptive toolbar (`⋮`), dark-mode message rendering, inline `.ics` calendar invitations with one-click iMIP **Accept / Maybe / Decline** replies ([#289](https://github.com/xmasdv/mindy/issues/289), upcoming 1.8.0), and reply inside the reader.
- **Folders:** create, rename, move, delete, empty and **Mark all as read**; Trash, Junk, Drafts, Sent and Archive recognized in many languages and mappable per account.
- **Writing:** rich-text composer with HTML and plain-text parts, attachments (25 MB), forwards with original attachments, server drafts, undo send (background send), local forgotten-attachment detector ([#291](https://github.com/xmasdv/mindy/issues/291), upcoming 1.8.0), recipient suggestions from the encrypted address book and this session, several Visual/HTML signatures with inline images (including local insert/replace in HTML mode, shipped in 1.7.1) and sender identities (aliases).
- **Contacts ([#229](https://github.com/xmasdv/mindy/issues/229), [#230](https://github.com/xmasdv/mindy/issues/230)):** local encrypted address book (Contacts window `Ctrl+K`), saved contact names and initials in message lists, search results, and the reader, contact cards from any name with write/call/Teams/Meet/WhatsApp actions and matching-name **Add to existing**, favorites, groups, photos, vCard 2.1/3.0/4.0 and Google/Outlook CSV import with preview, and vCard 3.0/4.0 export with plain-text warning.
- **Triage & subscriptions:** multi-select, drag to folders (also across accounts), archive, **Report spam / Not spam**, move, quick hover Star/Delete on message and conversation rows, session-only **Undo** (`Ctrl+Z`, [#218](https://github.com/xmasdv/mindy/issues/218), shipped in 1.6.0), delete with confirmation before any permanent delete, message rules applied by Mindy while it is open, **Subscriptions** view with RFC 8058 one-click unsubscribe, **Block sender**, and server-backed sender sweep ([#213](https://github.com/xmasdv/mindy/issues/213), upcoming 1.8.0), and fuzzy **Command palette** (`Ctrl+Shift+P`, [#291](https://github.com/xmasdv/mindy/issues/291), upcoming 1.8.0).
- **Safety & resilience:** remote images blocked by default (never in Junk), offline tracker-pixel detection and reader notice ([#222](https://github.com/xmasdv/mindy/issues/222), shipped in 1.6.0), sender authenticity badges (`Verified`/`Unverified`/`Via`/`Spoofed`) and Inbox list marker ([#215](https://github.com/xmasdv/mindy/issues/215), shipped in 1.6.0), trusted senders honored only for messages the server verified, warning before deceptive links, attachment name cleaning, risky-type confirmation, Windows AMSI pre-scan (shipped in 1.1.0) and Mark-of-the-Web / Attachment Manager verification of saved files, sender brand logos (BIMI and site icon) for verified senders only, staggered wake reconnects and shared-host backoff ([#333](https://github.com/xmasdv/mindy/issues/333), upcoming 1.8.0), and a calm **provider rate-limit banner** ([#224](https://github.com/xmasdv/mindy/issues/224), upcoming 1.8.0).
- **Notifications:** IMAP IDLE Windows toasts with Reply, Flag and Delete, an unread badge on the taskbar icon and macOS Dock, and clicking one opens the message.
- **Local data:** optional encrypted header index so folders open instantly (headers only, erasable, with immediate open/delete on bound cached rows).
- **Look and language:** light, dark, system, Brisa, Aire and Cristal themes; English and Español (Latinoamérica); keyboard presets.
- **Distribution:** server certificates checked with the OS certificate store; signed updater with a persistent **Update available** title-bar notice (official releases check for updates and install only after you confirm); official Windows (`.exe`, not yet Authenticode-signed), Linux (`.deb`, `.AppImage`), and macOS universal (`.dmg`, `.app.tar.gz`, ad-hoc signed) builds by CI.
- **Print / Save PDF** (`Ctrl+P`), `.eml` export, and native `mailto:` link / read-only local `.eml` file handling ([#287](https://github.com/xmasdv/mindy/issues/287), shipped in 1.6.0).

## Phase 2: Hardening

- **Live-server testing** against Gmail, Fastmail, iCloud, Outlook IMAP and self-hosted servers (Dovecot, Cyrus) and fixes for protocol edge cases. Community help with unusual servers is especially valuable.
- **Signed releases:** Windows Authenticode signing (so SmartScreen stops warning) and Apple Developer code signing / notarization for macOS (see [RELEASING.md](RELEASING.md)).
- Independent external review of the security-sensitive modules.

## Phase 3: Next

- **Google verification** of Sign in with Google (submitted December 2026). Sign in again, Cancel and clear sign-in errors shipped in 1.3.2.
- **Google Calendar** (view and respond to invitations, basic agenda) via Google OAuth.
- **Contacts remaining work (from [#236](https://github.com/xmasdv/mindy/issues/236)):**
  1. **Remaining import sources ([#230](https://github.com/xmasdv/mindy/issues/230)):** Thunderbird profiles and addresses collected from Sent.
  2. **Online contacts ([#231](https://github.com/xmasdv/mindy/issues/231)):** Google Contacts, Microsoft contacts and CardDAV (iCloud, Fastmail, Nextcloud), read-only at first. Google Contacts waits for the current Google verification, because it adds a new permission that Google reviews again.
- Richer unified views (other folders).

Google Calendar and Google Contacts need new Google permissions, each reviewed by Google (see [PRODUCT.md](PRODUCT.md#known-limits)).

## Phase 4: Later

- Additional UI languages (using the typed keyed catalog in `src/lib/i18n/`, see [TRANSLATING.md](TRANSLATING.md#adding-a-new-language)).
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
