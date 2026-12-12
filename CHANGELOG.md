# Changelog

All notable changes to Mindy are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project aims to follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html) from 1.0 onward.

## [Unreleased]

### Added

- **Sign in with Microsoft** (OAuth 2.0 + PKCE) for Outlook.com, Hotmail, and Live personal accounts, shown in Add account when configured (#141).
- **Cristal** theme with a translucent Windows 11 Mica backdrop that follows the system light/dark mode and falls back cleanly to solid frosted surfaces when transparency is off or on other platforms. Needs an owner check on Windows 11 before the next release.
- **Aire** light theme with a soft grey canvas, borderless rounded white panes, dotted list separators, blue accents and orange unread indicators.

### Changed

- Internal: added a typed keyed i18n message catalogue (`src/lib/i18n/`) with `Intl.PluralRules` support and key/placeholder parity tests, and migrated all non-component TypeScript modules off inline `tr()` calls while normalizing remaining Spanish voseo strings to tú-neutral `es-419` (first step of #124).
- Search IPC responses (`MessagePage` and `UnifiedPage`) now expose optional `matches` and `complete` metadata indicating the server match count and whether the entire folder was scanned, without affecting normal folder pagination.
- IMAP search in very large folders now scans newest-first in bounded server-side sequence windows and streams matching UIDs in bounded memory.
- Internal: the open dialogs, row menu, delete prompt and drag feedback live in one UI store, and the composer state in its own store; components no longer write mail state fields directly (first step of #121).
- Internal: the message list is split into a search/filter bar, a row component and the list body, `FolderTree` takes the drag hover as a prop and `Menu` takes its submenu empty label from the caller (first step of #123).
- Internal: the composer is split into one shared compose controller (recipients, attachments, send and undo, server drafts) and two thin shells, the modal and the inline reply, which share the notices, dialogs and drop overlay (completes #123).
- Internal: the open message, its body cache and the trusted senders live in a reader store, and the reader and the mail actions no longer import each other (second step of #121).
- Internal: the list on screen and its loading state live in a list store, and the selection, cursor and quick filter in a selection store; the redundant list counters are kept apart and documented, with no change to behaviour (third step of #121).
- Internal: the accounts, folders and preferences live in their own stores, the mail modules receive only the narrow state they use, and the main store is now a thin composition root (completes #121).
- Consolidated Rust test fake IMAP/HTTP servers and fixture builders into `crate::test_support` and added missing tests for SMTP error mapping, preview network-error propagation vs server refusals, and end-to-end watcher `authserv-id` learning.
- Generated TypeScript IPC payload types directly from Rust using `ts-rs` and verified them against the backend in `cargo test`.
- Split the IMAP engine into focused modules, made all session helpers generic over `imap::Stream`, and avoided selecting a folder twice when reporting spam.
- Settings sections share one heading style with their actions beside it, the Keyboard row includes its “Press ? to see the active list” help, Optimize signatures says what it does, and Accounts, Appearance and About have fitting icons.
- Opening an attachment now runs an in-memory Windows AMSI content scan before writing the file to disk.
- Settings no longer repeats itself: checking for updates lives only under Updates (About shows the version), remote images only under Privacy and security (with a labelled count), and the per-account mail check is one titled group named by account. The delay for marking as read appears only with “After a delay”.
- Dragging an account or a rule into a new order now shows it live: the row lifts and follows the pointer, the others slide to make room, the new order appears on release without waiting for the save, and the list scrolls when the pointer nears its edge. A grip marks the rows that can be dragged. Escape cancels the drag without closing Settings.
- Visual regression checks in CI now guard the main screens and styling details across Light, Dark and Brisa.
- Adding a Gmail, iCloud, Yahoo or Fastmail account explains in plain words what an app password is, opens the provider's page to create one, and lists the steps there.
- Adding an Outlook.com, Hotmail or Live address explains that Microsoft accepts only its own sign-in, which Mindy does not offer yet (#141), instead of failing to connect.
- Clicking a collapsed account in the sidebar opens it and shows its Inbox in one click; clicking an open account collapses it.
- In dark themes, messages now render on a dark background with light text (adapting light-designed HTML while leaving images untouched), with a per-message "Show original colours" toggle in the reader toolbar and an Appearance setting.
- Windows-only backend APIs (attachment scanning, BIMI DNS and WinRT toasts) are gated behind `cfg(windows)` with portable fallbacks, and CI now checks the Rust backend on macOS and Linux.
- The release workflow now also builds Linux `.AppImage` (signed for the updater) and `.deb` packages on Ubuntu 22.04 and attaches them alongside the Windows installer in the same draft release (Part of #136).
- The message list is now virtualised: only the rows near the viewport are in the DOM, so very large folders no longer grow it without bound (#122).
- Internal: `MessageList`, `MessageRow` and `MessageListBar` now use the keyed message catalogue (`src/lib/i18n/`), and the legacy `tr()` helper has been removed and guarded against regression (completes #124).

### Fixed

- Applying a rule to existing messages now pluralises the moved count properly in Spanish ("1 movido" instead of "1 movidos").
- Undoing a pending send after its composer closed now reopens the composer in its original mode (inline when the reader still shows that message, falling back to the modal when the inline host is gone).
- Loading more messages after a merged background refresh now continues from the updated page boundary in both single-folder and unified views without skipping or duplicating messages.
- An in-flight folder load that settles after an account is removed no longer writes stale folder, loading, or error state back for the removed account.
- Capped server searches (`complete: false`) now show a notice in the message list header reporting the loaded and minimum matched counts and prompting the user to narrow the search.
- A connection drop while removing the previous copy of a saved draft now retries cleanup on a fresh session and always returns the newly saved draft instead of causing a duplicate on retry.
- Removing an account now immediately clears its in-memory notification targets, rule run locks, and folder cache, and prevents removed-account header-index reads even when deleting the cache file is deferred until the next start.
- Removing an account while a reply was open inline no longer leaves the inline composer flag set without a draft.
- The theme swatches in Settings → Appearance are now miniature windows in each theme's own colours, so Light and Brisa no longer look the same.
- Desktop notifications showed an empty square next to “Mindy” in their header; they now show the Mindy symbol, with a navy M in the light Windows theme and a white M in the dark one, and switch when the Windows theme changes.
- With several messages selected and none open, Delete (and the other keyboard actions: read, star, archive, move) did nothing; they now act on the whole selection.
- Shift+Up and Shift+Down only moved the cursor; they now extend the selection, as Shift+click does.
- With no message open, the reader's top edge now works as a title bar (drag, double-click to maximize), and its keyboard hints keep a margin and wrap as whole shortcuts.
- In a narrow window the reader toolbar no longer slides under the window controls: Reply all, Forward and Archive move into More actions.
- Newsletter preview text hidden with `overflow`, `opacity` or `visibility` (for example in LinkedIn mail) showed down the left edge one letter per line; those properties are now kept, with safe values only.
- Removing an account now also clears its watcher errors and its folder loading and error state, so a removed account no longer leaves a stale warning or spinner state behind.
- The virtual message list drops its measured row heights when the theme, density or list width changes, so the scroll height stays correct; the keyboard and global Move to menus anchor to their row even when it is scrolled out of view (the list reveals it first); and a drag keeps its pointer capture on the list while rows scroll in and out of the window.

## [1.0.0] - 2026-12-12

First stable release.

### Highlights

- **Redesigned in a native Windows 11 style**, with a clearer text hierarchy, AA contrast in both themes and a theme picker that includes the new **Brisa** theme.
- **Safer by default:** confirmation before permanent deletes, warnings for deceptive links, safer attachments and no remote images in Junk.
- **Manage everything in the app:** accounts, folders, special-folder mapping, rules and signatures.
- **Drag and drop** messages onto folders, including folders of another account.

### Mail & folders

- **Reply inside the reader:** Reply, Reply all and Forward open an inline composer; Open in window moves the draft without losing anything.
- **Message list:** title and search in one header, compact filters, selection actions in the header, and a spinning refresh button instead of a "Syncing" banner.
- **Account chip** in unified views (All inboxes, Unread, Flagged, search) so you can tell which account a message belongs to.
- **Previews for every message type** (HTML-only, multipart, base64 and quoted-printable, other charsets), shown as safe text.
- **Newsletters look closer to other clients:** more safe CSS is supported, tables keep their columns and the reader uses the full pane width.
- **Folder management:** New folder, New subfolder, Rename, Move, Mark all as read, Empty Trash/Junk and Delete, from the right-click menu or the ⋯ button.
- **Special folders** (Trash, Junk, Drafts, Sent, Archive) are recognized in many languages and provider naming styles, can be mapped per account, and Mindy asks when it cannot tell.
- **Drag and drop** messages to folders, including across accounts, with visible drag feedback and a highlighted drop target.
- **Report spam / Not spam:** moves a message to Junk or back to the Inbox, sets or clears the junk flags when the server allows it, and marks spam as read.
- **Rules** applied by Mindy.
- **Signatures and identities** redesigned; signature images are embedded inline.
- Composer with account and identity combined in From, Attach in the toolbar and undo send with a 5-second countdown. A visible **Open** button on each attachment.

### Accounts

- **Settings → Accounts:** edit name, server, port, security, username and password; delete; and reorder accounts (the order is used in the sidebar, unified lists and pickers).
- **Server autodiscovery** when adding an account: host, port, security and username are filled in from the email address.
- **Sender brand logos** (BIMI and site icon) looked up once per organisational domain, cached, with initials as fallback; only for messages the server verified; can be turned off in Privacy. No Gravatar.

### Security & privacy

- **Server certificates** are verified with the Windows certificate store, so mail servers behind corporate or antivirus certificates installed in Windows work; there is no "trust anyway" option and hostnames are always checked.
- **Confirmation before any permanent delete:** deleting inside Trash, emptying Trash and Shift+Delete.
- **Deceptive link warning:** Mindy warns before opening a link whose visible address differs from its real destination or points to an IP address, and names the real host.
- **Safe attachments:** hidden direction and format characters are removed from file names, reserved Windows device names are renamed, saved files are marked as downloaded from the internet, and risky types (such as .exe, .scr, .js, .vbs, .lnk, .bat, .ps1, .msi, .iso, and double extensions) ask for confirmation.
- **Windows security scanning:** saving an attachment goes through the Windows Attachment Manager, so your antivirus and Windows policy can block it. A blocked file is not kept and Mindy tells you.
- **No remote images in Junk**, even for trusted senders.
- The trusted senders list is searchable and compact, with undo and Remove all.
- **Sender verification is decided once, when a folder is listed:** a message counts as verified only when your own mail server vouched for it with `dmarc=pass` for the sender's domain (not in Junk). Mindy learns which server name to believe for each account instead of trusting any `Authentication-Results` header, so a header written by a sender cannot unlock remote images for a trusted address or show a brand logo. Without a learned server name nothing is treated as verified. The limit of this rule is documented in `docs/SECURITY.md`.
- **Exported `.eml` files** go through Windows security scanning like saved attachments.
- Signature images are downloaded over HTTPS only, through the same vetted fetcher as brand logos and autodiscovery.
- The documentation now has one list of every network destination Mindy contacts (`docs/SECURITY.md`).

### Appearance

- **Theme system** with swatches in Settings → Appearance and the new **Brisa** theme; the light theme uses white and neutral surfaces.
- Sidebar with Compose on top, Favorites, and each account with its folders; it becomes an icon rail below 1150 px. Long folder names show a tooltip.
- Themed dropdowns everywhere, a crisper multi-size app icon that reads on dark taskbars, and Language moved into General.

### Notifications

- Windows-style toasts with the sender's avatar, the account as a secondary line, grouped notifications and **Reply**, **Flag** and **Delete** buttons.

### Reliability

- **Clearer errors:** failures are reported with specific, localized messages (the server is not answering, the folder changed, certificate or sign-in problems) instead of generic text, and moves between accounts, rules and signature images explain why something was skipped.
- **Answered state:** replying to a message marks the original as answered on the server after the send succeeds, and tells you if that could not be stored.
- **Trusted senders:** removing several senders at once is a single, all-or-nothing change.

### Fixed

- **Deleted mail is no longer lost silently:** earlier versions could permanently delete mail when no Trash folder was detected. Mindy now moves mail to a known Trash or asks you to choose one.
- The reader no longer breaks table columns into one letter per line.
- Message previews no longer show raw HTML entities or invisible filler characters, and appear consistently.
- Composer pickers and toolbar colors follow the theme.

### Under the hood

- One identity for every message (account, folder, UIDVALIDITY and UID) is required by every read and action, so a stale list can never act on another message.
- The interface and the backend share a checked command contract; the architecture document's command table is verified against it.
- CI and the release workflow run the same strict gates (formatting, lints as errors, ESLint, tests, `cargo deny` for advisories, licenses and duplicate crates), and a release build now fails when the tag, the versions, the changelog date or the updater configuration do not match.

### Known limitations

- Rules run only while Mindy is open.
- Calendar and contacts for Gmail OAuth accounts are not available yet.
- A mail server that adds no `Authentication-Results` header never gets verified senders, so no brand logos and no automatic remote images for trusted senders on that account.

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

[Unreleased]: https://github.com/xmasdv/mindy/compare/v1.0.0...HEAD
[1.0.0]: https://github.com/xmasdv/mindy/releases/tag/v1.0.0
[0.1.5]: https://github.com/xmasdv/mindy/releases/tag/v0.1.5
[0.1.4]: https://github.com/xmasdv/mindy/releases/tag/v0.1.4
[0.1.3]: https://github.com/xmasdv/mindy/releases/tag/v0.1.3
[0.1.2]: https://github.com/xmasdv/mindy/releases/tag/v0.1.2
[0.1.1]: https://github.com/xmasdv/mindy/releases/tag/v0.1.1
[0.1.0]: https://github.com/xmasdv/mindy/releases/tag/v0.1.0
