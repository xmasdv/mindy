# Mindy User Guide

This guide explains every feature of Mindy as it exists today. Items that are planned but not built are listed at the end under [Not available yet](#not-available-yet). If something here does not match what you see, please [open an issue](https://github.com/xmasdv/mindy/issues/new/choose).

Contents: [Install](#install) · [Concepts](#concepts) · [Accounts](#accounts) · [Navigating](#navigating-folders-and-the-unified-inbox) · [Notifications](#notifications) · [Reading](#reading-messages) · [Conversations](#conversations) · [Calendar invitations](#calendar-invitations) · [Remote images](#remote-images) · [Searching](#searching) · [Contacts](#contacts) · [Writing](#writing-messages) · [Signatures](#signatures) · [Identities](#sender-identities) · [Rules](#rules) · [Undo send](#undo-send) · [Triage](#triage-select-move-archive-junk-delete) · [Subscriptions and cleanup](#subscriptions-and-cleanup) · [Special folders](#special-folders) · [Folders](#managing-folders) · [Print and export](#print-save-as-pdf-and-export) · [Command palette](#command-palette) · [Appearance](#appearance) · [General](#general) · [View](#view) · [Local header index](#local-header-index) · [Language](#language) · [Shortcuts](#keyboard-shortcuts) · [Updates](#updates) · [About](#about) · [Troubleshooting](#troubleshooting)

## Install

Download official builds from [mindy.email/download](https://mindy.email/download) or the [GitHub Releases page](https://github.com/xmasdv/mindy/releases):

- **Windows (10/11, 64-bit):** run `Mindy_*_x64-setup.exe` (requires WebView2, included on Windows 11 and fetched by the installer on Windows 10 if missing). Because the installer is not yet code-signed, SmartScreen may warn "Windows protected your PC" — choose **More info → Run anyway** only if you downloaded it from this repository's Releases page.
- **Linux (x86_64):** install `Mindy_*_amd64.deb` (Debian/Ubuntu) or run `Mindy_*_amd64.AppImage`. Both packages require **WebKitGTK 4.1** (`libwebkit2gtk-4.1-0`) and a running Secret Service keyring (such as GNOME Keyring or KWallet) for stored credentials; the `.deb` declares its runtime dependencies for `apt`, while the `.AppImage` also requires **FUSE 2** (`libfuse2`).
- **macOS (Apple Silicon & Intel, universal):** download `Mindy_*_universal.dmg`, open it, and drag **Mindy** to **Applications**. Because the bundle is ad-hoc signed without an Apple Developer certificate, Gatekeeper blocks the first launch: open Mindy once and click **Done** on the warning (not **Move to Trash**), then open **System Settings → Privacy & Security** and click **Open Anyway**, or remove the quarantine attribute in Terminal with `xattr -dr com.apple.quarantine /Applications/Mindy.app`.

## Concepts

- **Always online.** Mindy works directly on your mail server over IMAP. Nothing is downloaded to your computer: messages live in memory while the app runs and disappear when you quit. You need a network connection to read mail.
- **What is saved locally** is settings (your account server details, how often each account checks for new mail, signatures, identities, `rules.json`, `window-placement.json`, `conversations` in `general.json`, trusted senders, language, and the notifications switch), your encrypted local address book (`contacts/`), the sender brand logos you have seen (see Sender logos) and, unless you turn it off, an encrypted index of message headers (sender, subject, date, read/starred/answered flags, verification verdict, threading and `List-*` headers, keywords/labels, and a short preview; never recipients, sizes, bodies or attachments) that makes folders open instantly. Manage it in **Settings → Privacy and security**. Passwords and tokens go in your operating system's credential store. See the [privacy model](../README.md#privacy-model).
- **Where to find things.** The left sidebar lists accounts and folders. The middle pane is the message list. The right pane is the reader. The gear icon in the sidebar opens Settings. Settings is a window with a category list on the left (General, Accounts, Appearance, Reading, Notifications, Composing, Rules, Privacy and security, Updates, About) and the selected category on the right (the default category is **General**); use the arrow keys to move through the list, Esc to close, and Mindy reopens the last category you used. On narrow windows the list becomes a drop-down at the top.

## Accounts

### Add an account

1. On the welcome screen, from the sidebar, or from **Settings → Accounts**, choose **Add account** (when opened from Settings, Settings closes so the dialog opens standalone, and reopens if you cancel).
2. Choose your provider: **Gmail**, **Outlook / Hotmail** (when configured in the build), **iCloud**, **Yahoo**, or **Other account** (Fastmail, work email, or custom domain).
3. **iCloud, Yahoo and Other account:** enter your **email address**, **password** (or **app password** for iCloud, Yahoo, and Fastmail — use **How do I get an app password?** for provider steps and a direct link), and optional **display name** (defaults to your email if left blank). For **Other account**, Mindy detects server settings automatically when you leave the email field and keeps **Advanced options** collapsed unless detection fails, in which case **Server settings** expands for you to enter the **IMAP server**, **SMTP server**, **port** and **security** (TLS or STARTTLS).
   **Outlook.com, Hotmail and Live:** Microsoft refuses passwords in third-party mail apps for personal Microsoft accounts and requires signing in with Microsoft. Entering one of these addresses in **Other account** routes you to the **Outlook / Hotmail** screen when configured in the build (or explains that Microsoft sign-in is required if not).
4. Select **Add account**. Mindy logs in to the IMAP server before saving anything; if the login fails, nothing is stored and you see the server's error. When connected, select **Go to my inbox**.

The password is saved in the system credential store (Windows Credential Manager, macOS Keychain, or the Linux Secret Service), never in a file.

### Add a Gmail account with Google sign-in

Available in builds that include a Google OAuth client (see the [README](../README.md#enabling-google-sign-in-in-your-own-build)); otherwise the **Gmail** tile opens the Gmail app-password form directly. Select **Gmail** → **Continue with Google** (or **I prefer to use an app password**). The **Why?** disclosure explains the temporary “Google hasn't verified this app” notice while Google's review is in progress, why Mindy requests full mail access, and Mindy's server-free privacy model, with links to the privacy policy, GitHub repository, and **Copy question for my AI**. Mindy opens your default browser and shows a waiting screen with **Cancel** until you finish or cancel.

### Add a Microsoft account (Outlook.com or Microsoft 365 work/school)

Available in builds configured with a Microsoft OAuth client ID (`MINDY_MICROSOFT_CLIENT_ID`). Choose **Outlook / Hotmail** in **Add account**, select **Personal** (for Outlook.com, Hotmail, or Live) or **Work or school** (for Microsoft 365 organizational accounts), and choose **Continue with Microsoft**. Mindy opens your default browser for OAuth 2.0 + PKCE sign-in, stores the refresh token in the system credential store, and configures IMAP (`outlook.office365.com:993`, TLS) and SMTP (`smtp-mail.outlook.com:587` for personal, `smtp.office365.com:587` for work/school, STARTTLS) with XOAUTH2 automatically. Shared mailboxes and delegation are not supported.

**Notes for Microsoft 365 IT administrators:** Mindy requests only delegated `IMAP.AccessAsUser.All`, `SMTP.Send`, `offline_access`, `openid`, `profile`, and `email` permissions. If a work or school account cannot connect:

- **Admin consent required:** grant user or tenant admin consent for Mindy in Microsoft Entra ID (**Enterprise applications**).
- **IMAP or SMTP AUTH disabled:** enable IMAP and Authenticated SMTP for the mailbox in Exchange Admin Center (`Set-CASMailbox -Identity <user> -ImapEnabled $true -SmtpClientAuthenticationDisabled $false`; Mindy uses OAuth 2.0 XOAUTH2, not Basic password auth, and Exchange Online still requires Authenticated SMTP to be enabled per mailbox or tenant).
- **Conditional Access:** allow sign-in for Mindy / OAuth IMAP from the user's device policy.

### Manage accounts (Settings → Accounts)

**Settings → Accounts** lists every account as a card with its color, display name, email and provider or mail server. **Add account** opens the same dialog as the sidebar.

- **Edit** (`⋮` menu): change the **display name** (also the sender name of that account's messages), the **username**, the **IMAP** and **SMTP** server, port and security, and the **password**. The saved password is never shown; leave the field blank to keep the current one. If you change the IMAP or SMTP **server name**, you must type the password again (the saved one is never sent to a different server). When you change a server, port, security, the username or the password, Mindy first signs in to the IMAP server and, if the SMTP settings, the username or the password changed, to the SMTP server too (TLS required) with the new settings; if that fails you see the error and nothing is changed or saved. A new password is stored under a new keychain entry before the settings switch to it, and the old entry is removed afterwards, so a crash never leaves the account without a working password. Name-only edits are saved without a connection test. After saving, the account's new-mail connection restarts so the new settings apply at once. The email address cannot be changed (add the account again for a different address). Mindy uses one username for both IMAP and SMTP. Google and Microsoft accounts only allow changing the name; if an OAuth token expires or is revoked, use **Sign in again**.
- **Delete** (`⋮` menu): asks for confirmation, then removes the account from Mindy, including its saved password, rules and local index. Your mail stays on the server.
- **Order**: drag an account card by its grip handle to reorder with a live preview (press <kbd>Esc</kbd> while dragging to cancel without closing Settings), or use **Move up** / **Move down** in its `⋮` menu. The order is saved and used by the sidebar, the combined views and the account pickers (From, rules and others). Existing installations keep their current order until you change it.

### Remove an account

Open the account's **options** menu in the sidebar and choose **Remove account…** (or use **Settings → Accounts → `⋮` → Delete**). Mindy forgets the account and deletes its saved password or token from the credential store. Your mail stays on the server.

## Navigating folders and the unified inbox

- Each account shows its folders with **unread counts** from the server. Select a folder to list its messages, newest first; choose **Load more** at the bottom for older messages.
- A full-width **Compose** button sits at the top of the sidebar, followed by **Favorites** (**All inboxes**, **Unread**, **Flagged**), then one collapsible folder tree per account, labeled with its display name (hover for the address) and showing a Gmail, Outlook or generic icon chosen from its mail server. Clicking a collapsed account expands it and opens its **Inbox** in one click; clicking an open account collapses it. Below about 1150 px of window width the sidebar shrinks to an icon rail automatically; you can also collapse or expand it at any window width with the collapse button at the bottom-left of the sidebar (or <kbd>Ctrl</kbd>+<kbd>\\</kbd>), which is remembered across restarts. Use the menu button at the top of the rail or the expand button at its bottom to restore the full sidebar.
- **Favorites** holds virtual views across all accounts' INBOX: **Unread** and **Flagged** are searched on the server each time you open them (newest 100 per account; the cached headers are shown first while it runs), and **All inboxes** (below).
- With two or more accounts, **All inboxes** appears and merges every account's INBOX, newest first. If one account is unreachable, Mindy reports which one and still shows the others; use **Retry**. Searching from here covers all accounts (see [Search all accounts](#search-all-accounts)).
- **Refresh** (the refresh button, <kbd>F5</kbd> or <kbd>Ctrl</kbd>+<kbd>T</kbd>) re-reads the current folder. Use an account's **Refresh folders** option to reload its folder list.

## Notifications

While Mindy runs, it keeps one extra connection per account (IMAP IDLE) to learn about new INBOX mail right away. It shows a native Windows notification (bottom right, near the clock, and kept in the Action Center). Each toast has a round avatar with the sender's initials on a color that is the same as the one in the message list; the title is the sender's name (or address), the next line the subject ("(No subject)" when empty) and the last a short preview of the message (up to about 120 characters, plain text). Under the text, in a smaller line, goes the account that received the message, and the toast has three buttons with an icon above each label: **Reply** opens Mindy on the message with a reply started; **Flag** stars it (the server's `\Flagged` flag) and **Delete** moves it to the Trash with the server's own MOVE command (never a permanent delete: with no Trash folder, when it is already there, or on a server without MOVE support, nothing is deleted and Mindy shows an error). If Mindy could not learn the folder's UIDVALIDITY when the mail arrived, the toast shows only **Reply**. Flag and Delete work in the background without opening the window and only act while the folder is the same one the toast was shown for (the server's UIDVALIDITY); if that cannot be confirmed or the server refuses, Mindy comes forward with an error message and nothing changes. The icons follow the Windows light or dark theme. Clicking the toast itself (not a button) opens the message. When more than three messages arrive together you get a single "N new emails" toast instead, showing the account, up to three sender names ("… and 2 more") and a cluster of their avatars; it has no buttons, and clicking it opens that account's Inbox. The avatar pictures are small files that Mindy keeps in `%LOCALAPPDATA%\app.mindy.mail\avatars` (at most 200, the oldest are removed); the button icons are three small files per theme in `%LOCALAPPDATA%\app.mindy.mail\toast-icons`. Mindy never shows new-mail alerts inside its own window; it only shows errors there. Toggle notifications with the bell button at the bottom of the sidebar, and choose **Settings → Notifications → Play sound** (on by default) to hear the default Windows notification sound or turn it off for silent alerts; only these two choices are saved. **Send test notification** shows the same native alert. Even with notifications off, unread badges stay current. Mindy must be running (minimized is fine), and clicking a notification brings Mindy to the front (restoring it if minimized or in the tray) and opens that message; for a summary toast it opens that account's Inbox. Windows only reports a click while the notification is still on screen, not after it moved to the Action Center, and then Mindy is not brought forward. If the connection drops, Mindy reconnects automatically with a growing delay (up to five minutes) and reports mail that arrived meanwhile. Some mail servers (typically shared hosting) close idle connections after about a minute; Mindy notices this per account, learns how long the connection survives and refreshes it just before, so you do not need to do anything and the log stays quiet. When the computer wakes from sleep or hibernation, Mindy staggers account reconnects across 0–6 seconds (so shared-host accounts do not hammer login at once) and refreshes expired OAuth access tokens automatically.

**Check for new mail.** In **Settings → Notifications**, each account has a **Check for new mail** list: **Automatic (instant)** (the default, a live connection), or **Every 1 min**, **3 min**, **5 min** or **10 min**. The interval options keep no connection open: Mindy connects, looks for new mail, disconnects and waits, which suits servers that keep dropping live connections. Changing the choice takes effect immediately and is saved per account.

## Reading messages

1. Select a message. It opens in the side reader. **Double-click** a message in the list to open it in its own window (double-clicking a message that is already open in a window brings that window forward). When a message is marked as read depends on **Settings → Reading**: when opened (default), after a number of seconds (default 2; opening another message cancels it), or manually only.
2. The header shows the sender, recipients (use **Show all recipients** for long lists), date and Reply-To when set.
3. HTML mail is sanitized and scripts never run. Newsletters keep their safe layout (spacing, colors, borders, tables) but cannot load anything remote or run code. In dark themes, Mindy adapts light messages to match the dark theme while keeping images unchanged (you can turn this off in **Settings → Appearance → Show messages in dark mode when the theme is dark**). To view any individual message on a light sheet with its original colours, click **Show original colours** (sun icon) in the reader toolbar.
   **Zoom the message text:** hold <kbd>Ctrl</kbd> and scroll the mouse wheel over the reader, or press <kbd>Ctrl</kbd>+<kbd>+</kbd> / <kbd>Ctrl</kbd>+<kbd>-</kbd> while the reader has focus (<kbd>Ctrl</kbd>+<kbd>0</kbd> resets to 100%). Steps are 10% from 50% to 300%, a small indicator shows the level, and it is remembered. Only the message text zooms, not the app.
4. Attachments are listed under the header. Choose **Save** next to one to pick a destination in the system save dialog; nothing is written until you choose a path. **Double-click** an attachment (or focus it and press **Enter**, or right-click it and choose **Open**) to open it with your default app. Mindy cleans unsafe filenames (stripping hidden direction-control characters), blocks programs and scripts (`.exe`, `.msi`, `.bat`, `.cmd`, `.ps1`, `.vbs`, `.js`, `.jar`, `.lnk`, `.hta`, `.appref-ms`, and similar) and double extensions such as `factura.pdf.exe` from **Open** (suggesting you save and inspect them instead), and asks **This file may be dangerous** before saving a risky filename (checked against the name you chose in the save dialog). On **Windows**, **Open** runs an in-memory **Windows AMSI** content scan before writing the temporary copy to disk, and both **Open** and **Save** mark the file with Mark-of-the-Web and run Windows Attachment Manager / antivirus verification; if Windows blocks it, Mindy deletes the file (or refuses to open it) and shows **Windows blocked this file** with the reason. Temporary copies live in Mindy's own temp folder, which is wiped on start and exit. On **Linux and macOS**, Mindy enforces the built-in filename sanitization and dangerous-extension checks. Opening is unavailable while a folder shows only the local index (read-only rows).
5. Toolbar actions: **Reply**, **Archive** and **Delete** are always at hand. **⋮ More** holds the rest, in groups: **Mark** (mark as unread or flag), **Reply all** and **Forward**; **Move to folder** and **Report spam** or **Not spam**; **Print / Save PDF**, **Export .eml** and **Show original**; and, in the reading pane, the actions on the sender (**Block sender**, **Move all from this sender…**, **Delete all from this sender**). On a flagged message **Mark** also shows on the bar. **Close** is <kbd>Esc</kbd>.
6. **Delete** moves a message to Trash; if you are already in Trash, deletion is permanent. Permanent deletion removes only the selected messages and needs a server with UIDPLUS; on a server without it Mindy refuses and explains why instead of risking other messages marked as deleted. If Mindy does not know which folder is the Trash of that account, nothing is deleted: it asks you to choose it (see [Special folders](#special-folders)).

### Conversations

Optional conversation grouping is **off by default**. Turn it on in **Settings → Reading → Group messages into conversations**.

- **Grouping:** on Gmail, Mindy groups messages by `X-GM-THRID`; on other IMAP servers, it groups by `References` and `In-Reply-To` headers (never by subject). Grouping applies inside a single folder of one account; unified views (**All inboxes**, **Unread**, **Flagged**) and search results stay ungrouped.
- **List and reader:** each thread shows a message-count badge in the list and includes Sent replies. In the reader, the newest message opens expanded while earlier messages and Sent replies stay collapsed and are downloaded only when you expand them.
- **Folder-scoped actions:** triage actions (read/unread, flag, move, archive, spam, delete) apply to all messages of that conversation in the current folder, and Mindy shows the exact count in the confirmation/action copy.

### Calendar invitations

When a message includes an `.ics` invitation (`text/calendar` part or `.ics` attachment), Mindy renders an inline invitation card above the body showing the event title, date and time converted to your local timezone, organizer, attendees, location, safe `https://` meeting links, and cancellation or update badges.

- Choose **Accept**, **Maybe**, or **Decline** to send a standard RFC 6047 iMIP `METHOD:REPLY` response over your account's SMTP transport.
- No calendar database is stored on disk and no extra OAuth calendar scopes are requested.

## Remote images

Remote images are blocked by default so that opening a message contacts no third party (tracking pixels reveal that you opened it and your IP address). When a message has blocked images the reader shows **Remote images are blocked to protect your privacy** with two choices:

- **Show images**: load the images for this message, once. This is not remembered.
- **Always show from <sender>**: add the sender's address to your trusted senders.

Manage trusted senders in **Settings → Privacy and security**: the list shows every trusted address with a **Remove** button. If the list cannot be read, images stay blocked. Even then, Mindy only loads plain `http(s)` images; CSS backgrounds, frames, fonts and other remote content stay blocked. Printing never loads remote content.

**Trackers:** when a message contains remote tracking pixels (1×1 images, images hidden with inline CSS, or images from Mindy's small bundled list of dedicated tracking hosts), the reader shows a discreet note stating how many trackers were blocked. If you click **Show images** (or the sender is trusted), normal images load while detected trackers remain blocked, and the note updates to say so. Detection is completely offline, reports only the count, and is not saved anywhere.

**Junk folder:** messages in the Junk folder (the account's resolved Junk, whether detected or chosen in Special folders) never load remote images, even from a trusted sender or after **Show images**. The reader shows a short note instead of the buttons, and the rule is enforced when the message is read, not only in the interface. Use **Not spam** to move a message back to the Inbox, where the normal rules apply.

## Sender authenticity

Mindy shows whether your receiving mail server could confirm who sent a message, directly from the `Authentication-Results` header your server already added (no extra network lookups):

- **Verified:** a discreet check next to the sender name. Hovering shows the authenticated domain.
- **Unverified:** a calm warning below the sender naming the domain Mindy could not confirm.
- **Via:** when another service authenticated the message on the sender's behalf (for example a mailing platform), Mindy shows **via** with the authenticating domain.
- **Display-name spoof:** if the sender's display name contains an email address different from the actual sender address (for example `"bank@bank.com" <evil@example.test>`), Mindy shows a clear warning naming both addresses, even if the real domain passed authentication.
- **Unknown:** when the server added no authentication header, or before Mindy has learned your server's header identity from incoming Inbox mail, nothing is shown.

**Inbox list marker:** by default, Mindy shows a small warning dot next to unverified or spoofed senders in the Inbox list (never in Junk, Sent, or other folders, and never for messages with no authentication headers). Turn this on or off in **Settings → Privacy and security → Sender authenticity → Mark unverified senders in the list**.

**Junk folder:** sender authenticity indicators are never shown in Junk.

## Sender logos

Where a sender has a brand logo, Mindy shows it instead of the initials in the message list, the reader header and desktop notifications (notifications use a logo only once it has been saved, and only raster ones). Mindy looks for the logo once per sender domain (the BIMI record, then the website icon), saves the result on this computer and falls back to the initials when there is none. Only the domain is contacted, never your message or account; no Gravatar. In **Settings → Privacy and security → Sender logos** you can turn this off (**Show sender brand logos**; nothing is looked up and saved logos are hidden) or erase the saved logos (**Delete saved logos**).

## Searching

Press <kbd>Ctrl</kbd>+<kbd>F</kbd> or <kbd>/</kbd> (in Outlook style, <kbd>Ctrl</kbd>+<kbd>E</kbd>), type a query, and press **Enter**. While you type, matching people from your [contacts](#contacts) appear first, then matching messages already in the list. The search runs on the server in the current folder and shows the newest 100 matches. **Clear search** (the × button) returns to the folder. In **All inboxes** (and the Unread and Flagged views) the same box searches **all your accounts at once**; see [Search all accounts](#search-all-accounts).

### Search all accounts

When a unified view is open, the search box says **Search all accounts**. Type a query and press **Enter**; Mindy searches every account on its server at the same time and shows the newest 200 matches together as **Search results**, each row marked with its account's color. Open, reply, move or delete them like any other message. Nothing is stored beyond the local header index rules (see [Local header index](#local-header-index)): results are searched on the server every time.

Click **Filters** next to the box to narrow the search (filters can also be used without any text):

- **Search in**: **Inboxes** (the default) or **All folders**. All folders also searches every other folder of each account but skips Trash, Junk and "All Mail" folders, and can take longer. Your choice is remembered.
- **From**: the sender contains this text.
- **Date**: any time, last 7 days, last 30 days, this year, or since a date you pick.
- **With attachments**: *approximate*. Mindy asks the server for messages whose top-level type is `multipart/mixed`, which usually, but not always, means they carry files; some messages with files are missed and some without files match. The results banner reminds you.
- **Unread**.

If one account cannot be searched, Mindy says which one and still shows the others; use **Retry**. **Clear search** (×) returns to **All inboxes**.

## Contacts

Mindy keeps an **address book** on this computer. It holds the people you add, not your mail, and nothing in it is uploaded. Saved contact names and initials replace raw sender display names in message lists, search results, and the reader (updating live when you save a contact). Open it with the **Contacts** button next to **New message** in the sidebar, or press <kbd>Ctrl</kbd>+<kbd>K</kbd>. It opens in its own window, which you can move to another screen.

### Find a person

Type in the search box at the top of the window. It matches name, email, company and phone, and the list narrows as you type. Use the **Favorites** and **Frequent** groups at the top to reach people quickly.

### Open a card from any name

Click a name or address in the message list, the reader or the search results and a small card opens next to it. Press <kbd>Esc</kbd> or click outside it to close. The card has these actions, and only the ones that apply to that person are shown:

- **Write**: opens a standalone compose window to the address (or adds the address to **To** when an inline reply is active). If the person has more than one email, **Write** shows a menu so you can choose which one.
- **Call**: opens the phone number with your phone app (a `tel:` link). Shown when the person has a phone number.
- **Video call**: opens a Microsoft Teams chat or call with the address, or a new Google Meet, in your browser.
- **WhatsApp**: opens a WhatsApp chat in your browser. Mindy reads a phone number without a country code as a number in your **default country** (**Settings → Composing → Default country for phone numbers**, Argentina by default); numbers that are not valid are not linked.
- **See all their emails**: searches the server for messages from or to that person.
- **Add to contacts**: shown only when the person is not in your address book yet. If a contact with a matching name already exists under another address, Mindy offers **Add to existing** (**Add to {name}**) alongside **New contact**.

### Several emails, phones and favorites

A contact can have up to 20 emails and 20 phone numbers. The first email is the **principal** address: Mindy uses it when you write to the person without choosing one, and the list shows it with a "+N" for the others. Click **Add to favorites** (the star) to put someone in **Favorites**; favorites also appear under their letter. Favorites are stored with the contact on this computer only.

### Create and edit a contact

Click **New contact** (+) in the Contacts window, or **Add to contacts** on a card. Fill in the fields you need; **Add email**, **Add phone** and **Add field** add more (nickname, birthday, addresses, websites and others). The first email in the list is the principal address. To change a contact, select it, click **Edit** and then **Save**. If you select another contact while the current one has changes, Mindy asks **Save changes?**, with **Save**, **Discard** and **Cancel**.

A photo is picked from a file (PNG, JPEG, GIF or WebP, up to 2 MB). Mindy turns it upright, reduces it to 256 pixels and stores it as a small JPEG without its metadata (the location, camera data and other EXIF information are removed). A contact's photo is shown in lists only for a sender that Mindy verified; for anyone else, the initials are shown.

To remove a contact, open it and click **Delete contact**. Only the contact is removed from this computer; your messages are not affected.

### Suggestions when you write

When you type a recipient in **To**, **Cc** or **Bcc**, Mindy suggests people from your contacts first, then the addresses you used in this session. Contacts you write to most come first. Mindy counts the addresses of messages you send, on this computer, to rank those suggestions. Turn the counting off in **Settings → Privacy and security → Contacts → Count how often I write to people**; turning it off also clears the counts.

### Offer to add people when you reply

This is **off by default**. Turn it on in **Settings → Composing → Offer to add contacts when replying**. After a reply or reply-all is sent, if it went to people who are not in your contacts, Mindy shows a notice: one person (**Add {name} to your contacts?**) or several (**Add 3 people to your contacts?**). Click **Add** to open the contact editor, or, for several people, untick anyone you do not want and save the rest. The message has already been sent; this step does not change it.

### Import contacts from Google, Outlook or a file

1. Open **Contacts** and click **More actions** (the `⋮` button), then **Import contacts**.
2. Click **Choose file** and pick a vCard 2.1, 3.0, or 4.0 (`.vcf`) or `.csv` file. Mindy reads the file on your computer and sends nothing. It accepts files up to 20 MB and 20,000 contacts.
3. Check the preview. The counts show **New**, **Duplicates** and **Problems** (rows Mindy could not read, such as an email that is not valid). Use **Show** to filter the rows. Nothing has been written yet.
4. For a contact that already exists, choose what to do: **Merge** fills in blank fields and adds new emails and groups without overwriting what you have; **Skip** leaves the existing contact as it is; **Add anyway** creates a second contact. The choice applies to every duplicate, and you can change any single row.
5. Click **Import** (with the number of contacts). The summary shows what was added, merged, skipped and not imported.

To get the file, export from the service first: in **Google Contacts**, choose **Export** and then **Google CSV** or **vCard**; in **Outlook**, use the contacts export to **CSV** (on the web, **People → Manage → Export contacts**; in the desktop app, **File → Open & Export → Import/Export**). Menus change over time; choose the CSV or vCard option.

### Export contacts

**More actions** (`⋮`) → **Export vCard 4.0** or **Export vCard 3.0** saves every contact to a `.vcf` file that you choose. Version 3.0 is for older programs. Mindy shows a confirmation warning before saving because the exported `.vcf` file is **plain text** and unencrypted: anyone who opens it can read the names, emails, phones and notes, so store it with care.

### Delete all contacts, or reset

**Settings → Privacy and security → Contacts → Delete all contacts** removes every contact, group and recipient count, and the key that opens the address book. It cannot be undone, so export first if you may need the contacts again. **Reset contacts** (in **More actions** and in the same settings section) does the same. Use it when Mindy says that the address book cannot be opened: Mindy never deletes contacts on its own, so an unreadable book stays as it is until you reset it.

### Privacy

- The address book is encrypted with AES-256-GCM. Its key is kept in your operating system's credential store under its own entry (`contacts-key`), separate from the key of the header index. Without that key, a copy of the file cannot be read.
- Nothing is sent to a server, to Google, to Microsoft or to any other service by Mindy. The only links Mindy opens are the ones you click: the Teams, Google Meet and WhatsApp links, and `tel:` numbers.
- If the key is lost (for example after reinstalling the operating system), the address book cannot be opened. Export a vCard now and then to keep a copy.
- Contacts are not synced with Google or Microsoft yet; see [Not available yet](#not-available-yet).

## Writing messages

1. Choose **Compose** or press <kbd>Ctrl</kbd>+<kbd>N</kbd> (or <kbd>Ctrl</kbd>+<kbd>M</kbd>) to open a new message in its own window, so you can write without blocking the inbox or write multiple messages at once. Reply with <kbd>Ctrl</kbd>+<kbd>R</kbd>, reply all with <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>R</kbd>, forward with <kbd>Ctrl</kbd>+<kbd>L</kbd>. Replies and forwards open **inline** in the reader, as part of the page (no box or inner scrollbar; the reader scrolls as a whole). While you write, the reader's toolbar is replaced by a command bar: **Send**, **Attach**, **Signature ▾**, **Format** (shows or hides the formatting row) and **⋮** (**Open in window**, show or hide **Cc** and **Bcc**); on the right it shows **Draft saved** and **Discard**. The subject is an editable heading, and **To**, **Cc** and **Bcc** each have a row of recipient chips: type an address (with suggestions) and press <kbd>Enter</kbd>, <kbd>,</kbd> or leave the field to turn it into a chip, remove one with its **×** or <kbd>Backspace</kbd>. A **From** line appears only when you have more than one account or alias. Below the editor, **Original message from …** shows the first three lines of the message you are answering; **Show all** expands it, **Edit original** brings it into the editor so you can trim it, and **Remove original** deletes it from the message (undoable with <kbd>Ctrl</kbd>+<kbd>Z</kbd>; the compose window has **Remove original** in its toolbar when a quote is present). **Open in window** moves the same draft into its own compose window, and <kbd>Esc</kbd> or **Discard** closes it (the draft is saved to the server first when you press <kbd>Esc</kbd>); <kbd>Ctrl</kbd>+<kbd>Enter</kbd> sends. Resuming a draft from **Drafts** also opens in a compose window (or focuses the window already editing it).
2. Pick the sender in **From** when there is a choice: your accounts and, for the selected account, its aliases are listed together (the field is hidden when there is only one sender). Changing account resets the alias; the signature follows the new account's default unless you picked one by hand.
3. Fill in **To**, optionally **Cc/Bcc**, and **Subject**. As you type, Mindy suggests people from your encrypted address book first (ranked by local sending frequency when counting is enabled), then addresses seen in messages loaded this session (from memory only): use <kbd>↑</kbd>/<kbd>↓</kbd> and <kbd>Enter</kbd> or click a suggestion; <kbd>Esc</kbd> dismisses the list. Typing comma-separated addresses also works. Invalid addresses are flagged ("Check these addresses") before sending.
4. Write in the rich-text editor: bold, italic, underline, links, lists and quotes. Pressing <kbd>Tab</kbd> from **Subject** moves straight into the message body without stepping through the formatting buttons; press <kbd>Alt</kbd>+<kbd>F10</kbd> in the body to jump to the formatting toolbar (<kbd>←</kbd>/<kbd>→</kbd>/<kbd>Home</kbd>/<kbd>End</kbd> to move between buttons, <kbd>Esc</kbd> to return to the body). The message is sent as HTML with an automatically derived plain-text alternative. Replies and forwards quote the original.
5. **Attach** files with the button in the formatting toolbar or by dragging them onto the composer ("Drop files to attach"). **Paste or insert images** directly into the message body from your clipboard or via the **Insert image** toolbar button (PNG, JPEG, GIF or WebP; WebP is converted to PNG and large images are scaled down cleanly). Select an image to resize it with its corner handles or the **Small / Medium / Original** size buttons. The total of attachments and inline images (including forwarded ones) may not exceed **25 MB**. With files attached, the composer shows how much of that you have used and about how large the message will be once sent (encoding adds roughly a third); it warns from 20 MB on, because some servers refuse messages that large. Forwarding includes the original attachments by default; they are fetched from the server at send time and never cached.
6. Press **Send** or <kbd>Ctrl</kbd>+<kbd>Enter</kbd>. If you have no attachments and your non-quoted text mentions attaching a file (in English or Spanish, checked 100% locally), Mindy prompts once with **Add attachment** and **Send anyway** (enabled by default; toggle in **Settings → Composing**). Once confirmed, a toast counts down 5 seconds with **Undo**; the message leaves only when it reaches zero.

Drafts are saved on the server, never on your computer. While you write, Mindy autosaves the message about four seconds after your last edit, and again when you close the composer, into the Drafts folder your server advertises (the IMAP `\Drafts` special-use role). Open a message in **Drafts** to resume it. **Discard** asks for confirmation and deletes the server copy. Sending a message removes its draft after the server accepts the message. If Mindy cannot tell which folder holds your drafts (neither the server's `\Drafts` role nor a common name such as *Borradores* or *Entwürfe*), it asks you to choose it once; see [Special folders](#special-folders). Remote images in a resumed draft stay blocked until you choose **Show images** or **Remove images and continue**. See the README section "Server drafts" for the exact replacement and deletion rules.

Mail is sent through your account's SMTP server. After sending, a copy is appended to your Sent folder, except on Gmail, which files sent mail itself. If the Sent folder is unknown, Mindy asks you to choose it before sending; cancelling does not send the message.

If sending reports an error, delivery may still have succeeded. Check your Sent folder first; Mindy asks you to confirm before it sends again, to avoid duplicates.

## Signatures

Open **Settings → Signatures and identities**.

1. Choose **New signature**, give it a **name** and compose its content in the **Visual** rich-text editor (or switch to **HTML** to paste or edit raw HTML such as table layouts; pasting HTML markup—including HTML copied from syntax-highlighted code blocks—into the visual editor switches to HTML mode automatically, and **Visual** stays disabled while the HTML uses table/style layouts or remote images), then **Done**. Click any signature card (or its actions menu) to edit, duplicate, or delete it.
2. Under **Default signature per account**, pick which signature each account adds to new messages and replies (or **No signature**).
3. In the composer, use the **Signature** picker to switch or remove the signature for that message (or see when no signatures are saved yet; open compose windows refresh their signature list when they regain focus and remove the active signature if it was deleted). Signatures created with HTML layouts (tables or inline styles) are inserted as a single block that cannot be edited inside the message—edit them in **Settings → Signatures and identities** instead.

**Images in signatures.** Mindy makes signature images travel inside the message, so the recipient's mail client does not have to load them from the web (and does not block them):

- When you save a signature, any image it points to on the web (a logo pasted from a website or an imported HTML signature) is downloaded **once**, optimized and stored in the signature. Sending never downloads anything again. If an image cannot be downloaded, it stays as a link and the rest of the signature saves normally. Mindy only displays signature images that are saved inside the signature; if an image could not be saved, Mindy shows a notice in its place instead of loading it from the internet, with a **Replace from file** button beside each failed URL in HTML mode so you can swap broken links with a local image in one click.
- The **image** button in the Visual editor—and **Insert image from file** in the HTML editor toolbar—opens a file picker (PNG, JPEG, GIF or WebP). The image is checked, shrunk when it is wider than 600 px or larger than 150 KB, and embedded at the cursor.
- **Optimize signatures** (below the default signatures) does the same for the signatures you already have and shows a summary: how many images were embedded, how many were optimized and which failed, with the reason.
- When you send, each image is attached to the message as an inline image (shown in place by Gmail, Outlook, Apple Mail and other desktop clients; some clients also list it as an attachment). Links and layout are unchanged.

Signatures are sanitized when saved and stored locally as settings. Deleting a signature clears any defaults pointing to it; messages already sent keep it.

## Sender identities

Open **Settings → Signatures and identities**, choose an account, and add an alias with a **display name**, **sender address** and optional **Reply-To**. Edit or delete aliases the same way. In the composer pick the alias in **From**; **Account default** uses the account's own address. Your provider must allow sending from the alias address; Mindy still signs in to SMTP with the selected account. Aliases are stored per account, and only the values you enter are saved.

## Rules

Rules sort incoming mail for you, for example "move everything from this sender to a folder".

- **Quick rule:** right-click a message → **Create rule…**. The dialog starts on **Sender** with the sender's address filled in; switch to **Recipient** to match the recipient's address instead. The rule matches that exact mailbox address, never the display name (a message whose *name* looks like the address does not match). Choose the folder in **Move to**, and optionally tick **Mark as read** and **Also apply to existing messages**. **Save** creates the rule.
- **Manage rules:** **Settings → Rules** lists the rules of each account. Use the switch to turn a rule on or off, **Edit**, **Delete**, **Apply now** (runs it on the current Inbox), and drag a rule by its grip handle to reorder with a live preview (<kbd>Esc</kbd> cancels without closing Settings) or use the ↑ ↓ buttons. **+ New rule** opens the editor: any number of conditions (*sender*, *recipient* or *subject* **contains** / **is**, not case sensitive; *sender address* and *recipient address* match the exact mailbox address only), **match all** or **any**, and actions (**move to folder**, **mark as read**, **flag**, **mark as junk**). *Stop processing more rules* ends the list for a matching message.
- **How they run:** rules are evaluated in order on each new message that arrives in the Inbox. A message moved by a rule leaves the Inbox and does not trigger a notification; mail that stays in the Inbox notifies as usual. After a rule moves a message, later rules no longer apply to it. Moves use the server's targeted MOVE (never a mailbox-wide expunge) and only run while the Inbox is still the same one the message was read from (if the server renumbered it, Mindy changes nothing). If a move fails, the message stays in the Inbox. If the server copies a message but cannot remove it from the Inbox (servers without MOVE), the message is reported as *marked as deleted* instead of moved. The watcher and **Apply now** never run at the same time on an account, so a message is moved once. Messages already marked as deleted on the server are ignored. If sorting a batch of new mail takes too long before anything was changed (for example while Apply now is running), the batch is tried again on the next check (up to three times, then the mail is announced as it is); if some messages were already moved, only the rest are announced.
- **Applying to existing mail:** "Apply to existing messages" and **Apply now** search the Inbox on the server (up to the newest 1000 matches) and apply the rule's actions, then report how many messages matched and moved, plus any actions that failed (a partly successful run is shown as a problem with the first error).
- **Rules only run while Mindy is open** (the tray counts as open). Mail that arrives while Mindy is closed is not sorted automatically; use **Apply now** on a rule afterwards. Server-side rules (Sieve) are planned for later.
- Rules are saved per account in `rules.json` in Mindy's settings folder; only what you enter is stored, never message content. A saved rule that is malformed (an empty value, a repeated id or an unknown field) is not run: Settings → Rules lists it under *Some saved rules cannot run*, and Mindy never rewrites the file just because it could not read a rule.

## Undo send

When you press **Send**, Mindy waits **five seconds** before contacting the SMTP server ("Sending in 5 seconds"). Choose **Undo send** to cancel and keep editing; closing the composer does not cancel the send. Once sending begins, it cannot be undone. Tray Quit shows a notice and keeps Mindy open while a message is preparing or sending; try quitting again after it finishes. Delivery can take longer than five seconds. Operating-system shutdown or forced termination can still lose an in-memory message.

## Triage: select, move, archive, junk, delete

- **Select several messages** with <kbd>Ctrl</kbd>-click, <kbd>Shift</kbd>-click, or from the keyboard with <kbd>Shift</kbd>+<kbd>↑</kbd> / <kbd>Shift</kbd>+<kbd>↓</kbd> to extend the selection. A toolbar appears with **Archive**, **Report spam** (**Spam** in the toolbar; **Not spam** appears instead when the messages are in Junk), **Mark read**, **Mark unread** and **Move to…**.
- **Drag** selected messages onto any folder in the sidebar to move them, including a folder of another account. Folders that cannot hold messages (not selectable) refuse the drop.
- **Archive** and **Junk** move messages to the owning account's server-designated Archive or Junk folder. With a selection that spans accounts (possible in All inboxes) each account's messages go to its own folder. If Mindy cannot find that folder for an account, it asks you to choose it ([Special folders](#special-folders)); if you cancel, that account's messages stay where they are.
- **Report spam / Not spam** (top-level reader toolbar icon—folding into `⋮` on narrow windows—plus right-click menu and the selection toolbar): **Report spam** moves the messages to the account's Junk folder (asking you to choose it if it is unknown) and marks them read; when the server allows custom flags for that folder it also sets `$Junk` and clears `$NotJunk`. **Not spam** is shown only in Junk: it sets `$NotJunk`, clears `$Junk` (same server rule) and moves the messages back to the Inbox. Mindy never forces those flags on a server that does not allow them; the message is still moved. Like every move it is bound to the folder version you are looking at, and it is refused for a folder assigned to two roles until you fix **Special folders**. Messages already in the right place are left alone.
- **Undo move, archive, junk and delete (<kbd>Ctrl</kbd>+<kbd>Z</kbd>):** when the server reports exact destination IDs (`COPYUID` or `APPENDUID`), the toast after moving, archiving, reporting spam or deleting to Trash offers **Undo**, and <kbd>Ctrl</kbd>+<kbd>Z</kbd> (<kbd>Cmd</kbd>+<kbd>Z</kbd> on macOS) reverses the last action in this session (up to 10 actions, held in memory only and never written to disk). Several messages moved together undo as one step, including cross-account moves. Several actions in a row share one toast: **Undo** reverses the latest and then offers the one before. Before moving messages back, Mindy verifies that neither folder's version (`UIDVALIDITY`) changed and skips any message already moved or deleted elsewhere. Undoing a spam report moves the messages back to their original folder (any `$Junk` / `$NotJunk` server keyword stays as-is). Permanent deletes in Trash cannot be undone and never show an Undo button.
- **Quick star, archive and delete on hover:** hover any row in the message list to star, archive or delete that specific message or conversation without selecting or opening it. While several rows are selected, use the bar above the list instead.
- **Permanent delete asks first.** Deleting in the Trash (the **Delete** key, the row's trash button, the toolbar, the reader's **Delete** button or the right-click menu, one message or many) shows *Permanently delete N messages. This can't be undone.* before anything is sent; **Cancel** leaves everything as it was. Deleting anywhere else moves the messages to Trash with no prompt, and **Empty** always asks. The confirmation toast says what actually happened (moved to Trash, or deleted permanently) according to the server's answer.
- **Move to…** (toolbar, right-click menu and the reader's **Move**) lists the folders of **all your accounts, grouped by account**. Within one account the server's own MOVE is used (it needs MOVE or UIDPLUS support).
- **Moving to another account** copies each message to the destination folder (keeping its read, starred and answered state and its original date) and only then removes the original, one message at a time. Reading never marks the original as read. With several messages Mindy shows progress and ends with a summary: *moved*, *copied only* or *failed*. If the source server lacks UIDPLUS it cannot safely remove just that message, so the copy is made and the original is **kept** (reported as "copied only"; delete the original yourself). If the destination refuses the message (for example, over quota), the original is untouched. Messages larger than **50 MB** (or whose size the server does not report) are refused. A move is bound to the folder list you are looking at: if the folder changed on the server since the list was loaded, Mindy refuses and asks you to refresh. If the server refuses to remove the original after copying, the message is reported as *copied, original marked deleted but not removed*; if the connection drops while removing it, as *copied, removal not confirmed* — in both cases check the source folder, since the message may now exist in both places. A connection loss during a cross-account move is never retried automatically, because the copy may already exist; check the destination folder before trying again.
- **Right-click** a message (or press <kbd>Shift</kbd>+<kbd>F10</kbd> / the Menu key on the list) for **Reply**, **Reply all**, **Forward**, **Mark as read/unread**, **Flag**, **Archive**, **Report spam** / **Not spam**, **Move to…** (submenu with the account's folders), **Print / Save PDF**, **Export .eml**, **Create rule…**, **Block sender**, **Delete all / Move all from this sender**, and **Delete**. If the message is part of the selection the action applies to the whole selection; otherwise only to that message. Reply, Forward, Print / Save PDF, and Export .eml apply to a single message. <kbd>Esc</kbd> or a click elsewhere closes the menu.
- **Quick filters** (a segmented control under the list header: **All**, **Unread**, **Flagged**, **With attachments**) filter only the messages already loaded; a note above the list says so. The filter button in the header offers the same choices in a single folder, and the search filters when a combined view is open. Selecting messages replaces the header with the action toolbar. They reset when you change folder. Attachment availability (`hasAttachments`) comes from IMAP `BODYSTRUCTURE` at list/search time without opening messages.
- <kbd>Ctrl</kbd>+<kbd>A</kbd> selects all visible messages, <kbd>Shift</kbd>+<kbd>↑</kbd> / <kbd>Shift</kbd>+<kbd>↓</kbd> extends the selection, and <kbd>Esc</kbd> clears the selection, only while the list has focus (never while typing in a field).
- Action shortcuts (default Mindy style: <kbd>M</kbd> toggles read, <kbd>S</kbd> stars, <kbd>Delete</kbd> deletes; plus read, star, archive and move shortcuts in other styles) act on the entire selection when messages are selected, even when no message is open in the reader. See [Keyboard shortcuts](#keyboard-shortcuts).
- Moves and deletes are never retried automatically after a connection loss, since the server may already have applied them; check the folder before trying again.

## Subscriptions and cleanup

Mindy helps you clean up newsletters and recurring senders without uploading anything to a third-party service:

- **Unsubscribe in the reader:** messages carrying a `List-Unsubscribe` header show an **Unsubscribe** button in the reader. For verified, non-Junk senders advertising RFC 8058 one-click unsubscribe, Mindy confirms the destination host and sends the one-click HTTPS `POST`; otherwise it opens a pre-filled `mailto:` composer or asks for confirmation (with deceptive-link checks) before opening an external link.
- **Subscriptions view:** open **Subscriptions** in the sidebar to see mailing lists grouped by `List-Id` or sender, sorted by message volume, with quick **Unsubscribe**, **Block sender**, and sweep actions.
- **Block sender:** creates a single deduplicated Junk rule for that sender in **Settings → Rules** so future mail goes straight to Junk while Mindy is open.
- **Delete all / Move all from this sender (sweep):** runs a server-side IMAP `SEARCH` to show the exact count of matching messages in the folder and lets you delete or move them in one step, with a **Keep only the latest** option.

## Special folders

Mindy recognizes an account's Trash, Junk, Drafts, Sent and Archive folders in this order: **your own choice**, then what the server declares (IMAP special-use), then the folder's name in English, Spanish, Portuguese, Italian, French, German, Dutch and the usual provider names (*Deleted Items*, *Elementos eliminados*, *Junk E-mail*, *Papelera*…).

- **Choose them yourself:** open an account's **⋮** menu (or right-click the account) → **Special folders…**. Each role has a list of that account's folders plus **Automatic (…)**, which shows what Mindy detects (or *not detected*). Choosing a folder replaces the detected one; **Automatic** goes back to detection.
- **When a role is unknown**, the action that needs it (delete → Trash, Mark as junk → Junk, save draft → Drafts, Archive → Archive, sending → Sent) opens this window focused on that role with a short question such as *We could not find the Trash folder of ana@example.com. Choose which one it is.* After you save, the action runs once. If you cancel, the action is not performed. Mindy never deletes mail permanently because a Trash could not be found.
- The choice is saved per account in `accounts.json` (`specialFolders`); accounts without it keep automatic detection.

## Managing folders

- **Open the menu:** right-click a folder or an account, or use its **⋮** button. Both open the same Mindy menu. Mindy hides the system (WebView) right-click menu everywhere except in text fields, and in the message body when text is selected (to copy it).
- **New folder:** from the account menu, **New folder…** creates a folder at the account root. From a folder, **New subfolder…** creates one inside it. Type only the name; Mindy adds the server's hierarchy delimiter for you.
- **Rename** changes a folder's name and keeps it under the same parent. **Move to…** moves it under another folder or to the account root (a server RENAME of its whole path).
- **Mark all as read** marks every unread message in the folder as read.
- **Empty folder…** appears only on Trash and Junk. It asks for confirmation stating how many messages will go, then permanently deletes them all. The confirmation is tied to the folder as it was when the dialog opened: if the folder changed on the server in the meantime (a different folder version), Mindy refuses and deletes nothing; reopen the command to try again. It applies only to the account's current Trash or Junk, including a folder you chose in **Special folders…**.
- **Delete folder…** asks for confirmation (and warns when the folder has subfolders); it can permanently remove everything inside.
- **Protected folders:** INBOX and special folders (Sent, Drafts, Trash, Junk, Archive, All Mail), whether declared by the server, recognized by name or chosen by you in **Special folders…**, cannot be renamed, moved or deleted, nor can a folder that contains one. They can still hold subfolders and be marked as read.
- **Special folders without a server role:** when the server gives no special-use flag for a role, Mindy recognises common names (case and accents ignored) in English, Spanish, Portuguese, Italian, French, German and Dutch, such as *Deleted Items*, *Papelera*, *Lixeira*, *Corbeille*, *Papierkorb*, *Junk E-mail*, *Borradores*, *Elementos enviados*, *Archivo*. They must be at the top level or directly under INBOX, show their localized name and icon, and sort with the other special folders. A flag from the server always wins; if several folders match one role, the top-level one is used.
- If the connection drops mid-operation, check the server before retrying.

## Print, save as PDF and export

In an open message choose **Print / Save PDF** (the printer icon in the toolbar, or <kbd>Ctrl</kbd>+<kbd>P</kbd>, <kbd>Cmd</kbd>+<kbd>P</kbd> on macOS, which never fires while you type). The system print dialog opens, where you can choose a printer or a PDF destination. The print view is separate from the reader and always blocks remote content, even for trusted senders. Choose **Export .eml** to save the original message exactly as the server holds it; cancelling the save dialog saves nothing.

## Opening `mailto:` links and `.eml` files

Mindy can open `mailto:` links from browsers or other apps and display local `.eml` files directly—whether Mindy is already running (handed off to the running instance) or launched fresh.

- **`mailto:` links:** Mindy parses `to`, `cc`, `bcc`, `subject`, and `body` according to RFC 6068 and opens a standalone compose window pre-filled with those fields using your active or first configured account. Links never auto-send—you always review and click **Send** yourself. Unknown or unsafe parameters (such as `attach` or `from`) are ignored. If no account is configured yet, Mindy shows a calm reminder instead of opening an empty composer.
- **Local `.eml` files:** double-clicking a saved `.eml` file opens it in a standalone read-only reader window. The file is parsed in memory (up to 25 MB) through Mindy's HTML sanitizer with remote images blocked—nothing is uploaded to a mail server or written to a local database, and server-only actions (Reply, Archive, Move, Delete) are hidden.
- **Setting Mindy as your default handler:**
  - **Windows:** open **Settings → Apps → Default apps → Mindy** to assign `.eml` files (registered by the installer) and `MAILTO` links.
  - **macOS:** Mindy declares both `.eml` documents and the `mailto` URL scheme in its bundle; choose Mindy under **Mail → Settings → General → Default email reader** (or right-click any `.eml` file → **Get Info → Open with → Change All**).
  - **Linux:** the `.deb` package registers the `message/rfc822` MIME type for `.eml` files; to also set Mindy as your `mailto:` handler, configure `x-scheme-handler/mailto` in your desktop environment's default apps settings (or via `xdg-mime`).

## Command palette

Press <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> (<kbd>Cmd</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> on macOS) in the main window to open the fuzzy command palette. Type to jump to any account or folder, move the selected messages or conversations to a folder, open Compose, Contacts, or Settings, switch between light and dark themes, or trigger common mail actions. Matching runs 100% locally in memory.

## Appearance

**Settings → Appearance → Theme** shows one swatch card per theme:

- **System** (default): follows your operating system between Light and Dark.
- **Light** and **Dark**: Mindy's standard light and dark palettes.
- **Brisa**: a light theme with neutral surfaces, a blue accent, solid blue selected rows with white text, and colored folder icons.
- **Aire**: a light theme with rounded floating cards on a soft canvas.
- **Cristal**: a translucent Windows 11 Mica backdrop that follows system light or dark mode, with a solid frosted fallback on systems without Mica.

The theme choice is stored in the app's local UI storage; if the saved theme is no longer available, Mindy goes back to System.

**Dark-mode message rendering:** **Show messages in dark mode when the theme is dark** (on by default) adapts light emails to match dark themes while keeping images unchanged. Turn it off here to keep every message on a light sheet, or use the per-message **Show original colours** (sun icon) toggle in the reader toolbar for a single email.

## General

In **Settings → General**: **Keep Mindy in the tray when closed** (labeled **Keep Mindy in the menu bar when closed** on macOS, or **Keep Mindy running when closed** on Linux; on by default) keeps Mindy running in the background when you close the window, so new-mail alerts continue. Where a tray or menu bar icon is available, its tooltip shows the unread total; left-click shows the window, and the menu has **Open Mindy**, **Compose** and **Quit** (use **Quit** to exit while this is on). **Start with Windows** / **Start when you log in to your Mac** / **Start when you log in** (off by default) launches Mindy at login (minimized to the tray or menu bar when available; otherwise the window opens). **Keyboard** picks the shortcut style (see [Keyboard shortcuts](#keyboard-shortcuts)). On Windows and macOS, **Show counter on the taskbar** / **Show counter on the Dock** (on by default) draws a red badge on Mindy's Windows taskbar icon or macOS Dock icon with the total unread count of all accounts' Inboxes, the same number as **All inboxes**; it shows "99+" above 99, disappears at 0 and updates a moment after the count changes. Turning it off removes the badge. This option is not shown on Linux, which has no unread badge. Only the tray choice is saved by Mindy; the startup choice is stored in your system's autostart configuration.

## View

**Settings → Appearance** sets the message list density and **Settings → Reading** the reading pane position.

- **Comfortable** shows a colored avatar with the sender's initials, the sender, time, subject and a one- or two-line preview of the body. **Compact** shows one line per message without avatar or preview.
- Messages are grouped under date headers (Today, Yesterday, This week, This month, then by month and year) that stay visible while you scroll.
- In **All inboxes** a solid-color account chip with the account name marks each message's account.
- The reading pane can be on the **Right**, **Bottom**, or **Hidden** (the message then opens in place of the list; close it with <kbd>Esc</kbd>).
- Previews are read from the first few KB of each message without marking it as read, and are only kept in the encrypted header index (see below). If one can't be fetched the row simply shows no preview.

## Local header index

Mindy keeps an **encrypted index of headers** on your computer so that a folder shows its messages immediately, with "Syncing…" while it checks the server. It holds only sender, subject, date, read/starred/answered flags, the sender verification verdict, threading headers (`Message-ID`, `In-Reply-To`, `References`), `List-*` headers (`List-Id`, `List-Unsubscribe` with One-Click flag), IMAP keywords / Gmail labels, and the short preview for the newest 2,000 messages per folder. Cached rows with a `uidValidity` can be opened and deleted immediately (guarded by `select_bound` / `stale_folder` rollback if the folder changed on the server); other actions wait until the server answers. Bodies and attachments are never stored, and the server stays the source of truth: new, changed and deleted messages are synced every time you open a folder. In **Settings → Privacy and security** you can switch it off (**Keep an encrypted local index of headers**, on by default), which also erases it, or erase it at any time with **Erase local index**. Removing an account deletes its index. If the server cannot be reached, the cached list stays on screen with an error message.

## Language

Mindy defaults to Español (Latinoamérica). Choose English or Español on the welcome screen or in **Settings → General**; it applies immediately, including notification text. Want another language? See [TRANSLATING.md](TRANSLATING.md).

## Keyboard shortcuts

Press <kbd>?</kbd> or <kbd>Ctrl</kbd>+<kbd>/</kbd> in the app to see this list. On macOS, <kbd>Cmd</kbd> works wherever <kbd>Ctrl</kbd> is shown. Single-letter keys are disabled while you type or when a dialog is open.

Choose a style in **Settings → General → Keyboard**: **Mindy** (the default, below), **Outlook** or **Gmail**. The choice is saved on this computer, and the help overlay (<kbd>?</kbd>) always shows the active style. The tables here list Mindy's style first, then the two alternatives.

| Group | Action | Keys |
|---|---|---|
| Messages | New message | <kbd>Ctrl</kbd>+<kbd>N</kbd>, <kbd>Ctrl</kbd>+<kbd>M</kbd> |
| Messages | Reply | <kbd>Ctrl</kbd>+<kbd>R</kbd> |
| Messages | Reply all | <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>R</kbd> |
| Messages | Forward | <kbd>Ctrl</kbd>+<kbd>L</kbd> |
| Messages | Mark as read / unread | <kbd>M</kbd> |
| Messages | Star / unstar | <kbd>S</kbd> |
| Messages | Archive (then opens the next message) | <kbd>E</kbd> |
| Messages | Delete | <kbd>Delete</kbd> |
| Messages | Print message | <kbd>Ctrl</kbd>+<kbd>P</kbd> |
| Navigation | Next message | <kbd>↓</kbd>, <kbd>J</kbd> |
| Navigation | Previous message | <kbd>↑</kbd>, <kbd>K</kbd> |
| Navigation | Open message | <kbd>Enter</kbd> |
| Navigation | Search | <kbd>Ctrl</kbd>+<kbd>F</kbd>, <kbd>/</kbd> |
| Navigation | Open contacts | <kbd>Ctrl</kbd>+<kbd>K</kbd> |
| Navigation | Get messages (refresh) | <kbd>F5</kbd>, <kbd>Ctrl</kbd>+<kbd>T</kbd> |
| Composer | Send message | <kbd>Ctrl</kbd>+<kbd>Enter</kbd> |
| General | Close message, composer or dialog | <kbd>Esc</kbd> |
| General | Collapse / expand sidebar | <kbd>Ctrl</kbd>+<kbd>\\</kbd> |
| General | Command palette | <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> |
| General | Keyboard shortcuts help | <kbd>Ctrl</kbd>+<kbd>/</kbd>, <kbd>?</kbd> |

### Outlook style

| Action | Keys |
|---|---|
| New message | <kbd>Ctrl</kbd>+<kbd>N</kbd> |
| Reply / Reply all / Forward | <kbd>Ctrl</kbd>+<kbd>R</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>R</kbd> / <kbd>Ctrl</kbd>+<kbd>F</kbd> |
| Mark as read / unread | <kbd>Ctrl</kbd>+<kbd>Q</kbd> / <kbd>Ctrl</kbd>+<kbd>U</kbd> |
| Delete / Archive | <kbd>Delete</kbd> / <kbd>Backspace</kbd> |
| Move to… (opens the Move menu on the current message) | <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>V</kbd> |
| Print message | <kbd>Ctrl</kbd>+<kbd>P</kbd> |
| Flag / unflag | <kbd>Insert</kbd> |
| Search | <kbd>Ctrl</kbd>+<kbd>E</kbd> |
| Open contacts | <kbd>Ctrl</kbd>+<kbd>K</kbd> |
| Command palette | <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> |
| Next / previous / open | <kbd>↓</kbd> / <kbd>↑</kbd> / <kbd>Enter</kbd> |
| Get messages | <kbd>F5</kbd>, <kbd>F9</kbd> |

### Gmail style

| Action | Keys |
|---|---|
| Compose | <kbd>C</kbd> |
| Reply / Reply all / Forward | <kbd>R</kbd> / <kbd>A</kbd> / <kbd>F</kbd> |
| Archive | <kbd>E</kbd> |
| Delete | <kbd>#</kbd>, <kbd>Delete</kbd> |
| Star / unstar | <kbd>S</kbd> |
| Mark as read / unread | <kbd>Shift</kbd>+<kbd>I</kbd> / <kbd>Shift</kbd>+<kbd>U</kbd> |
| Select / unselect the current message | <kbd>X</kbd> |
| Print message | <kbd>Ctrl</kbd>+<kbd>P</kbd> |
| Next / previous | <kbd>J</kbd>, <kbd>↓</kbd> / <kbd>K</kbd>, <kbd>↑</kbd> |
| Open message | <kbd>O</kbd>, <kbd>Enter</kbd> |
| Search | <kbd>/</kbd> |
| Open contacts | <kbd>Ctrl</kbd>+<kbd>K</kbd> |
| Command palette | <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> |
| Get messages | <kbd>F5</kbd> |

In every style, <kbd>Ctrl</kbd>+<kbd>Enter</kbd> sends, <kbd>Ctrl</kbd>+<kbd>P</kbd> (<kbd>Cmd</kbd>+<kbd>P</kbd> on macOS) prints the open message, <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> opens the Command palette, <kbd>Ctrl</kbd>+<kbd>Z</kbd> (<kbd>Cmd</kbd>+<kbd>Z</kbd> on macOS) undoes the last move, archive, junk or Trash action outside text fields and dialogs, <kbd>Esc</kbd> closes, <kbd>Ctrl</kbd>+<kbd>\\</kbd> collapses or expands the sidebar, <kbd>?</kbd> or <kbd>Ctrl</kbd>+<kbd>/</kbd> shows help, and <kbd>Shift</kbd>+<kbd>↑</kbd> / <kbd>Shift</kbd>+<kbd>↓</kbd> extends the message selection in the list. When messages are selected, <kbd>Delete</kbd> and the active style's read/unread, star/flag, archive and move shortcuts act on the whole selection even when no message is open. Single-key shortcuts (such as Gmail's letters or Outlook's <kbd>Backspace</kbd>) never fire while you type in a field or the editor, or while a dialog is open.

The source of truth is [`src/lib/shortcuts.ts`](../src/lib/shortcuts.ts). Mindy intercepts <kbd>Ctrl</kbd>+<kbd>R</kbd>, <kbd>Ctrl</kbd>+<kbd>F</kbd> and <kbd>Ctrl</kbd>+<kbd>N</kbd> so the embedded webview's reload, find and new-window defaults never run, even in styles that do not use those keys.

## Updates

**Settings → About** shows whether updates are available. Official releases include a trusted signing key and HTTPS update endpoint (see [RELEASING.md](RELEASING.md)): they check when the main window starts, every 6 hours while open, and when the main window regains focus if the last check is older than 6 hours. When a new version is found, Mindy tells you with a persistent **Update available** button in the main window's title bar (and one toast notification the first time that version is seen). Clicking either opens **Settings → About** directly on **Install update…** so you can review and install it with one click and confirmation; Mindy never installs or restarts without your click. Mindy verifies the update's signature before installing; any network or signature error leaves your current version untouched, and failed background checks stay silent outside Settings. Builds from source without that configuration have no update source and report that updates are unavailable; install new versions from the [Releases page](https://github.com/xmasdv/mindy/releases).

## About

**Settings → About** shows the Mindy logo, the installed version, the state of [updates](#updates) with **Check for updates**, the license (MIT) and links to the repository, the release notes for your version, the issue tracker and this guide. **Copy support information** puts the version and your operating system on the clipboard, with nothing personal, so you can paste it into a bug report. In the browser preview the version comes from `package.json`.

## Troubleshooting

| Problem | Try |
|---|---|
| Windows warns "Windows protected your PC" | Expected: the installer is not yet Authenticode-signed. Use **More info → Run anyway** only for files from this repository's Releases. |
| "Sign in with Google" is missing | Your build has no Google OAuth client. Use IMAP with an app password instead. |
| Google sign-in shows an unverified-app warning or stops working | Official Google sign-in is in production while under Google verification, so it shows Google's "hasn't verified this app" notice (**Advanced → Go to Mindy (unsafe)**) and has a 100-account cap until approved. If an OAuth token expires or is revoked, use **Sign in again**. |
| Microsoft 365 work/school sign-in reports admin consent, Conditional Access, or disabled IMAP/SMTP AUTH | Ask your IT administrator to approve Mindy in Entra ID, allow the device under Conditional Access, or enable IMAP and Authenticated SMTP for your mailbox (see [Add a Microsoft account](#add-a-microsoft-account-outlookcom-or-microsoft-365-workschool)). |
| Login fails for Gmail/iCloud/Yahoo/Fastmail | Use an app password, and make sure IMAP is enabled for the account. |
| Images missing in a newsletter | They are blocked by default. Choose **Show images** or trust the sender. |
| A folder cannot be renamed or deleted | It is INBOX, a server special folder, or contains one. |
| Archive/Junk reports an error | The server does not advertise that folder role. Create a folder and use **Move to…** instead. |
| A move or delete reported a connection error | Refresh and check the folder before retrying; Mindy never replays these automatically. |
| No notifications | Check the sidebar switch, your operating system's notification settings, and that Mindy is running. Use **Settings → Notifications → Send test notification** to test the toast. A red "!" next to an account means its new-mail check is failing (hover for the error); Mindy retries automatically, and errors are also written to `mindy.log` in the app log folder. |
| "The server isn't responding. Your IP may be blocked by the host's firewall.", "Reconnecting to {host} shortly.", or a provider rate-limit banner | Shared hosting firewalls (cPanel CSF/LFD) and mail providers (Gmail `[THROTTLED]`/`[OVERQUOTA]`/"Too many simultaneous connections", Outlook.com, or `UNAVAILABLE`/busy IMAP responses) temporarily throttle clients that connect too often. Mindy uses a scaled per-IP connection budget of `max(8, 3*N).min(20)` per 60 s burst and `max(30, 12*N).min(96)` per hour (reserving `2` burst and `6` hourly slots for interactive actions), staggers wake-from-sleep reconnects across `0–6 s`, evicts idle command sessions with `LOGOUT` after 60 s, and backs off politely (`30 s, 1, 2, 4, 8, 15 min`) across all accounts sharing that host when a server does not answer or reports `UNAVAILABLE`. When a provider rate-limits an account, Mindy shows a calm rate-limit banner with a live countdown to the next retry time and clears it automatically after a successful sync—while keeping loaded lists and folders intact and suppressing routine red sidebar `!` badges. If every port on a shared-hosting server stops answering, your IP is probably blocked: wait (blocks usually expire), try from another network (such as your phone's data), or ask your hosting provider to unblock your IP in the firewall. Mindy resumes by itself; do not keep restarting it. |
| Linux: cannot save password | A Secret Service provider (GNOME Keyring, KWallet) must be running. |

For bugs, [open an issue](https://github.com/xmasdv/mindy/issues/new/choose) and redact addresses, tokens and message content.

## Not available yet

These are on the [roadmap](ROADMAP.md) but **not implemented**:

- Google Calendar, and syncing contacts with Google or Microsoft. The address book is local only for now (see [Contacts](#contacts)).
- Signed Windows installers (Authenticode) and Apple Developer code signing / notarization for macOS (the automatic update channel is live for Windows, Linux AppImage, and macOS `.app.tar.gz`).
- Offline reading of message bodies or attachments (only the encrypted header index is stored locally, by design).
