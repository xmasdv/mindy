# Mindy Architecture

Mindy is a Tauri 2 desktop app: a Rust core talks to mail servers, and a Svelte 5 web UI renders the result.

```text
+---------------------------+   Tauri IPC (invoke / events)   +-------------------------------+
| Webview: Svelte 5 UI      | <-----------------------------> | Rust core (src-tauri/)        |
| src/  (no network access) |   camelCase args, string errors | IMAP, SMTP, OAuth, keychain,  |
| sandboxed iframe for mail |                                 | sanitizer, watchers, settings |
+---------------------------+                                 +---------------+---------------+
                                                                              | TLS (rustls)
                                                                      your IMAP / SMTP servers,
                                                                      Google sign-in (optional)
```

This document is for contributors. For end-user behavior see the [user guide](USER_GUIDE.md); to contribute see [CONTRIBUTING.md](../CONTRIBUTING.md).

## Design rules

- **Always online:** no message bodies or attachments on disk. State that outlives a request is in memory (`state.rs`), a small settings file, or the optional encrypted header index (`cache.rs`, see [Local header index](#local-header-index)).
- **Rust owns secrets and the network.** The webview CSP allows `connect-src` only to IPC; the UI cannot fetch anything itself.
- **Untrusted mail is sanitized in Rust** before it reaches the UI, and the UI renders it in a sandboxed iframe without scripts.
- **Fail closed:** a sanitizer, settings or connection error produces an error or the safest default (for example remote images stay blocked), never raw content.

## Process model

| Part | Role |
|---|---|
| Rust core (`src-tauri/`) | IMAP, SMTP, OAuth, keychain, sanitizing; owns all secrets and network access |
| Webview UI (`src/`) | Svelte 5 interface; no direct network access (CSP `connect-src` allows only IPC) |
| IPC | The UI calls Rust through Tauri commands; arguments are camelCase, errors arrive as typed `{ kind, detail?, retryAfter?, message }` objects |

## Module map

### Rust (`src-tauri/src/`)

| File | Responsibility |
|---|---|
| `lib.rs` | App setup, plugin and command registration |
| `commands.rs` | Shared constants and helpers of the command modules (`fan_out`, `note_index`) and the module list |
| `commands/accounts.rs` | Sign-in, autodiscovery, edit, reorder, remove, check interval |
| `commands/folders.rs` | Folder list, special-folder mapping, create/rename/move/delete, snapshot, empty, mark read, status |
| `commands/messages.rs` | Lists, unified lists and search, open, flags, move, cross-account move, delete, spam, the toast Flag/Delete action |
| `commands/outgoing.rs` | Send, server drafts, composer file pickers |
| `commands/attachments.rs` | Save, open and export (every file goes through `attachment_safety`) |
| `commands/rules.rs`, `commands/signatures.rs` | Rules and signatures |
| `commands/settings.rs` | Language, notifications, taskbar badge, header index and brand-logo switches, sender logo, trusted senders, identities |
| `message_ref.rs` | `MessageRef` / `FolderRef`: the one message identity (required UIDVALIDITY) |
| `safe_http.rs` | The one HTTP fetcher (https only, size and time caps, destination vetting, no redirects off the scope); used by autodiscovery, signature images, brand logos and OAuth |
| `brand_logos.rs` | Sender brand logos (BIMI and site icon) cached per organisational domain in an encrypted index; only for `dmarc=pass` mail outside Junk |
| `attachment_safety.rs`, `attachment_open.rs` | Attachment name sanitizer, risk classes, Windows Attachment Manager scan and Mark-of-the-Web; staging for "Open" |
| `cross_move.rs` | Copy-then-remove move between accounts |
| `state.rs` | In-memory state: accounts, cached IMAP sessions, access tokens |
| `cache.rs` | Encrypted local header index: AES-256-GCM files, key provider, per-folder merge/cap, on/off setting |
| `imap.rs` | IMAP client: folders, lists, fetch, search, flags, move, delete, append, STATUS, new-message envelopes, incremental sync into the header index |
| `unified.rs` | Unified inbox: pure merge of per-account pages and the per-account cursor |
| `host_guard.rs` | Per-server politeness: shared connect backoff (1/5/15/30 min) and an hourly connection budget, keyed by resolved IP |
| `watch.rs` | Background INBOX watchers (IMAP IDLE with learned renewal, or interval checks), backoff schedule, clock-jump detector, new-UID diff, `mail:*` events |
| `notifications.rs` | Desktop notification text and grouping; the on/off setting (`notifications.json`) |
| `smtp.rs` | SMTP sending and message building (MIME tree: mixed, alternative, related) |
| `compose.rs` | Outgoing helpers: HTML to plain text, `data:` images to `cid:` parts, attachment loading and the 25 MB limit |
| `signatures.rs` | `signatures.json` settings: signatures and default per account |
| `signature_images.rs` | Embeds signature images at save time: safe one-time download (reqwest), magic-byte checks, optimization with the `image` crate (png, jpeg, gif, webp features only), `data:` URI + width/height; also the local-file picker path |
| `oauth.rs` | Google OAuth 2.0 PKCE loopback flow, XOAUTH2 strings |
| `keychain.rs` | OS credential store access |
| `store.rs` | `accounts.json` settings persistence; `write_atomic` shared by settings files |
| `trusted.rs` | `trusted_senders.json`: senders whose remote images load without asking, honored only for a message whose server vouched for it (`SenderCheck`: `Authentication-Results` `dmarc=pass`, not Junk) |
| `sanitize.rs` | HTML sanitizing (ammonia allowlist, remote content removal; optional approved remote images; a variant for user-written HTML that keeps `https` images) |
| `paging.rs` | Newest-first paging over IMAP sequence numbers (by page or by offset) |
| `css.rs` | Conservative CSS parsing and serialization (cssparser): inline declarations and `<style>` blocks reduced to a resource-free allowlist |
| `folder_management.rs` | Validation and planning for create/rename/delete folder mutations against a fresh server LIST, including protected-role checks |
| `identities.rs` | `identities.json`: sender aliases per account, validated on save and again at send time |
| `language.rs` | `language.json`: UI locale (`en` or `es-419`) shared with native strings such as the export dialog filter and notifications |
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
| `locale.svelte.ts` | `tr(en, es)` translation helper, current locale, persistence (native `set_language`/`read_language` or browser `localStorage`); see [TRANSLATING.md](TRANSLATING.md) |
| `selection.ts`, `message-actions.ts`, `folder-actions.ts`, `identity-selection.ts`, `recipient-suggestions.ts`, `undo-send.ts` | Pure, unit-tested helpers: multi-select, print/export, folder rules, identity choice, recipient matching, the undo-send timer |
| `update.ts`, `update-service.ts`, `update-client.ts` | Updater state machine, service and Tauri transport (fail closed when unconfigured) |
| `theme.svelte.ts`, `ui.svelte.ts` | Theme preference (light, dark, system; `localStorage`) and dialog open state (`ui.settingsOpen`) |
| `components/` | `Sidebar`, `FolderTree`, `MessageList`, `Reader`, `MessageFrame` (sandboxed iframe), `Composer`, `RichTextEditor` (TipTap), `AddAccountDialog`, `SettingsDialog` (appearance, privacy/trusted senders, signatures), `SignaturesSettings`, `ShortcutsDialog`, `Welcome`, `TitleBar` (integrated window chrome: the main window has `decorations: false`; no separate bar. The sidebar brand row and list/reader toolbars carry `data-tauri-drag-region` on empty areas (double-click toggles maximize), and floating minimize/maximize/close controls sit top-right over the reader header; inert in the browser preview), dialogs and menus |

## Message identity and IPC contract

One identity everywhere: `MessageRef { accountId, folder, uidValidity, uid }` (Rust `message_ref.rs`, TS `types.ts`; `FolderRef` is the same without `uid`).

- **No ref without `uidValidity`.** It is required on every read or mutation of a message (open, flags, move, delete, forward/draft attachments, print, export, notification and toast targets). A bare UID never crosses IPC.
- **Server-side `select_bound`.** One function selects the folder and compares the server's UIDVALIDITY with the ref's before any command runs. Mismatch → `stale_folder`, nothing changed. Bulk actions such as emptying a folder are also bound to the max UID seen.
- **Row id = `refKey(ref)`.** List rows, selection, cursor, open message, menus, drag and pending actions hold refs, and the reader cache is keyed by `refKey`. `MessageDetail` carries its ref.
- **One reconcile rule.** Every list replacement goes through a single `reconcile(prev, next)`; refs from a different folder generation are dropped, never reinterpreted.
- **Typed errors.** `AppError` serializes as `{ kind, detail?, retryAfter?, message }`. `kind` is a stable snake_case code (`ErrorKind` in `error.rs`, `AppErrorKind` in `src/lib/errors.ts`); `message` is English for logs only. All user-facing text is in `userMessage(e)` in `errors.ts` (English and Spanish via `tr`); the interface never parses `message`.

## Command contract

Every command below is registered in the `invoke_handler` of `src-tauri/src/lib.rs`, implemented in the `src-tauri/src/commands/` modules (except `updater_configured`, defined in `lib.rs`, and `get_general_settings`, `set_keep_in_tray`, `set_autostart`, `set_tray_unread`, defined in `shell.rs`) and wrapped in `src/lib/api.ts`. The names live once in `src/lib/commands.ts`; `commands.test.ts` checks them, and every argument name, against the Rust signatures and the browser-preview mock. Arguments are camelCase; a `message` or `messages` argument is a `MessageRef` / `MessageRef[]`, a `draft` a `DraftRef` (= `MessageRef`), a `folder` argument that names a generation a `FolderRef`; errors are `AppError` values serialized as typed `{ kind, detail?, retryAfter?, message }` objects (see above).

| Command | Returns |
|---|---|
| `updater_configured` | `bool`: true only when a valid minisign public key and HTTPS endpoint(s) are embedded (see [Updater trust](#updater-trust)) |
| `create_folder(accountId, name)` | creates a mailbox after validating against a fresh LIST |
| `rename_folder(accountId, folder, name)` | renames an ordinary mailbox |
| `delete_folder(accountId, folder)` | deletes an ordinary mailbox (may permanently remove its contents) |
| `read_language` / `set_language(locale)` | current locale string / persists `en` or `es-419` |
| `get_print_message(message)` | `MessageDetail` with remote content blocked even for trusted senders; does not mark as read |
| `export_message(message)` | saves the original RFC 822 bytes to a path chosen in a save dialog; `null` if cancelled |
| `list_identities(accountId)` | `Identity[]` for that account |
| `save_identity(accountId, identity)` | `Identity` (created when `id` is empty; validated) |
| `delete_identity(accountId, id)` | removes the alias |
| `list_accounts` | `Account[]` |
| `google_sign_in_available` | `bool` |
| `add_password_account(input)` | `Account` (logs in before saving) |
| `add_google_account(loginHint?)` | `Account` (browser PKCE sign-in) |
| `remove_account(accountId)` | settings and keychain secret removed |
| `list_folders(accountId)` | `Folder[]` |
| `list_messages(accountId, folder, page, pageSize)` | `MessagePage` (page 0 = newest) |
| `search_messages(accountId, folder, query)` | `MessagePage` (server-side, newest 100) |
| `get_message(message, allowRemoteImages?)` | `MessageDetail` (its `accountId`, `folder`, `uidValidity` and `uid` flattened into it; marks read; HTML already sanitized; refused above the size cap). `remoteImages` is `none`, `blocked`, or `shown`; images load only when `allowRemoteImages` is true or the sender is trusted **and** verified (`dmarc=pass`), and never in Junk |
| `list_trusted_senders` | `string[]` (lowercase emails, sorted) |
| `trust_sender(email)` | adds the address (case-insensitive, deduplicated); invalid email is rejected and nothing changes |
| `untrust_sender(email)` | removes the address |
| `set_flag(messages, flag, enabled)` | flag: `seen`, `flagged`, `answered`; each folder generation is bound by its own `select_bound` |
| `move_messages(messages, target)` | moves messages of one folder generation |
| `move_across_accounts(messages, targetAccountId, targetFolder)` | `MoveResult[]`: copy to the other account, then remove the original, one message at a time |
| `report_spam(messages, spam)` | "Es spam" (to Junk, read, `$Junk` when allowed) / "No es spam" (back to INBOX) |
| `delete_messages(messages, allowPermanent)` | `"trashed"` or `"deleted"`: to Trash; permanent only when already in Trash **and** `allowPermanent` (the user confirmed), else `confirm_permanent_delete` |
| `send_message(message)` | SMTP send; copy appended to Sent except on Gmail |
| `save_attachment(message, index)` | saved path, or null if cancelled; the effective name is classified, a risky one is confirmed and every file is scanned and marked by Windows |
| `open_attachment(message, index)` | stages the attachment in Mindy's temp folder, scans it and opens it with the default app |
| `save_draft(message, previous)` | `DraftSaved { draft: DraftRef \| null, previousRemoved }`: appends to the Drafts folder, then removes `previous` |
| `get_draft(draft, allowRemoteImages?)` | `DraftDetail { draft, message, bcc, inReplyTo, identityId }` |
| `delete_draft(draft)` | `bool`: false when kept (no UIDPLUS, or another folder) |
| `folder_snapshot(accountId, folder)` | `{ count, uidValidity, maxUid }`: what "empty folder" is bound to |
| `empty_folder(folder, maxUid)` | permanently deletes the Trash/Junk messages of that generation up to `maxUid`; returns how many |
| `mark_folder_read(folder)` | marks the unread messages of that generation as read; returns how many |
| `get_sender_logo(message)` | brand logo data URI or `null`; read from the message's own headers (`dmarc=pass`, not Junk) |
| `pick_attachments()` | `{path, name, size}[]` from the native file picker (empty if cancelled) |
| `describe_attachments(paths)` | `{path, name, size}[]` for files dropped on the composer |
| `list_signatures()` | `{signatures: Signature[], defaults: Record<accountId, signatureId>}` |
| `save_signature(signature)` | `Signature`; created when `id` is empty; HTML sanitized on save |
| `save_signature` image step | Before sanitizing, `save_with_images` embeds the signature's images (`signature_images::embed_images`); failures are logged and leave the link |
| `pick_signature_image()` | `{src, width, height, name} \| null`: native file dialog, optimized `data:` image |
| `optimize_signatures()` | `{updated, embedded, optimized, failed[{signature,url,reason}]}`: runs the same pipeline over all saved signatures |
| `delete_signature(id)` | removes it and clears the defaults pointing at it |
| `set_default_signature(accountId, signatureId \| null, kind)` | sets or clears an account's default (`new`, `reply` or `both`) |
| `folder_status(accountId, folders)` | `{path, unseen, total}[]` through IMAP STATUS; folders the server refuses are omitted |
| `list_unified_inbox(pageSize, cursor?)` | `{messages, cursor, failures, total}`; messages carry `accountId` and `folder` |
| `get_notifications_enabled()` | `bool` |
| `set_notifications_enabled(enabled)` | saves the switch, then applies it |
| `set_check_interval(accountId, minutes \| null)` | saves how often the account looks for new mail (1, 3, 5, 10 or automatic) and restarts its watcher |

`OutgoingMessage` also carries `identityId?` (an alias owned by the same account; unknown or foreign ids are rejected before credentials are touched). Fields beyond the basics: `html?` (rich body), `attachments?: {path}[]` (files read at send time), `forwardAttachments?: {message: MessageRef, indexes}` (re-fetched from the server at send time, bound to the message's generation), `draft?: DraftRef`. `Signature` is `{id, name, html}`.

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
| `mail:new` | `{accountId, messages: [{uid, from, email, subject, preview}]}` | New INBOX messages arrived (UID above the last one seen) |
| `mail:changed` | `{accountId, folder}` | The INBOX changed (new mail, flags, expunge); the UI refreshes badges and the list when it shows that INBOX or the unified view |
| `shell:open-message` | `{kind: "message", accountId, folder, uidValidity, uid}` or `{kind: "folder", accountId, folder}` | A notification was clicked: a message (its ref flattened) or a grouped notice (the folder only) |
| `shell:toast-action` | `{action, accountId, folder, uidValidity, uid}` | The toast's Reply button (Flag and Delete run in the backend) |
| `shell:toast-error` | `{action, message, error}` | A toast Flag or Delete failed; `error` is the typed error |

### Unified inbox

`list_unified_inbox` reads the INBOX of every account in parallel (30 s limit each) and merges the pages newest first (date, then UID, then account id; undated last). The cursor maps each account id to how many of its messages were already delivered, so "Load more" continues each account from its own position; it is `null` when every reachable account is exhausted. An account that fails is listed in `failures` and keeps its previous offset. The offset is a message count, so mail arriving between two calls can repeat a message; the UI drops repeats. Opening, flagging, moving and deleting use each row's own `accountId` and `folder`. Search stays per folder.

## Background watchers (IMAP IDLE)

- One tokio task per account (`watch::Watchers`), started at app start and when an account is added, stopped when it is removed (a `watch` channel signals cancellation; an account missing from state also ends the task).
- Each watcher opens its **own** IMAP connection (`AppState::connect`), never the shared command session, EXAMINEs INBOX and IDLEs. No lock is held while waiting.
- **Automatic mode (default).** IDLE is re-issued (DONE + IDLE, then a fetch) every 10 minutes. `IdleLearner` learns per account when the server or a middlebox closes idle connections: when the connection is closed during IDLE at a consistent elapsed time (two drops within 30 % of each other), the renew interval becomes 75 % of the shorter one (min 20 s, max 10 min), so IDLE is renewed before the drop. Learning restarts after an hour of healthy renewals. A closed IDLE reconnects quietly: it is logged only every third drop in a row and when the learned interval changes, and `watcher:status` reports an error only when a reconnect fails. A server without IDLE is polled every minute with NOOP.
- **Interval mode.** The per-account setting `checkMinutes` (`Account.check_minutes`, `accounts.json`, user-entered; 1, 3, 5 or 10, absent = automatic) makes the watcher hold no connection: connect, EXAMINE INBOX (same UIDVALIDITY handling), fetch above `last_seen`, notify, LOGOUT, sleep. `set_check_interval(accountId, minutes | null)` validates and saves it (`AppState::set_check_minutes`), then restarts that account's watcher (`Watchers::start` cancels the previous task).
- **Resume from sleep.** `Watchers::watch_clock` compares the wall clock every 30 s; a jump of more than twice that (the computer slept) bumps a `watch` counter every watcher listens to. An IDLE watcher ends IDLE with a short DONE timeout and fetches (a dead connection reconnects quietly); an interval watcher checks at once.
- On a server notification the watcher fetches envelopes of UIDs above the last one seen, emits `mail:new` and `mail:changed`, and shows a desktop notification ("<sender>: <subject>", one summary when more than 3 arrive together) if notifications are on. Watchers keep running with notifications off so badges stay current.
- Errors reconnect with exponential backoff: 2 s, 4 s, ... capped at 5 minutes; the schedule resets after a successful connection. Failures to *connect* are governed instead by the shared per-host backoff and hourly budget (see Host-level limits below); the watcher waits for the host pause. Mail that arrived while disconnected is reported on reconnect.
- No mail data is written to disk by the watcher; only content-free error lines go to `mindy.log`. Clicking a notification opens Mindy on that message (`shell::notification_clicked`). A UIDVALIDITY change resets the watcher's baseline.

## Sanitizer

All inbound HTML passes through `sanitize.rs` before leaving Rust.

- **Allowlist (ammonia):** formatting, table and layout tags only. `script`, `style` (as an executable carrier), `iframe`, `object`, `embed`, `svg`, `math`, `form` and form controls are removed with their content. Event handlers and unknown attributes are dropped; links get a safe `rel`.
- **Remote content:** `img` sources that are not inline `data:` images are removed, as are `srcset`, `background`, `poster`, `link`, CSS `url()`/`image-set()`/`src()` and obfuscated variants (escapes, comments). Approved or trusted-sender images keep only absolute `http(s)` `src` values with `referrerpolicy="no-referrer"`.
- **Newsletter CSS (`css.rs`):** inline `style` attributes keep only a small set of declarations (box sizes, padding/margin, colors, borders, text alignment, simple fonts) whose values validate; `<style>` blocks are parsed with `cssparser`, selectors are restricted to single class, id or tag names (comma lists allowed; no combinators or attribute selectors), only `@media (min-width: Npx)` / `(max-width: Npx)` rules are kept, and `@import`, `@font-face`, `@namespace`, URLs, `position`, `behavior`, `-moz-binding` and `expression()` are discarded. This keeps newsletters readable without any way to fetch or execute.
- **Signature images (CID):** signatures store images as `data:` URIs (downloaded once on save, see `signature_images.rs`). `smtp::build_body` turns each distinct one into an inline part with `Content-ID: <id>`, `Content-Disposition: inline; filename="imageN.ext"`, its own `Content-Type` and base64 encoding. The tree is `mixed(alternative(text/plain, related(text/html, images)), files)`, each wrapper only when needed. We kept `alternative > related` (the shape Apple Mail writes; Gmail, Outlook and Thunderbird render it, and plain-text readers never see images) instead of `related > alternative`; unit tests assert the tree, the `cid:` ↔ Content-ID match, filenames and dispositions with and without attachments.
- **Signatures and compose:** `sanitize_signature_html` strips `<style>` blocks from user-saved signatures and keeps safe inline formatting; `send_message` sanitizes composer HTML again before building MIME.
- **Render side:** `MessageFrame` uses an iframe with `sandbox="allow-same-origin"` (no `allow-scripts`) under a restrictive CSP. Print uses a separate view with `img-src data:` only.

Any new content path must go through the sanitizer; the CSP alone cannot block remote images because approved images need `https:`/`http:`.

## Data flow

1. UI action calls a function in `api.ts`, which invokes a command.
2. The command gets (or opens) the account's IMAP session from `state.rs`, using the credential from the keychain or a refreshed OAuth token.
3. `imap.rs` performs the operation on the server; results map to `model.rs` types.
4. `get_message` runs HTML through `sanitize.rs` before returning, with remote images blocked unless approved for that call or the sender is trusted.
5. The UI updates `store.svelte.ts`; `MessageFrame` renders the sanitized HTML in a sandboxed iframe.

## What is persisted

| Data | Where |
|---|---|
| Account settings (server, port, display name, new-mail check interval) | `accounts.json` in the app config directory |
| Trusted senders (email addresses) | `trusted_senders.json` in the app config directory |
| Theme choice | `localStorage` in the webview (UI preference, no mail data) |
| Signatures and the default signature per account | `signatures.json` in the app config directory (settings, not mail; written atomically) |
| Notifications on/off | `notifications.json` in the app config directory (atomic write) |
| Sender identities (display name, address, Reply-To) | `identities.json` in the app config directory (atomic write) |
| UI language | `language.json` in the app config directory (desktop); `localStorage` in the browser preview |
| Passwords, OAuth refresh tokens | OS credential store |
| Attachments | Only where the user chooses to save them; files to send are read from their original location at send time, forwarded ones are fetched from the server and never cached |
| Message headers (sender, subject, date, flags, preview; no recipients or sizes) | Encrypted index `cache/<account id>.bin` in the app data directory; on by default, erasable in Settings → Privacy and security |
| Header index on/off | `cache-settings.json` in the app data directory |
| Index encryption key | OS credential store, entry `cache-key` of service `app.mindy.mail` |
| Message bodies, attachments, folder lists, sessions, access tokens | Memory only; gone on exit |

## Local header index

Supersedes the earlier "nothing stored locally" rule **for headers only**; bodies and attachments are still never written.

- **Format** (`cache.rs`): `MDYC1` magic, a 12-byte random nonce, then the AES-256-GCM ciphertext of a JSON document `{folders: {path: {uidValidity, highestUid, highestModseq, messages: [...]}}}`. A message row (`StoredRow`) holds **only** `uid`, `from`, `subject`, `date`, `seen`, `flagged`, `answered` and `preview`; recipients, size and attachment information are never persisted (a regression test decrypts a file and checks the exact key set). The account id is bound as associated data, so a file moved to another account fails authentication. Writes go through `store::write_atomic` (temporary file, then rename).
- **Key:** 32 random bytes from the OS, base64 in the credential store under `cache-key` (created on first use through the `SecretStore` abstraction, like passwords). Tests inject a fixed `KeyProvider` and never touch the real keychain.
- **Discard and rebuild:** an unreadable, tampered, wrong-key or mismatched file is deleted and treated as empty; a folder whose UIDVALIDITY differs from the server's is dropped and rebuilt.
- **Cap and bounds:** newest 2,000 messages per folder. A sync fetches envelopes of at most the newest 200 UIDs above the watermark (found with `UID SEARCH`, which returns every new UID as plain integers before the 200-envelope cap is applied; only envelopes are limited); a bigger gap rebuilds the index from the newest rows and older rows are added on demand as pages are read adjacent to what the index holds.
- **One writer:** the app is single-instance (`tauri-plugin-single-instance`, registered first in `lib.rs`): a second launch focuses/shows the existing window and exits, except the `--minimized` autostart launch, which stays hidden. This guarantees one process writes the cache files, so erase/disable and account removal cannot race another instance's sync.
- **Concurrency:** every read/write takes the store lock and re-reads the persisted on/off setting inside it, so no write follows a successful disable or erase (also from a second app instance). Accounts removed in this run are tombstoned so an in-flight sync cannot recreate their file. If deleting an account's file fails, the error reaches the UI, the id is recorded in `cache-pending-removal.json` and retried (failures logged) by `retain_accounts` at startup.
- **Commands:** `cached_messages(accountId, folder)` returns the cached rows and their UIDVALIDITY (`CachedPage`) without any network access. `list_messages` and `list_unified_inbox` stay server truth: with the index on they run `imap::list_slice`, which EXAMINEs the folder, fetches only UIDs above the highest cached one (with previews), refreshes flags for the cached UID range (`UID FETCH lo:hi (UID FLAGS) (CHANGEDSINCE m)` when the server advertises CONDSTORE and a MODSEQ is known, otherwise all flags in the range), removes UIDs missing from `UID SEARCH UID lo:*`, reads the requested page from the server (reusing cached previews so only new messages need a body-prefix fetch), saves the index and returns the folder's UIDVALIDITY with the page. `set_flag`, `move_messages`, `delete_messages` and `get_message` mirror their effect into the index. `get_header_cache_enabled`, `set_header_cache_enabled` (off erases) and `clear_header_cache` serve Settings → Privacy and security; `remove_account` deletes the account's file and startup removes files of unknown accounts.
- **Frontend:** opening a folder (or the unified views) first shows `cachedMessages` as display-only rows (`cached: true`: opening, flagging, moving, deleting and the context menu are refused), marked "Sincronizando…", and replaces them with the server result. If the server fails first or the cache arrives late, the cached rows are still shown with an error banner and Retry. In the unified list, accounts that failed keep their cached rows. `get_message` receives the list's UIDVALIDITY (`expectedUidValidity`) and the server refuses on mismatch. Unread and flagged unified views filter the cached inboxes until the server search returns.

## State and session model

`AppState` (`state.rs`) is managed Tauri state holding the account list, one lazily opened IMAP session slot per account (a mutex-guarded `ImapSession`), cached OAuth access tokens, and the credential store behind a trait (`KeyringStore` in production, `MemoryStore` in tests). Everything in it is memory only and is rebuilt after a restart; only account settings persist (`accounts.json`), with secrets in the keychain. The header index is separate managed state (`CacheStore`). Commands never hold a global lock: they lock only the slot for the account they use. Other managed state: `TrustedSenders`, `SignatureStore`, `IdentityStore`, `NotificationSettings`, `Language` and `Watchers`.

## Session reuse and reconnect

- One IMAP session per account is kept and reused.
- `with_session` runs reads and idempotent changes (list, fetch, search, set flags). Before using a cached session it is probed with `NOOP`; a connection failure drops the session, reconnects once, and retries the operation once.
- `with_session_once` is the **replay policy for operations that must not happen twice**: `move_messages`, `delete_messages` and the append of the Sent copy after SMTP. A cached session that no longer answers is replaced *before* the operation starts; once the operation has begun, a connection failure is returned to the caller and the operation is never re-run, because the server may already have applied it. Folder create/rename/delete follow the same rule. When adding a command that changes server state non-idempotently, use `with_session_once`.
- **Move, delete, and append never re-run** after a connection failure; a dead session is reconnected before they start, so they cannot happen twice.
- Server refusals (NO/BAD) are returned to the user and do not drop the session.
- **At most two connections per account**: the watcher's own and the one cached session (commands hold the slot lock, so they never open a second one). Every new connection, watcher or on-demand, goes through `AppState::connect_with`.

### Host-level limits (`host_guard.rs`)

Shared hosting firewalls (cPanel CSF/LFD) block IPs that connect too often or keep retrying a silent server. `AppState::connect_with` resolves the IMAP host and uses the first resolved IP as the key, so accounts on different names of one server share a `HostGuard` entry:

- **Shared backoff.** A connect timeout (no answer within 45 s) or a refused/aborted connection backs off *all* accounts on that host: 1, 5, 15, then 30 minutes (capped), reset by any connection that reaches the server. After the pause only one probe connects; the others wait for its result. A server that answers but rejects the login counts as reachable.
- **Warning.** After 3 consecutive timeouts the error becomes "El servidor no responde. Puede que tu IP esté bloqueada por el firewall del hosting." (shown as the account's red "!" and returned by UI actions).
- **Budget.** At most 30 new connections per rolling hour per host, across watchers and on-demand sessions. When used up, new connections fail with "Mindy pausó las conexiones a <host> para no ser bloqueado por el servidor; reintenta en X min"; watchers sleep until the pause ends, at most 10 minutes at a time, and keep polling that way.
- Pauses are logged once per pause (`mindy.log`, stage `host`), not per attempt. Tests use the paused tokio clock.
- Background watchers do not share this session; each has its own connection (see above), so a long IDLE never blocks a command.

## Identities and sending

An identity is `{id, displayName, email, replyTo?}` owned by one account in `identities.json`. It only changes the `From` and `Reply-To` headers; SMTP sign-in and server settings remain the selected account's. `IdentityStore::resolve(accountId, identityId)` is called first in `send_message` and rejects unknown or foreign ids; `validate` runs on save and again when building the message. The server must permit sending as the alias.

## Language

The UI calls `tr(en, es)` for every visible string; the locale (`en` or `es-419`, default `es-419`) is a Svelte rune so changes re-render live. On desktop the choice is written by `set_language` (writes are serialized so rapid changes persist in order) and read at startup by `read_language`; native-side strings (notifications, the export dialog filter) read the same `Language` state so they match the UI.

## Undo send

The composer hands the validated message to `createUndoSend` (`undo-send.ts`), which waits five seconds before invoking `send_message`. Cancelling during the delay (Undo send, or closing the composer) never reaches Rust. After dispatch starts there is no cancel. The pending message exists only in memory, so quitting during the delay discards it.

## Folder management

`folder_management::prepare` validates against a fresh LIST (consistent single-character hierarchy delimiter, no control characters or wildcards `*`/`%`, no empty path segments) and refuses any path that is, or contains, `INBOX` or a mailbox the server flags with a special-use role (sent, drafts, trash, junk, archive, all). Roles come from LIST special-use attributes in `imap.rs`. Archive and junk actions in the UI move messages to the account's role folder via `move_messages`.

## Updater trust

The updater plugin is registered at startup only if `updater_trusted` accepts the build's `plugins.updater` config: the `pubkey` must be base64 of a valid minisign public key, and `endpoints` must be a non-empty list of HTTPS URLs with a host and no credentials. The checked-in `tauri.conf.json` has neither, so default builds have no updater at all (`updater_configured` returns false and the UI shows that updates are unavailable). The release workflow overlays key and endpoint only for explicitly signed builds; see [RELEASING.md](RELEASING.md). The UI checks on startup only when configured, never downloads or installs without the user confirming, and Tauri verifies the artifact signature against the embedded key. Errors leave the installation unchanged. This is separate from Windows Authenticode code signing.

## TLS

IMAP and SMTP use TLS through rustls with the `ring` crypto provider.

## Build toolchain

- Rust stable, Node 20+, Tauri prerequisites.
- On Windows, cargo needs the MSVC environment: Git Bash's coreutils `link` shadows the MSVC linker. Run commands through `build-env.cmd` (for example `build-env.cmd npm run tauri dev`) or from PowerShell.

## Testing layers

- Rust unit tests: `cargo test --manifest-path src-tauri/Cargo.toml`.
- UI type and Svelte checks: `npm run check`.
- UI unit tests (shortcut matcher, selection, undo send, recipient suggestions, identities, locale, updater state): `npm test`.
- Frontend build: `npm run build`.
- Live-server testing is still planned (see [ROADMAP.md](ROADMAP.md)).

## Related documents

[Overview](../README.md) | [User guide](USER_GUIDE.md) | [Translating](TRANSLATING.md) | [Product](PRODUCT.md) | [Security](SECURITY.md) | [Roadmap](ROADMAP.md) | [Releasing](RELEASING.md) | [Design](../DESIGN.md)
