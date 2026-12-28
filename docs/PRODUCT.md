# Mindy Product Definition

Mindy is a fast, private, always-online, open-source (MIT) desktop email client for people who juggle several accounts, built with Rust, Tauri 2, and Svelte 5. It stays simple, fast, and reliable, without feature bloat.

> **Status:** version 1.7.1. Official builds are available for Windows (`.exe`, not yet Authenticode-signed), Linux (`.deb`, `.AppImage`), and macOS universal (`.dmg`, `.app.tar.gz`, ad-hoc signed).

## Users

| User | Situation |
|---|---|
| Multi-account independent professional | Handles several mailboxes (work, clients, personal) and wants one fast, calm window. |

## Jobs to be done

- Sign in to several accounts quickly and see which one I am working in.
- Scan a folder, find a message, and read it without delay.
- Reply, forward, or write a new message from the correct account.
- Triage: flag, mark read, move, delete.
- Trust that mail is private: no telemetry, no tracking pixels, no copy of message bodies or attachments on my disk (only a short preview in an encrypted, erasable header index).

## Principles

- **Always online:** every mailbox operation goes to the IMAP server; full message bodies and attachments are never written to disk. The only local mail data is an optional encrypted header index: headers only, never bodies or attachments. It holds sender, subject, date, flags, a preview of at most 200 characters, Message-ID, In-Reply-To, References, List-Id, List-Unsubscribe (with its One-Click flag), IMAP keywords and Gmail label names, and the sender state. A List-Unsubscribe value can contain a per-recipient token, so it is encrypted like the rest of the index and erased with it. The index is on by default and erasable in Settings → Privacy and security.
- **Simple:** a small feature set done well.

## Data on disk

Everything Mindy keeps on the computer, and how it is protected. Nothing is uploaded: no local file is sent to a server or a service.

| Data | Where | Protection | Erased by |
|---|---|---|---|
| Header index (headers only, see above) | One encrypted file per account in the app data folder | AES-256-GCM; key `cache-key` in the OS credential store | Settings → Privacy and security → Erase local index, or removing the account |
| Address book: contacts, groups, favorites, notes, and recipient counts while counting is on | `contacts/book.bin` in the app data folder | AES-256-GCM; key `contacts-key`, separate from the index key | Delete all contacts, or Reset contacts |
| Contact photos | `contacts/photos/<id>.bin`, one encrypted file each | The same key as the address book; re-encoded as a JPEG of at most 64 KB with metadata removed | The same as the address book |
| Preferences (default phone country, add-on-reply switch, counting switch) | `contacts-settings.json` in the settings folder | Plain JSON; holds no personal data | Not personal data, so not erased with the book |
| Sender brand logos | `logos/` in the app data folder | AES-256-GCM encrypted index and images | Settings → Privacy and security → Delete saved logos |
| Notification avatars and toast button icons | `avatars/` (at most 200) and `toast-icons/` in the app data folder | Local image cache | Oldest avatars evicted automatically; cleared with app data |
| Settings and configuration | `accounts.json`, `general.json`, `window-placement.json`, `rules.json`, `signatures.json`, `identities.json`, `trusted_senders.json` (plus notification/cache/language/brand-logo flags) | Plain JSON in the app config/data folder (credentials stay in OS keychain) | Removing an account or deleting entries in Settings |
| Diagnostic log | `mindy.log` and `mindy.log.1` in the app log folder (512 KiB each, 1 MiB total) | Closed-set diagnostic codes with no hostnames, credentials, or mail content | Rotated automatically; deleted manually if desired |

An export to vCard writes a plain `.vcf` file to a place you choose; that file is not encrypted. Mail bodies and attachments are never written to disk.
- **Private:** credentials in the OS keychain, remote content blocked, no telemetry.
- **Open:** MIT License, public repository.

## Scope

