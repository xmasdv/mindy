# Mindy

Mindy is a fast, open-source desktop email client for independent professionals who juggle several accounts. It is built in Rust with [Tauri 2](https://tauri.app) and a Svelte interface.

> **Status: early MVP preview.** Unsigned Windows builds only. Expect rough edges.

## How Mindy works

Mindy is **always online**. It talks to your mail server over IMAP for every operation and never stores your messages on disk:

- Folders, message lists, and messages are fetched from the server on demand and kept only in memory while the app runs.
- Recipient suggestions in To, Cc and Bcc use addresses from messages loaded for the selected account during this session only. Type a name or address, use the arrow keys and Enter or click a suggestion; Escape dismisses it. Manual comma-separated addresses still work.
- Sending uses your provider's SMTP server. The composer is rich text (HTML plus a plain-text alternative), supports several saved HTML signatures with a default per account, and attaches files (up to 25 MB per message); forwards include the original attachments.
- Send waits five seconds before contacting SMTP. Choose **Undo send** or close the composer during that delay to cancel and keep editing; closing the app during the delay loses the memory-only message. Once dispatch begins it cannot be undone. If sending reports an error, delivery may still have succeeded: check Sent before explicitly choosing to send again, to avoid duplicates.
- Passwords and OAuth tokens live in the operating system's credential store (Windows Credential Manager, macOS Keychain, Secret Service on Linux), never in plain files.
- Account settings, user-configured sender identities, and signatures are saved locally. Recipient suggestions and messages are not cached on disk; attachments and original messages are written only when you choose a destination.

## Supported accounts

| Provider | Sign-in |
|---|---|
| Any IMAP/SMTP provider | Email address and password (or app password) |
| Gmail | Google sign-in (OAuth 2.0) |

Gmail OAuth currently runs in Google's testing mode: access is limited to registered test users and sign-ins expire after seven days until the app completes Google verification.

## Unified inbox and notifications

- **All inboxes** (shown with two or more accounts) merges every account's INBOX, newest first. An account that is offline is reported without hiding the others.
- Select messages with the checkboxes, Ctrl-click, or Shift-click; use the selection toolbar to mark them read or unread, or move them to a folder. Dragging selected messages to a folder also moves them. Moves are limited to one account and require server MOVE or UIDPLUS support.
- Use an account's options menu to create a folder, or a folder's options button to rename or delete it on that account's server. Enter the full mailbox path, using the server's own hierarchy delimiter for nested folders. INBOX and server-designated special-use folders are protected. Deleting a folder requires confirmation and can permanently remove its contents; check the server before retrying if a connection is lost during an operation.
- Unread counts come straight from the server (IMAP STATUS) and show next to each folder.
- While Mindy runs, each account keeps one extra connection open (IMAP IDLE) to learn about new mail immediately and show a desktop notification. Notifications can be switched off in the sidebar; the only thing saved is that on/off choice.

## Print and export

In an open message, choose **Print / Save PDF** to open the system print dialog, where you can select a printer or a PDF destination. Printing uses a separate message view with remote content blocked, even for trusted senders. Choose **Export .eml** and a destination to save the original server bytes; cancelling saves nothing.

## Sender identities

In **Settings → Sender identities**, choose an account and add, edit, or delete an alias with a display name, sender address, and optional Reply-To address. Only values you enter are saved. Your provider must permit sending from the alias. In the composer, select the identity under **Identity**; **Account default** uses the account's original sender. Changing accounts resets the identity selection. Replies and forwards can also use an alias, while SMTP sign-in and server settings remain those of the selected account.

## Privacy and safety

- HTML email is sanitized and displayed without scripts.
- Remote images and other remote content are blocked. Show images for one message, or always for a sender you trust (Settings > Privacy).
- Mindy sends no telemetry.

## Keyboard shortcuts

Thunderbird-style; press `?` or `Ctrl+/` in the app for the full list.

| Keys | Action |
|---|---|
| `Ctrl+N` / `Ctrl+M` | New message |
| `Ctrl+R` / `Ctrl+Shift+R` / `Ctrl+L` | Reply / reply all / forward |
| `Ctrl+K` / `Ctrl+F` | Search |
| `Ctrl+Enter` | Send (composer) |
| `Esc` | Close message, composer, or dialog |
| `M` / `S` / `Delete` | Toggle read / toggle star / delete |
| `F5` / `Ctrl+T` | Get messages |
| `↑` `↓` or `J` `K`, `Enter` | Move in the list, open |

Single-letter keys are off while typing or when a dialog is open.

## Language

Mindy defaults to Español (Latinoamérica). On the welcome screen or in Settings → Language, choose English or Español (Latinoamérica); the change takes effect immediately. The desktop app saves the preference in its settings; browser preview uses local storage. If storage is unavailable, the selection lasts for the current session.

## Themes

Light, Dark, or System (follows Windows; the default). Choose in Settings (gear in the sidebar). Message HTML always renders on a white sheet so it stays readable in both themes.

## Development

Requirements: Rust (stable), Node.js 20+, and the [Tauri prerequisites](https://tauri.app/start/prerequisites/) for your platform.

```sh
npm install
npm run tauri dev      # run the app in development mode
cargo test --manifest-path src-tauri/Cargo.toml   # run backend tests
npm run tauri build    # build an installer
```

To enable Gmail sign-in, create a Google Cloud OAuth client of type **Desktop app** with the Gmail API enabled and the `https://mail.google.com/` scope, then provide its credentials at build or run time:

```sh
MINDY_GOOGLE_CLIENT_ID=... MINDY_GOOGLE_CLIENT_SECRET=... npm run tauri dev
```

## Project documents

| Document | Purpose |
|---|---|
| [Design](DESIGN.md) | Visual identity, color, layout, and accessibility. |
| [Product](docs/PRODUCT.md) | Users, jobs, and scope. |
| [Security](docs/SECURITY.md) | Threat model and vulnerability reporting. |
| [Contributing](CONTRIBUTING.md) | How to propose and contribute work. |

The previous Thunderbird-based prototype is archived at the `archive/thunderbird-fork` tag.

## License

Mindy is licensed under the [Mozilla Public License 2.0](LICENSE).
