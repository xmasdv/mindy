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
| `imap.rs` | IMAP client: folders, lists, fetch, search, flags, move, delete, append |
| `smtp.rs` | SMTP sending and message building (MIME tree: mixed, alternative, related) |
| `compose.rs` | Outgoing helpers: HTML to plain text, `data:` images to `cid:` parts, attachment loading and the 25 MB limit |
| `signatures.rs` | `signatures.json` settings: signatures and default per account |
| `oauth.rs` | Google OAuth 2.0 PKCE loopback flow, XOAUTH2 strings |
| `keychain.rs` | OS credential store access |
| `store.rs` | `accounts.json` settings persistence; `write_atomic` shared by settings files |
| `sanitize.rs` | HTML sanitizing (ammonia allowlist, remote content removal); a variant for user-written HTML that keeps `https` images |
| `paging.rs` | Newest-first paging over IMAP sequence numbers |
| `model.rs` | Shared serde types (camelCase) |
| `error.rs` | `AppError` and serialization to the UI |

### UI (`src/lib/`)

| File | Responsibility |
|---|---|
| `api.ts` | Typed wrappers over Tauri `invoke` |
| `store.svelte.ts` | Reactive app state (Svelte 5 runes) |
| `types.ts`, `format.ts`, `toast.svelte.ts`, `mock.ts` | Types, formatting, notifications, browser-preview mock |
| `editor/extensions.ts` | TipTap helpers: signature and quote blocks, paste sanitizing, signature insertion |
| `components/` | `Sidebar`, `FolderTree`, `MessageList`, `Reader`, `MessageFrame` (sandboxed iframe), `Composer`, `RichTextEditor` (TipTap), `SettingsDialog`, `SignaturesSettings`, `AddAccountDialog`, `Welcome`, dialogs and menus |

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
| `get_message(accountId, folder, uid)` | `MessageDetail` (marks read; HTML already sanitized) |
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

`OutgoingMessage` fields beyond the basics: `html?` (rich body), `attachments?: {path}[]` (files read at send time), `forwardAttachments?: {accountId, folder, uid, indexes}` (re-fetched from the server at send time). `Signature` is `{id, name, html}`.

## Message building

`send_message` builds the MIME tree in `smtp.rs`:

- Plain `body` only: a single `text/plain` part (previous behavior).
- With `html`: the HTML is sanitized again, the text part is derived from it (`compose::html_to_text`), and the message is `multipart/alternative` (text, then HTML).
- `data:` images in the HTML become `cid:` references; the HTML then sits in `multipart/related` with the images as inline parts (`Content-ID`).
- Attachments wrap everything in `multipart/mixed`. File content types come from the extension (`mime_guess`); forwarded attachments keep the original's type.
- Attachments from disk and from the forwarded message together may not exceed 25 MB; the check runs on file sizes before anything is read, and again when the message is built.

## Data flow

1. UI action calls a function in `api.ts`, which invokes a command.
2. The command gets (or opens) the account's IMAP session from `state.rs`, using the credential from the keychain or a refreshed OAuth token.
3. `imap.rs` performs the operation on the server; results map to `model.rs` types.
4. `get_message` runs HTML through `sanitize.rs` before returning.
5. The UI updates `store.svelte.ts`; `MessageFrame` renders the sanitized HTML in a sandboxed iframe.

## What is persisted

| Data | Where |
|---|---|
| Account settings (server, port, display name) | `accounts.json` in the app config directory |
| Signatures and the default signature per account | `signatures.json` in the app config directory (settings, not mail; written atomically) |
| Passwords, OAuth refresh tokens | OS credential store |
| Attachments | Only where the user chooses to save them; files to send are read from their original location at send time, forwarded ones are fetched from the server and never cached |
| Messages, headers, folder lists, sessions, access tokens | Memory only; gone on exit |

## Session reuse and reconnect

- One IMAP session per account is kept and reused.
- **Reads and idempotent changes** that fail with a connection error are retried once on a fresh session.
- **Move, delete, and append never re-run** after a connection failure; a dead session is reconnected before they start, so they cannot happen twice.
- Server refusals (NO/BAD) are returned to the user and do not drop the session.

## TLS

IMAP and SMTP use TLS through rustls with the `ring` crypto provider.

## Build toolchain

- Rust stable, Node 20+, Tauri prerequisites.
- On Windows, cargo needs the MSVC environment: Git Bash's coreutils `link` shadows the MSVC linker. Run commands through `build-env.cmd` (for example `build-env.cmd npm run tauri dev`) or from PowerShell.

## Testing layers

- Rust unit tests: `cargo test --manifest-path src-tauri/Cargo.toml`.
- UI type and Svelte checks: `npm run check`.
- Frontend build: `npm run build`.
- Live-server testing is still planned (see [ROADMAP.md](ROADMAP.md)).

## Related documents

[Overview](../README.md) | [Product](PRODUCT.md) | [Security](SECURITY.md) | [Roadmap](ROADMAP.md) | [Design](../DESIGN.md)
