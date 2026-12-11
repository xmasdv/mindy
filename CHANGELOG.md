# Changelog

All notable changes to Mindy are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project aims to follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html) once it leaves preview. Until 1.0, minor versions may include breaking changes.

## [Unreleased]

## [0.2.0] - 2026-12-11

### Changed

- **Redesign in a native Windows 11 style:** larger 14 px text and clearer hierarchy, contrast that meets WCAG AA in both themes, one accent color, unread shown by a dot and bold text, and the open message with its own background.
- **Message list:** title and search in one header, filters as a compact segmented control, and the selection actions replace the header instead of pushing the list down.
- **Sidebar:** Compose on top, Favorites (All inboxes, Unread, Flagged), then each account once with its folders; notifications are a bell in the footer. Below 1150 px the sidebar becomes an icon rail.
- **Light theme** uses white and neutral surfaces; the dark theme keeps its colors.
- **Composer:** account and identity combined in From, Attach in the formatting toolbar, Send and Discard in the footer, and undo send as a notice with a 5-second countdown.

### Added

- **Reply inside the reader:** Reply, Reply all and Forward open an inline composer below the message header; Open in window moves the draft to a separate window without losing anything.
- A visible **Open** button on each attachment.

## [0.1.5] - 2026-12-10

### Added

- **Settings → About:** version, update check, license, links to the repository, release notes, user guide and issue reporting, and a button that copies version and system for support.

### Fixed

- Mindy is gentler with mail servers and home network equipment: accounts on the same server share their reconnect waits, a server that does not answer is retried after 1, 5, 15 and up to 30 minutes, and at most 30 new connections per hour are opened to each server. After three attempts without an answer the account explains that a network device or the hosting firewall may be blocking the connection.

## [0.1.4] - 2026-12-10

### Added

- **Search all accounts:** in the unified views the search box searches every account (inboxes or all folders) with filters for sender, date, attachments and unread.
- **Keyboard presets:** choose Mindy, Outlook or Gmail shortcuts in Settings → General → Keyboard.
- **Open attachments** with a double-click, Enter or Open: the file opens in the default Windows app from a temporary Mindy folder that is cleared on start and exit. Programs and scripts are refused.
- **Zoom the message text** with Ctrl + mouse wheel, Ctrl + plus or minus, and Ctrl + 0 to reset.
- **Check for new mail per account:** Automatic, or every 1, 3, 5 or 10 minutes, in Settings → Notifications.

### Fixed

- New-mail and test notifications now appear: Mindy shows Windows notifications directly and reports any error.
- Accounts whose server closes idle connections (often after about a minute) stay connected: Mindy learns when the server drops the connection and renews it before that, reconnecting quietly. After the computer wakes from sleep, every account is checked at once.
- Broken or blocked inline images are hidden instead of showing an empty box.

### Changed

- The app icon now shows the white M of the Mindy logo on a navy square.
- The open message has its own background in the list, distinct from unread messages.

- **License changed to MIT.** Mindy is an independent project written from scratch; the name and logo are not covered by the license.
- **Documentation aligned with the current app:** server drafts, the encrypted header index, notification clicks and the signed updater are described as shipped; issue and pull request templates explain that comments are not a discussion channel; references to Discussions and the Wiki removed.

## [0.1.3] - 2026-12-10

### Added

- **Move between accounts:** drag messages onto a folder of any account, or pick it from the Move menus, which list every account's folders. Mindy copies the original (date and read/flagged/answered state kept) to the target and removes the source only after the target confirms, and only when the source server can remove that one message safely; otherwise the original is kept and the summary says so.
- **Bulk delete:** the selection toolbar, the Delete key and the right-click menu delete every selected message (with a confirmation in Trash).
- **Notifications from the clock:** new mail shows as a native Windows notification with the sender, subject and a short preview; optional sound in Settings → Notifications.

### Changed

- The selection toolbar is one compact row with a folder menu for Move.
- The reader no longer has a close button next to the window controls; press Esc, or use Back when the reading pane is hidden.
- The app icon has a white circle so it stays visible on dark taskbars.

### Fixed

- The reader no longer flickers on wide newsletters.
- List previews no longer show MIME boundaries or encoded text for multipart messages with long headers.

## [0.1.2] - 2026-12-10

### Fixed

- **New mail appears and notifies without manual refresh:** the watcher times out stuck steps and reconnects, uses TCP keepalive, re-issues IDLE every 10 minutes and always checks for new messages. Errors go to a local log that never includes message content.

### Added

- **Encrypted local header index:** folders open instantly from an AES-256-GCM encrypted index of sender, subject, date, read/flagged/answered state and preview, then sync with the server. No recipients, sizes, bodies or attachments are stored. Turn it off or erase it in Settings → Privacy and security.
- **Test notification button** in Settings → Notifications, and a warning on an account whose connection fails.
- **Window integrated into the app:** no separate Windows title bar; drag from the top of any pane, and the minimize, maximize and close buttons use Mindy's colors.
- **Sidebar inspired by desktop mail clients:** inboxes per account with provider icon and unread count, **Favorites** (All inboxes, Unread, Flagged) searched on the server across accounts, then each account's folders.
- **Message list:** sender initials in a colored circle, a short preview of the text, date groups (Today, Yesterday, This week…), account color in the unified inbox, quick filters (All, Unread, Flagged, With attachments).
- **Right-click menu** on messages: reply, reply all, forward, mark, flag, archive, junk, move and delete.
- **Reader:** header with avatar, recipients, folder and date, and an action toolbar.
- **Keyboard:** Ctrl+A selects all visible messages, Esc clears the selection.
- **Settings:** when to mark as read (on open, after N seconds, manually); density (comfortable or compact) and reading pane (right, bottom, hidden); keep Mindy in the system tray when closing the window and start with Windows.
- **Notifications:** clicking a new-mail notification opens Mindy on that message.

