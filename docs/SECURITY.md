# Mindy Security Model

Mindy handles mailbox content and account credentials while rendering untrusted inbound email. Security constraints apply before convenience features.

> **Status:** Mindy 1.0. This document describes the controls implemented in the code and the known gaps; it is not a certification or an audit claim.

## Assets

- Account credentials: passwords, app passwords, OAuth refresh and access tokens.
- Mailbox content: headers, bodies, and attachments. Bodies and attachments are held only in memory; headers may also be in the optional encrypted index.
- Sender identity: which account sends a message.

## Untrusted inputs

- Every inbound message: headers (including `Authentication-Results`), HTML, links, attachments.
- Server and network responses, including everything fetched from an address that came from mail or from a mail domain.
- The OAuth redirect request on the loopback port.

## Network destinations

This is the one canonical list of where Mindy connects. [README](../README.md#privacy-model) and [ARCHITECTURE](ARCHITECTURE.md) link here and do not restate it. Links that open in your browser or phone app only when you click them (the contact-card links in [Address book](#address-book)) are not requests of Mindy's own and are not listed. Anything not listed is not contacted: there is no telemetry, no analytics, no Gravatar, no remote font or script. A change that adds a destination must add it here in the same pull request (see the [review checklist](#security-review-checklist)).

| Destination | When | What is sent | Guard |
|---|---|---|---|
| **Your mail servers** (IMAP and SMTP, the host and port you configured) | Always, for every mailbox operation and the background watchers | Your credentials and mail, over TLS | TLS with the Windows certificate store, hostname always checked; shared per-server backoff and hourly connection budget for IMAP and SMTP (`host_guard.rs`) |
| **Google sign-in**: `accounts.google.com`, `oauth2.googleapis.com`, `openidconnect.googleapis.com` | Only for Gmail accounts added with Google sign-in, and when their token is refreshed | OAuth code and token requests | PKCE, no redirects followed, 64 KB answer cap, timeouts (`oauth.rs`) |
| **Autodiscovery hosts**, derived from the domain you typed in Add account / Edit account: `https://autoconfig.<domain>/mail/config-v1.1.xml` and `https://<domain>/.well-known/autoconfig/mail/config-v1.1.xml`, then TLS probes (handshake only, no credentials) to `imap.<domain>` and `mail.<domain>` on 993 and `smtp.<domain>` / `mail.<domain>` on 465 and 587. Big providers are answered from a built-in table without any request | Only while you add or edit an account | The domain only, never your address or password | `safe_http` with no redirects, 256 KB, 3 s; this is the **only** fetcher allowed to reach private (intranet) addresses, because a company mail domain may live there; hosts come from what you typed, never from a message |
| **Brand-logo and BIMI lookups**: a DNS TXT query for `default._bimi.<organisational domain>` through the system DNS resolver (your resolver learns the domain), the BIMI logo URL that record names, then `https://<organisational domain>/`, the icon it links and `/favicon.ico` | Only for a visible message the server verified (see [Authentication of the sender](#authentication-of-the-sender)), only for its organisational domain, and only while **Show sender brand logos** is on | A plain request: no message, no address, no cookies | `safe_http`: [Sender brand logos](#sender-brand-logos) |
| **Signature images**: each `https` image address inside a signature | Only when you save a signature or run **Optimize signatures**, never when reading or sending | A plain request (it reveals your IP to the image host, once) | `safe_http`, https only, any public host: [Controls](#controls) |
| **Remote images in a message**: the `https` image addresses in the message | Only after you approve (**Show images**), or for a trusted sender whose message the server verified, and never in Junk | The webview requests the image; it reveals your IP and that the message was opened | Sanitizer keeps only absolute `https` `src`, `referrerpolicy="no-referrer"`: [Remote images](#remote-images) |
| **Updater endpoint**: `https://github.com/xmasdv/mindy/releases/latest/download/latest.json`, then the installer it names (GitHub release assets) | Only in builds that embed an updater key and endpoint, at startup and from Settings → Updates | A plain request | Signature verified with the embedded minisign key before anything is installed; you confirm first: [Updater trust](ARCHITECTURE.md#updater-trust) |

Links you click are opened by the system browser; Mindy does not fetch them. Names are resolved by the system resolver; every HTTPS fetch above, autodiscovery included, is also resolved by Mindy itself so the answer can be vetted and pinned (only the autodiscovery TLS probes and your mail servers use the system resolver's answer directly).

## Controls

| Threat | Control |
|---|---|
| Malicious HTML or script in mail | HTML is sanitized in Rust with an `ammonia` allowlist (`sanitize.rs`) and rendered in an iframe sandboxed without `allow-scripts`; the CSP adds `freezePrototype` and links inside the frame have no native context menu |
| Tracking pixels, remote content | The sanitizer removes every remote resource by default, so opening a message contacts no third party. The exception is images you approve, or a verified trusted sender (see [Remote images](#remote-images)); never in Junk |
| Hostile CSS in newsletters | `css.rs` keeps a small allowlist of declarations and drops URLs, `@import`, `@font-face`, `position` and legacy script-capable properties |
| Deceptive links | Before a link opens, Mindy compares the address shown as text with the real destination and warns, naming the real host, when they differ or the host is an IP address |
| Credential theft from disk | Passwords and refresh tokens live in the OS credential store (`keychain.rs`); `accounts.json` holds only server settings |
| Reading mail metadata from disk | The only mail data on disk is the optional header index (`cache.rs`): AES-256-GCM, random 32-byte key in the OS credential store (`cache-key`), random nonce per write, account id authenticated; tampered or undecryptable files are discarded. It holds per message only UID, sender, subject, date, the read/starred/answered flags, a short preview and the sender-verified verdict (no recipients, sizes, bodies or attachments), plus per folder UIDVALIDITY and the highest UID/MODSEQ. Switch it off or erase it in Settings → Privacy and security; removing an account deletes its file. Mindy runs as a single instance per user, so one process is the only writer. It does not defend against malware running as your user (which can also read the credential store): use full-disk encryption against a lost device |
| Secrets and mail in logs | `mindy.log` lines are built only from fixed lists: the account id reduced to `[A-Za-z0-9_-]`, a stage, an error kind and a coarse reason. Server answers, host names, addresses, paths, folder names and message data cannot reach the file, because error text is classified and dropped, never copied. Credential types also redact secrets from `Debug` output |
| OAuth code interception | PKCE (S256), loopback redirect bound to `127.0.0.1`, `state` checked before the code is accepted; the client follows no redirects and caps answers at 64 KB |
| Transport eavesdropping | TLS for IMAP, SMTP, autodiscovery and every HTTPS fetch, through rustls with the platform verifier (`rustls-platform-verifier`: on Windows the system certificate store; lettre and reqwest use the same verifier through their features). A root CA that a company or antivirus installed in Windows is accepted. Full chain and hostname verification always apply: there is no "trust anyway" button and no option to skip checks, and if the platform verifier cannot start, the handshake fails instead of falling back. Trade-off: whoever can install a root CA in Windows can intercept mail traffic, as for every other app on that PC |
| Outbound requests from mail-derived addresses (SSRF, DNS rebinding) | One fetcher, `safe_http.rs`, used by signature images, brand logos and autodiscovery. It requires https, refuses user info, checks the host against the caller's scope before DNS, resolves the host itself and requires **every** answer to be a public internet address (loopback, private, link-local, CGNAT, multicast, documentation, ULA, IPv4-mapped and the other special-use blocks are refused; IPv6 must be global unicast `2000::/3` outside its special-use blocks), pins the connection to the vetted address, follows redirects by hand (at most 3, never to http) and re-vets every hop, uses no proxy and no cookies, and enforces a time limit and a size cap while streaming. Destinations and scheme are policy values injected by the caller; there are no test-only branches in the production path |
| Signature image fetching | Only on save or **Optimize signatures**: each `https` image is requested once through `safe_http` (10 s, 2 MB), its `Content-Type` must be PNG, JPEG, GIF or WebP and the magic bytes must agree, with a pixel limit before decoding. It is stored as a `data:` URI in `signatures.json`, within the 1.5 MB signature budget (images that do not fit are dropped in document order and reported). Local images come only from a file you pick in the native dialog (10 MB, same checks). The signature sanitizer keeps only `https` images, so an `http` image is never fetched and is removed on save and reported |
| Brand logos | See [Sender brand logos](#sender-brand-logos): bounded lookups for verified senders only |
| Forged sender | Features that grant something to an address depend on the receiving server's verdict, computed once per listing and stored as `senderVerified` (see [Authentication of the sender](#authentication-of-the-sender)) |
| Dangerous attachments | One classifier, `attachment_safety::assess(name)` (and `assess_path(path)` for on-disk files), used by save and open: the name is sanitized once (`safe_attachment_name`: bidi/format and control characters, forbidden characters and reserved Windows device names removed); Mindy's list of dangerous types (executables, scripts, shortcuts, remote-desktop files, Office add-ins and macro templates, search/library/settings shortcuts, cabinet packages, archived web pages, ClickOnce, Python…) and double extensions (`invoice.pdf.exe`, also with trailing dots) apply on every platform. On **Windows**, the shell's own opinion (`AssocIsDangerous` on the real extension) also feeds it. On **Linux and macOS**, Mindy additionally flags Unix/Linux executable and script types (`.sh`, `.bash`, `.desktop`, `.run`, `.AppImage`, `.bin`, `.jar`, `.py`, `.pl`, case-insensitive) and any existing file carrying Unix execute permission bits (`0o111`). Saving a risky file asks for confirmation before anything is written; opening one is refused |
| Saved and exported files | Files are written only to a path you pick in the native save dialog. On **Windows**, every file Mindy writes from mail (saved attachments, the temporary copy of **Open**, exported `.eml`) is scanned with AMSI (before staging on Open) and handed to the Windows Attachment Manager (`IAttachmentExecute`: zone policy, antivirus scan, Mark-of-the-Web `Zone.Identifier`). If Windows or the antivirus blocks it the file is deleted and you are told why; if the scan cannot run, Mindy writes the Mark-of-the-Web itself, and if that fails too the file is treated as blocked. On **Linux and macOS**, there is **no OS-level attachment scan** and no Mark-of-the-Web (`scan_and_mark` and `scan_bytes_amsi` return clean without invoking an OS scanner); protection relies on the filename sanitizer, the cross-platform and Linux/Unix dangerous-extension and double-extension rules, and the Unix execute-bit check |
| Temp files from opening attachments | **Open** writes the attachment to `%TEMP%\Mindy\open\<random-id>\<sanitized name>` (fresh directory per open) and opens it with the default app from the Rust side. The folder is deleted at startup and exit, best effort: a crash or an app still holding the file can leave plaintext copies until the next start |
| Unverified updates | The updater registers only with a valid minisign public key and an HTTPS endpoint; installs need your confirmation and a valid signature. Release builds fail in CI when the key or endpoint is missing (see [RELEASING.md](RELEASING.md)) |
| Unsafe or accidental deletion | Permanent deletes (inside Trash, emptying, Shift+Delete) always ask first; INBOX and special-folder mailboxes cannot be deleted; with no known Trash, mail is not deleted. Every message action carries a `MessageRef` with the folder's UIDVALIDITY, verified on the server before it runs; a mismatch changes nothing |
| Operations that must not run twice | Move, delete and append to Sent are never replayed after a connection drop (`with_session_once`) |
| Wrong-account sending | Compose is bound to the selected account; send uses that account's SMTP settings and a sender identity owned by it |
| Webview permissions | The window capability grants only the permissions the interface uses (window controls, event listening, `opener:allow-open-url` limited to http, https and mailto); the updater permissions are a separate capability. The CSP allows `connect-src` only to IPC, `img-src` `https:` / `data:` / `blob:`, no remote scripts, frames, styles or fonts |
| Supply chain | CI runs `cargo deny` (advisories, licenses, duplicate versions, sources; `src-tauri/deny.toml`) and builds with `--locked`; GitHub Actions are pinned by commit SHA and the signing job uses no package cache |
| Telemetry | None |

**Encrypted local files.** Every encrypted local file (the header index and, from 2.0, the address book) uses AES-256-GCM with a random nonce for every write and a key per store: `cache-key` for the header index and `contacts-key` for the address book, each generated in the OS credential store on first use. The file's purpose is bound as associated data (the account id for the index), so a file cannot be opened by another store or moved to another account. Turning the header index off deletes its files (the index is rebuilt from the server); deleting the address book will also delete its key entry, after which a copied file is unreadable. The address book's key is created only when its entry is absent: an entry that exists but cannot be used is an error and is never overwritten (`KeyPolicy::CreateOnlyIfAbsent`).

## Remote images

- By default the sanitizer removes every `img` whose source is not an inline `data:` image, and the reader shows a banner ("Remote images are blocked to protect your privacy.") with **Show images** (this message only) and **Always show from <sender>**.
- When approved, or when the sender's email is in `trusted_senders.json` **and** the message is sender-verified and not in Junk, the sanitizer keeps only absolute `https` `img src` values (an `http` source is upgraded to `https`) and adds `referrerpolicy="no-referrer"`. CSS `url()`/`image-set()`, `srcset`, `background` attributes, `poster`, `link`, frames, and every other remote resource are still removed.
- The CSP allows `img-src 'self' data: blob: https:` (no plain http), so it cannot block remote images by itself: **the sanitizer is the guard**, and any new content path must go through it.
- Approval is per message and not remembered; trust is per sender address (case-insensitive) and stored as a settings file, not mail. Trusted senders are listed and removable in Settings → Privacy and security. If the file cannot be read, images stay blocked.
- Images with no usable source are rendered as nothing, so blocked images leave no empty boxes.
- Loading an approved image reveals your IP address and the fact that the message was opened to the image host; that is why it needs approval.

## Authentication of the sender

The `From` address is forgeable, so two features that grant something to an address depend on the **receiving server's** verdict: trusted senders (`trusted.rs`) and brand logos (`brand_logos.rs`).

- **One verdict, computed once.** While it lists a folder, Mindy asks for the `Authentication-Results` header together with the summary. A message is **sender-verified** (`senderVerified`) when its `From` header holds exactly one address, the topmost `Authentication-Results` header written by the account's own authserv-id says `dmarc=pass` with a `header.from` in the same organisational domain as the `From` address, no other `dmarc` entry in it fails, and the folder is not Junk. `none`, `fail`, `temperror`, `bestguesspass` or a missing header are not a pass. The verdict is stored with the message row in the header index (a rebuildable index; its format version changes when the verdict logic does) and opening a message derives its trust from the same function. A trusted address on a message that is not verified is treated as untrusted (images stay blocked; the list is unchanged).
- **Only the topmost header counts, and only if it is the server's.** Each server prepends its own `Authentication-Results`, so lower ones may have been written by the sender. Only the topmost `Authentication-Results` header is read, for learning and for verifying: a message is verified only when that header's authserv-id (its first token) equals the account's stored authserv-id (case-insensitive) and that same header says `dmarc=pass` aligned with the single `From` address. An id-less topmost header, one with another id, or no header means unverified; lower headers are never searched, even if they carry the right id. With no known authserv-id the message is unverified (initials, no trust). A header whose first token contains `=` (`spf=pass; dmarc=pass`, the id-less form some servers write) has no authserv-id: it never counts and never teaches an id. A `From` with more than one address (or a group) is never verified. The verdict is computed for one `From` address and is granted only when the address the interface shows (the envelope's first `From`) is exactly that address (case-insensitive); otherwise the message is unverified.
- **The authserv-id is learned, not guessed per message.** Each account has an optional persisted `authservId`. It is learned only from mail **newly delivered to the INBOX after the account was added** and seen by the background watcher: never from listings, searches, Junk or mail that was already there (for example migrated mail, which carries the old provider's id). The watcher keeps its samples across checks; once it has seen at least 5 such messages from at least 3 distinct organisational `From` domains whose topmost `Authentication-Results` headers all carry the same authserv-id, the account adopts that id. A different id resets the count. The watcher reads the stored id on every check, so a freshly learned id applies to the next toasts; listings and opened messages use only the stored id. Until the id is learned there are no logos and no trust.
- **Residual limit.** What is guaranteed: the id is never taken from mail that existed before the account was added, from a folder listing or from an id-less header, only the topmost header is ever trusted, and a multi-address `From` never verifies. What is not: learning counts new INBOX arrivals after the account was added, which is not proof of SMTP delivery (mail copied or appended into the Inbox afterwards also counts). And it assumes the receiving server stamps its own `Authentication-Results` header on top of everything it delivers: a server that does not stamp its own header on top lets a sender's header be the topmost one, and such a sender (five messages from three domains with an id of their choosing, right after the account is added, then a forged `dmarc=pass` bearing that id) cannot be told apart from the server. Such an account has not been proven safe. The damage is bounded to what verification grants: loading remote images for an address you trusted, and showing a lookalike brand logo. It never grants access to credentials or commands.

## Sender brand logos

The list, reader and desktop notifications show a sender's logo instead of initials when one is known (`brand_logos.rs`). This is the one place where a mail address makes Mindy contact a third party, so it is bounded:

- **What is contacted:** see [Network destinations](#network-destinations): only the sender's organisational domain by the public suffix list, private suffixes included (mail.github.com → github.com, but tenant.github.io stays its own domain). Never the message, your address, cookies or credentials.
- **When:** `get_sender_logo(email)` does no IMAP access and looks up by organisational domain only. The interface asks only for rows with `senderVerified`, only when the row is visible, and caches per organisational domain, so spoofed or Junk mail cannot show a brand's logo or make Mindy contact a domain. Sent and Drafts rows (recipients) never trigger a lookup. Turning the setting off also stops a lookup already waiting or in progress.
- **Limits:** https only, 3 s per request, HTML ≤ 256 KB, icons ≤ 128 KB, BIMI SVG ≤ 64 KB, 3 redirects (never to http), at most 4 lookups at once and one in flight per domain.
- **Scope:** site-icon requests (the home page, each icon link, `/favicon.ico` and every redirect hop) must target the organisational domain or a subdomain of it; anything else is skipped before DNS resolution, so icons on a CDN are not used. The one exception is the BIMI `l=` URL, which the domain owner publishes in its own DNS record: it may be any public https host, but redirects may not leave that host.
- **Content:** raster icons are decoded and re-encoded as PNG ≤ 128 px (dimension-checked first). SVG is rebuilt from an allow list of shapes, gradients and presentational attributes; scripts, `foreignObject`, `style`, `image`, `use`, event handlers, external or non-local `href`s and CSS `url()` other than `url(#id)` are dropped, and malformed documents are rejected. SVG is only shown through `<img>` (data URI), never in notifications.
- **Cache and control:** `%LOCALAPPDATA%\app.mindy.mail\logos\` with an index encrypted like the header index (AES-256-GCM, key in the credential store; file names derived from the key and domain, so neither the index nor the folder lists the domains), 500 domains (least recently used dropped), kept 30 days (7 days when a domain has no logo). **Settings → Privacy and security → Show sender brand logos** (on by default; bounded by the verification above) turns lookups off and hides cached logos; **Delete saved logos** erases the cache.

## Autodiscovery

Account autodiscovery (`autodiscover.rs`) is the one fetcher allowed to reach **private** addresses (the `safe_http::AnyNetwork` destination policy): a company's mail domain may legitimately resolve to an intranet host. It still pins the connection, is https only, follows no redirects and caps the size; the hosts are derived from the address you typed, never from a message. The TLS probes of the guessing step are plain TCP connects to the candidate mail ports followed by a TLS handshake with hostname verification; no credentials are sent.

## Address book

The address book (contacts, groups, favorites, photos and recipient counts) is local and encrypted. Nothing in it is sent anywhere by Mindy; it makes no network request of its own.

- **Storage:** `contacts/book.bin` (magic `MDCT1`, associated data `contacts/book`) and one `contacts/photos/<id>.bin` per photo (magic `MDCP1`, associated data `contacts/photo/<id>`). Both are AES-256-GCM under the `contacts-key` entry. Each file is bound to its purpose, so a photo file cannot be opened as the book, or moved to another contact.
- **Key policy:** the key is created only when its entry is absent. An entry that exists but cannot be used is an error and is never overwritten. A book that cannot be opened is reported as unreadable (`storage`, detail `unreadable`), and Mindy never erases it on its own. Only the user's explicit **Reset contacts** or **Delete all contacts** removes the book and the key.
- **Photos:** input over 2 MB is refused before it is decoded. Only PNG, JPEG, GIF (first frame) and WebP are accepted; SVG and other formats are refused. The photo is turned upright from its EXIF orientation, reduced to 256 px and re-encoded as a JPEG, so no metadata reaches disk; the output is capped at 64 KiB. Photos are never fetched from a link found in a message.
- **Where a photo shows:** only for a sender Mindy verified (`senderVerified`). A spoofed "boss@" message shows initials, never the boss's photo.
- **External links:** Call, WhatsApp, Teams and Meet open in the system handler, and only for links Mindy builds from validated data: `tel:+<digits>` (the number normalised to E.164, and `openCallLink` accepts only that form), `https://wa.me/<digits>`, Teams links with the address percent-encoded, and `https://meet.google.com/new`. `openExternal` opens only `http`, `https` and `mailto`. A number that is not valid gets no link.
- **Import bounds:** a file is checked by size before it is read (20 MB). It is decoded from a byte-order mark, UTF-8, UTF-16 or Windows-1252. Rows, cells and lists are capped (20 emails, 20 phones, LIST_MAX for each list), and a cell's values are capped before deduplication. A preview is kept in memory for 30 minutes, at most three at once. A commit is all or nothing, and a row choice that does not match a duplicate is refused with the typed code `import_override`.
- **Messages:** the import and the photo picker report a file that cannot be read with a fixed message, without OS error text, which can name the user's paths. The typed codes are kept.
- **Counting:** the recipient counter stores the addresses you sent to, locally, only while counting is on. The backend stops counting when the switch is off, and turning it off clears the counts.
- **Export:** a vCard export is plain text by design. The save dialog opens in the backend, and the webview never supplies a path.
- **Send path:** the add-on-reply offer and the counts run only after the server accepted the message. Undo and failures never reach them, and they never change the send.

## Invariants

- Message bodies and attachments are never persisted. Headers are persisted only in the encrypted, erasable local index described above; with the index off nothing is written.
- Rendering content never grants access to Tauri commands or application APIs.
- Failures fail closed: sanitizer or connection errors show an error, not unsanitized content.
- Operations that must not run twice (move, delete, append to Sent) are never replayed after a connection drop.
- Mail data never reaches logs, errors shown to the interface or the network except as listed in [Network destinations](#network-destinations).

## Google sign-in

Official builds use the Google client ID and secret built into the release and ignore `MINDY_GOOGLE_*` run-time variables; the variables are read only in dev builds that have nothing built in. Google's token answers are checked for the Gmail scope and a refresh token before anything is stored, and a rejected IMAP or SMTP token is never reused.

## Known gaps

- No code signing yet; Windows builds are unsigned (SmartScreen warns on install).
- Google sign-in is published but still under Google's restricted-scope review (see [PRODUCT.md](PRODUCT.md#known-limits) and [GOOGLE_OAUTH.md](GOOGLE_OAUTH.md)).
- The Google OAuth client secret for a desktop app is not confidential by Google's model; do not treat it as a secret store.
- The authserv-id learning rule has the residual limit described in [Authentication of the sender](#authentication-of-the-sender).
- Limited live-server testing; no external security audit. The security-sensitive modules have had internal review only.

## Security review checklist

- [ ] Attacker-controlled inputs and trust boundaries identified.
- [ ] New content paths go through the sanitizer and CSP.
- [ ] No secret reaches logs, errors, or disk outside the keychain.
- [ ] No new network destination or telemetry; if one is added, it is in the [Network destinations](#network-destinations) list and goes through `safe_http`.
- [ ] Destructive operations are not replayed on reconnect.

## Reporting a vulnerability

**Do not file a public issue or pull request for a suspected vulnerability.** Use GitHub's [private vulnerability reporting form](https://github.com/xmasdv/mindy/security/advisories/new). Scope, response goals, supported versions and safe harbor are in the root [SECURITY.md](../SECURITY.md). Do not post exploit details, credentials, mailbox data, tokens, or personal information publicly.

## Related documents

[Overview](../README.md) | [Security policy](../SECURITY.md) | [Product](PRODUCT.md) | [Architecture](ARCHITECTURE.md) | [Roadmap](ROADMAP.md) | [Contributing](../CONTRIBUTING.md)