| Area | Included |
|---|---|
| Accounts | Generic IMAP/SMTP with password (or app password); Gmail via OAuth 2.0 (PKCE) and personal Outlook.com/Hotmail/Live plus Microsoft 365 work and school accounts via **Sign in with Microsoft** (OAuth 2.0 + PKCE) |
| Navigation | Folder tree per account with unread badges; collapsible sidebar (<kbd>Ctrl</kbd>+<kbd>\</kbd>, persisted across restarts); unified **All inboxes**, **Unread**, **Flagged**, and cross-account search (shown with two or more accounts) |
| Notifications | Desktop notifications for new INBOX mail through IMAP IDLE; clicking one opens the message; switch on or off in the sidebar or Settings → Notifications |
| Reading | Paged message list (newest first), server-side search, optional **Conversations** (off by default), standalone message windows (double-click), sender authenticity indicators in the reader (verified, unverified, via, display-name spoof) with an optional Inbox list marker (Settings → Privacy and security), sanitized HTML reader with dark-mode message rendering (and per-message **Show original colours**), and inline `.ics` calendar invitations with one-click iMIP **Accept / Maybe / Decline** replies |
| Writing | Rich-text composer (bold, italic, underline, links, lists, quotes) sent as HTML with a plain-text alternative; reply, forward (SMTP); local forgotten-attachment detector (English and Spanish, toggle in Settings → Composing) |
| Drafts | Server drafts: the composer autosaves to the account's IMAP Drafts folder and drafts resume from there |
| Signatures | Several named **Visual / HTML** signatures with embedded inline images (including local image insert and replace in HTML mode), a default per account, a picker in the composer |
| Triage | Flags (read, starred, answered), quick hover Star/Delete, move (including cross-account move via drag-and-drop or Move menu), archive, junk, delete (to Trash; permanent when already in Trash), session-only Undo / `Ctrl+Z` for moves, archive, junk and Trash deletes, and client-side message **Rules** applied while Mindy is open |
| Subscriptions & cleanup | **Subscriptions** view grouping mailing lists by `List-Id` or sender, **Unsubscribe** in the reader (RFC 8058 one-click HTTPS POST for verified non-Junk senders, `mailto:`, or confirmed link), **Block sender** (deduplicated Junk rule), and server-backed **Delete all / Move all from this sender** with **Keep only the latest** |
| Attachments | Save to a user-chosen path; attach files when composing (25 MB total); forwards carry the original's attachments |
| Contacts | A local address book, encrypted and erasable: saved contact names and initials in mail lists, search results, and the reader (updating live on save); search; a card from any name with Write, Call, Video call, WhatsApp and see-all-mail actions; favorites; several emails and phones; groups; photos; import from vCard (2.1, 3.0, 4.0) and Google or Outlook CSV files with a preview; vCard 3.0 and 4.0 export (with a plain-text confirmation warning); recipient suggestions in To, Cc and Bcc; and an offer to add the people a reply went to (off by default) |
| Productivity | Command palette (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd>), sender identities, undo send (five seconds), recipient suggestions from the address book and this session, multi-select with move, archive and junk, folder create/rename/delete, print/PDF (`Ctrl+P`), `.eml` export, and native `mailto:` link / read-only local `.eml` file opening |
| Connection resilience | Shared-host connection pacing, staggered wake reconnects, automatic OAuth token recovery after sleep/hibernation, and a calm **provider rate-limit banner** with live retry countdown when IMAP is throttled |
| Appearance and language | Light, Dark, System, Brisa, Aire, and Cristal themes; English and Español (Latinoamérica) |
| Updates | Opt-in signed updater with a persistent **Update available** title-bar notice (and one toast per version), inactive unless a trusted key and HTTPS endpoint are embedded |

## Non-goals

| Not included | Note |
|---|---|
| Offline mode | Requires the network; no sync engine |
| Local mail store | Message bodies and attachments stay on the server; search is server-side. Only the optional encrypted header index (headers only) is kept locally (see the [README](../README.md#local-header-index)) |
| Calendar and contact sync | Calendar is not included. The address book is local only; syncing contacts with Google or Microsoft is planned, see [ROADMAP.md](ROADMAP.md) |
| Shared mailboxes and delegation | Microsoft 365 work and school mailboxes are supported for direct sign-in; shared mailboxes and delegated access are out of scope |
| AI features | Out of scope |

## Known limits

- **Google sign-in is under Google review:** until it is approved, the first sign-in shows Google's "hasn't verified this app" notice (Advanced → Go to Mindy) and at most 100 Google accounts can sign in. An expired or revoked sign-in is fixed with **Sign in again**.
- **Remote images are blocked** by default; approve them per message or per trusted sender.
- **The Windows installer is not Authenticode-signed,** so SmartScreen warns on install.
- **The macOS universal `.dmg` is ad-hoc signed** without an Apple Developer certificate, so Gatekeeper blocks the first launch (open via **System Settings → Privacy & Security → Open Anyway** or `xattr -dr com.apple.quarantine /Applications/Mindy.app`).
- Live-server coverage is still limited; expect rough edges with unusual IMAP servers.

- **Notifications need the app running;** a minimized app is still connected.
- **The unified inbox covers INBOX only;** other folders stay per account (though **Search all accounts** searches across all accounts, including an **All folders** scope).

## Related documents

[Overview](../README.md) | [User guide](USER_GUIDE.md) | [Architecture](ARCHITECTURE.md) | [Security](SECURITY.md) | [Roadmap](ROADMAP.md) | [Design](../DESIGN.md)
