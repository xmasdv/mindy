# Mindy Architecture

Mindy is a Tauri 2 desktop app: a Rust core talks to mail servers, and a Svelte 5 web UI renders the result.

```text
+---------------------------+   Tauri IPC (invoke / events)   +-------------------------------+
| Webview: Svelte 5 UI      | <-----------------------------> | Rust core (src-tauri/)        |
| src/  (no network access) |   camelCase args, typed errors  | IMAP, SMTP, OAuth, keychain,  |
| sandboxed iframe for mail |                                 | sanitizer, watchers, settings |
+---------------------------+                                 +---------------+---------------+
                                                                              | TLS (rustls, OS
                                                                              | certificate store)
                                                                      mail servers and the other
                                                                      destinations in SECURITY.md
```

Every host Mindy contacts is listed once, in [SECURITY.md → Network destinations](SECURITY.md#network-destinations); this document does not repeat that list.

This document is for contributors. For end-user behavior see the [user guide](USER_GUIDE.md); to contribute see [CONTRIBUTING.md](../CONTRIBUTING.md).

## Design rules

- **Always online:** no message bodies or attachments on disk. State that outlives a request is in memory (`state.rs`), a small settings file, or the optional encrypted header index (`cache.rs`, see [Local header index](#local-header-index)).
- **Rust owns secrets and the network.** The webview CSP allows `connect-src` only to IPC; the UI cannot fetch anything itself. The one thing the webview loads from the network is a remote image the user approved, which the sanitizer limits to `https`.
- **Untrusted mail is sanitized in Rust** before it reaches the UI, and the UI renders it in a sandboxed iframe without scripts.
- **Fail closed:** a sanitizer, settings or connection error produces an error or the safest default (for example remote images stay blocked), never raw content.

## Process model

| Part | Role |
|---|---|
| Rust core (`src-tauri/`) | IMAP, SMTP, OAuth, keychain, sanitizing; owns all secrets and network access |
| Webview UI (`src/`) | Svelte 5 interface; no direct network access (CSP `connect-src` allows only IPC) |
| IPC | The UI calls Rust through Tauri commands; arguments are camelCase, errors arrive as typed `{ kind, detail?, retryAfter?, message }` objects (see [Typed errors](#typed-errors)) |

## Module map

### Rust (`src-tauri/src/`)

| File | Responsibility |
|---|---|
| `lib.rs` | App setup, plugin and command registration, the `updater_configured` and `log_updater_failure` commands |
| `commands.rs` | Shared constants and helpers of the command modules (`fan_out`, `note_index`) and the module list |
| `commands/accounts.rs` | Sign-in, autodiscovery, edit, reorder, remove, check interval |
| `commands/folders.rs` | Folder list, special-folder mapping, create/rename/move/delete, snapshot, empty, mark read, status |
| `commands/messages.rs` | Lists, unified lists and search, open, flags, move, cross-account move, delete, spam |
| `commands/conversations.rs` | Folder conversation listing, member resolution, and bulk conversation actions |
| `commands/contacts.rs` | Local address book, groups, photos, settings, import/export, and contacts window commands |
| `commands/outgoing.rs` | Send, server drafts, composer file pickers |
| `commands/attachments.rs` | Save, open and export (every file goes through `attachment_safety`) |
| `commands/rules.rs`, `commands/signatures.rs` | Rules and signatures |
| `commands/identity.rs` | Sender identities |
| `commands/privacy.rs` | Brand-logo switch, sender logo lookup, trusted senders, Inbox unverified-sender list marker setting |
| `commands/settings.rs` | Language, notifications, taskbar badge, header index switch and erase |
| `shell.rs` | Tray, autostart, `general.json`, notification clicks, standalone compose/message/local-`.eml` windows, and settings commands; tray Quit (`quit_app` / `cancel_quit`) |
| `os_open.rs` | RFC 6068 `mailto:` parser, bounded in-memory `.eml` loader (`LocalEmlStore`), cold-start queue (`PendingOsOpens`), single-instance / macOS `RunEvent::Opened` routing |
| `window_placement.rs` | `window-placement.json`: main-window normal bounds and maximized state persistence (`write_atomic`), plus multi-monitor work-area restoration (`restore_rect`) |
| `message_ref.rs` | `MessageRef` / `FolderRef`: the one message identity (required UIDVALIDITY) |
| `error.rs` | `AppError`, its typed causes and serialization to the UI |
| `model.rs` | Shared serde types (camelCase) |
| `ts_bindings.rs` | TypeScript IPC binding generation (`src/lib/ipc-types.generated.ts`) |
| `state.rs` | In-memory state: accounts, cached IMAP sessions with idle-session eviction (`IDLE_SESSION_TTL = 60s`) and LRU cap eviction, access tokens; `AppState::run`, the central operation timeout |
| `imap/` | IMAP client: `connect.rs` (TLS, LOGIN/XOAUTH2), `capabilities.rs` (server capability registry and per-mailbox keyword support), `uidplus.rs` (APPENDUID and COPYUID parsing), `bound.rs` (`select_bound`), `folders.rs`, `listing.rs` (fetch, incremental sync into the header index, the sender-verified verdict at list time), `threads.rs` (RFC 5256 `* THREAD` response parser, Gmail `X-GM-THRID`, RFC 5256 `UID SORT (REVERSE DATE)`, and bounded Sent-folder lookup — never Subject threading), `peek.rs`, `preview_fetch.rs`, `mutations.rs` (flags, move, delete, spam, Sent append), `search.rs`, `message.rs` |
| `calendar.rs` | In-memory `.ics` (RFC 5545) calendar invitation parser (256 KiB cap, safe `https://` meeting URLs only, zero disk persistence) and RFC 6047 iMIP `METHOD:REPLY` MIME builder (#289) |
| `subscriptions.rs` | RFC 2369 / RFC 8058 `List-Unsubscribe` parsing, safe one-click HTTPS POST (`safe_http::post_form`), header-index subscription grouping, and sender sweep preview/execution (#213) |
| `conversations.rs` | Folder conversation grouping, ordering, and member aggregation |
| `contacts/` | Local encrypted address book: `store.rs`, `vcard.rs`, `csv.rs`, `decode.rs`, `import.rs`, `import_session.rs`, `export.rs`, `photo.rs`, `settings.rs`, `model.rs` |
| `smtp.rs` | SMTP sending and message building (MIME tree: mixed, alternative, related) |
| `compose.rs` | Outgoing helpers: HTML to plain text, `data:` images to `cid:` parts, attachment loading and the 25 MB limit |
| `drafts.rs` | Server drafts: identity of a saved draft, replace-by-UID |
| `cross_move.rs` | Copy-then-remove move between accounts |
| `folder_management.rs` | Validation and planning for create/rename/delete folder mutations against a fresh server LIST, including protected-role checks |
| `unified.rs`, `paging.rs`, `search.rs` | Unified inbox merge and cursor; newest-first paging over sequence numbers; search criteria |
| `preview.rs` | Plain-text previews from any MIME structure (HTML-only, multipart, base64 / quoted-printable, other charsets) |
| `rules.rs` | `rules.json`: per-account rules, their validation and execution |
| `host_guard.rs` | Per-server politeness: shared connect backoff (30 s–15 min) on timeouts, refusals, or IMAP `UNAVAILABLE`/throttling (`Outcome::Busy`), priority gate, scaled priority-aware burst/hourly budgets with interactive headroom, and RAII per-host active-connection cap `min(2 * N, 8)`, keyed by resolved IP; IMAP and SMTP both go through it |
| `watch.rs` | Background INBOX watchers (IMAP IDLE with persistent learned renewal and per-account jitter, or command-session polling via `with_background_session` for `check_minutes` and non-IDLE servers), jittered backoff schedule, clock-jump detector with staggered `0–6 s` wake reconnects, new-UID diff, `mail:*` events |
| `notifications.rs` | Windows toast text, buttons and grouping; the on/off setting (`notifications.json`) |
| `taskbar_badge.rs` | Unread count overlay on the Windows taskbar icon and macOS Dock badge |
| `cache.rs` | Encrypted local header index: AES-256-GCM files, key provider, per-folder merge/cap, on/off setting |
| `sealed_store.rs` | Shared AES-256-GCM sealed files: magic, AAD and a per-store key entry; read, atomic write, erase, key deletion (see [Sealed stores](#sealed-stores)) |
| `store.rs` | `accounts.json` settings persistence; `write_atomic` shared by settings files |
| `json_store.rs` | Versioned JSON settings store (`JsonStore<T>`) with corrupt-file preservation |
| `forget.rs` | `ForgetAccount` trait and `forget_everywhere` cleanup on account removal |
| `keychain.rs` | OS credential store access |
| `oauth.rs` | Google and Microsoft OAuth 2.0 PKCE loopback flows, XOAUTH2 strings, dual-clock `AccessToken` expiry (`Instant` + `SystemTime` across sleep/hibernation) |
| `tls.rs` | The one TLS client configuration (rustls with the platform verifier) and the one HTTPS client builder |
| `safe_http.rs` | The one HTTP fetcher (`get` and `post_form`: https only, size and time caps, destination vetting, pinned addresses, no redirects off the scope); used by autodiscovery, signature images, brand logos, and RFC 8058 one-click unsubscribe |
| `autodiscover.rs` | Account autodiscovery: built-in providers, autoconfig XML, verified host guesses |
| `brand_logos.rs` | Sender brand logos (BIMI and site icon) cached per organisational domain in an encrypted index |
| `trusted.rs` | `trusted_senders.json`, the sender-verified verdict (`Authentication-Results`, authserv-id), `SenderState` (verified, unverified, via, spoofed, unknown), and display-name spoof detection |
| `attachment_safety.rs`, `attachment_open.rs` | Attachment name sanitizer, one risk classifier, Windows Attachment Manager scan and Mark-of-the-Web; staging for "Open" |
| `sanitize.rs`, `css.rs` | HTML sanitizing (ammonia allowlist, remote content removal; a variant for user-written HTML that keeps `https` images); conservative CSS parsing and serialization (cssparser) |
| `signatures.rs`, `signature_images.rs` | `signatures.json` (signatures and default per account); embeds signature images at save time (safe one-time download, magic-byte checks, optimization with the `image` crate, `data:` URI) |
| `identities.rs` | `identities.json`: sender aliases per account, validated on save and again at send time |
| `language.rs` | `language.json`: UI locale (`en` or `es-419`) shared with native strings such as the export dialog filter and notifications |
| `logging.rs` | `mindy.log`: content-free diagnostics (512 KiB × 2 rotation, 1 MiB cap) built only from fixed stages, kinds, reasons, and closed-set `HostEvent` codes (no hostnames) |

### UI (`src/`)

| File | Responsibility |
|---|---|
| `routes/+page.svelte`, `routes/+layout.svelte`, `routes/compose/`, `routes/message/`, `routes/contacts/` | Main window, global layout, and separate composer, reader, and contacts windows |
| `lib/api.ts` | Typed wrappers over Tauri `invoke` |
| `lib/os-open.ts` | Cold-start drain and live `shell:os-open` routing for `mailto:` links and local `.eml` files |
| `lib/window-geometry.ts` | `bottomClip`: measures maximized bottom overflow against monitor `workArea` and `innerHeight` to set `--window-clip-bottom` |
| `lib/commands.ts` | The one list of command names (`API_COMMANDS`, `SHELL_COMMANDS`); `commands.test.ts` checks it against Rust, `api.ts`, the mock and the [command table](#command-contract) |
| `lib/errors.ts` | Typed IPC errors and `userMessage(e)`, the only place error text lives (English and Spanish via `i18n`); no string parsing |
| `lib/types.ts`, `lib/ipc-types.generated.ts` | Types mirroring `model.rs` (`MessageRef`, `FolderRef`, summaries, details, `refKey`) and generated IPC bindings |
| `lib/store.svelte.ts`, `lib/stores/*.svelte.ts` | Reactive app state (Svelte 5 runes): `accounts`, `list`, `reader`, `selection`, `compose`, `contacts`, `prefs`, `ui`, and the `store.svelte.ts` facade |
| `lib/mail/*.ts` | The mail logic behind the store: `accounts`, `list`, `conversations`, `rows`, `selection`, `drag`, `actions`, `reader`, `compose`, `signatures`, `prefs` |
| `lib/contacts/*.ts` | Address book logic: `actions`, `add-offer.svelte.ts`, `add-on-reply`, `after-send`, `import`, `list`, `phone`, `rank`, `window-bridge` |
| `lib/mock.ts`, `lib/test-support.ts` | Browser-preview mock (throws the same typed errors as the backend) and test builders |
| `lib/shortcuts.ts`, `lib/keyboard.svelte.ts` | Keyboard shortcut map, presets and the pure matcher |
| `lib/editor/extensions.ts` | TipTap helpers: signature and quote blocks, paste sanitizing, signature insertion |
| `lib/locale.svelte.ts`, `lib/i18n/` | Typed `t(key)` / `tp(key)` translation catalogs (`en.ts`, `es.ts`, `index.ts`), current locale, persistence (native `set_language`/`read_language` or browser `localStorage`); see [TRANSLATING.md](TRANSLATING.md) |
| `lib/update.ts`, `update-service.ts`, `update-client.ts`, `update-notice.ts` | Updater state machine, service, Tauri transport (fail closed when unconfigured), main-window periodic re-check and announce-once controller |
| `lib/theme.svelte.ts`, `themes.ts`, `ui.svelte.ts`, `view.svelte.ts` | Theme registry and preference (light, dark, system, Brisa, Aire, Cristal; `localStorage`), dialog open state, list density and pane position |
| `lib/*.ts` (pure helpers) | Unit-tested helpers next to their `*.test.ts`: selection, list actions, folder actions, delete confirmation, attachment risk, link safety, special folders, autodiscovery, sender logos, accounts settings, identity selection, recipient suggestions, undo send, taskbar badge… |
| `lib/components/` | `Sidebar`, `FolderTree`, `MessageList`, `ConversationRow`, `RateLimitBanner`, `Reader`, `ConversationReader`, `MessageFrame` (sandboxed iframe), `ComposerForm` (shared form used by `/compose`), `InlineComposer`, `RichTextEditor` (TipTap), `ContactsView`, `ContactCard`, `ImportWizard`, `SettingsDialog` and one component per settings category, `AddAccountDialog`, `SpecialFoldersDialog`, `LinkWarningDialog`, `ConfirmDialog`, `Menu`, `ThemedSelect`, `Modal`, `TitleBar` (integrated window chrome: `decorations: false` on Windows/Linux with floating window controls top-right, and macOS native overlay traffic lights; empty areas carry `data-tauri-drag-region`, double-click toggles maximize; inert in the browser preview) |

**Capabilities and UIDPLUS.** `imap/capabilities.rs` defines the capability registry (`Capabilities`: MOVE, UIDPLUS, CONDSTORE, IDLE, SPECIAL-USE and the other checked extensions, read by `read_capabilities`) and `KeywordSupport`, which reads the keywords a selected mailbox accepts from its PERMANENTFLAGS. Capabilities belong to the connection; keyword support belongs to each SELECT or EXAMINE. `imap::connect` reads them once, right after LOGIN or AUTHENTICATE, and the connection keeps them next to its session (`PermittedSession.caps`, `TimedSession.caps`, and the watcher's own connection). Operations take `&Capabilities` from there, so one connection sends one CAPABILITY; a reconnect reads them again. `imap/uidplus.rs` reads the `APPENDUID` code (drafts, cross-account moves) and provides `uid_copy_tracked` and `uid_move_tracked`, which return the `COPYUID` mapping from source to destination UIDs; `src-tauri/src/imap/mutations.rs` calls them for move, archive, junk, and Trash operations to power session Undo (since v1.6.0). Each set expands up to `MAX_EXPANDED_UIDS`, and mismatched sizes give no mapping.

## Message identity and IPC contract

One identity everywhere: `MessageRef { accountId, folder, uidValidity, uid }` (Rust `message_ref.rs`, TS `types.ts`; `FolderRef` is the same without `uid`).

- **No ref without `uidValidity`.** It is required on every read or mutation of a message (open, flags, move, delete, forward/draft attachments, print, export, notification and toast targets). A bare UID never crosses IPC.
- **Server-side `select_bound`.** One function selects the folder and compares the server's UIDVALIDITY with the ref's before any command runs. Mismatch → `stale_folder`, nothing changed. Bulk actions such as emptying a folder are also bound to the max UID seen.
- **Row id = `refKey(ref)`.** List rows, selection, cursor, open message, menus, drag and pending actions hold refs, and the reader cache is keyed by `refKey`. `MessageDetail` carries its ref.
- **One reconcile rule.** Every list replacement goes through a single `reconcile(prev, next)`; refs from a different folder generation are dropped, never reinterpreted.
- **Typed errors.** See [Typed errors](#typed-errors).

## Typed errors

`AppError` (`error.rs`) serializes as `{ kind, detail?, retryAfter?, message }`. `kind` is a stable snake_case code (`ErrorKind`; `AppErrorKind` in `src/lib/errors.ts`). `message` is English for logs only; the interface never parses it, and neither does the backend: decisions are made on the variant, never on error text.

- **Network failures carry a typed cause** (`NoAnswer`, `Refused`, `Reset`, `Tls`, `Other`) derived from `io::ErrorKind` and timeouts at the point of failure. `host_guard.rs` and logging read that cause.
- **Every user-visible refusal is a `Rejected{code}` or a dedicated variant**; `Invalid(String)` is only for internal preconditions. `detail` holds codes and identifiers only, never server text.
- **Typed payloads instead of strings** where a result carries a reason: `MoveResult.reason`, rule-run problems and signature-image failures are `{ kind, detail? }` objects. `userMessage(e)` and its siblings in `errors.ts` turn them into English or Spanish text through `t(key)` / `tp(key)`.
- **SMTP errors** map to `auth`, `network`, `timeout` or `refused`, and SMTP connections go through `HostGuard` like IMAP.
- The browser-preview mock throws the same typed payloads.

## Command contract

Every command below is registered in the `invoke_handler` of `src-tauri/src/lib.rs`, implemented in a `src-tauri/src/commands/` module (or `shell.rs`) and wrapped in `src/lib/api.ts`. The names live once in `src/lib/commands.ts`; `commands.test.ts` checks them, and every argument name, against the Rust signatures and the browser-preview mock, and checks that this table lists exactly `API_COMMANDS`. Arguments are camelCase. A message-addressing argument is always typed: `message` / `messages` are `MessageRef` / `MessageRef[]`, `draft` / `previous` a `DraftRef` (= `MessageRef`), a `folder` that names a generation a `FolderRef`; a bare UID never crosses IPC. Errors are typed (see [Typed errors](#typed-errors)). Six more commands, `read_language`, `set_language`, `updater_configured`, `log_updater_failure`, `quit_app` and `cancel_quit`, are invoked directly by the desktop shell code (`SHELL_COMMANDS`: language, updater and quit) and are not in this table. Quit (tray) first emits `shell:quit-requested`: the interface dispatches every pending send at once and calls `quit_app` when all succeeded (immediately when none is pending), or `cancel_quit` when one failed (it is restored on screen); the backend exits by itself 15 s after the request unless cancelled.

`MessageSummary` carries `senderVerified: boolean` and `senderState?: SenderState`, and `MessageDetail` carries `senderState: SenderState`, all derived from `SenderCheck` as described in [SECURITY.md](SECURITY.md#authentication-of-the-sender); `OutgoingMessage` carries `source?` (the `MessageRef` being answered), `identityId?` (an alias owned by the same account), `html?`, `attachments?: {path}[]` (read at send time), `forwardAttachments?: {message: MessageRef, indexes}` (re-fetched from the server at send time) and `draft?: DraftRef`.

| Command | Purpose |
|---|---|
| `list_accounts` | `Account[]` in the user's order (each with its optional `authservId`) |
| `google_sign_in_available` | `bool`: whether this build embeds a Google OAuth client |
| `microsoft_sign_in_available` | `bool`: whether this build embeds a Microsoft OAuth client |
| `discover_mail_settings` | Server settings for an email address: built-in provider table, then the provider's autoconfig, then verified host guesses (see [Network destinations](SECURITY.md#network-destinations)) |
| `add_password_account` | `Account`; logs in before saving; the password goes to the credential store |
| `add_google_account` | `Account` after the browser PKCE sign-in (`loginHint?`) |
| `add_microsoft_account` | `Account` after the Microsoft browser PKCE sign-in for personal Outlook.com/Hotmail/Live or Microsoft 365 work/school (`loginHint?`, `kind?`: `"personal"` \| `"work"`) |
| `update_account` | Edits name, servers, security, username and optionally the password of an account; verifies the login before saving |
| `retry_account` | Explicitly retries an auth-paused account with a single interactive sign-in probe and wakes its watcher on success |
| `reauth_account` | Signs an OAuth account (Google or Microsoft) in again as the same address (`accountId`): the sign-in must be that account, its refresh token is replaced, the pause and cached token are cleared and the watcher restarts. Settings, rules, signatures, identities and the local index are kept |
| `cancel_sign_in` | Cancels the sign-in in progress (adding an account or signing in again), if any |
| `auth_paused_accounts` | `string[]`: the ids of the accounts whose credentials were rejected and wait for a sign-in or a retry |
| `rate_limited_accounts` | `Record<string, number>`: accounts currently rate-limited by their mail provider, mapped to the Unix epoch timestamp (ms) when the real host backoff ends |
| `reorder_accounts` | Saves the account order used by the sidebar, unified lists and pickers |
| `remove_account` | Removes the account, its secret, its header index file and its watcher |
| `set_check_interval` | `accountId, minutes \| null`: how often the account looks for new mail (1, 3, 5, 10 or automatic); restarts its watcher |
| `list_folders` | `Folder[]` with their resolved special role |
| `get_special_folders` | The manual special-folder mapping and the resolved roles of an account |
| `set_special_folders` | Saves the manual mapping (Trash, Junk, Drafts, Sent, Archive); refuses one folder for two roles |
| `create_folder` | Creates a mailbox after validating the name against a fresh LIST |
| `rename_folder` | Renames an ordinary mailbox |
| `delete_folder` | Deletes an ordinary mailbox (may permanently remove its contents); protected roles are refused |
| `move_folder` | Moves a mailbox under another parent |
| `folder_snapshot` | `{count, uidValidity, maxUid}`: what "empty folder" is bound to |
| `empty_folder` | Permanently deletes the Trash/Junk messages of that folder generation up to `maxUid`; returns how many |
| `mark_folder_read` | `accountId, folder`: marks every unread message of the folder as read; returns how many |
| `folder_status` | `{path, unseen, total}[]` through IMAP STATUS; folders the server refuses are omitted |
| `list_messages` | `MessagePage` (page 0 = newest); each summary carries `senderVerified` and `senderState` |
| `list_conversations` | `ConversationPage` of grouped folder conversations (#211) |
| `conversation_members` | `MessageRef[]` of members in a conversation, optionally including Sent replies (#211) |
| `conversation_action` | Applies a folder-scoped action (`ConversationAction`) to every member of a conversation (#211) |
| `cached_messages` | The header index rows of a folder and its UIDVALIDITY, with no network access |
| `list_unified_inbox` | `{messages, cursor, failures, total}`: the INBOX of every account merged newest first |
| `search_unified` | Flagged / Unread unified views searched on the server across accounts |
| `search_all` | Search across all accounts (inboxes or all folders) with sender, date, attachment and unread filters |
| `search_messages` | Server-side search in one folder (newest 100) |
| `get_header_cache_enabled` | `bool`: whether the encrypted header index is on |
| `set_header_cache_enabled` | Turns the header index on or off (off erases it) |
| `clear_header_cache` | Erases the header index |
| `get_notifications_enabled` | `bool` |
| `set_notifications_enabled` | Saves the notifications switch and applies it |
| `get_notification_sound` | `bool`: whether toasts play the Windows sound |
| `set_notification_sound` | Saves the sound switch |
| `send_test_notification` | Shows a native test toast |
| `set_taskbar_badge` | Turns the unread badge on the taskbar icon on or off |
| `get_sender_logo` | `email`: the brand logo data URI of the sender's organisational domain, or `null`; no IMAP access (see [SECURITY.md](SECURITY.md#sender-brand-logos)) |
| `get_brand_logos_enabled` | `bool` |
| `set_brand_logos_enabled` | Turns brand-logo lookups on or off |
| `clear_brand_logos` | Erases the cached logos |
| `get_general_settings` | General settings (keep in tray, start with Windows, tray unread badge); implemented in `shell.rs` |
| `set_keep_in_tray` | Keeps Mindy in the system tray when the window closes; implemented in `shell.rs` |
| `set_conversations` | Switches grouped conversation view on or off in `general.json` (#211); implemented in `shell.rs` |
| `set_autostart` | Starts Mindy with Windows; implemented in `shell.rs` |
| `set_tray_unread` | Shows the unread count on the tray icon; implemented in `shell.rs` |
| `set_window_backdrop` | Enables or clears the Windows 11 Mica backdrop for the Cristal theme; returns whether native translucency is active; implemented in `shell.rs` |
| `open_compose_window` | Opens a separate frameless compose window (`compose-<n>`) at `/compose?accountId=...` (with optional `handoffId` or draft coordinates); implemented in `shell.rs` |
| `focus_compose_window` | Shows, unminimizes, and focuses an existing `compose-*` window by label; implemented in `shell.rs` |
| `list_compose_windows` | Returns the labels of all currently open `compose-*` windows; implemented in `shell.rs` |
| `open_message_window` | Opens a separate frameless message reader window (`message-<n>`) at `/message?accountId=...&folder=...&uidValidity=...&uid=...`; implemented in `shell.rs` |
| `open_local_eml_window` | Opens a separate read-only message reader window (`message-<n>`) at `/message?localEmlId=...` for a validated `LocalEmlStore` token; implemented in `shell.rs` |
| `focus_message_window` | Shows, unminimizes, and focuses an existing `message-*` window by label; implemented in `shell.rs` |
| `list_message_windows` | Returns the labels of all currently open `message-*` windows; implemented in `shell.rs` |
| `take_pending_os_opens` | Drains `mailto:` and `.eml` OS open events captured before the main window mounted and switches future opens to live `shell:os-open` emission; implemented in `os_open.rs` |
| `get_local_eml` | Returns the parsed, sanitized `LocalEmlDetail` held in memory for an opaque `localId` token (never reads arbitrary filesystem paths from IPC); implemented in `os_open.rs` |
| `close_local_eml` | Releases an in-memory local `.eml` entry when its standalone reader window closes; implemented in `os_open.rs` |
| `get_message` | `MessageDetail` (its ref flattened into it; marks read per the setting; HTML sanitized; refused above the size cap; carries `senderState` derived by `SenderCheck`, always `unknown` in Junk). Remote images load only when `allowRemoteImages` is true, or the sender is trusted **and** the message is sender-verified, and never in Junk |
| `get_print_message` | `MessageDetail` with remote content blocked even for trusted senders; does not mark as read |
| `export_message` | Saves the original RFC 822 bytes to the path chosen in a save dialog, scanned and marked by Windows; `null` if cancelled |
| `list_trusted_senders` | `string[]` (lowercase emails, sorted) |
| `trust_sender` | Adds the address (case-insensitive, deduplicated); an invalid email is rejected and nothing changes |
| `untrust_senders` | `emails: string[]`: removes all of them in one atomic write |
| `get_list_authenticity_marker` | `bool`: whether unverified senders show a discreet marker in the Inbox list (default `true`, stored in `general.json`) |
| `set_list_authenticity_marker` | Saves the Inbox unverified-sender list marker setting in `general.json` |
| `set_flag` | `messages, flag, enabled`: `flag` is `seen`, `flagged` or `answered`; each folder generation is bound by its own `select_bound` |
| `move_messages` | Moves messages of one folder generation to a folder of the same account; returns an optional session undo group id when the server reported `COPYUID` |
| `move_across_accounts` | `MoveResult[]`: copies to the other account, then removes the original, one message at a time; refusals are typed `{kind, detail?}` reasons; carries an optional `undo` group id when every moved message returned `APPENDUID` |
| `delete_messages` | `DeleteResult {outcome: "trashed" \| "deleted", undo?}`: to Trash (with optional undo group id from `COPYUID`); permanent only when already in Trash **and** `allowPermanent` (the user confirmed), else `confirm_permanent_delete` (never undoable) |
| `report_spam` | "Report spam" (to Junk, read, `$Junk` when the server allows) / "Not spam" (back to INBOX); returns an optional session undo group id when the server reported `COPYUID` |
| `undo_move` | `UndoOutcome {restored, skipped, refused?}`: undoes a recent move, archive, junk or Trash action by session `groupId` after verifying destination/source `UIDVALIDITY` and destination UID existence (memory-only `UndoHistory`, cap 10, never guesses) |
| `send_message` | SMTP send through the account; stores `\Answered` on `message.source` after success and returns `{answered: "stored" \| "failed" \| "none"}`; the copy is appended to Sent except on Gmail and Outlook.com |
| `send_imip_reply` | Builds an RFC 6047 iMIP `METHOD:REPLY` (`text/plain` + `text/calendar; method=REPLY`) and sends it through the account's SMTP transport; stores `\Answered` on `input.source` when provided and writes nothing to disk |
| `save_attachment` | Saved path, or `null` if cancelled; the effective name is classified, a risky one is confirmed, and the file is scanned and marked by Windows |
| `save_inline_image` | Saves an inline message image from the reader via the native save dialog (`<= 25 MiB`, filename sanitized, scanned and marked by Windows); `null` if cancelled |
| `open_attachment` | Stages the attachment in Mindy's temp folder, scans it and opens it with the default app; risky types are refused |
| `pick_attachments` | `{path, name, size}[]` from the native file picker (empty if cancelled) |
| `describe_attachments` | `{path, name, size}[]` for files dropped on the composer |
| `pick_inline_image` | Opens the image file picker for a message body, validates, and optimizes (<= 1600 px) |
| `prepare_inline_image` | Validates and optimizes pasted image bytes into a `data:` URI |
| `save_draft` | `DraftSaved {draft, previousRemoved}`: appends to the Drafts folder, then removes `previous` |
| `get_draft` | `DraftDetail {draft, message, bcc, inReplyTo, identityId}` |
| `delete_draft` | `bool`: false when kept (no UIDPLUS, or another folder) |
| `list_identities` | `Identity[]` of an account |
| `save_identity` | `Identity` (created when `id` is empty; validated) |
| `delete_identity` | Removes the alias |
| `list_rules` | `Rule[]` of an account, plus rules that cannot run |
| `save_rule` | Creates or updates a rule (validated) |
| `delete_rule` | Removes a rule |
| `reorder_rules` | Saves the rule order |
| `apply_rule_now` | Applies one rule to the Inbox now; returns matched, moved and typed problems |
| `list_signatures` | `{signatures, defaults}` |
| `save_signature` | `Signature`; created when `id` is empty; HTML sanitized, images embedded (`signature_images::embed_images`; failures are typed and leave the link) |
| `delete_signature` | Removes it and clears the defaults pointing at it |
| `pick_signature_image` | `{src, width, height, name} \| null`: native file dialog, optimized `data:` image |
| `optimize_signatures` | `{updated, embedded, optimized, failed[]}`: runs the same pipeline over all saved signatures |
| `set_default_signature` | `accountId, signatureId \| null, kind` (`new`, `reply` or `both`) |
| `load_address_book` | `{contacts, groups, frequency}`: the book without photo bytes (`hasPhoto` says which contacts have one); `frequency` maps lowercase addresses to their counts |
| `save_contact` | `Contact` (validated; id and uid set when new). `photo`: `{kind: "keep"}` or null keeps it, `{kind: "remove"}`, or `{kind: "upload", dataBase64}` (size-checked before decoding, re-encoded as JPEG) |
| `delete_contacts` | Removes contacts, their photos and their group memberships |
| `save_group` | `Group` (created when `id` is empty); every member must be a contact |
| `delete_group` | Removes the group; its members stay in the book |
| `get_contact_photo` | `string \| null`: the photo as a `data:` URI, for display only |
| `pick_contact_photo` | `string \| null`: base64 of the image file picked in the backend's open dialog, for `save_contact`'s upload; null when cancelled |
| `record_sent` | Counts each address once per message, while counting is on. Called once the server accepts a message: `mail/compose.ts` hands the To, Cc and Bcc addresses to `contacts/after-send.ts`, which calls it and then reloads the book. Nothing is called for undo, a failed send or a draft |
| `get_contact_settings` | `ContactSettings {addOnReply, countRecipients, defaultCountry}`; `defaultCountry` is the ISO code used for phone numbers without a country (Argentina by default) |
| `set_contact_settings` | Saves the settings; switching counting off clears the counts first |
| `export_contacts` | `{written} \| null`: vCard 3.0 or 4.0 written to a file the user picks in the backend's save dialog; null when cancelled. Plaintext by design |
| `erase_contacts` | Deletes the book, its photos and the book key; the settings are kept |
| `open_contacts_window` | Opens the contacts window (label `contacts`, route `/contacts`, capability `contacts.json`), or focuses it when open; returns the label |
| `start_import` | `ImportPreview \| null`: the backend's file dialog (vCard `.vcf` or CSV); reads the file (size checked from metadata, then decoded), parses it (vCard, or Google and Outlook CSV by header), and keeps the rows in memory under an opaque `importId` (30 minutes, at most 3). Writes nothing; null when cancelled |
| `commit_import` | `{importId, defaultAction, overrides}` → `ImportSummary`: one locked book write (all or nothing) that merges, skips or adds each duplicate (default `merge`; `overrides` change single rows), then stores the photos. The session closes on success and is kept on failure |
| `cancel_import` | `{importId}`: drops an open import without writing anything; an unknown id is ignored |
| `unsubscribe_one_click` | `{message}` → `string`: sends an RFC 8058 one-click HTTPS POST (`List-Unsubscribe=One-Click`) via `safe_http::post_form` after re-verifying the message on the server; refuses Junk, unverified senders, plain HTTP and non-public IPs; returns the destination host |
| `list_subscriptions` | `{accountId?}` → `SubscriptionsList`: groups mailing lists/newsletters from the local header index by `List-Id` or sender email, sorted by message volume, excluding Sent/Drafts/Trash/Junk |
| `block_sender` | `{accountId, senderEmail}` → `BlockSenderResult`: creates a single deduplicated mail rule moving future mail from `senderEmail` to Junk (reuses/re-enables any existing block rule) |
| `sweep_sender_preview` | `{accountId, senderEmail, folderPath?}` → `SweepPreview`: runs server-side IMAP `UID SEARCH FROM` (filtered to exact sender email) and returns the exact server count and bound `MessageRef`s newest first |
| `sweep_sender_execute` | `{accountId, messages, action, keepLatest}` → `SweepResult`: deletes or moves the confirmed sweep targets via IMAP, optionally keeping the single latest message, and updates the local header index |

### Events (backend to UI)

| Event | Payload | Sent when |
|---|---|---|
| `mail:new` | `{accountId}` | New INBOX messages arrived (UID above the last one seen); the interface refreshes the list, which carries the new rows |
| `mail:changed` | `{accountId, folder}` | The INBOX changed (new mail, flags, expunge); the UI refreshes badges and the list when it shows that INBOX or the unified view |
| `mail:folder-status` | `{accountId, status}` | Best-effort `STATUS INBOX (MESSAGES UNSEEN)` emitted by a watcher right before `EXAMINE`; updates unread badges without extra command sessions |
| `mail:rate-limit` | `{accountId, retryAt}` | An account entered (`retryAt: number`, Unix epoch ms) or exited (`retryAt: null`) provider IMAP rate-limiting/throttling; updates the per-account `RateLimitBanner` (#224) |
| `watcher:status` | `{accountId, status}` | Watcher connection or auth status change (for example `HostUnresponsive`, `Auth`, or persistent reconnect failures; routine transient `HostPaused` backoffs are suppressed) |
| `shell:open-message` | `{kind: "message", accountId, folder, uidValidity, uid}` or `{kind: "folder", accountId, folder}` | A notification was clicked: a message (its ref flattened) or a grouped notice (the folder only) |
| `shell:compose` | `{handoffId?, accountId?}` | Routes a compose request to the main window when a separate compose window is not used |
| `shell:os-open` | `{kind: "mailto", to, cc, bcc, subject, body}` or `{kind: "eml", localId, fileName}` | An OS `mailto:` link or local `.eml` file arrived via single-instance handoff or macOS `RunEvent::Opened` after the main window mounted |
| `compose:window-closed` | `{label}` | A separate `compose-*` window closed |
| `message:window-closed` | `{label}` | A separate `message-*` window closed |
| `shell:toast-action` | `{action, accountId, folder, uidValidity, uid}` | The toast's Reply button (Flag and Delete run in the backend and fail through `shell:toast-error`) |
| `shell:quit-requested` | none | Tray Quit: refuse and notify while a send is owned, otherwise call `quit_app`; there is no automatic retry or forced exit |
| `shell:toast-error` | `{action, message, error}` | A toast Flag or Delete failed; `error` is the typed error |

### Unified inbox

"All inboxes" loads each account's `INBOX` independently from the frontend via concurrent `list_messages` calls and merges each account's rows incrementally newest first (date, then UID desc, then account id; undated last) as soon as it resolves. Healthy accounts appear live immediately while slower or failing accounts keep their cached header-index rows (`display`-only) until they settle into live rows or a typed `UnifiedFailure` banner. Per-account pagination state (`unifiedAccounts`) tracks whether each account is exhausted or failed so "Load more" only fetches non-exhausted accounts (or retries failed ones), and `mail:changed` on `INBOX` refreshes only the changed account(s) across the 300 ms debounce window. Opening, flagging, moving and deleting use each row's own `accountId` and `folder`. Search (`search_all`) and Unread/Flagged (`search_unified`) still run across accounts via their unified commands. (`list_unified_inbox` remains exported in the backend command surface for parity.)

## Background watchers (IMAP IDLE)

- One tokio task per account (`watch::Watchers`), started at app start (deferred by `BOOT_WATCH_DELAY`, 2 s, so interactive INBOX sync runs first) and immediately when an account is added, stopped when it is removed (a `watch` channel signals cancellation; an account missing from state also ends the task).
- In **automatic mode (default)** when the server advertises `IDLE`, the watcher opens its **own** IMAP connection (`AppState::connect`), never the shared command session, runs `STATUS INBOX` (best-effort) then `EXAMINE INBOX`, and enters `IDLE`. No lock is held while waiting.
- **IDLE renewal.** IDLE is re-issued (DONE + IDLE, then a fetch) every 10 minutes with bounded per-account jitter. `IdleLearner` learns per account when the server or a middlebox closes idle connections: when the connection is closed during IDLE at a consistent elapsed time (two drops within 30 % of each other), the renew interval becomes 75 % of the shorter one (min 20 s, max 10 min), so IDLE is renewed before the drop; learned intervals persist instead of resetting every hour. A closed IDLE reconnects quietly: it is logged only every third drop in a row and when the learned interval changes, and `watcher:status` suppresses routine transient `HostPaused` backoffs while still reporting persistent `HostUnresponsive`, `Auth`, or real reconnect failures. A server without `IDLE` is polled every minute through the account's cached command session (`AppState::with_background_session`), running `EXAMINE INBOX`, `UID SEARCH UNSEEN`, and `UID FETCH` without opening a second connection or logging out.
- **Interval mode.** The per-account setting `checkMinutes` (`Account.check_minutes`, `accounts.json`, user-entered; 1, 3, 5 or 10, absent = automatic) polls through the account's cached command session (`AppState::with_background_session`) instead of opening a dedicated connection or logging out every cycle: `EXAMINE INBOX` (same UIDVALIDITY handling), best-effort `UID SEARCH UNSEEN`, fetch above `last_seen`, notify, sleep. `set_check_interval(accountId, minutes | null)` validates and saves it (`AppState::set_check_minutes`), then restarts that account's watcher (`Watchers::start` cancels the previous task).
- **Resume from sleep.** `Watchers::watch_clock` compares the wall clock every 30 s; a jump of more than twice that (the computer slept) bumps a `watch` counter every watcher listens to. Before reconnecting, each watcher waits a deterministic per-account stagger of `0–6 s` (`WAKE_STAGGER_MAX`, #333) so multi-account setups on the same server do not burst simultaneously after wake. An IDLE watcher then ends IDLE with a short DONE timeout and fetches (a dead connection reconnects quietly); an interval watcher checks at once.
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
3. `imap/` performs the operation on the server; results map to `model.rs` types.
4. `get_message` runs HTML through `sanitize.rs` before returning, with remote images blocked unless approved for that call or the sender is trusted.
5. The UI updates the store (`store.svelte.ts` and `src/lib/mail/*`); `MessageFrame` renders the sanitized HTML in a sandboxed iframe.

## What is persisted

Settings files are JSON in the app config directory, written atomically through `store::write_atomic`. None of them holds mail.

| Data | Where |
|---|---|
| Account settings (server, port, security, username, display name, order, new-mail check interval, manual special-folder mapping, learned authserv-id) | `accounts.json` |
| Trusted senders (email addresses) | `trusted_senders.json` |
| Message rules (per account, only what the user entered) | `rules.json` |
| Signatures and the default signature per account | `signatures.json` |
| Sender identities (display name, address, Reply-To) | `identities.json` |
| Notifications on/off and sound | `notifications.json` |
| Keep in tray, conversations view | `general.json` (`keepInTray` and `conversations`; "Start with Windows" is the OS autostart entry, not a Mindy file) |
| Main window position, size, and maximized state | `window-placement.json` (normal physical bounds + `maximized`, validated against current monitor work areas on startup) |
| UI language | `language.json` (desktop); `localStorage` in the browser preview |
| Brand-logo switch | `brand_logos.json` |
| Address book settings (`addOnReply`, `countRecipients`, `defaultCountry`) | `contacts-settings.json` (config directory, plain JSON, no personal data) |
| Theme, list density and pane position, keyboard preset, reader zoom, sidebar collapsed state | `localStorage` in the webview (UI preferences) |
| Passwords, OAuth refresh tokens | OS credential store |
| Message headers (sender, subject, date, flags, preview, `senderVerified` verdict, and MDYC3 threading/list/keyword fields: `messageId`, `inReplyTo`, `references`, `listId`, `listUnsubscribe`, `listUnsubscribeOneClick`, `keywords`, `gmThreadId`, `senderState`; no recipients or sizes) | Encrypted index `cache/<account id>.bin` in the app data directory; on by default, erasable in Settings → Privacy and security |
| Header index on/off; accounts whose index file could not be removed yet | `cache-settings.json`, `cache-pending-removal.json` in the app data directory |
| Encrypted address book (contacts, groups, favorites, notes, EXIF-stripped photos, optional recipient counts) | `contacts/book.bin` and `contacts/photos/<id>.bin` in the app data directory; erasable in Settings → Privacy and security → Contacts |
| Index, logo-index, and address-book encryption keys | OS credential store (`cache-key` of service `app.mindy.mail`, the logo key, and `contacts-key`) |
| Brand-logo cache (encrypted index and logo files) | `%LOCALAPPDATA%\app.mindy.mail\logos\`; erasable in Settings → Privacy and security |
| Toast avatars and button icons | `%LOCALAPPDATA%\app.mindy.mail\avatars` and `toast-icons` (small image files, at most 200 avatars) |
| Diagnostics (no mail data) | `mindy.log` and `mindy.log.1` in the app log directory, 512 KiB each (1 MiB total) |
| Attachments | Only where the user chooses to save them, plus the temporary copy of "Open" (wiped at start and exit); files to send are read from their original location at send time, forwarded ones are fetched from the server and never cached |
| Message bodies, folder lists, sessions, access tokens | Memory only; gone on exit |

## Settings files and account removal

- **Versioned settings (`json_store.rs`):** `JsonStore<T>` keeps a top-level `version` next to the store's fields and writes through `store::write_atomic`. A missing file reads as the default. A file that cannot be parsed is moved aside as `<name>.corrupt-<millis>` and reported, never overwritten. A file written by a newer Mindy is refused and left unchanged. Existing stores (accounts, rules, signatures, identities, trusted senders) keep their unversioned files and their current read errors.
- **Account removal (`forget.rs`):** `ForgetAccount` is implemented by each per-account store that `remove_account` cleans (rules, signatures, identities). `forget_everywhere` calls each one once, in order, and returns the failures; `remove_account` logs them and continues. The header index (`CacheStore::remove_account`, which keeps a retry list) and the in-memory notification targets are cleaned separately.
- **OAuth scopes (`oauth.rs`):** `authorization_url_with_scopes` and `microsoft_authorization_url_with_scopes` append extra scopes after the sign-in set. Sign-in passes none, so the consent URL is unchanged (tests pin the scope strings). Token exchange and refresh still send the sign-in scope set; a feature that adds a scope must send it there too and check the granted scopes.

## Local header index

Supersedes the earlier "nothing stored locally" rule **for headers only**; bodies and attachments are still never written.

- **Format** (`cache.rs`): `MDYC3` magic, a 12-byte random nonce, then the AES-256-GCM ciphertext of a JSON document `{folders: {path: {uidValidity, highestUid, highestModseq, messages: [...]}}}`. A message row (`StoredRow`) holds **only** `uid`, `from`, `subject`, `date`, `seen`, `flagged`, `answered`, `preview`, the `senderVerified` verdict, and the MDYC3 header fields `messageId`, `inReplyTo`, `references`, `listId`, `listUnsubscribe`, `listUnsubscribeOneClick`, `keywords`, `gmThreadId` and `senderState`; recipients, size and attachment information are never persisted (a regression test decrypts a file and checks the exact key set). MDYC3 rows are read from the `HEADER.FIELDS` block that `imap/listing.rs` `summary_items` requests: Message-ID and In-Reply-To lose their angle brackets and any value with quotes, brackets, whitespace or control characters is dropped; References keeps the root and the last ten ids; List-Unsubscribe is cut at 1024 bytes. Gmail accounts add `X-GM-LABELS` only when they advertise `X-GM-EXT-1`; `commands/conversations.rs` also fetches `X-GM-THRID` via `imap::gmail_thread_ids` to group Gmail conversations and caches `gmThreadId` in the row. Caps are applied when a listing is read and again when a row is stored (`cache::cap_*`). The account id is bound as associated data, so a file moved to another account fails authentication. Writes go through `store::write_atomic` (temporary file, then rename).
- **Key:** 32 random bytes from the OS, base64 in the credential store under `cache-key` (created on first use through the `SecretStore` abstraction, like passwords). Tests inject a fixed `KeyProvider` and never touch the real keychain.
- **Discard and rebuild:** an unreadable, tampered, wrong-key or mismatched file is deleted and treated as empty; a folder whose UIDVALIDITY differs from the server's is dropped and rebuilt.
- **Cap and bounds:** newest 2,000 messages per folder. A sync fetches envelopes of at most the newest 200 UIDs above the watermark (found with `UID SEARCH`, which returns every new UID as plain integers before the 200-envelope cap is applied; only envelopes are limited); a bigger gap rebuilds the index from the newest rows and older rows are added on demand as pages are read adjacent to what the index holds.
- **One writer:** the app is single-instance (`tauri-plugin-single-instance`, registered first in `lib.rs`): a second launch focuses/shows the existing window and exits, except the `--minimized` autostart launch, which stays hidden. This guarantees one process writes the cache files, so erase/disable and account removal cannot race another instance's sync.
- **Concurrency:** every read/write takes the store lock and re-reads the persisted on/off setting inside it, so no write follows a successful disable or erase (also from a second app instance). Accounts removed in this run are tombstoned so an in-flight sync cannot recreate their file. If deleting an account's file fails, the error reaches the UI, the id is recorded in `cache-pending-removal.json` and retried (failures logged) by `retain_accounts` at startup.
- **Commands:** `cached_messages(accountId, folder)` returns the cached rows and their UIDVALIDITY (`CachedPage`) without any network access. `list_messages` and `list_unified_inbox` stay server truth: with the index on they run `imap::list_slice`, which EXAMINEs the folder, fetches only UIDs above the highest cached one (with previews), refreshes flags for the cached UID range (`UID FETCH lo:hi (UID FLAGS) (CHANGEDSINCE m)` when the server advertises CONDSTORE and a MODSEQ is known, otherwise all flags in the range), removes UIDs missing from `UID SEARCH UID lo:*`, reads the requested page from the server (reusing cached previews so only new messages need a body-prefix fetch), saves the index and returns the folder's UIDVALIDITY with the page. `set_flag`, `move_messages`, `delete_messages` and `get_message` mirror their effect into the index. `get_header_cache_enabled`, `set_header_cache_enabled` (off erases) and `clear_header_cache` serve Settings → Privacy and security; `remove_account` deletes the account's file and startup removes files of unknown accounts.
- **Frontend:** opening a folder (or the unified views) first shows `cachedMessages`, marked "Syncing…", and replaces them with the server result. If the server fails first or the cache arrives late, the cached rows are still shown with an error banner and Retry. In the unified list, accounts that failed keep their cached rows. Cached header-index rows that carry `uidValidity` can be opened and deleted immediately (sending the row's `MessageRef`, which the backend validates with `select_bound` and refuses with `stale_folder` on generation mismatch, rolling back and reloading), while `unbound` rows without a generation remain display-only, flag/move actions still sync first, and compose still requires the fetched message detail. Unread and flagged unified views filter the cached inboxes until the server search returns.

## Sealed stores

`sealed_store.rs` is the one file format for encrypted local files: `MAGIC | nonce (12 random bytes, new for every write) | AES-256-GCM ciphertext and tag`. The magic names the format, the AAD binds a file to its owner (the account id for the header index, the store name for any other store), and each store has its own key entry in the credential store (`cache-key` for the header index; the address book uses `contacts-key`, shipped in v1.4.0). A key is created on first use and is never shared between stores, so erasing one store cannot touch another.

- `SealedStore::read`: `None` for a missing file; an error for a file that does not authenticate. It never reads such a file as empty, so a later write cannot silently replace it.
- `SealedStore::write`: seals with a fresh nonce and replaces the file atomically (`store::write_atomic`).
- `SealedStore::erase` deletes the file; `KeychainKey::delete_entry` deletes the key. Once the key is gone, the old file cannot be opened.
- The header index keeps its own reader (`cache.rs`), which discards an unauthenticated file and rebuilds it from the server. Its bytes are unchanged: the same `MDYC3` magic, the account id as AAD and the `cache-key` entry.

## Address book storage

`contacts/` (shipped in v1.4.0) keeps the address book under `<app data>/contacts/`; `commands/contacts.rs` is its IPC. Settings are `contacts-settings.json` in the config directory (plain JSON through `JsonStore`, no personal data):

- `book.bin`: one sealed file (magic `MDCT1`, AAD `contacts/book`, key entry `contacts-key`) holding contacts, groups and the recipient frequency counter (`BookFile`, `version` 1).
- `photos/<contact id>.bin`: one sealed file per photo (magic `MDCP1`, AAD `contacts/photo/<id>`, same key), holding a `data:image/jpeg` URI. Every photo is decoded, turned upright from its JPEG EXIF Orientation (read by a small bounded parser in `photo.rs`, applied to the pixels before fitting), and re-encoded as a fresh JPEG (fit to 256 px, flattened onto white, quality 82 with fallbacks for noisy images), so EXIF, GPS and text chunks never reach disk; the output is capped at 64 KiB. Accepted input: PNG, JPEG, GIF (first frame), WebP; SVG is refused.
- The book key uses `KeyPolicy::CreateOnlyIfAbsent`: an entry that exists but cannot be decoded is an error and is never overwritten. The header index keeps `ReplaceUnreadable`.
- A book that does not open is `AppError::Unreadable` (kind `storage`, detail `unreadable`). Every write refuses while it is unreadable; only `ContactStore::erase_all` removes it, on explicit user request.
- Every mutation is one locked read-modify-write; a failed change writes nothing. A save prepares its photo before the lock, and touches the photo file only after the book is written.
- Ids are canonical lowercase UUIDs (safe as file names). Notes keep line breaks; every other field is single-line.
- `contacts/decode.rs` (v1.4.0) reads an import file under the 20 MB cap, checking the size from metadata before reading, and decodes it from a BOM (UTF-8, UTF-16 LE or BE), strict UTF-8, or Windows-1252, reporting which one was used.
- `contacts/import.rs` `check_overrides` refuses a row choice that is out of range, repeated, or not a duplicate in the run. It runs on the apply result inside the locked book write, so a refused commit writes nothing (`import_override`).
- `contacts/vcard.rs` reads vCard 2.1, 3.0, and 4.0 (2.1 quoted-printable and bare parameters included) and writes vCard 3.0 and 4.0 without storing anything: unfolding, quoted parameters, escapes and inline photos are read; remote PHOTO URLs are ignored; input caps refuse oversized files with `TooLarge`; output is CRLF, folded at 75 octets, with `\`, `,`, `;` and newlines escaped.

## State and session model

`AppState` (`state.rs`) is managed Tauri state holding the account list, one lazily opened IMAP session slot per account (a mutex-guarded `ImapSession`), cached OAuth access tokens, and the credential store behind a trait (`KeyringStore` in production, `MemoryStore` in tests). Everything in it is memory only and is rebuilt after a restart; only account settings persist (`accounts.json`), with secrets in the keychain. The header index is separate managed state (`CacheStore`). Commands never hold a global lock: they lock only the slot for the account they use. Other managed state: `TrustedSenders`, `SignatureStore`, `IdentityStore`, `RuleStore`, `BrandLogos`, `ContactStore`, `ContactSettings`, `ImportSessions`, `UndoHistory`, `NotificationSettings`, `Language`, `GeneralSettings`, `WindowPlacement`, `NotificationTargets`, `TrayState`, `Watchers`, and `Keepalive`.

## Session reuse and reconnect

- One IMAP session per account is kept and reused.
- `with_session` runs reads and idempotent changes (list, fetch, search, set flags). Before using a cached session it is probed with `NOOP`; a connection failure drops the session, reconnects once, and retries the operation once.
- `with_session_once` is the **replay policy for operations that must not happen twice**: `move_messages`, `delete_messages`, `report_spam`, `undo_move`, `save_draft`/`delete_draft`, `empty_folder`, `conversation_action`, and the append of the Sent copy after SMTP. A cached session that no longer answers is replaced *before* the operation starts; once the operation has begun, a connection failure is returned to the caller and the operation is never re-run, because the server may already have applied it. Folder create/rename/delete follow the same rule. When adding a command that changes server state non-idempotently, use `with_session_once`.
- **Move, delete, and append never re-run** after a connection failure; a dead session is reconnected before they start, so they cannot happen twice.
- Server refusals (NO/BAD) are returned to the user and do not drop the session.
- **At most two connections per account**: the watcher's own and the one cached session (commands hold the slot lock, so they never open a second one). Every new connection, watcher or on-demand, goes through `AppState::connect_with`.

- **OAuth token recovery (`oauth.rs`, `state.rs`, #334).** Cached `AccessToken` entries track expiry on both the monotonic clock (`expires_at: Instant`, immune to backward wall-clock adjustments) and the wall clock (`expires_at_wall: SystemTime`, which advances across sleep/hibernation when the monotonic clock freezes). If a cached token is still rejected with an auth error on IMAP (`connect_for`) or SMTP (`smtp_attempt_with_pause`), Mindy evicts the stale token and performs a single transparent refresh-and-retry before pausing the account.

### Host-level limits (`host_guard.rs`)

Shared hosting firewalls (cPanel CSF/LFD) block IPs that connect too often or keep retrying a silent server. `AppState::connect_with` resolves the IMAP host and uses the first resolved IP as the key, so accounts on different names of one server share a `HostGuard` entry:

- **Shared backoff.** A connect timeout (no answer within 20 s TCP / 45 s full connect), a refused/aborted connection, or an IMAP `UNAVAILABLE`/throttling response (`Outcome::Busy` / `AppError::Busy`, #224) backs off *all* accounts on that host: 30 s, 1, 2, 4, 8, then 15 minutes (capped), reset by any connection or command that succeeds. After the pause only one probe connects; the others wait for its result. A server that answers but rejects the login counts as reachable. When an account enters or exits provider rate-limiting, `AppState` emits `mail:rate-limit` (`{ accountId, retryAt }`) so the UI displays a calm per-account `RateLimitBanner` (also hydrated on startup via `rate_limited_accounts`) and clears it automatically after the next successful IMAP command.
- **Warning.** After 3 consecutive timeouts the error becomes the typed `host_unresponsive` ("The server isn't responding. Your IP may be blocked by the host's firewall."), shown as the account's red "!" and returned by UI actions.
- **Budget.** Rolling per-host budgets scale with `accounts_on_host` within safe caps (`max(8, 3 * N).min(20)` per 60 s burst and `max(30, 12 * N).min(96)` per rolling hour, #333), with dedicated interactive headroom (`2` burst / `6` hourly slots reserved for `Priority::Interactive` so background watchers cannot starve user actions). When used up, new connections fail with the typed `host_paused` error (calmly shown as reconnecting shortly with `retryAfter` and automatic quiet retry in the UI); watchers sleep until the pause ends with bounded per-account jitter.
- Pauses are logged once per pause (`mindy.log`, stage `host`, closed-set `HostEvent` under `"-"` with no hostnames), not per attempt. Tests use the paused tokio clock.
- IDLE watchers do not share the command session; each holds its own connection (see above), so a long `IDLE` never blocks a command. Non-IDLE and `checkMinutes` interval watchers reuse the cached command session (`AppState::with_background_session`) to avoid extra connections.

## Identities and sending

An identity is `{id, displayName, email, replyTo?}` owned by one account in `identities.json`. It only changes the `From` and `Reply-To` headers; SMTP sign-in and server settings remain the selected account's. `IdentityStore::resolve(accountId, identityId)` is called first in `send_message` and rejects unknown or foreign ids; `validate` runs on save and again when building the message. The server must permit sending as the alias.

## Language

The UI calls typed `t(key)` / `tp(key)` helpers backed by catalogs in `src/lib/i18n/` (`en.ts`, `es.ts`, `index.ts`) for every visible string; the locale (`en` or `es-419`, default `es-419`) is a Svelte rune so changes re-render live. On desktop the choice is written by `set_language` (writes are serialized so rapid changes persist in order) and read at startup by `read_language`; native-side strings (notifications, the export dialog filter) read the same `Language` state so they match the UI.

## Undo send

The composer registers send preparation before awaiting its draft save, then hands the snapshot to `createUndoSend` (`undo-send.ts`), which waits five seconds before invoking `send_message`. Undo cancels during the delay; closing the composer does not. Tray Quit refuses and shows a notice while preparation, the undo window or delivery is active; the user can retry after the send settles. Five seconds is not a delivery deadline. Operating-system shutdown or process termination can still discard an in-memory message.

## Folder management

`folder_management::prepare` validates against a fresh LIST (consistent single-character hierarchy delimiter, no control characters or wildcards `*`/`%`, no empty path segments) and refuses any path that is, or contains, `INBOX` or a mailbox the server flags with a special-use role (sent, drafts, trash, junk, archive, all). Roles come from LIST special-use attributes in `imap/folders.rs`. Archive and junk actions in the UI move messages to the account's role folder via `move_messages`.

## Updater trust

The updater plugin is registered at startup only if `updater_trusted` accepts the build's `plugins.updater` config: the `pubkey` must be base64 of a valid minisign public key, and `endpoints` must be a non-empty list of HTTPS URLs with a host and no credentials. The checked-in `tauri.conf.json` has neither, so default builds have no updater at all (`updater_configured` returns false and the UI shows that updates are unavailable). The release workflow overlays key and endpoint only for explicitly signed builds; see [RELEASING.md](RELEASING.md). In the main window, `src/lib/update-notice.ts` checks on startup when configured, re-checks silently every 6 hours (and on window focus when at least 6 hours have elapsed since the last check), and surfaces available updates via a discreet title-bar notice plus a once-per-version toast. It never downloads or installs without the user confirming in **Settings → Updates**, bounds the installer download with an explicit timeout while reporting progress and installer-launch phases, grants `core:resources:allow-close` so rechecks can release prior `Update` handles, logs failed steps (`check`, `download`, `install`) as closed-enum notes to `mindy.log`, and relies on Tauri to verify the artifact signature against the embedded key. Errors leave the installation unchanged. This is separate from Windows Authenticode code signing.

## TLS

Every TLS connection (IMAP, SMTP, autodiscovery probes and HTTPS fetches) verifies the server with the operating system's certificate store through rustls and `rustls-platform-verifier` (CryptoAPI on Windows, Security.framework / Keychain on macOS, system trust store on Linux), with the `ring` crypto provider. `tls.rs` holds the one client configuration and the one HTTPS client builder; lettre (SMTP) and reqwest use the same verifier through their own features. Hostname verification is always on and there is no option to skip verification: if the platform verifier cannot start, the connector is built with an empty root store and every handshake fails instead of falling back to weaker trust. A root CA that a company or an antivirus installed in the OS certificate store is therefore accepted without a list of Mindy's own.

## Build toolchain

- Rust stable, Node 20+ (CI uses 22), Tauri prerequisites.
- On Windows, cargo needs the MSVC environment. Git Bash's coreutils `link` shadows the MSVC linker, so run cargo and Tauri from PowerShell or from a shell where `vcvars64.bat` of the Visual Studio 2022 Build Tools has been loaded.

## Dependencies worth a note

- `@tiptap/pm` is listed on purpose although no source file imports it: it is the required peer dependency (pinned to the same version) of `@tiptap/core`, which provides the ProseMirror packages the editor runs on. npm 7+ would install it automatically, but declaring it keeps the version under our control and the lockfile explicit; removing it would leave that version to implicit resolution.
- Rust duplicate crate versions are checked by `cargo deny`; `src-tauri/deny.toml` lists every tolerated duplicate with the upstream crate that causes it. Mindy's own direct dependencies are kept on the newest version.

## Testing and CI

CI ([`ci.yml`](../.github/workflows/ci.yml)) and the release workflow run exactly these gates; run them locally before a pull request:

| Command | Checks |
|---|---|
| `npm test` | Frontend unit and component tests (Vitest), including the IPC contract test `commands.test.ts` |
| `npm run check` | Svelte and TypeScript checks |
| `npm run lint` | ESLint, no warnings allowed |
| `npm run build` | Production frontend build |
| `npm run test:visual` | Playwright visual regression suite against baseline screenshots (also runs in the Playwright `visual` CI job) |
| `cargo fmt --check --manifest-path src-tauri/Cargo.toml` | Rust formatting |
| `cargo clippy --locked --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` | Rust lints, warnings are errors |
| `cargo test --locked --manifest-path src-tauri/Cargo.toml` | Backend tests |
| `cargo deny --manifest-path src-tauri/Cargo.toml check advisories licenses bans sources` | Dependency advisories, licenses, duplicates and sources (a CI job; needs `cargo-deny`) |

Live-server testing is still planned (see [ROADMAP.md](ROADMAP.md)).

## Related documents

[Overview](../README.md) | [User guide](USER_GUIDE.md) | [Translating](TRANSLATING.md) | [Product](PRODUCT.md) | [Security](SECURITY.md) | [Roadmap](ROADMAP.md) | [Releasing](RELEASING.md) | [Design](../DESIGN.md)
