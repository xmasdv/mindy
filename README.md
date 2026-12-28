<div align="center">

# Mindy

**A fast, private, always-online desktop email client for people who juggle several accounts.**

Built with Rust, [Tauri 2](https://tauri.app) and [Svelte 5](https://svelte.dev). Open source under the MIT License.

[![CI](https://github.com/xmasdv/mindy/actions/workflows/ci.yml/badge.svg)](https://github.com/xmasdv/mindy/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Version: 1.7.1](https://img.shields.io/badge/version-1.7.1-green.svg)](CHANGELOG.md)
[![Rust](https://img.shields.io/badge/rust-stable-b7410e.svg?logo=rust)](https://www.rust-lang.org)
[![Tauri 2](https://img.shields.io/badge/tauri-2-24c8db.svg?logo=tauri)](https://tauri.app)
[![Svelte 5](https://img.shields.io/badge/svelte-5-ff3e00.svg?logo=svelte)](https://svelte.dev)
[![PRs welcome](https://img.shields.io/badge/PRs-welcome-brightgreen.svg)](CONTRIBUTING.md)

[Website](https://mindy.email/) · [Download](https://mindy.email/download) · [Features](https://mindy.email/features) · [User guide](docs/USER_GUIDE.md) · [Architecture](docs/ARCHITECTURE.md) · [Roadmap](docs/ROADMAP.md) · [Contribute](CONTRIBUTING.md)

</div>

> **Status: 1.7.1, stable release.** Official builds include Windows installers (not yet code-signed), Linux `.deb` / `.AppImage` packages, and a universal macOS `.dmg` plus signed updater `.app.tar.gz` (ad-hoc signed). Please [report problems](https://github.com/xmasdv/mindy/issues/new/choose).

## Why Mindy

- **Always online, almost nothing stored locally.** Every mailbox operation goes straight to your IMAP server. Message bodies and attachments are held in memory only and are gone when you quit. The one exception is an optional, encrypted local *index of headers* (sender, subject, date, flags and a short preview) so lists open instantly and then sync with the server; you can turn it off and erase it in Settings → Privacy and security. There is no local mail database of bodies to leak, sync, or corrupt.
- **Private by default.** Mail HTML is sanitized in Rust and rendered without scripts. Remote images and other remote content are blocked until you approve them. No telemetry.
- **Several accounts, one window.** Per-account folder trees (with manual sidebar collapse/expand at any width via the sidebar footer button or <kbd>Ctrl</kbd>+<kbd>\</kbd>, persisted across restarts), a **Contacts** window (<kbd>Ctrl</kbd>+<kbd>K</kbd>) next to Compose, a unified "All inboxes" view, unread badges and desktop notifications.
- **Familiar and fast.** Keyboard shortcuts for every common action, Light, Dark, System, Brisa, Aire and Cristal themes (with dark-mode message rendering), English and Latin American Spanish.
- **Open.** MIT-licensed, small codebase, a documented architecture and a welcoming contribution process.

## Screenshots

![Mindy inbox in light mode](site/shots/inbox-en-light.webp)

Explore more screenshots (light and dark themes, conversations, composer, contacts, and settings) on the [Mindy features page](https://mindy.email/features).

## Features

Everything below is implemented in the code today. See the [user guide](docs/USER_GUIDE.md) for step-by-step instructions.

| Area | What you get |
|---|---|
| Accounts | Any IMAP/SMTP provider with password or app password (with built-in app-password steps and provider links for Gmail, iCloud, Yahoo and Fastmail), plus **Sign in with Google** for Gmail and **Sign in with Microsoft** for personal Outlook.com, Hotmail, Live, and Microsoft 365 work and school accounts (OAuth 2.0 with PKCE, XOAUTH2, shown when configured in the build). Server autodiscovery when adding an account; edit, delete and drag-to-reorder accounts with live preview in Settings → Accounts. |
| Navigation | Folder tree per account (clicking a collapsed account expands it and opens its Inbox in one click; clicking an open account collapses it; collapse or expand the sidebar manually at any width via the sidebar footer button or <kbd>Ctrl</kbd>+<kbd>\</kbd>, persisted across restarts), a **Contacts** window button (<kbd>Ctrl</kbd>+<kbd>K</kbd>) next to Compose, unread counts from the server, and unified views (All inboxes, Unread, Flagged, search across accounts) with an account chip on each message. |
| Folders | Create, rename, move, delete and empty folders from the right-click menu. Trash, Junk, Drafts, Sent and Archive are recognized in many languages, can be mapped per account, and Mindy asks when it cannot tell. |
| Notifications | Windows toasts for new INBOX mail via IMAP IDLE, with sender avatar, grouping and Reply, Flag and Delete buttons. |
| Reading | Paged list (newest first), previews for every message, server-side search, optional **Conversations** (off by default; **Settings → Reading → Group messages into conversations**; Gmail `X-GM-THRID`, other servers `References`/`In-Reply-To`, never subject; folder-scoped actions across all conversation messages in that folder; includes Sent replies; earlier messages downloaded only on expand), double-click to open a message in a standalone window, sanitized HTML reader that uses the full pane width with an adaptive toolbar (folding extra actions into `⋮` as the window narrows), dark-mode message rendering in dark themes (with a per-message **Show original colours** toggle), inline `.ics` calendar invitations with one-click iMIP **Accept / Maybe / Decline** replies, and reply inside the reader. |
| Newsletters | A strict allowlist keeps safe layout CSS (selectors, spacing, colors, borders, tables) while stripping anything that could fetch or run code. |
| Remote images | Blocked by default, and never loaded in Junk. Show them for one message or always for a trusted sender (Settings → Privacy and security). When a message contains tracking pixels (1×1, hidden, or from a bundled offline list), the reader shows a discreet count and keeps those trackers blocked even when images are shown. |
| Link safety | Warns before opening a link whose visible address differs from its real destination, naming the real host. |
| Sender authenticity | Shows whether the receiving server confirmed the sender (verified check with domain tooltip, calm unverified warning, **via** label when authenticated for another domain, and display-name spoof warning) with zero network lookups, plus an optional discreet Inbox list marker (Settings → Privacy and security). Never shown in Junk. |
| Writing | Rich-text composer sent as HTML plus a plain-text alternative. Reply, reply all, forward (forwards carry original attachments). Server-saved drafts. Forgotten-attachment detector (checks non-quoted text locally in English and Spanish before sending with zero attachments; toggle in Settings → Composing). |
| Attachments | Attach files with a picker or drag and drop, up to 25 MB per message. Opening or saving cleans unsafe filenames and checks dangerous extensions across all platforms (including Linux and macOS); on Windows, opening runs an in-memory **AMSI** content scan before writing to disk and marks files with Mark-of-the-Web. |
| Signatures and identities | Several named **Visual / HTML** signatures with embedded inline images (including local **Insert image from file** and **Replace from file** in HTML mode), a default per account, and sender aliases with optional Reply-To. |
| Undo send | Pressing Send closes the composer immediately and sends in the background after five seconds with an **Undo** pill (closing the composer does not cancel a pending send). |
| Recipient suggestions | To, Cc and Bcc suggest your contacts first, then addresses from messages loaded this session (memory only). |
| Contacts | A local address book, encrypted with its own key and erasable: saved contact names and initials replace raw sender display names in message lists, search results, and the reader (updating live on save); search; a card from any name with Write, Call, Teams or Meet video and WhatsApp links (and matching-name offers to add a new address to an existing contact); favorites; several emails and phones; groups; photos; import from vCard 2.1/3.0/4.0 and Google or Outlook CSV files after a preview; vCard 3.0 and 4.0 export (with a confirmation warning that exported `.vcf` files are unencrypted plain text). After a reply, Mindy can offer to add the people it wrote to (off by default). |
| Triage | Flags, quick hover **Star** and **Delete** row actions, mouse and keyboard multi-select (`Shift+Up` / `Shift+Down`, with `Delete`, read, star, archive and move shortcuts acting on the whole selection even with no message open), move, drag and drop to folders (also across accounts), archive, **Report spam / Not spam**, delete (to Trash; permanent deletes always ask for confirmation), and session-only **Undo** (`Ctrl+Z`) for moves, archive, junk and Trash deletes. |
| Subscriptions & cleanup | **Subscriptions** view grouping mailing lists by `List-Id` or sender sorted by volume, **Unsubscribe** in the reader (RFC 8058 one-click HTTPS POST for verified non-Junk senders, `mailto:`, or confirmed link), **Block sender** (deduplicated Junk rule), and server-backed **Delete all / Move all from this sender** with a **Keep only the latest** option. |
| Command palette | Fuzzy keyboard launcher (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd>) to jump to any account or folder, move selected messages, open Compose/Contacts/Settings, switch themes, and run common mail actions—100% locally in memory. |
| Rules | Message rules applied by Mindy while it is open; drag-to-reorder with live preview in Settings → Rules. |
| Sender logos | Brand logos (BIMI and site icon) cached per domain, with initials as fallback; can be turned off. |
| Print and export | Print or save as PDF (<kbd>Ctrl</kbd>+<kbd>P</kbd>, reader toolbar, or right-click menu; remote content always blocked), export the original message as `.eml` (toolbar or right-click menu), open local `.eml` files in a standalone read-only sanitized reader, and open `mailto:` links directly in a pre-filled compose window. |
| Appearance | **Light**, **Dark**, **System**, **Brisa**, **Aire** (light with rounded floating cards) and **Cristal** (translucent Windows 11 Mica backdrop following system light/dark, with solid fallback), plus dark-mode message rendering. |
| Language | English and Español (Latinoamérica), switchable live. |
| Shortcuts | Several keyboard presets. Press <kbd>?</kbd> in the app. |
| Connection resilience | Shared-host connection pacing, staggered wake reconnects, automatic OAuth token recovery after sleep/hibernation, and a calm **provider rate-limit banner** with a live retry countdown when Gmail, Outlook.com, or shared hosting throttles IMAP. |
| Updates | Signed updater: official releases check for new versions and show a persistent **Update available** notice in the title bar (plus one toast per version); updates install only after you confirm. Builds without a trusted public key and HTTPS endpoint have no update source. |

Planned, **not** implemented yet: Google Calendar, syncing contacts with Google and Microsoft, code-signed (Authenticode) installers. See the [roadmap](docs/ROADMAP.md).

## Server drafts

While you write, Mindy saves the message to the account's **Drafts** folder on the IMAP server a few seconds after you stop typing, and again when you close the composer. Nothing is kept on this computer.

- **Folder:** Mindy resolves the Drafts folder in order: your own mapping in **Special folders**, then the server's SPECIAL-USE `\Drafts` attribute, then localized Drafts folder name matching (such as *Borradores* or *Entwürfe*). If none matches, Mindy prompts you to choose it in **Special folders**; if you cancel, saving is cancelled and the composer stays open.
- **Replacing:** each save appends the new copy first. Only after the server confirms it, the previous copy is removed by its UID (`UID STORE \Deleted` + `UID EXPUNGE`). That needs the UIDPLUS extension; without it Mindy keeps the earlier copies (and tells you once) rather than risk a mailbox-wide `EXPUNGE`. A failed save leaves the previous draft untouched, and saves are never retried automatically.
- **Identity of a draft:** Mindy remembers each saved draft as account + folder + UID + UIDVALIDITY, taken from the server's `APPENDUID` answer or, without it, from a search that must match exactly one DRAFT-flagged message by Message-ID; if that is not certain the previous copy is kept. A draft is deleted only for the same account, in that account's Drafts folder, while UIDVALIDITY is unchanged. Changing the sender account leaves the old account's draft untouched and starts a new draft for the new account.
- **Resume:** open a message in the Drafts folder to continue it in the composer, with its recipients (including Bcc), subject, formatted body and sender identity. Remote images stay blocked, as in the reader, and saving is paused until you show them (**Show images**) or choose **Remove images and continue**. Attachments are re-read from the draft on the server, like forwarded attachments.
- **Sending** removes the draft after the server accepted the message. **Discard** asks for confirmation and deletes the saved draft.
- **Limitations:** recipients that are not valid addresses yet are not stored in the draft. The sender identity is recorded in an `X-Mindy-Identity` header that only Mindy reads. If the server does not let Mindy find the new copy again, the previous copy is kept. Closing the whole app mid-edit saves nothing beyond the last autosave.

## Install

1. Download from [mindy.email/download](https://mindy.email/download) or the [GitHub Releases page](https://github.com/xmasdv/mindy/releases).
2. **Windows (10/11, 64-bit):** download `Mindy_*_x64-setup.exe` (requires the WebView2 runtime, which Windows 11 includes and the installer fetches on Windows 10 if missing). Run it — the installer is **unsigned**, so Windows SmartScreen may show "Windows protected your PC". Choose **More info → Run anyway** only if you downloaded the file from this repository's Releases page. Code signing is on the [roadmap](docs/ROADMAP.md).
3. **Linux (x86_64):** download either `Mindy_*_amd64.deb` (Debian/Ubuntu) or `Mindy_*_amd64.AppImage`.
   - **Runtime dependencies:** both packages require **WebKitGTK 4.1** (`libwebkit2gtk-4.1-0`) and a running Secret Service keyring (such as GNOME Keyring or KWallet) for stored credentials; the `.deb` declares its runtime dependencies for `apt`, while the `.AppImage` additionally requires **FUSE 2** (`libfuse2`).
4. **macOS (Apple Silicon & Intel, universal):** download `Mindy_*_universal.dmg`, open it, and drag **Mindy** to **Applications**.
   - **First launch (unsigned):** the `.dmg` is ad-hoc signed without an Apple Developer certificate, so Gatekeeper blocks the first launch. Open Mindy once and click **Done** on the warning (not **Move to Trash**), then open **System Settings → Privacy & Security** and click **Open Anyway**, or remove the quarantine attribute in Terminal:
     ```sh
     xattr -dr com.apple.quarantine /Applications/Mindy.app
     ```

Releases are built by [GitHub Actions](.github/workflows/release.yml) from a tagged commit and published by the maintainer after review; see [docs/RELEASING.md](docs/RELEASING.md).

Official builds include **Sign in with Google**. Until Google finishes reviewing Mindy (submitted in December 2026), the first sign-in shows Google's "Google hasn't verified this app" notice: choose **Advanced → Go to Mindy (unsafe)** to continue, and at most 100 Google accounts can sign in before the review is approved. Mindy has no server: mail goes only between your computer and Google ([privacy policy](https://mindy.email/privacy)). IMAP/SMTP password and app-password accounts work everywhere.

## Build from source

### Prerequisites (all platforms)

- [Rust](https://rustup.rs) (stable toolchain)
- [Node.js](https://nodejs.org) 20 or newer (CI uses 22) and npm
- Git

### Windows

1. Install **Visual Studio 2022 Build Tools** with the **Desktop development with C++** workload (MSVC v143 toolset and a Windows 10/11 SDK).
2. Ensure the WebView2 runtime is installed (included in Windows 11).
3. Run cargo and Tauri **through the MSVC environment**. Git Bash ships a coreutils `link` that shadows the MSVC linker and breaks Rust builds. Use PowerShell (or the *Developer PowerShell for VS 2022*), or load `vcvars64.bat` from your Visual Studio 2022 Build Tools in the shell before running `npm run tauri dev` or `npm run tauri build`.

### macOS

Install the Xcode Command Line Tools (`xcode-select --install`), then follow the [Tauri macOS prerequisites](https://tauri.app/start/prerequisites/#macos). The credential store is the macOS Keychain. The base config sets `nsis` as the default bundle target and [`src-tauri/tauri.macos.conf.json`](src-tauri/tauri.macos.conf.json) configures ad-hoc signing (`signingIdentity: "-"`), native overlay traffic-light window controls (`titleBarStyle: "Overlay"`, `hiddenTitle: true`), and a Dock unread count badge; use `npm run tauri dev` or pass a bundle target such as `npm run tauri build -- --bundles app,dmg`.

### Linux

Install the [Tauri Linux prerequisites](https://tauri.app/start/prerequisites/#linux). On Debian/Ubuntu these are typically:

```sh
sudo apt install build-essential curl wget file pkg-config libssl-dev libdbus-1-dev \
  libwebkit2gtk-4.1-dev libxdo-dev libayatana-appindicator3-dev librsvg2-dev
```

Credentials use the Secret Service API, so a provider such as GNOME Keyring or KWallet must be running. Pass a bundle target, for example `npm run tauri build -- --bundles deb`. Linux builds are not tested by the maintainers; reports and fixes are welcome.

### Run, test, build

```sh
npm install
npm run tauri dev                                   # desktop app with hot reload
npm run dev                                         # UI only in a browser, with a mock backend
npm test                                            # frontend unit tests (Vitest)
npm run check                                       # Svelte and TypeScript checks
npm run lint                                        # ESLint (no warnings allowed)
npm run build                                       # production frontend build
cargo fmt --check --manifest-path src-tauri/Cargo.toml                                   # Rust formatting
cargo clippy --locked --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings  # Rust lints
cargo test --locked --manifest-path src-tauri/Cargo.toml                                 # backend tests
npm run tauri build                                 # installer (NSIS on Windows)
```

### Enabling Google sign-in in your own build

Create a Google Cloud OAuth client of type **Desktop app** with the Gmail API enabled and the `https://mail.google.com/` scope, then provide its credentials at build or run time:

```sh
MINDY_GOOGLE_CLIENT_ID=... MINDY_GOOGLE_CLIENT_SECRET=... npm run tauri dev
```

Without them Mindy offers password sign-in only. A desktop-app client secret is not confidential under Google's model; never reuse one that protects anything else.

## Privacy model

Mindy's core promise is that your mail lives on your server, not on your disk. The only mail data it writes is the optional header index described below, which you can erase or turn off at any time.

| Data | Where it lives |
|---|---|
| Message bodies, attachments, folder lists, search results, recipient suggestions from this session | **Memory only.** Gone when the app exits. |
| Address book: contacts, groups, favorites, notes and recipient counts (while counting is on), and one photo per contact | Encrypted in `contacts/` in the app data directory: `book.bin` and one `.bin` file per photo, with its own key `contacts-key` in the OS credential store, separate from the header index key. Erasable in Settings → Privacy and security → Contacts (**Delete all contacts**). Nothing is uploaded. |
| Add-on-reply, counting switches, and `defaultCountry` | `contacts-settings.json` (no personal data) |
| Message **headers** (see below): sender, subject, date, read/starred/answered flags, a sender-verified flag, a ≤ 200-character plain-text preview, Message-ID, In-Reply-To, References, List-Id, List-Unsubscribe (and its One-Click flag), IMAP keywords and Gmail label names, and the sender state (no recipients, no sizes) | **Encrypted local index** (on by default): `cache/<account id>.bin` in the app data directory, newest 2,000 messages per folder. Encryption key in the OS credential store. Off and erasable in Settings → Privacy and security. |
| Passwords, app passwords, OAuth refresh tokens | **OS credential store:** Windows Credential Manager, macOS Keychain, Secret Service on Linux. Never plain files. |
| Account settings (server, port, security, username, display name, order, special-folder mapping) | `accounts.json` in the app config directory |
| Trusted senders (email addresses) | `trusted_senders.json` |
| Message rules | `rules.json` |
| Signatures and per-account defaults | `signatures.json` |
| Sender identities | `identities.json` |
| Notifications on/off | `notifications.json` |
| Keep Mindy in the tray when closed (`keepInTray`) and conversation grouping (`conversations`) | `general.json` ("Start with Windows" is the OS autostart entry, not a Mindy file) |
| Window size, position, and pane widths | `window-placement.json` in the app config directory |
| Diagnostic log (closed-set diagnostics with no hostnames; 512 KiB each, 1 MiB total) | `mindy.log` / `mindy.log.1` in the app log directory |
| Language | `language.json` (desktop) or browser local storage (UI preview) |
| Theme | Webview `localStorage` |
| Attachments, exported `.eml`, PDFs, exported vCard (`.vcf`, plain text) | Written only where you choose in a save dialog |
| Header index on/off | `cache-settings.json` in the app data directory |
| Sender brand logos (encrypted index and images; erasable in Settings → Privacy and security) and their on/off setting | `%LOCALAPPDATA%\app.mindy.mail\logos\`, `brand_logos.json` |

### Local header index

To open folders without waiting for the server, Mindy keeps an index of **headers only**, one file per account. Per folder it stores the UIDVALIDITY and the highest UID and MODSEQ seen, plus for each of the newest 2,000 messages **exactly**: UID, sender, subject, date, the read/starred/answered flags, the sender-verified flag, the short preview, the threading and list headers (Message-ID, In-Reply-To, the last ten References, List-Id, List-Unsubscribe and whether it is One-Click), the custom IMAP keywords and Gmail label names (at most 16) and the sender state. It never stores recipients, sizes, message bodies, HTML, attachment contents or attachment names, nor whether a message has attachments. A List-Unsubscribe value can contain a per-recipient token; it is encrypted with the rest of the index and erased with it.

- **Encryption:** AES-256-GCM with a random 32-byte key kept in the OS credential store (service `app.mindy.mail`, entry `cache-key`). A fresh random nonce is used for every write and the account id is authenticated with the data. Files are replaced atomically.
- **Self-healing:** a file that is corrupt, tampered with, encrypted with another key, or a folder whose UIDVALIDITY changed is discarded and rebuilt from the server.
- **Sync:** opening a folder shows the index at once ("Syncing…"), then asks the server only for the newest messages (at most 200 per sync) above the highest cached UID, refreshes flags (CONDSTORE `CHANGEDSINCE` when available) and drops messages the server no longer has. The server remains the source of truth. Cached rows with a `uidValidity` can be opened and deleted immediately (guarded by `select_bound` / `stale_folder` rollback if the folder changed on the server); other mutations wait until the server list replaces them. If the server cannot be reached the cached rows stay visible with an error and a Retry.
- **One writer:** Mindy is single-instance (`tauri-plugin-single-instance`): launching it again brings the running window forward (a `--minimized` login launch stays quiet) and the second process exits, so only one process ever writes the index.
- **Control:** Settings → Privacy and security has a switch (**Keep an encrypted local index of headers**, on by default) and **Erase local index**. Turning it off deletes every file and stops all writing: the setting is persisted and re-checked under a lock before every write, so nothing is written after it returns, even by a second running instance. Removing an account deletes its file; if that fails, Mindy tells you, records the file and retries (and logs failures) at the next start.
- **Limits:** the index protects against casual reading of files, not against malware running as your user that can also read your credential store. Use full-disk encryption for stronger protection of a lost device.

### Address book

The address book keeps the people you add (names, emails, phones, notes, favorites and groups) in one encrypted file, `contacts/book.bin`, and each contact photo in its own encrypted file. It has its own key in the OS credential store (`contacts-key`), so erasing it never touches the header index, and erasing the header index never touches it. **Settings → Privacy and security → Contacts → Delete all contacts** removes the files and the key; a copy of the files without the key cannot be read. An export to vCard (`.vcf`) is a plain-text file, so keep it as carefully as the contacts themselves. Counting how often you write to people, which ranks suggestions, can be turned off, and turning it off clears the counts.

Mindy sends no telemetry. Besides your own mail servers it contacts only the hosts in the canonical list of [network destinations](docs/SECURITY.md#network-destinations) (Google and Microsoft sign-in, account autodiscovery, brand-logo and BIMI lookups, signature images, approved remote images and the updater), each with its guard. The full threat model is in [docs/SECURITY.md](docs/SECURITY.md); to report a vulnerability privately, read [SECURITY.md](SECURITY.md).

## Documentation

| Document | Purpose |
|---|---|
| [User guide](docs/USER_GUIDE.md) | Every feature step by step, plus keyboard shortcuts |
| [Architecture](docs/ARCHITECTURE.md) | Frontend/backend split, module map, IPC command table, typed errors, session model, sanitizer, watchers, TLS, updater trust |
| [Translating](docs/TRANSLATING.md) | Add or improve a UI language |
| [Roadmap](docs/ROADMAP.md) | What is planned and what is not |
| [Product](docs/PRODUCT.md) | Users, scope and non-goals |
| [Security model](docs/SECURITY.md) | Threats, controls, the list of network destinations and invariants |
| [Open-source model](docs/OPEN_SOURCE.md) | Licensing and contribution terms |
| [Google OAuth](docs/GOOGLE_OAUTH.md) | Google Cloud OAuth setup and verification notes |
| [Website](docs/WEBSITE.md) | Public website (`mindy.email`) architecture, builds and publishing |
| [Releasing](docs/RELEASING.md) | Release workflow and updater trust |
| [Installer testing](docs/INSTALLER-TESTING.md) | Windows installer smoke check |
| [Design](DESIGN.md) | Visual identity and accessibility |
| [Brand manual](docs/brand/brand-manual.pdf) | Logo variants, colours and their use ([gallery](docs/brand/brand-gallery.html)) |
| [Changelog](CHANGELOG.md) | Notable changes |

## Contributing

Collaboration is very welcome, from typo fixes and translations to protocol edge cases and new providers. Start with [CONTRIBUTING.md](CONTRIBUTING.md), look for issues labeled [`good first issue`](https://github.com/xmasdv/mindy/labels/good%20first%20issue) or [`help wanted`](https://github.com/xmasdv/mindy/labels/help%20wanted), and read the [Code of Conduct](CODE_OF_CONDUCT.md). Security issues go through [SECURITY.md](SECURITY.md), never public issues.

## Acknowledgements

Mindy was built using [Gentle Shell](https://github.com/Gentleman-Programming/gentle-shell), an open-source development environment.

## License

Mindy is licensed under the [MIT License](LICENSE). Mindy is an independent project written from scratch. The Mindy name and logo are not covered by the license: forks are welcome under their own name.
