# Mindy Rust MVP

Replace the Thunderbird fork with an open-source, always-online Rust desktop mail client (Tauri 2 + Svelte) that ships a usable MVP within 48 hours.
Fork work is archived at tag `archive/thunderbird-fork` (commit `dcc38b5`).

## Specs

- S1: "quiero que el proyecto sea opensource" — keep MPL-2.0, public repository.
- S2: "lo necesitamos lanzar en 48hs" / "un mvp usable" — usable MVP, unsigned Windows preview built by CI.
- S3: "una version en Rust, que permita loguear las cuentas" — add, list, and remove mail accounts; credentials in the OS keychain.
- S4: "solo operar los correos via IMAP, sin descarga local. Como si fuese online todo el tiempo." — every mailbox operation goes to the IMAP server; no message bodies or headers persisted to disk (in-memory cache only).
- S5: "IMAP + gmail oauth" — generic IMAP/SMTP with password, plus Gmail via OAuth2 (PKCE loopback, XOAUTH2).
- S6: "La que sea mas rapida, mas fluida, moderna y sencilla de mantener." — decision: Tauri 2 + Svelte 5, Rust backend; HTML mail sanitized, scripts disabled, remote content blocked by default.
- S7: "Reemplazar el contenido de este repo" — remove fork tooling (patches, overlay, tools, config, branding, sources.lock) on branch `feat/rust-mvp`.
- S8: "hay que corregir los accesos rapidos de teclas como los tiene thundirbird ctrl R, ctrl N etc" — Thunderbird shortcuts: Ctrl+N/Ctrl+M new message, Ctrl+R reply, Ctrl+Shift+R reply all, Ctrl+L forward, Ctrl+K/Ctrl+F search, Ctrl+Enter send, M toggle read, S toggle star, Delete delete, F5 refresh.
- S9: "Faltan firmas en html (que se puedan guardar varias.)" — multiple saved HTML signatures, a default per account, rich-text composer sending HTML + plain-text alternative.
- S10: "Falta calendario, y agenda de contactos." — answer: "Google (Calendar + Contacts vía OAuth)".
- S11: "todo lo que puedas agregar que consideres que pueda reemplazar mañana mismo emclient" — answer (imprescindibles): "Adjuntar archivos al redactar", "Bandeja unificada + notificaciones".
- S12: "Tambien quiero algunos themes, minimamente uno claro ademas del actual dark." — light, dark, and follow-system.
- S14: answer to "Que mas incluirias en esta version?" (esencial): "Borradores en servidor + deshacer envío", "Autocompletar destinatarios", "Selección múltiple, arrastrar, Archivar/Spam", "Identidades/alias + actualización automática".
- S15: (calidad): "Newsletters bien renderizados", "Gestión de carpetas + imprimir/PDF".
- S13: "Y que las imagenes de los correos se puedan descargar con mi aprobacion." — remote images blocked by default; per-message "show" and "always for this sender"; trusted senders stored in settings.

- S16: “que se pueda cambiar de idioma. Lo quiero es español latam”.

## Tasks

