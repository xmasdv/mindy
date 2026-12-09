# Mindy Architecture

Mindy is a Tauri 2 desktop app: a Rust core talks to mail servers, and a Svelte 5 web UI renders the result.

## Process model

| Part | Role |
|---|---|
| Rust core (`src-tauri/`) | IMAP, SMTP, OAuth, keychain, sanitizing; owns all secrets and network access |
| Webview UI (`src/`) | Svelte 5 interface; no direct network access (CSP `connect-src` allows only IPC) |
| IPC | The UI calls Rust through Tauri commands; arguments are camelCase, errors arrive as readable strings |

## Module map

### Rust (`src-tauri/src/`)

| File | Responsibility |
|---|---|
| `lib.rs` | App setup, plugin and command registration |
| `commands.rs` | Tauri command handlers (the IPC surface) |
| `state.rs` | In-memory state: accounts, cached IMAP sessions, access tokens |
| `imap.rs` | IMAP client: folders, lists, fetch, search, flags, move, delete, append, STATUS, new-message envelopes |
| `unified.rs` | Unified inbox: pure merge of per-account pages and the per-account cursor |
| `watch.rs` | Background INBOX watchers (IMAP IDLE), backoff schedule, new-UID diff, `mail:*` events |
| `notifications.rs` | Desktop notification text and grouping; the on/off setting (`notifications.json`) |
| `smtp.rs` | SMTP sending and message building (MIME tree: mixed, alternative, related) |
| `compose.rs` | Outgoing helpers: HTML to plain text, `data:` images to `cid:` parts, attachment loading and the 25 MB limit |
| `signatures.rs` | `signatures.json` settings: signatures and default per account |
| `oauth.rs` | Google OAuth 2.0 PKCE loopback flow, XOAUTH2 strings |
| `keychain.rs` | OS credential store access |
| `store.rs` | `accounts.json` settings persistence; `write_atomic` shared by settings files |
| `trusted.rs` | `trusted_senders.json`: senders whose remote images load without asking |
| `sanitize.rs` | HTML sanitizing (ammonia allowlist, remote content removal; optional approved remote images; a variant for user-written HTML that keeps `https` images) |
| `paging.rs` | Newest-first paging over IMAP sequence numbers (by page or by offset) |
| `model.rs` | Shared serde types (camelCase) |
| `error.rs` | `AppError` and serialization to the UI |

### UI (`src/lib/`)

| File | Responsibility |
|---|---|
| `api.ts` | Typed wrappers over Tauri `invoke` |
| `store.svelte.ts` | Reactive app state (Svelte 5 runes) |
| `types.ts`, `format.ts`, `toast.svelte.ts`, `mock.ts` | Types, formatting, notifications, browser-preview mock |
| `shortcuts.ts` | Keyboard shortcut map and pure matcher (`shortcuts.test.ts`, run with `npm test`) |
| `editor/extensions.ts` | TipTap helpers: signature and quote blocks, paste sanitizing, signature insertion |
| `theme.svelte.ts`, `ui.svelte.ts` | Theme preference (light, dark, system; `localStorage`) and dialog open state (`ui.settingsOpen`) |
| `components/` | `Sidebar`, `FolderTree`, `MessageList`, `Reader`, `MessageFrame` (sandboxed iframe), `Composer`, `RichTextEditor` (TipTap), `AddAccountDialog`, `SettingsDialog` (appearance, privacy/trusted senders, signatures), `SignaturesSettings`, `ShortcutsDialog`, `Welcome`, dialogs and menus |

## Command contract

