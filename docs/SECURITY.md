# Mindy Security Model

Mindy handles mailbox content and account credentials while rendering untrusted inbound email. Security constraints apply before convenience features.

> **Status:** Mindy 1.0. This document describes implemented controls and known gaps; it is not a certification or audit claim.

## Assets

- Account credentials: passwords, app passwords, OAuth refresh and access tokens.
- Mailbox content: headers, bodies, and attachments, held only in memory.
- Sender identity: which account sends a message.

## Untrusted inputs

- Every inbound message: headers, HTML, links, attachments.
- Server and network responses.
- The OAuth redirect request on the loopback port.

## Controls

| Threat | Control |
|---|---|
| Malicious HTML or script in mail | HTML is sanitized in Rust with an `ammonia` allowlist (`sanitize.rs`); rendered in an iframe sandboxed without `allow-scripts` |
| Tracking pixels, remote content | Remote resources are stripped by default, so opening a message contacts no third party. The only exception is remote images the user approves; see [Remote images](#remote-images) |
| Credential theft from disk | Passwords and refresh tokens live in the OS credential store (`keychain.rs`); `accounts.json` holds only server settings |
| Reading mail metadata from disk | The only mail data on disk is the optional header index: AES-256-GCM, random 32-byte key in the OS credential store (`cache-key`), random nonce per write, account id authenticated; tampered or undecryptable files are discarded. It holds, per message, only UID, sender, subject, date, the read/starred/answered flags and a short preview (no recipients, sizes, bodies or attachments), plus per folder UIDVALIDITY and the highest UID/MODSEQ. Switch it off or erase it in Settings → Privacy and security; removing an account deletes its file. Mindy runs as a single instance per user, so one process is the only writer of the index files. It does not defend against malware running as your user (which can also read the credential store) — use full-disk encryption on lost-device risk |
| Secrets in logs | Credential types redact secrets from `Debug` output |
| OAuth code interception | PKCE (S256), loopback redirect bound to `127.0.0.1`, `state` checked before the code is accepted |
| Transport eavesdropping | TLS for IMAP and SMTP via rustls. Server certificates are verified by the operating system store through `rustls-platform-verifier` (on Windows, the system certificate store), so a root CA that a company or an antivirus installed in Windows is accepted, and Mindy needs no list of its own. The same verifier covers IMAP and autodiscover (`tls.rs`), SMTP (lettre's `rustls-platform-verifier` feature) and HTTPS fetches (reqwest). Full chain and hostname verification always apply: there is no "trust anyway" button, no option to skip checks, and if the platform verifier cannot start the handshake fails instead of falling back. The trade-off: whoever can install a root CA in Windows (an administrator, or malware with that right) can intercept mail traffic, as for every other app on that PC |
| Temp files from opening attachments | **Abrir** writes the attachment to `%TEMP%\Mindy\open\<random-id>\<sanitized name>` (fresh directory per open, path parts and reserved Windows characters/device names removed) and opens it with the default app from the Rust side (no extra JS opener permission). Executable and script extensions (`.exe .msi .bat .cmd .com .scr .ps1 .vbs .js .jar .lnk .hta` and more) are refused. The folder is deleted at startup and exit, best effort: a crash or an app still holding the file can leave plaintext copies until the next start |
| Dangerous attachments | Saved names are sanitized (bidi/format and control characters, forbidden characters and reserved Windows device names removed). Before writing, the backend checks the file name chosen in the save dialog; a program/script type or a double extension (`factura.pdf.exe`, also with trailing dots) needs a native confirmation (Cancelar / Guardar igual), and declining writes nothing. Abrir uses the same classifier and refuses those files. After the file is written (Save and the temporary copy of Abrir) Mindy hands it to the Windows Attachment Manager (`IAttachmentExecute`: zone policy, antivirus scan, Mark-of-the-Web `Zone.Identifier`). If Windows or the antivirus blocks it, Mindy deletes the file, tells the user the reason and does not open it. If the scan cannot run Mindy writes the Mark-of-the-Web itself and keeps the file; if that write fails too the file is treated as blocked and deleted (if it cannot be deleted the error says so). An AMSI pre-scan is planned for 1.1 |
| Arbitrary file writes | Attachments and `.eml` exports are saved only to a path the user picks in the native save dialog |
| Hostile CSS in newsletters | `css.rs` keeps a small allowlist of declarations and drops URLs, `@import`, `@font-face`, `position` and legacy script-capable properties |
| Unverified updates | The updater registers only with a valid minisign public key and HTTPS endpoint; installs need explicit user confirmation and a valid signature (see [Updater trust](ARCHITECTURE.md#updater-trust)) |
| Unsafe folder deletion | INBOX and special-use mailboxes are protected; deletion needs confirmation and runs once, never replayed |
| Signature image fetching | Only when a signature is saved or the user runs **Optimize signatures**, never when sending or reading: each `http`/`https` image in the signature is requested once (`signature_images.rs`). **Destinations:** Mindy follows redirects itself (automatic redirects are off, at most 3, never https to http) and, for the first request and every hop, resolves the host and refuses anything that is not a public internet address: loopback, private, link-local, CGNAT (100.64/10), unspecified, multicast, broadcast, documentation, and every IPv6 address outside global unicast 2000::/3 (default-deny: ULA, link-local, discard 100::/64, NAT64 and the like), plus the special-use blocks inside it (2001::/23 including 2001:db8::/32, 2002::/16 6to4, 3fff::/20, retired 6bone 3ffe::/16); IPv4-mapped forms are judged by their IPv4 address and the whole IPv4-compatible ::/96 range is denied. Every resolved address must pass, and the request is pinned to the vetted address (`ClientBuilder::resolve`), so DNS rebinding cannot swap in a private one; system proxies are not used. URLs with a user name or password are refused, and failure logs and reports show the address without user info, query string or fragment. Tests may reach a loopback test server only through a `cfg(test)` allowance that does not exist in production builds. **Other limits:** no cookies or credentials, a 10 s timeout, at most 2 MB while streaming, a `Content-Type` of PNG/JPEG/GIF/WebP confirmed by the file's magic bytes, and a pixel limit before decoding. The image is stored as a `data:` URI in `signatures.json`, budgeted against the 1.5 MB signature limit (the budget covers every image, local or already embedded: text that fits is never rejected because of images; images that do not fit are dropped in document order, or keep their link, and are reported; an `<img>` over 4 MB is dropped and reported before anything else, and only input over 64 MB is rejected; the local image picker refuses an image that would not fit). A failure leaves the link and is reported; because the signature sanitizer keeps only `https` images, an `http` image that cannot be embedded is removed on save and reported as such. The request reveals the user's IP to the image host (once). Local images are read only from a file the user picks in the native dialog (10 MB limit, same checks) |
| Wrong-account sending | Compose is bound to the selected account; send uses that account's SMTP settings |
| Outbound requests from mail-derived addresses | One fetcher, `safe_http.rs`, used by signature images and brand logos: https only, every hop resolved by Mindy and every answer must be a public internet address (loopback, private, link-local, CGNAT, ULA, mapped and other special-use blocks refused), the connection pinned to the vetted address, redirects followed by hand (at most 3, never to http) and re-vetted, scope limited to the sender's registrable domain / one host / any public host per caller, no user info, no proxy, no cookies, hard timeout and a size cap enforced while streaming. The Google OAuth client (`oauth.rs`) follows no redirects, has connect and total timeouts and a 64 KB answer cap |
| Dangerous attachments | One name sanitizer (`attachment_safety::safe_attachment_name`) and one image sniffer (`safe_http::ImageKind`). Opening is refused when Mindy's list (executables, scripts, shortcuts, remote-desktop files, Office add-ins and macro templates, search/library/settings shortcuts, cabinet packages, archived web pages, ClickOnce, Python…) **or** Windows (`AssocIsDangerous` on the real extension) says dangerous; saving goes through the Windows Attachment Manager |
| Native menus and plugin permissions | The window capability grants only the permissions the interface uses (window controls, event listening, `opener:allow-open-url` limited to http, https and mailto); the updater permissions live in their own capability. The CSP adds `freezePrototype`, and links inside the message frame have no native context menu |
| Telemetry | None. Mindy makes no network calls except to the user's mail servers and Google sign-in |

## Remote images

- By default the sanitizer removes every `img` whose source is not an inline `data:` image, and the reader shows a banner ("Remote images are blocked to protect your privacy.") with **Show images** (this message only, one fetch) and **Always show from <sender>**.
- When approved, or when the sender's email is in `trusted_senders.json` **and** the message passed DMARC (see [Authentication of the sender](#authentication-of-the-sender)) and is not in Junk, the sanitizer keeps only absolute `https` `img src` values (an `http` source is upgraded to `https`) and adds `referrerpolicy="no-referrer"`. CSS `url()`/`image-set()`, `srcset`, `background` attributes, `poster`, `link`, frames, and every other remote resource are still removed.
- The CSP therefore allows `img-src 'self' data: blob: https:` (no plain http). The CSP can no longer block remote images by itself: **the sanitizer is the guard**, and any new content path must go through it. Scripts, frames, styles, fonts, and connections stay local-only.
- Approval is per message and not remembered; trust is per sender address (case-insensitive) and stored as a settings file, not mail. Trusted senders are listed and removable in Settings > Privacy. If the file cannot be read, images stay blocked.
- Images with no usable source (blocked) are rendered as nothing: the reader hides `img` elements without `src`, including their alt text, so blocked images leave no empty boxes.
- Loading an approved image reveals the user's IP address and the fact the message was opened to the image host; that is why it needs approval.

## Authentication of the sender

The `From` address is forgeable, so two features that grant something to an address are gated on the **receiving server's** verdict: trusted senders (`trusted.rs`) and brand logos (`brand_logos.rs`). Both use `trusted::SenderCheck`:

- The message's `Authentication-Results` must say `dmarc=pass` with a `header.from` that shares the registrable domain of the `From` domain, and the message must not be in the account's resolved Junk folder. `none`, `fail`, `temperror`, `bestguesspass`, a missing header, or any failing `dmarc` entry in the same header is not a pass.
- Only the **topmost** `Authentication-Results` counts (each server prepends its own, so lower ones may be written by the sender). When the account's authserv-id is known it is passed so topmost headers from another system are skipped. Limit: if the server adds no such header at all, a header written by the sender could be topmost; without the authserv-id this cannot be told apart from a real one.
- A trusted address on a message that does not pass is treated as untrusted (images stay blocked; the list is unchanged). A logo is neither looked up nor taken from the cache for such a message: initials are shown.

## Sender brand logos

The list, reader and desktop notifications show a sender's logo instead of initials when one is known (`src-tauri/src/brand_logos.rs`). This is the one place where a mail address makes Mindy contact a third party, so it is bounded:

- **What is contacted:** only the sender's registrable domain by the public suffix list, private suffixes included (mail.github.com → github.com, but tenant.github.io stays its own domain): a DNS TXT query for `default._bimi.<domain>` (Windows only), the BIMI logo URL it names, then `https://<domain>/` and the icon it links (or `/favicon.ico`). Never the message, the user's address, cookies or credentials; no Gravatar or other lookup service.
- **Limits:** https only, 3 s per request, HTML ≤ 256 KB, icons ≤ 128 KB, BIMI SVG ≤ 64 KB, 3 redirects (never to http), at most 4 lookups at once and one in flight per domain.
- **Scope:** site-icon requests (the home page, each icon link, `/favicon.ico` and every redirect hop) must target the registrable domain or a subdomain of it; anything else is skipped before DNS resolution, so icons on a CDN are not used. The one exception is the BIMI `l=` URL, which the domain owner publishes in its own DNS record: it may be any public https host, but redirects may not leave that host. Lookups are only made for senders: Sent and Drafts rows (recipients) never trigger one. Turning the setting off also stops a lookup already waiting or in progress.
- **When:** only for a message that passed the sender check above (DMARC pass, not Junk) and only for the organisational domain of its `From`, so spoofed or Junk mail cannot show a brand's logo or make Mindy contact a domain.
- **Destinations:** every hop goes through `safe_http` (see Controls): resolved by Mindy, every address must be public, pinned, redirects re-vetted, no user info, no system proxy.
- **Content:** raster icons are decoded and re-encoded as PNG ≤ 128 px (dimension-checked first). SVG is rebuilt from an allow list of shapes, gradients and presentational attributes; scripts, `foreignObject`, `style`, `image`, `use`, event handlers, external or non-local `href`s and CSS `url()` other than `url(#id)` are dropped, and malformed documents are rejected. SVG is only shown through `<img>` (data URI) in the interface, never in notifications.
- **Cache and control:** `%LOCALAPPDATA%\app.mindy.mail\logos\` with an index encrypted like the header cache (AES-256-GCM, key in the credential store; file names derived from the key and domain, so neither the index nor the folder lists the domains), 500 domains (least recently used dropped), kept 30 days (7 days when a domain has no logo). **Settings → Privacy and security → Mostrar logos de marca de los remitentes** (on by default; it is bounded by the DMARC gate above) turns lookups off and hides cached logos; **Borrar logos guardados** erases the cache.

## Autodiscovery

Account autodiscovery (`autodiscover.rs`) is the one fetcher allowed to reach **private** addresses (`Policy::private_destinations`): a company's mail domain may legitimately resolve to an intranet host. It still pins the connection, is https only, follows no redirects and caps the size, and the host is derived from the address the user typed, never from a message.

## Invariants

- Message bodies and attachments are never persisted. Headers are persisted only in the encrypted, erasable local index described above (this supersedes the earlier "no header cache" rule); with the index off nothing is written.
- Rendering content never grants access to Tauri commands or application APIs.
- Failures fail closed: sanitizer or connection errors show an error, not unsanitized content.
- Operations that must not run twice (move, delete, append to Sent) are never replayed after a connection drop.

## Known gaps

- No code signing yet; Windows builds are unsigned.
- Gmail OAuth runs in Google testing mode (see [PRODUCT.md](PRODUCT.md#known-limits)).
- The Google OAuth client secret for a desktop app is not confidential by Google's model; do not treat it as a secret store.
- Limited live-server testing; no external security audit.
- The security-sensitive modules have had internal review only; there has been no independent external review.
- A UIDVALIDITY change is not detected by the background watchers.

## Security review checklist

- [ ] Attacker-controlled inputs and trust boundaries identified.
- [ ] New content paths go through the sanitizer and CSP.
- [ ] No secret reaches logs, errors, or disk outside the keychain.
- [ ] No new network destination or telemetry.
- [ ] Destructive operations are not replayed on reconnect.

## Reporting a vulnerability

**Do not file a public issue or pull request for a suspected vulnerability.** Use GitHub's [private vulnerability reporting form](https://github.com/xmasdv/mindy/security/advisories/new). Scope, response goals, supported versions and safe harbor are in the root [SECURITY.md](../SECURITY.md). Do not post exploit details, credentials, mailbox data, tokens, or personal information publicly.

## Related documents

[Overview](../README.md) | [Security policy](../SECURITY.md) | [Product](PRODUCT.md) | [Architecture](ARCHITECTURE.md) | [Roadmap](ROADMAP.md) | [Contributing](../CONTRIBUTING.md)