- T1 [S1,S6,S7] Remove fork content, scaffold Tauri app, update README — inline — commit: pending
- T2 [S3,S4] Rust IMAP core: accounts, keychain, folders, message list, message fetch, HTML sanitizing — inline — Risk: item 2 — commit: pending
- T3 [S5] Gmail OAuth2 PKCE loopback + XOAUTH2 for IMAP/SMTP — inline — Risk: item 2 — commit: pending
- T4 [S4] SMTP send/reply, flags, move, delete, server-side search — inline — commit: pending
- T5 [S2,S6] Svelte UI: account setup, folder tree, list, reader, composer — inline — commit: pending
- T6 [S1,S2] Windows CI build + preview release workflow, docs refresh — inline — Risk: item 5 — commit: 0b37777 (docs), 5b44864 (ci), 81a270e (icons); release waits for user push + tag
- T7 [S8,S12,S13] Thunderbird shortcuts, light/dark/system themes, remote images with approval — worker (worktree) — Risk: item 2 (remote content guard) — commit: feat/t7-ux fast-forward into feat/rust-mvp
- T8 [S9,S11] Rich-text composer, multiple HTML signatures, file attachments (compose and forward) — worker (worktree) — commit: a283c9b (merge)
- T9 [S11] Unified inbox and desktop notifications via IMAP IDLE — worker (worktree) — Risk: item 4 (background sessions) — commit: 0ae6e49 (merge)
- T11 [S14] Server drafts autosave, undo send, recipient autocomplete, identities/aliases — worker (worktree) — partial commit: 827ff18 (in-memory autocomplete; rendered composer check failed); other workflows not verified.
- T12 [S14,S15] Multi-select, drag to folders, archive/spam/mark all read, folder create/rename/delete, print/PDF/.eml — worker (worktree) — commit: pending
- T13 [S14,S15] Safe newsletter CSS rendering, auto-update — worker (worktree) — Risk: item 2 (sanitizer), item 5 (updater) — commit: pending
- T10 [S10] Google Calendar and Contacts via OAuth — after T7-T9 — blocked on user Google OAuth client — commit: pending

- T14 [S16] Implement language selection and localized mail UI; validate live switching and persistence in the rendered application.

## Log

- L1: "quiero que el proyecto sea opensource, puede ser un fork de thunderbird, pero lo necesitamos lanzar en 48hs. Como lo hacemos? porque compilar en local lleva horas, y los resultados que tuvimos fueron malisimos. Si queres investigar un poco mas hacelo. Sino comenzaremos por una version en Rust, que permita loguear las cuentas y solo operar los correos via IMAP, sin descarga local. Como si fuese online todo el tiempo."
- L2: UI base answer: "una app como esta? como gentle shell? que decis? me gusta la idea." then "La que sea mas rapida, mas fluida, moderna y sencilla de mantener." Decision: Tauri 2 (stable API, full sanitized HTML rendering) over GPUI (unstable API, no webview).
- L3: Accounts: "IMAP + gmail oauth". Launch: "un mvp usable". Location: "Reemplazar el contenido de este repo".
- L4: Fork WIP preserved: commit `dcc38b5` on `feat/mail-shell`, tag `archive/thunderbird-fork` (not pushed). Stray `Microsoft/` PowerShell cache left untracked.
- L6: Decision (parent): Tauri command contract shared by backend (T2-T4) and UI (T5). Rust types live in `src-tauri/src/model.rs` (serde camelCase). Commands take camelCase args and return `Result<T, AppError>`; errors serialize to a readable string.
  - `list_accounts() -> Account[]`
  - `google_sign_in_available() -> bool`
  - `add_password_account(input: NewPasswordAccount) -> Account` (logs in to IMAP before saving; password goes to the OS keychain)
  - `add_google_account(loginHint?: string) -> Account` (browser PKCE sign-in; refresh token to the keychain)
  - `remove_account(accountId) -> null` (removes settings and keychain secret)
  - `list_folders(accountId) -> Folder[]`
  - `list_messages(accountId, folder, page, pageSize) -> MessagePage` (page 0 = newest)
  - `search_messages(accountId, folder, query) -> MessagePage` (server-side, newest 100)
  - `get_message(accountId, folder, uid) -> MessageDetail` (marks read; `html` is already sanitized)
  - `set_flag(accountId, folder, uids, flag: "seen"|"flagged"|"answered", enabled) -> null`
  - `move_messages(accountId, folder, uids, target) -> null`
  - `delete_messages(accountId, folder, uids) -> null` (to Trash; permanent when already in Trash)
  - `send_message(message: OutgoingMessage) -> null` (SMTP; copy appended to Sent except Gmail)
  - `save_attachment(accountId, folder, uid, index) -> string | null` (native save dialog; returns saved path or null when cancelled)