| Command | Returns |
|---|---|
| `list_accounts` | `Account[]` |
| `google_sign_in_available` | `bool` |
| `add_password_account(input)` | `Account` (logs in before saving) |
| `add_google_account(loginHint?)` | `Account` (browser PKCE sign-in) |
| `remove_account(accountId)` | settings and keychain secret removed |
| `list_folders(accountId)` | `Folder[]` |
| `list_messages(accountId, folder, page, pageSize)` | `MessagePage` (page 0 = newest) |
| `search_messages(accountId, folder, query)` | `MessagePage` (server-side, newest 100) |
| `get_message(accountId, folder, uid, allowRemoteImages?)` | `MessageDetail` (marks read; HTML already sanitized). `remoteImages` is `none`, `blocked`, or `shown`; images load only when `allowRemoteImages` is true or the sender is trusted |
| `list_trusted_senders` | `string[]` (lowercase emails, sorted) |
| `trust_sender(email)` | adds the address (case-insensitive, deduplicated); invalid email is rejected and nothing changes |
| `untrust_sender(email)` | removes the address |
| `set_flag(accountId, folder, uids, flag, enabled)` | flag: `seen`, `flagged`, `answered` |
| `move_messages(accountId, folder, uids, target)` | moves messages |
| `delete_messages(accountId, folder, uids)` | to Trash; permanent when already in Trash |
| `send_message(message)` | SMTP send; copy appended to Sent except on Gmail |
| `save_attachment(accountId, folder, uid, index)` | saved path, or null if cancelled |
| `pick_attachments()` | `{path, name, size}[]` from the native file picker (empty if cancelled) |
| `describe_attachments(paths)` | `{path, name, size}[]` for files dropped on the composer |
| `list_signatures()` | `{signatures: Signature[], defaults: Record<accountId, signatureId>}` |
| `save_signature(signature)` | `Signature`; created when `id` is empty; HTML sanitized on save |
| `delete_signature(id)` | removes it and clears the defaults pointing at it |
| `set_default_signature(accountId, signatureId \| null)` | sets or clears an account's default |
| `folder_status(accountId, folders)` | `{path, unseen, total}[]` through IMAP STATUS; folders the server refuses are omitted |
| `list_unified_inbox(pageSize, cursor?)` | `{messages, cursor, failures, total}`; messages carry `accountId` and `folder` |
| `get_notifications_enabled()` | `bool` |
| `set_notifications_enabled(enabled)` | saves the switch, then applies it |

`OutgoingMessage` fields beyond the basics: `html?` (rich body), `attachments?: {path}[]` (files read at send time), `forwardAttachments?: {accountId, folder, uid, indexes}` (re-fetched from the server at send time). `Signature` is `{id, name, html}`.

## Message building

`send_message` builds the MIME tree in `smtp.rs`:

- Plain `body` only: a single `text/plain` part (previous behavior).
- With `html`: the HTML is sanitized again, the text part is derived from it (`compose::html_to_text`), and the message is `multipart/alternative` (text, then HTML).
- `data:` images in the HTML become `cid:` references; the HTML then sits in `multipart/related` with the images as inline parts (`Content-ID`).
- Attachments wrap everything in `multipart/mixed`. File content types come from the extension (`mime_guess`); forwarded attachments keep the original's type.
- Attachments from disk and from the forwarded message together may not exceed 25 MB; the check runs on file sizes before anything is read, and again when the message is built.

### Events (backend to UI)

| Event | Payload | Sent when |
|---|---|---|
| `mail:new` | `{accountId, messages: [{uid, from, subject}]}` | New INBOX messages arrived (UID above the last one seen) |
| `mail:changed` | `{accountId, folder}` | The INBOX changed (new mail, flags, expunge); the UI refreshes badges and the list when it shows that INBOX or the unified view |

### Unified inbox

`list_unified_inbox` reads the INBOX of every account in parallel (30 s limit each) and merges the pages newest first (date, then UID, then account id; undated last). The cursor maps each account id to how many of its messages were already delivered, so "Load more" continues each account from its own position; it is `null` when every reachable account is exhausted. An account that fails is listed in `failures` and keeps its previous offset. The offset is a message count, so mail arriving between two calls can repeat a message; the UI drops repeats. Opening, flagging, moving and deleting use each row's own `accountId` and `folder`. Search stays per folder.