### Changed

- **Settings reorganized into categories** (General, Appearance, Reading, Notifications, Compose, Privacy and security, Updates) with consistent rows.
- **Single instance:** Mindy runs once; opening it again shows the existing window.
- Unread messages have their own background, not only a dot.
- Selection checkboxes removed: select with Ctrl+click and Shift+click.

## [0.1.1] - 2026-12-10

### Fixed

- The row checkbox in the message list no longer renders as a large box over the sender and subject.
- A plain click opens a message without selecting it, so the selection toolbar no longer appears on every click. Selection starts with the checkbox, Ctrl+click or Shift+click.

### Added

- Automatic updates: Mindy checks for new versions at startup and in Settings, verifies the signature and installs only after you confirm. Copies of 0.1.0 need this one manual install.

### Changed

- The selection toolbar is more compact, with short labels, tooltips and a **Clear selection** action.
- Deleting, archiving, marking as junk or moving the open message now opens the next message.
- Build tooling moved to SvelteKit 3 (no user-visible change).

## [0.1.0] - 2026-12-10

First public preview. Unsigned Windows installer only.

### Added

- Server drafts: autosave to the account's IMAP Drafts folder, resume, and discard with confirmation; drafts are bound to account, folder, UID and UIDVALIDITY and are never stored locally.
- Open-source community documentation: overhauled README, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md` (Contributor Covenant 2.1), root `SECURITY.md`, `docs/USER_GUIDE.md`, `docs/TRANSLATING.md`, extended `docs/ARCHITECTURE.md` and `docs/ROADMAP.md`.
- GitHub community files: structured bug report and feature request forms, pull request template, `CODEOWNERS`, and weekly Dependabot updates for npm, Cargo and GitHub Actions.
- **Accounts:** generic IMAP/SMTP with password or app password, and Gmail with an app password (Google OAuth sign-in is built in but needs a Google client ID that the published preview does not include). Passwords and refresh tokens live in the operating system credential store. Add, list and remove accounts.
- **Always-online IMAP core:** folders, paged newest-first lists, server-side search, message fetch, flags, move, delete, SMTP send. No message bodies or headers are written to disk. Session reuse with a single retry for reads; move, delete and append are never replayed after a connection failure.
- **Svelte 5 interface:** three-pane layout with folder tree, message list and reader.
- **Safe HTML rendering:** Rust sanitizer (ammonia allowlist) and a sandboxed iframe without scripts; remote content blocked by default.
- **Remote images with approval:** show for one message or always for a trusted sender; trusted senders manageable in Settings.
- **Keyboard shortcuts** (Ctrl+N, Ctrl+R, Ctrl+Shift+R, Ctrl+L, Ctrl+K/F, Ctrl+Enter, M, S, Delete, F5) with an in-app help overlay.
- **Themes:** light, dark and follow-system.
- **Rich-text composer** (TipTap) that sends HTML plus a plain-text alternative, with file attachments (25 MB total), drag and drop, and forwards that carry original attachments.
- **Multiple saved HTML signatures** with a default per account.
- **Unified inbox**, unread badges from IMAP STATUS, and desktop notifications through IMAP IDLE with reconnect backoff.
- **Recipient suggestions** from messages loaded in the current session (memory only).
- **Multi-select** with checkboxes, Ctrl-click and Shift-click; move, drag to folder, archive and mark as junk within the owning account.
- **Folder management:** create, rename and delete ordinary folders, with INBOX and special-use folders protected.
- **Sender identities (aliases)** per account with optional Reply-To.
- **Undo send:** five-second delay before SMTP is contacted.
- **Print / Save PDF** through the system dialog with remote content always blocked, and `.eml` export of the original message.
- **Newsletter rendering:** conservative CSS allowlist for inline styles and `<style>` blocks, with no external resources.
- **Language:** English and Español (Latinoamérica), switched live, persisted natively; notification text follows the language.
- **Opt-in signed updater:** active only when a valid minisign public key and HTTPS endpoints are embedded; installs only after explicit confirmation.
- **CI and releases:** Windows checks (`npm run check`, `npm run build`, `cargo test`), unsigned preview release workflow, and a disposable-runner installer smoke check.

### Fixed

- Targeted expunge now requires a tagged store success before removing messages.
- Keychain module renamed so it is no longer ignored by `.gitignore`; IMAP refusals (NO/BAD) are no longer treated as connection loss; credential types redact sensitive values from `Debug` output.
- Sidebar follows the light theme.

### Known limitations

- Unsigned Windows installer: SmartScreen warns on install.
- Gmail OAuth runs in Google testing mode (100 test users, sign-in expires after seven days).
- Google Calendar and Contacts (including contact photos) and Microsoft OAuth are planned, not implemented (see the [roadmap](docs/ROADMAP.md)).
- Limited live-server testing; macOS and Linux are untested by maintainers.

[Unreleased]: https://github.com/xmasdv/mindy/commits/main
[0.1.0]: https://github.com/xmasdv/mindy/releases