- L7: Local toolchain: Git Bash `/usr/bin/link` shadowed MSVC; VS 2022 Build Tools lacked the VC workload, added via VS installer `modify` with user approval. Run cargo through the MSVC environment (vcvars64) or from PowerShell.
- L8: Independent verifier (gentle-ai-verify) on the backend found: `secrets.rs` ignored by `.gitignore` (blocker), IMAP NO/BAD treated as connection loss with unsafe retries of move/delete/append, removal order, Debug leaks, CSS `src(`, loopback stall. All fixed (renamed to `keychain.rs`; 54 tests). Backend history split into commits a56a8ee (build), b19f9d7 (core), 0501b03 (auth), 5facb04 (mail), 89efc8c (backend), then 113289c (ui), 0b37777 (docs); pre-split backup branch `backup/rust-mvp-unsplit`.
- L9: Native review: single backend commit exceeded the lens context budget; after splitting, the user declined consent for b19f9d7 and chose "Saltear la review nativa en todos" for the MVP. Native review is pending before a stable release.
- L10: User test with real Gmail (app password): folders, list, HTML reader OK. Then: "buscar funciona despues de dar enter / responder funciona (hay que corregir los accesos rapidos de teclas como los tiene thundirbird ctrl R, ctrl N etc) / compose ok. Faltan firmas en html (que se puedan guardar varias.) / ya me he enviado correo ok. / Falta calendario, y agenda de contactos. Y todo lo que puedas agregar que consideres que pueda reemplazar mañana mismo emclient que no lo soporto. Tambien quiero algunos themes, minimamente uno claro ademas del actual dark. Y que las imagenes de los correos se puedan descargar con mi aprobacion."
- L11: Answers: calendar/contacts "Google (Calendar + Contacts vía OAuth)"; must-haves "Adjuntar archivos al redactar", "Bandeja unificada + notificaciones"; order "Correo primero, después calendario/contactos".
- L12: "ok continua. No te detengas hasta completar el .exe 100% funcional con lo solicitado". The existing unsigned Windows installer predates T11–T13. Do not treat it as the new delivery. Re-test the installed executable with an isolated test mailbox and record provider-dependent gaps; do not use personal mailboxes.
- L13: S15 verification baseline in `t13-render`: library tests 119 passed, 6 failed, all in newsletter sanitization. No change to the sanitizer was integrated at that point. Keep remote content blocked unless approved; do not ship widened CSS support until the isolated reader and consent checks pass.
- L5: Constraint: Gmail OAuth in Google "testing" mode allows max 100 test users and 7-day refresh tokens until Google verification; the user must create the Google Cloud OAuth client.

- Integration evidence: local units `564be8d` (opt-in updater), `411de0f` (newsletter layout), `cbe88cc` (disposable runner installer smoke), `be9386f` (selection/actions) and `9e9c8c0` (IMAP move transcripts). No push or hosted install. Backend run: 133 passed; frontend snapshot at cbe88cc: 19 passed, type check clean, production build successful. `npm audit --omit=dev` reported zero advisories at that frontend snapshot; the full dependency audit reported two low and one high. This is not a Rust or executable security audit.

- Google contact photos deferred: “si imap no lo trae, lo agregaremos cuando tengamos el oauth de google.” Photos belong to the future Google Contacts integration with explicit permission, not an external avatar lookup or a blocker for the IMAP preview.
- Language request: “que se pueda cambiar de idioma. Lo quiero es español latam”.

- S16 integration: `4fa25ea` (native preference/notifications) and `067ddd7` (interface). Frontend: 64 passed, type check clean, production build successful. Native: 150 passed. Browser verified default es-419, live switch to en, persistence across reload and return to Spanish; custom folder names remained unchanged. Packaged-app restart and installed smoke test not demonstrated.

- T11 server drafts integrated in 3c57574 after two independent verifications (account/UID/UIDVALIDITY binding, exact-one Message-ID fallback, APPENDUID, RFC 3501 continuation loop, close race, remote-image consent). Rust 167 passed, frontend 85 passed; browser mock: autosave, resume, confirmed discard. Docs (README, USER_GUIDE, ROADMAP, CHANGELOG) updated. User request L-docs: "No te olvides de completar debidamente github, documentacion ultra detallada (en ingles) ya que es open source. Y quiero colaboraciones" — docs/community files in 7e617d4; Discussions, labels and private vulnerability reporting enabled.
