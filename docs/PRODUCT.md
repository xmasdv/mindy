# Mindy Product Definition

Mindy is an open-source (MPL-2.0), always-online desktop email client built with Rust, Tauri 2, and Svelte 5. It is simple, beautiful, fast, and reliable, without feature bloat.

> **Status:** early MVP preview. Unsigned Windows builds only.

## Users

| User | Situation |
|---|---|
| Multi-account independent professional | Handles several mailboxes (work, clients, personal) and wants one fast, calm window. |
| Former Postbox user | Misses a focused, quick desktop client and wants an actively maintained, open alternative. |

## Jobs to be done

- Sign in to several accounts quickly and see which one I am working in.
- Scan a folder, find a message, and read it without delay.
- Reply, forward, or write a new message from the correct account.
- Triage: flag, mark read, move, delete.
- Trust that mail is private: no telemetry, no tracking pixels, no local copy of my mail.

## Principles

- **Always online:** every mailbox operation goes to the IMAP server; messages are never written to disk.
- **Simple:** a small feature set done well.
- **Private:** credentials in the OS keychain, remote content blocked, no telemetry.
- **Open:** MPL-2.0, public repository.

## MVP scope

| Area | Included |
|---|---|
| Accounts | Generic IMAP/SMTP with password (or app password); Gmail via OAuth 2.0 (PKCE) |
| Navigation | Folder tree per account with unread badges; "All inboxes" unified view (shown with two or more accounts) |
| Notifications | Desktop notifications for new INBOX mail through IMAP IDLE; switch on or off in the sidebar |
| Reading | Paged message list (newest first), server-side search, sanitized HTML reader |
| Writing | Rich-text composer (bold, italic, underline, links, lists, quotes) sent as HTML with a plain-text alternative; reply, forward (SMTP) |
| Signatures | Several named HTML signatures, a default per account, a picker in the composer |
| Triage | Flags (read, starred, answered), move, delete (to Trash; permanent when already in Trash) |
| Attachments | Save to a user-chosen path; attach files when composing (25 MB total); forwards carry the original's attachments |
| Productivity | Sender identities, undo send (five seconds), in-memory recipient suggestions, multi-select with move, archive and junk, folder create/rename/delete, print/PDF and `.eml` export |
| Appearance and language | Light, dark and system themes; English and Español (Latinoamérica) |
| Updates | Opt-in signed updater, inactive unless a trusted key and HTTPS endpoint are embedded |

## Non-goals for the MVP

| Not in MVP | Note |
|---|---|
| Offline mode | Requires the network; no sync engine |
| Local storage or indexing | Search is server-side |
| Calendar and contacts | Not in the MVP; Google Calendar and Contacts are planned, see [ROADMAP.md](ROADMAP.md) |
| Microsoft OAuth | Planned, see [ROADMAP.md](ROADMAP.md) |
| Postbox import | Out of scope |
| AI features | Out of scope |

## Known limits

- **Gmail OAuth is in Google testing mode:** at most 100 test users, and users must sign in again every 7 days until Google verification completes.
- **Remote images are blocked** by default; approve them per message or per trusted sender.
- **Server-side drafts are not implemented:** the composer does not autosave anywhere.
- **Windows preview is unsigned,** so SmartScreen warns on install.
- Live-server coverage is still limited; expect rough edges with unusual IMAP servers.

- **Notifications need the app running,** and a minimized app is still connected. Clicking a desktop notification is handled by the operating system; Mindy does not yet bring itself to the front or open the message.
- **The unified inbox covers INBOX only;** other folders stay per account, and search works inside one folder.

## History

An earlier Thunderbird-based prototype is archived at the `archive/thunderbird-fork` tag. It is not part of the current product.

## Related documents

[Overview](../README.md) | [User guide](USER_GUIDE.md) | [Architecture](ARCHITECTURE.md) | [Security](SECURITY.md) | [Roadmap](ROADMAP.md) | [Design](../DESIGN.md)
