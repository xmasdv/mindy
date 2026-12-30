# Changelog

All notable changes to Mindy are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project aims to follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html) from 1.0 onward.

## [Unreleased]

## [1.9.1] - 2026-12-30

### Added

- **Right-click menu on inline images in the message reader:** right-clicking any loaded inline image (including in conversations, standalone message windows, and images wrapped in links) now opens Mindy's menu with **Copy image** (in-memory PNG copy with zero extra network fetches) and **Save image as…** (native save dialog with filename sanitization and Windows Attachment Manager / Mark-of-the-Web safety checks).
- **Message size while composing (#221):** with files attached, the composer shows how much of the 25 MB limit is used and about how large the message will be once sent, and warns from 20 MB on, before sending is refused.

### Changed

- **One Undo toast for several actions in a row:** archiving, moving or deleting messages one after another no longer piles up toasts. **Undo** reverses the latest action and then offers the one before.

### Fixed

- **Reply, reply all and forward shortcuts right after opening a message** no longer get lost while the message loads: the reply opens as soon as it is on screen.

## [1.9.0] - 2026-12-29

### Added

- **Archive with <kbd>E</kbd>:** archives the open or selected messages from the keyboard and opens the next one, as <kbd>Del</kbd> already did. It never acts while you type.
- **Archive button on message list rows**, next to Star and Delete.

### Changed

- **Calmer reader toolbar:** Reply, Archive and Delete show with their names; every other action stays available, grouped under **More**.
- **Quieter message list:** row buttons show only under the pointer or keyboard focus, stacked in a narrow column in the Comfortable density, and Compact rows give the subject more room.
- **Selection toolbar in the primary colour**, so acting on several messages stands out from the one-message buttons.
- **Quieter sidebar:** counts show only on Inbox and Drafts; other folders with unread mail are bold and keep the count in their tooltip.
- **The contact card opens from the sender's name only**, not from the empty space beside it.
- **Settings are easier to find:** the list is grouped into Accounts and mail, Mindy, and System. Signatures and sender identities have their own section, the reading pane moved from Appearance to Reading, and Updates is now part of About. Every option is still there.
- **Calmer Settings:** one button height, one spacing and fewer text sizes, help only where it explains something, a taller window when the screen allows it, and Privacy no longer opens with an empty list.
- **Polished Settings sections across all six themes:** stretched Appearance theme swatch grids to full width and clipped split-preview pills cleanly inside `System` and `Cristal` cards, upgraded section-header actions (`+ Add account`, `Optimize signatures`, `+ New signature`, `+ New identity`, `+ New rule`) to tactile compact secondary buttons, wrapped the Rules account selector and empty state in cards, updated the reorder hint glyph to `⋮`, styled destructive Privacy actions with danger emphasis, and updated About to display the current teal Mindy app icon.
- **Refined UI craft across controls, Settings, sidebar, message list, and reader:** added tactile elevation and focus polish to shared controls and Settings cards, decluttered sidebar account/folder `⋮` triggers until hover or focus, upgraded message list quick filters to pill chips, added an elevated backing pill for row actions so Star and Delete never overlap snippet text, and polished the reader toolbar and remote-images blocked banner across all six themes.

### Fixed

- **Pressing <kbd>Enter</kbd> in To, Cc, Bcc or Subject no longer sends the message.** In the compose window it submitted the form, so a message could leave without a subject or text. Only **Send** and <kbd>Ctrl</kbd>+<kbd>Enter</kbd> send.
- **Window buttons no longer cover the search box, filters or Refresh** in Subscriptions, or in the message list when the reading pane is at the bottom or hidden.
- **The first contact can be created:** with an empty address book, **New contact** opened a form that stayed hidden.
- **<kbd>Esc</kbd> closes a reply or compose window while you write in the body** (the draft is saved first), as the guide says.
- **Clicking the blank space under a message puts the cursor in your text**, not inside the signature, where what you typed was lost when the signature changed and the forgotten-attachment check missed it.
- **Secondary text on the selected message in Brisa** now meets the 4.5:1 contrast minimum.
- **Closing a reply while the cursor is in it** no longer raises an internal error.

## [1.8.0] - 2026-12-28

### Added

- **Command palette (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd>):** fuzzy keyboard launcher in the main window to jump to any account or folder, move selected messages or conversations to a folder, open Compose, Contacts, or Settings, toggle light/dark theme, and run common mail actions—100% locally in memory.
- **Forgotten-attachment detector:** before sending a message or inline reply with zero attachments, Mindy checks the non-quoted body locally for English and Spanish attachment keywords and prompts once with **Add attachment** and **Send anyway** (enabled by default; toggle in **Settings → Composing**).
- **Inline `.ics` calendar invitations with iMIP replies (#289):** messages containing `text/calendar` parts or `.ics` attachments now render an inline invitation card in the reader showing event title, local-timezone date and time, organizer, attendees, location, safe `https://` meeting links, cancellation/update badges, and one-click **Accept**, **Maybe**, and **Decline** buttons that send standard RFC 6047 iMIP `METHOD:REPLY` responses over the account's SMTP transport without storing calendar data on disk or requesting extra OAuth scopes.
- **Provider rate-limit banner:** when Gmail (`[THROTTLED]`, `[OVERQUOTA]`, `"Too many simultaneous connections"`), Outlook.com, or shared hosting throttles an IMAP connection, Mindy now shows a calm banner on that account explaining the temporary limit and counting down to the real retry time from the host backoff, clearing automatically after a successful IMAP command or sync.
- **Subscriptions, one-click unsubscribe, block sender, and sender sweep:** messages with `List-Unsubscribe` now offer an **Unsubscribe** button in the reader (supporting RFC 8058 one-click HTTPS POST for verified non-Junk senders with host confirmation, `mailto:` compose handoff, and external link confirmation with deceptive-link warnings); a new **Subscriptions** view groups mailing lists by `List-Id` or sender sorted by volume; **Block sender** creates a single deduplicated Junk rule in Settings → Rules; and **Delete all / Move all from this sender** uses server-side IMAP `SEARCH` with real counts and a **Keep only the latest** option.

### Fixed

- **Exporting `.eml` messages and saving attachments on Windows:** Windows Attachment Manager (`IAttachmentExecute::SetSource`) now receives `"about:internet"` instead of the bare string `"mail"`, preventing Windows from rejecting saved `.eml` files and attachments with `INET_E_SECURITY_PROBLEM` ("Windows security policy blocked this file") while still applying the Internet-zone Mark-of-the-Web (`ZoneId=3`).
- **Shared-hosting reconnects after sleep/hibernation and `UNAVAILABLE` responses:** staggered per-account watcher wake-ups (`0–6 s`) after resume, scaled the shared-host 60-second burst budget (`max(8, 3×N)` up to 20) for multi-account hosts, and added polite host-level backoff when an IMAP server answers `UNAVAILABLE` / busy so accounts sharing an IP pause together instead of hammering login.
- **OAuth access tokens now recover automatically after hibernation:** cached Google and Microsoft access tokens check both monotonic and wall-clock expiry so tokens invalidated during sleep/hibernation refresh immediately, and a rejected cached OAuth token transparently refreshes and retries once (for both IMAP and SMTP) before pausing the account.
- **Account display name in action error toasts:** failed delete, spam, move, folder-load, and missing special-folder toasts now show the account's display name (or email address if unnamed) instead of its internal UUID.

## [1.7.1] - 2026-12-23

### Added

- **Insert and replace local images in the HTML signature editor:** HTML mode now has an **Insert image from file** toolbar button to embed a local image at the cursor, and failed remote image notices include a **Replace from file** button beside each URL to swap broken links (such as Dropbox links) with a local image in one click.

### Changed

- **Larger, cleaner email row actions:** removed the cramped `⋮` button from message and conversation rows (all row actions remain available via right-click context menu) and enlarged the remaining **Star** and **Delete** buttons to 28×28 px side-by-side below the date without overlapping subject or snippet text.

### Fixed

- **External links inside the composer and app shell never navigate the Mindy window:** every Tauri webview window (`main`, `compose`, `message`, `contacts`) now enforces an `on_navigation` origin allowlist rejecting non-app URLs (while preserving `<iframe srcdoc>` reading and printing), `RawSignatureBlock` and `RichTextEditor` prevent default link navigation on click, and the app layout blocks external `<a href>` clicks in capture phase.
- **Modern flexbox and `object-fit` CSS in emails and signatures:** the HTML sanitizer now preserves safe, resource-free layout properties (`display: flex` / `inline-flex`, `gap`, `row-gap`, `column-gap`, `align-items`, `justify-content`, `flex-direction`, `flex-wrap`, and `object-fit`) in inline styles and stylesheets while continuing to reject `url()`, CSS functions, and invalid values.
- **Pasting HTML copied from code blocks into signatures:** pasting raw HTML that carries both `text/plain` source and syntax-highlighted `text/html` now switches cleanly to HTML mode instead of pasting literal escaped tags into Visual mode.

## [1.7.0] - 2026-12-23

### Added

- **Visible update notice in the main window:** when a newer version is available, the main window shows a persistent **Update available** button in the title bar and one toast notification per version; clicking either opens **Settings → Updates** on **Install update…** so you can install with one click, while Mindy re-checks silently every 6 hours and on focus when stale.
- **Print with <kbd>Ctrl</kbd>+<kbd>P</kbd>:** <kbd>Ctrl</kbd>+<kbd>P</kbd> (<kbd>Cmd</kbd>+<kbd>P</kbd> on macOS) prints the open message, in every keyboard style and in the message window. It does not fire while you type or when a dialog or the composer is open. The shortcut is listed in the keyboard help.
- **Print and export from the message list:** the right-click menu of a single message has **Print / Save PDF** and **Export .eml**; both are disabled for a multi-selection.

### Changed

- **New teal app icon:** the Mindy app icon is a teal tile with a brand-blue left arc and a light-blue right arc, replacing the blue-navy tile; the red unread badge is unchanged.
- **Windows notifications** show the new teal app icon.
- **Reader toolbar shows its actions:** **Report spam / Not spam**, **Print / Save PDF**, **Export .eml** and **Show original** are icon buttons in the reader and the message window instead of being hidden in the **⋮** menu. Actions fold into **⋮** one at a time, from the end, as the window narrows, instead of at a single width breakpoint. **Show original** shows its on or off state.

### Fixed

- **Signature images never load from the internet:** un-embedded remote signature images now render as a neutral placeholder in the composer and Settings Visual editor (updating to the embedded image once saved, or showing the failure notice) instead of mounting an `<img>` element, while keeping outgoing mail unchanged and injecting resolved plain markup for open raw signature wrappers.
- **Signatures UX and HTML support:** signature cards are now clickable across the entire card (not just the title), deleting a signature shows an inline **Undo** row inside Settings above the dialog backdrop, clicking **Done** with an empty name blocks closing and focuses the name field, the signature editor includes a **Visual / HTML** switch (opening table/styled or remote-image signatures in HTML mode, disabling Visual mode when HTML formatting or remote images are present, and auto-switching when HTML markup is pasted), card previews and `RawSignatureBlock` strip non-`data:` images from the DOM so unembedded remote images are never fetched by the webview, HTML signatures with tables or inline styles are preserved intact in the composer and across draft save/reopen (while stripping signature markers from sent and incoming mail), and the compose window's **Signature** picker stays visible, fits at the 560 px minimum width, and refreshes (removing deleted signatures) when the window regains focus.
- **OS-aware General settings labels:** **Settings → General** now adapts startup, tray/menu bar, and unread-badge wording to Windows, macOS, and Linux (hiding the unread-badge toggle on Linux, where no badge is shown).
- **High-visibility vertical `⋮` menus and email row actions:** replaced all "more actions" triggers with solid vertical 3-dot (`⋮`) icons at the same visual weight as other icons, improved resting contrast and hover states across the sidebar, selected folders (including Brisa), inline composer, reader toolbar, and settings cards, and added a `⋮` actions button to message and conversation rows.
- **Conversation list sync, recipients, and attachment filter:** conversation mode now syncs with the server instead of returning a frozen local cache, carries recipients (`to`) and attachment indicators (`hasAttachments`) from the latest message so **Sent**/**Drafts** rows and the **With attachments** quick filter work, clarifies in Settings that grouping applies inside a single folder of one account, and keeps the list consistent when toggling the setting.

## [1.6.0] - 2026-12-22

### Added

- **Native `mailto:` links and local `.eml` file viewer:** Mindy now accepts `mailto:` URIs and `.eml` files on cold start, single-instance handoff (Windows/Linux), and macOS open events, registering `.eml` file associations and the macOS `mailto` scheme. Clicking a `mailto:` link opens a pre-filled compose window (`to`, `cc`, `bcc`, `subject`, `body`) without auto-sending and ignores unsafe parameters; opening a local `.eml` file renders it in a standalone read-only window through the same HTML sanitizer with remote images blocked and no server upload.
- **Undo move, archive, junk and delete (<kbd>Ctrl</kbd>+<kbd>Z</kbd>):** after moving, archiving, marking as spam or moving messages to Trash on servers that report `COPYUID` / `APPENDUID` (UIDPLUS), the confirmation toast offers **Undo**, and <kbd>Ctrl</kbd>+<kbd>Z</kbd> (<kbd>Cmd</kbd>+<kbd>Z</kbd> on macOS) undoes the last session action without interfering with text editing. Multi-select actions undo in a single step, including cross-account moves. History is kept in memory only (up to 10 actions per session, cleared when an account is removed), verifies folder `UIDVALIDITY` and message existence before moving anything back, skips messages already moved elsewhere, and never offers undo for permanent deletes.
- **Quick delete on message and conversation rows:** hovering a row in the message list reveals a trash button below the star (or beside it in compact density) to delete that specific message or conversation in one click without selecting or opening it, while still asking for confirmation before permanent deletion in Trash.
- **Sender authenticity in the reader and Inbox list:** Mindy now shows the receiving server's authentication verdict next to the sender in the reader (including conversations and standalone message windows) using the same `Authentication-Results` check as trusted senders and brand logos, with no extra network lookups: a discreet check with the authenticated domain when verified, a calm warning when the sender could not be confirmed, a **via** label when authenticated through another domain (such as a mailing service), and a clear display-name spoof warning when a display name shows a different email address than the real sender. Messages without authentication headers or before the account's server identity is learned stay neutral, and Junk never shows a badge. A discreet warning dot also marks unverified senders in the Inbox list (on by default; toggle in **Settings → Privacy and security → Mark unverified senders in the list**).
- **Tracker notice in the reader:** when a message contains remote tracking pixels (1×1 images, images hidden with inline CSS, or images from a small bundled offline list of dedicated tracking hosts), the reader shows a discreet note with the number of blocked trackers. Even after **Show images** or for a trusted sender, detected trackers stay stripped and never load. Detection is offline, reports only a per-message count (never host names), and is not stored.
- **Microsoft 365 work and school accounts:** **Add account → Outlook / Hotmail** now offers a **Personal** vs **Work or school** choice so organizational Microsoft 365 mailboxes sign in via Microsoft Entra ID (`/organizations` OAuth 2.0 + PKCE, `outlook.office365.com:993`, `smtp.office365.com:587`) alongside existing personal Outlook.com/Hotmail/Live accounts. Mindy validates `tid`, `iss`, `aud`, and `exp` on Microsoft ID tokens (rejecting personal tokens on work sign-ins) and shows clear, actionable messages when an organization requires IT admin consent, blocks sign-in through Conditional Access, or has IMAP/SMTP AUTH disabled for the mailbox.

### Changed

- **Rust dependencies and TLS builder update:** bumped minor/patch Rust dependencies (including `tauri` and `rustls`) and migrated `tls.rs` to `rustls::ClientConfig::builder_with_provider`, enforcing the single platform-verifier trust boundary across all `rustls` builder entry points in `clippy.toml`.

## [1.5.0] - 2026-12-18

### Added

- **Conversations (optional, off by default):** turn on **Settings → Reading → Group messages into conversations** to group replies into one row per conversation. The row shows how many messages it holds, and actions such as mark as read, move, archive, spam and delete apply to every message of the conversation in that folder (the toolbar and the menu say how many). Opening a conversation shows the newest message expanded and the earlier ones collapsed, including your replies from Sent; an earlier message is downloaded only when you expand it. Gmail groups by its own conversation id; other servers group by the reply headers, never by subject. With the setting off, the list works exactly as before.
- **Contact names in your mail:** once an address is in your contacts, the message list, search results and reader show the name you saved (and its initials) instead of the address or the sender's own name, and they update as soon as you save the contact.

### Changed

- **Easier-to-scan message list:** sender, subject and preview now have clearly different sizes and weights, so the sender stands out and the preview stays in the background.
- **Exporting contacts** asks for confirmation first and reminds you that the vCard file is plain text, not encrypted.
- **Sign-in page in your language:** the page the browser shows after signing in with Google or Microsoft follows Mindy's language.

### Fixed

- **Shared-host IMAP reliability:** idle command sessions now close cleanly with `LOGOUT` after 60 seconds instead of staying open forever alongside IDLE watchers, cutting persistent sockets per shared server IP in half; learned IDLE renewal intervals persist instead of resetting hourly; watcher delays are jittered per account; and `HostGuard` scales budgets across accounts on the same IP while reserving headroom for interactive actions.
- **Calm, cache-first reconnects:** temporary host pauses no longer replace loaded messages or folder trees with red error screens, no longer light up red sidebar badges for routine background backoff, and quietly retry automatically when the pause expires.
- **Cleaner, smaller diagnostics log:** removed leftover window-maximize resize logging from `mindy.log`, tightened rotation to 512 KiB per file (1 MiB total) with Windows-safe fallback, and switched host-pause entries to closed-set event codes with no hostnames.

## [1.4.2] - 2026-12-16

### Fixed

- **Write from Contacts and contact cards:** clicking **Write** in the Contacts window or on a contact card now opens a standalone compose window pre-addressed to that person instead of leaving an invisible inline draft in the main window.
- **Contact cards for unknown addresses:** **Open full record** is no longer shown for people who are not in your address book, and **Add to contacts** stays reachable even while an inline reply is open.
- **Existing contacts with another address:** when a sender's email is not in your contacts yet, Mindy checks for matching names in your address book and offers to add the new address to the existing contact (with a picker when multiple contacts share the name) alongside **New contact**.

## [1.4.1] - 2026-12-16

### Fixed

- **Contacts window after importing large address books:** contacts with duplicate emails, phone numbers, or notes no longer trigger a `500 Internal Error` screen, and large address books (thousands of contacts) now open and scroll smoothly without stalling on the loading skeleton.
- **Contacts loading layout and window recovery:** the loading skeleton now fills the full width of the Contacts window, unexpected errors in any window keep the title bar and show a **Reload** button instead of a bare error page, and the Contacts window closes cleanly when quitting Mindy.

## [1.4.0] - 2026-12-16

On first start after updating, Mindy rebuilds its encrypted local header index once from the server (the index format changed).

### Added

- **Collapsible sidebar at any window width:** a collapse button to the left of **Add account** in the sidebar footer (and a matching expand button at the bottom of the icon rail, plus <kbd>Ctrl</kbd>+<kbd>\\</kbd>) shrinks the sidebar to the icon rail and remembers the preference across restarts while keeping automatic narrow-window collapsing intact.

### Changed

- **Redesigned Add account flow:** rebuilt **Add account** as a standalone two-step modal (never stacked over Settings; cancelling when opened from Settings → Accounts returns to Settings). Step 1 presents 5 provider tiles (**Gmail**, **Outlook / Hotmail**, **iCloud**, **Yahoo**, and **Other account**). Step 2 shows only what that provider needs: browser sign-in with a **Why?** disclosure for Gmail's temporary unverified-app notice (3-step walkthrough, full-access reason, server-free privacy note, **Copy question for my AI**, **View code on GitHub**, and an app-password fallback), **Continue with Microsoft** for Outlook/Hotmail, email + app password with **How do I get an app password?** disclosure and optional display name for iCloud/Yahoo, and automatic server detection (with **Advanced options** / **Server settings** expanded only when needed) for **Other account**, plus dedicated waiting, error, and **Account added!** states.

### Fixed

- **No more false "check your credentials":** a connection dropped during sign-in, a server that is busy or limiting connections, and a temporary sign-in failure are no longer treated as a wrong password; they retry on their own. A rejected password is re-checked after 5, 15 and 60 minutes instead of blocking the account until restart, an account locked by its provider stays paused, and every **Retry** button really reconnects. `mindy.log` records the server's reason code (never the password).
- **Account chips in the unified views** show the name you gave the account (for example "Subastas España" instead of the address), in the account's solid color.
- The window's minimize, maximize and close buttons keep working even if measuring the maximized window fails.
- **"With attachments" quick filter in single-folder and unified views:** message summaries now determine `hasAttachments` from IMAP `BODYSTRUCTURE` during listing and search (ignoring inline images and signatures, and without persisting attachment metadata in the local header index) so filtering by **With attachments** works in single-folder and unified views without opening each message first.

### Contacts

- **Address book:** a new **Contacts** window, opened with the people button next to **New message** or with <kbd>Ctrl</kbd>+<kbd>K</kbd>. Contacts are stored encrypted on this computer, with their own key, and nothing is uploaded.
- **Find and open people:** search by name, email, company or phone. Click any name or address in a message for a card with **Write**, **Call**, **Video call** (Teams or Google Meet), **WhatsApp** and **See all their emails**.
- **Edit:** several emails and phone numbers per contact, favorites, groups and photos (turned upright and reduced). Mindy asks before it drops unsaved changes.
- **Suggestions:** recipient suggestions in To, Cc and Bcc list your contacts first, ranked by how often you write to them. Counting can be turned off in **Settings → Privacy and security**.
- **Offer to add people after a reply:** off by default. Turn it on in **Settings → Composing**; after a reply, Mindy offers to add the people who are not in your contacts.
- **Import** vCard (`.vcf`) and Google or Outlook CSV files, with a preview and a choice for duplicates (merge, skip or add anyway). Nothing is written until you confirm.
- **Export** your contacts as vCard 4.0 or 3.0. The file is plain text.
- **Delete all contacts** and **Reset contacts** in **Settings → Privacy and security** remove the address book and its key.
- Search stays on <kbd>Ctrl</kbd>+<kbd>F</kbd> and <kbd>/</kbd> (Outlook style: <kbd>Ctrl</kbd>+<kbd>E</kbd>). Contacts are not synced with Google or Microsoft yet.

## [1.3.2] - 2026-12-15

Includes everything prepared for 1.3.1, which was not released.

### Added

- **Sign in again** for Google and Microsoft accounts whose sign-in expired or was revoked: Settings → Accounts and the message list offer **Sign in again**, which keeps the account's rules, signatures, identities and local index (before, the only fix was removing and re-adding the account).
- **Cancel** while Mindy waits for a Google or Microsoft sign-in in the browser; closing the dialog cancels too.

### Changed

- **Clear sign-in errors:** an expired sign-in, a cancelled or not-yet-allowed Google account, a missing Gmail permission and signing in with a different account each have their own message instead of "Check your credentials". A Google outage no longer pauses the account.
- Official builds use their built-in sign-in client; environment variables can no longer replace it.

### Fixed

- **Window opens where you left it:** main window position, size, and maximized state are saved to `window-placement.json` and restored safely against current monitor work areas (falling back to centered on the primary monitor when a display is disconnected or off-screen).
- **Maximized bottom no longer hidden:** when the window is maximized, Mindy measures how far it reaches past the screen's usable area and shrinks the layout by exactly that much, so the bottom of each pane stays visible above the taskbar. Each maximize/restore writes the measured numbers to `mindy.log`.
- **Breathing room at the bottom of panes:** the message list, reader, sidebar, message window, editor and dialogs fade out their last lines instead of cutting text mid-line, leave space after the last item, and their scrollbars end before the rounded corners (the down arrow is no longer clipped).
- **Narrowest window size:** at the minimum width with the sidebar open, the reader no longer runs past the right edge and the window controls no longer cover its buttons.
- **Dialogs scroll with their buttons always visible:** for example **Add account** with **Server settings** open on a small window.
- Clicking the minimize/maximize/close buttons no longer leaves a blue focus ring on them; the splitter's keyboard focus ring is no longer clipped.

## [1.3.0] - 2026-12-14

### Fixed

- **Quick filters no longer keep an unmatching open message visible:** switching to **Unread**, **Flagged**, or **With attachments** now hides the open message and closes the reader when it does not match the chosen filter (while keeping a message that matched when opened, such as an unread message that becomes read, until you leave it or switch filters).

### Changed

- **Tab from Subject goes straight to the message body** in the reply editor and the compose window, without stopping on each formatting button. The formatting toolbar is still reachable from the keyboard with **Alt+F10** (arrow keys move between buttons, Escape returns to the text), and the signature picker moved to the compose window's footer.

### Added

- **macOS native window controls and Dock badge:** on macOS, the main, compose, and message windows use native overlay traffic lights (`titleBarStyle: "Overlay"`, `hiddenTitle: true`), hide the custom Windows-style min/max/close controls while reserving top-left header space, and show the unread count on the Dock icon (cleared at 0).
- **macOS build:** unsigned universal `.dmg` (Apple Silicon and Intel) with ad-hoc signing and signed updater bundle (`.app.tar.gz`).
- **Remove or edit the previous email** when replying or forwarding: the inline reply shows **Edit original** and **Remove original**, and the compose window has a **Remove original** button. What you remove is not sent nor kept in the draft (Ctrl+Z brings it back); forwarded attachments stay unless you remove them.
- **Paste and resize images in the message body**: paste screenshots or copied images directly into the composer (or pick them with **Insert image**); Mindy validates and optimizes them, lets you resize them inline with corner handles or **Small / Medium / Original** presets, counts inline image bytes toward the 25 MB limit, and sends them as inline MIME parts.
- **New messages, drafts, and popped-out replies always open in their own compose window**: pressing **Compose** (<kbd>Ctrl</kbd>+<kbd>N</kbd>/<kbd>Ctrl</kbd>+<kbd>M</kbd>), choosing **Compose** from the tray, resuming a draft from **Drafts**, or clicking **Open in window** on an inline reply opens a standalone compose window instead of a modal over the app (inline replies stay inline).
- **Open messages in a separate window**: double-clicking a message in the list opens it in its own reader window (single-clicking still opens it in the side reader); double-clicking an already-open message focuses its window.

## [1.2.2] - 2026-12-14

### Fixed

- The message list no longer draws a blue focus ring around a row you click after having used the keyboard (arrows, Delete, Ctrl+click). The ring now shows only while you move through the list with the arrow keys or the next/previous shortcuts, or reach it with Tab, and disappears as soon as you use the mouse.

## [1.2.1] - 2026-12-14

### Fixed

- **In-app updater reliability & feedback:** bounded installer downloads with an explicit 3-minute timeout so stalled connections never leave **Settings → Updates** frozen indefinitely, added live download progress (percentage/bytes) and an explicit installer-launch stage (with a taskbar hint for Windows security prompts), granted `core:resources:allow-close` with defensive resource cleanup so manual **Check for updates** retries never fail on permissions, and logged failed updater steps (`check`, `download`, `install`) as closed-enum notes to `mindy.log` (#205).

## [1.2.0] - 2026-12-14

### Changed

- **Progressive unified inbox:** All Inboxes loads each account independently so healthy accounts appear immediately without waiting up to 30 s for slow or unreachable servers, `Load more` skips already-exhausted accounts, and new-mail events refresh only the changed account (#190, #200).
- **Cache-first startup & deferred watchers:** opening Mindy renders cached `INBOX` rows immediately without waiting on folder listing (including offline), removes the 60-folder boot `STATUS` burst in favor of lazy counts, and defers background watchers by 2 s while emitting the initial `INBOX` unread count on their own connection (#190, #199).
- **Resilient IMAP connection model:** interval (`checkMinutes`) and non-IDLE watchers reuse the account's cached command session instead of opening extra connections, an RAII hard cap keeps open sockets per resolved server IP at `min(2 × accounts, 8)` with idle-session eviction, and periodic `NOOP` keepalives prevent server inactivity disconnects (#190, #203).
- **Zero-lag webmail interactions:** clicking or deleting cached header-index rows with a valid `UIDVALIDITY` responds immediately (guarded by backend `stale_folder` rollback), multi-account deletes hide all rows and advance the reader immediately while running IMAP deletes in parallel, and the pointer drag threshold is raised to 12 px so rapid clicks are never swallowed (#202).

### Fixed

- Multi-selecting rows with Ctrl+Click or Shift+Click no longer shows an outer blue focus ring around the clicked row (#202).
- Adding a Gmail account now shows the **2-Step Verification** prerequisite and direct setup link right above the app-password button instead of hiding them inside the collapsed help steps (#198).

## [1.1.2] - 2026-12-13

### Changed

- **Instant reader header:** opening a message shows its sender, subject and date at once from the list row, and only the body waits for the server.
- **Aire** now uses the same teal as Light and Dark for buttons, links, switches and selection; focus rings stay blue.
- The window controls (minimize, maximize, close) sit on the reader toolbar's row with the same shape as its buttons, and follow the floating panes of Aire and Cristal. When the window is maximized their click area still reaches the screen corner.

### Fixed

- The tray and small taskbar icons now show the full Mindy mark (the M with its two arcs) instead of a bare M; the macOS icon is regenerated from the same drawing.
- Settings: the **Theme** row no longer squeezes its description into a one-word column, long category names such as "Privacidad y seguridad" stay on one line, and wide controls drop under their text in narrow windows.

### Development

- `npm run check` no longer reports errors when Playwright is not installed; the Playwright files are type-checked separately when it is.
- The unit test suite uses every CPU core (about half the wall time locally).

## [1.1.1] - 2026-12-13

### Changed

- **Instant background send:** clicking **Send** (or pressing `Ctrl+Enter`) closes the composer immediately and sends in the background with a compact **Sending… Undo** pill; clicking **Undo** or a send failure reopens the composer with the message intact.

### Fixed

- Unified views now show an error state with a **Retry** button instead of "This folder is empty" when accounts fail to respond, background mail-change events no longer cancel initial cached list loads, and navigating away while expanding an account's folders no longer jumps back to its Inbox.
- Connection pacing, a per-server priority gate (interactive work ahead of background watchers), and shared exponential backoff (`30s` up to `15m`) prevent hosting firewalls from blocking accounts on shared servers (#190).
- Authentication failures (IMAP or SMTP) no longer trigger automatic background retries until the user edits the account or explicitly clicks **Retry**, and unified failure banners show **Check your password** with an **Edit** action (or a retry countdown for transient failures) (#190).
- Open IMAP sessions now disconnect cleanly with `LOGOUT` on app exit (#190).
- Brand logos (BIMI SVGs) with wrapped or tabbed SVG path attributes now render properly instead of empty white circles, previously cached empty SVG logos are refetched automatically, and broken logo images fall back to sender initials.
- Resetting a corrupt or unreadable local header-index file now records a diagnostics log note.

## [1.1.0] - 2026-12-12

### Added

- **Sign in with Microsoft** (OAuth 2.0 + PKCE) for Outlook.com, Hotmail, and Live personal accounts in Add account when configured (#141).
- **Aire** light theme with a soft grey canvas, borderless rounded white panes, dotted list separators, blue accents, and orange unread indicators.
- **Cristal** theme with a translucent Windows 11 Mica backdrop that follows system light/dark mode and falls back cleanly to solid frosted surfaces when transparency is off or on other platforms.
- **Linux installers:** official releases now include signed `.AppImage` (with updater support) and `.deb` packages built on Ubuntu 22.04 alongside the Windows installer (#136).
- **Dark-mode message rendering:** messages in dark themes now render on a dark background with light text while leaving images untouched, with a per-message **Show original colours** toggle in the reader toolbar and a setting in **Settings → Appearance**.

### Changed

- **Virtualized message list:** only rows near the viewport stay in the DOM, keeping very large folders responsive (#122).
- **Bounded server-side search:** IMAP searches in very large folders now scan newest-first in bounded windows, stream matching UIDs in bounded memory, and show a header notice with loaded and minimum match counts when results are capped.
- **Live drag-to-reorder in Settings:** dragging an account or rule now lifts and follows the pointer with animated reordering, grip handles, edge auto-scrolling, and `Esc` to cancel without closing Settings.
- **Streamlined Settings:** unified section headings and icons, removed duplicate controls across Updates, About, and Privacy & security, grouped per-account mail check intervals, and hid the mark-as-read delay unless "After a delay" is selected.
- **Guided app-password setup:** adding a Gmail, iCloud, Yahoo, or Fastmail account explains app passwords in plain language, lists the steps, and opens the provider's app-password page.
- **One-click account expansion:** clicking a collapsed account in the sidebar expands it and opens its Inbox in one click; clicking an open account collapses it.
- Internal architecture, localization, and test infrastructure improvements (modular frontend stores and components, typed keyed i18n catalogue, `ts-rs` IPC type generation, cross-platform Rust CI, and visual regression checks).

### Fixed

- Applying a rule to existing messages now pluralises the moved count properly in Spanish ("1 movido" instead of "1 movidos").
- Undoing a pending send after closing the composer now reopens it in its original mode (inline when the original message is still open, or modal otherwise).
- Loading more messages after a merged background refresh now continues from the updated page boundary in both single-folder and unified views without skipping or duplicating messages.
- Removing an account now immediately clears all in-memory state (notification targets, rule locks, folder cache, watcher and folder errors, loading flags, and active inline reply state) and ignores late in-flight folder loads.
- A connection drop while removing the previous copy of a saved draft now retries cleanup on a fresh session and returns the newly saved draft instead of creating a duplicate.
- Theme swatches in **Settings → Appearance** now render miniature windows in each theme's own colours so Light and Brisa are visually distinct.
- Desktop notifications now display the Mindy symbol (adapting to the Windows light or dark theme) instead of an empty square.
- Keyboard actions (`Delete`, read, star, archive, move) now act on the full selection even when no message is open, and `Shift+Up` / `Shift+Down` extend the selection like `Shift+click`.
- With no message open, the reader's top edge now works as a draggable title bar, and keyboard hints wrap cleanly as whole shortcuts.
- Narrow windows no longer slide the reader toolbar under the window controls; Reply all, Forward, and Archive collapse into **More actions**.
- Newsletter preview text hidden with `overflow`, `opacity`, or `visibility` no longer renders vertically along the left edge.
- The virtualized message list now resets measured row heights on theme, density, or width changes, scrolls off-screen target rows into view before anchoring Move menus, and keeps pointer capture during drag scrolling.

### Security

- Opening an attachment on Windows now runs an in-memory **Windows AMSI** content scan before writing the temporary file to disk, alongside filename sanitization and dangerous-extension checks on all platforms (including Linux and macOS).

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

[Unreleased]: https://github.com/xmasdv/mindy/compare/v1.9.1...HEAD
[1.9.1]: https://github.com/xmasdv/mindy/compare/v1.9.0...v1.9.1
[1.9.0]: https://github.com/xmasdv/mindy/compare/v1.8.0...v1.9.0
[1.8.0]: https://github.com/xmasdv/mindy/compare/v1.7.1...v1.8.0
[1.7.1]: https://github.com/xmasdv/mindy/compare/v1.7.0...v1.7.1
[1.7.0]: https://github.com/xmasdv/mindy/compare/v1.6.0...v1.7.0
[1.6.0]: https://github.com/xmasdv/mindy/compare/v1.5.0...v1.6.0
[1.5.0]: https://github.com/xmasdv/mindy/compare/v1.4.2...v1.5.0
[1.4.2]: https://github.com/xmasdv/mindy/compare/v1.4.1...v1.4.2
[1.4.1]: https://github.com/xmasdv/mindy/compare/v1.4.0...v1.4.1
[1.4.0]: https://github.com/xmasdv/mindy/compare/v1.3.2...v1.4.0
[1.3.2]: https://github.com/xmasdv/mindy/compare/v1.3.0...v1.3.2
[1.3.0]: https://github.com/xmasdv/mindy/compare/v1.2.2...v1.3.0
[1.2.2]: https://github.com/xmasdv/mindy/compare/v1.2.1...v1.2.2
[1.2.1]: https://github.com/xmasdv/mindy/compare/v1.2.0...v1.2.1
[1.2.0]: https://github.com/xmasdv/mindy/compare/v1.1.2...v1.2.0
[1.1.2]: https://github.com/xmasdv/mindy/compare/v1.1.1...v1.1.2
[1.1.1]: https://github.com/xmasdv/mindy/compare/v1.1.0...v1.1.1
[1.1.0]: https://github.com/xmasdv/mindy/compare/v1.0.0...v1.1.0
[1.0.0]: https://github.com/xmasdv/mindy/releases/tag/v1.0.0
[0.1.5]: https://github.com/xmasdv/mindy/releases/tag/v0.1.5
[0.1.4]: https://github.com/xmasdv/mindy/releases/tag/v0.1.4
[0.1.3]: https://github.com/xmasdv/mindy/releases/tag/v0.1.3
[0.1.2]: https://github.com/xmasdv/mindy/releases/tag/v0.1.2
[0.1.1]: https://github.com/xmasdv/mindy/releases/tag/v0.1.1
[0.1.0]: https://github.com/xmasdv/mindy/releases/tag/v0.1.0