## Background watchers (IMAP IDLE)

- One tokio task per account (`watch::Watchers`), started at app start and when an account is added, stopped when it is removed (a `watch` channel signals cancellation; an account missing from state also ends the task).
- Each watcher opens its **own** IMAP connection (`AppState::connect`), never the shared command session, EXAMINEs INBOX and IDLEs. No lock is held while waiting.
- IDLE is re-issued every 28 minutes (Gmail drops idle connections at about 30). A server without IDLE is polled every 2 minutes with NOOP and STATUS.
- On a server notification the watcher fetches envelopes of UIDs above the last one seen, emits `mail:new` and `mail:changed`, and shows a desktop notification ("<sender>: <subject>", one summary when more than 3 arrive together) if notifications are on. Watchers keep running with notifications off so badges stay current.
- Errors reconnect with exponential backoff: 2 s, 4 s, ... capped at 5 minutes; the schedule resets after a successful connection. Mail that arrived while disconnected is reported on reconnect.
- Nothing is written to disk. Limits: a UIDVALIDITY change is not detected; clicking a notification is left to the operating system (the notification plugin offers no click callback on desktop).

## Data flow

1. UI action calls a function in `api.ts`, which invokes a command.
2. The command gets (or opens) the account's IMAP session from `state.rs`, using the credential from the keychain or a refreshed OAuth token.
3. `imap.rs` performs the operation on the server; results map to `model.rs` types.
4. `get_message` runs HTML through `sanitize.rs` before returning, with remote images blocked unless approved for that call or the sender is trusted.
5. The UI updates `store.svelte.ts`; `MessageFrame` renders the sanitized HTML in a sandboxed iframe.

## What is persisted

| Data | Where |
|---|---|
| Account settings (server, port, display name) | `accounts.json` in the app config directory |
| Trusted senders (email addresses) | `trusted_senders.json` in the app config directory |
| Theme choice | `localStorage` in the webview (UI preference, no mail data) |
| Signatures and the default signature per account | `signatures.json` in the app config directory (settings, not mail; written atomically) |
| Notifications on/off | `notifications.json` in the app config directory (atomic write) |
| Passwords, OAuth refresh tokens | OS credential store |
| Attachments | Only where the user chooses to save them; files to send are read from their original location at send time, forwarded ones are fetched from the server and never cached |
| Messages, headers, folder lists, sessions, access tokens | Memory only; gone on exit |

## Session reuse and reconnect

- One IMAP session per account is kept and reused.
- **Reads and idempotent changes** that fail with a connection error are retried once on a fresh session.
- **Move, delete, and append never re-run** after a connection failure; a dead session is reconnected before they start, so they cannot happen twice.
- Server refusals (NO/BAD) are returned to the user and do not drop the session.
- Background watchers do not share this session; each has its own connection (see above), so a long IDLE never blocks a command.

## TLS

IMAP and SMTP use TLS through rustls with the `ring` crypto provider.

## Build toolchain

- Rust stable, Node 20+, Tauri prerequisites.
- On Windows, cargo needs the MSVC environment: Git Bash's coreutils `link` shadows the MSVC linker. Run commands through `build-env.cmd` (for example `build-env.cmd npm run tauri dev`) or from PowerShell.

## Testing layers

- Rust unit tests: `cargo test --manifest-path src-tauri/Cargo.toml`.
- UI type and Svelte checks: `npm run check`.
- UI unit tests (shortcut matcher): `npm test`.
- Frontend build: `npm run build`.
- Live-server testing is still planned (see [ROADMAP.md](ROADMAP.md)).

## Related documents

[Overview](../README.md) | [Product](PRODUCT.md) | [Security](SECURITY.md) | [Roadmap](ROADMAP.md) | [Design](../DESIGN.md)
