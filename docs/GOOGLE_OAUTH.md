# Enabling Sign in with Google (maintainer guide)

How to turn on **Sign in with Google** for Gmail in official Mindy builds and take the Google Cloud project through verification so any Gmail user can sign in.

Mindy's code already implements the flow: OAuth 2.0 with PKCE over a loopback redirect, and XOAUTH2 for IMAP and SMTP. What is missing is a Google Cloud project owned by the maintainer, the client credentials in GitHub, and Google's verification.

> **Status (December 15, 2026):** done up to the review. Project `mindy-517810` (organization becominds.com), External, **In production**; branding verified; restricted-scope verification submitted. Until Google approves, users see the unverified-app notice and at most 100 accounts can sign in. Site: <https://mindy.becominds.com/>.

## 0. Before you start

| Need | Why | Mindy value |
|---|---|---|
| A domain you control, with DNS access | Google verifies the "top private domain" of the homepage and privacy policy in Search Console. A shared `*.github.io` is not accepted | `mindy.becominds.com` (subdomain of the maintainer's `becominds.com`) |
| Public homepage | Brand verification | `https://mindy.becominds.com/` (from `site/index.html`) |
| Public privacy policy, on the same domain | Brand and scope verification | `https://mindy.becominds.com/privacy.html` (from `site/privacy.html`). The URL cannot change after approval |
| App logo, 120×120 PNG | Consent screen | `site/logo-120.png` (the teal Mindy icon) |
| A support email you read | Consent screen and Google's review emails | The maintainer's address |

## 1. Domain (`mindy.becominds.com`)

The maintainer already owns `becominds.com`, whose DNS is on Cloudflare and which is verified in Google Search Console. A free subdomain of it is a domain Google accepts without extra checks. (Free shared domains were tried first: `*.github.io` cannot be verified, and `is-a.dev` depends on a volunteer review.)

1. In Cloudflare → `becominds.com` → **DNS** → **Add record**: type `CNAME`, name `mindy`, target `xmasdv.github.io`, **proxy off** (grey cloud, "DNS only"), so GitHub can issue the HTTPS certificate.

## 2. Publish the site on the domain

1. `site/` is published by the **Pages** workflow (Settings → Pages → Source: **GitHub Actions**).
2. Settings → Pages → **Custom domain** `mindy.becominds.com`, then **Enforce HTTPS** once the certificate is issued.
3. Keep the repository public. A private repository makes the URLs return 404, and Google withdraws the approval.

## 3. Verify the domain in Search Console

`becominds.com` is already a verified **Domain** property in Search Console (DNS `TXT` at Cloudflare). The account that verified it must be an Owner or Editor of the Cloud project. **Never delete that record**: removing it breaks the OAuth approval.

## 4. Create the Google Cloud project

1. Go to <https://console.cloud.google.com/> and create a **New project** named `Mindy`.
2. Under **APIs & Services → Library**, enable the **Gmail API**. Mindy uses IMAP and SMTP, not the API, but Google lists the scope under it.
3. Open **Google Auth Platform**:
   - **Branding**:
     - App name: `Mindy`.
     - Support email: your address.
     - Logo: upload `site/logo-120.png` (the teal Mindy icon, 120×120 PNG). After any icon change, upload the new file here again so the consent screen shows the current icon.
     - Home page: `https://mindy.becominds.com/`.
     - Privacy policy: `https://mindy.becominds.com/privacy.html`.
     - Authorized domain: `becominds.com`.
     - Developer contact: your address.
   - **Audience**: user type **External**. Leave the publishing status in **Testing** for now, and add your Gmail address and any beta testers (100 at most) under **Test users**.
   - **Data access → Add or remove scopes**: add exactly these four. Do not add scopes for features that do not exist yet: Google rejects "future enhancements". Contacts is added only when #231 ships.
     - `https://mail.google.com/`
     - `openid`
     - `.../auth/userinfo.email`
     - `.../auth/userinfo.profile`
   - **Clients → Create client**: application type **Desktop app**, name `Mindy desktop`. No redirect URI is needed: Mindy listens on `http://127.0.0.1:<random port>`, which Google allows for Desktop clients.
4. Copy the **Client ID** and **Client secret**. The secret is shown in full only once.

## 5. Put the credentials in GitHub

Run these commands yourself. Never paste the secret into chats, issues or files.

```sh
gh variable set MINDY_GOOGLE_CLIENT_ID -R xmasdv/mindy --body "<client id>"
gh secret   set MINDY_GOOGLE_CLIENT_SECRET -R xmasdv/mindy   # paste when prompted
```

The release workflow already passes both values to the build (`.github/workflows/release.yml`). For a local test build, export the same two names in your shell before `npm run tauri dev`.

The secret ends up inside the shipped binary. That is expected for installed apps: Google treats Desktop client secrets as non-confidential, and PKCE is what protects the flow.

## 6. Test in Testing mode

1. Build or run with the credentials. **Add account** now shows **Sign in with Google**.
2. Sign in with a test user. Check that you can read mail, send mail and use **Sign in again**.
3. Expect a re-sign-in every 7 days while the project is in Testing. Mindy shows **Sign in again** for the paused account.

## 7. Submit for verification

1. In **Audience**, click **Publish app**: the status becomes **In production**. Until Google approves, anyone can try to sign in, but sees the unverified-app warning, and there is a lifetime cap of 100 users.
2. Go to **Verification center → Prepare for verification** and fill in the form with the text in [Verification package](#verification-package) below.
3. Upload the demo video (YouTube, **unlisted**).
4. Answer Google's emails quickly; each round trip adds days. Plan for about six weeks: reported reviews of restricted scopes take three to nine weeks.

### Security assessment (CASA)

Google requires a paid third-party security assessment for restricted scopes when the app can reach the data "from or through a third-party server". Mindy has no server: mail flows only between the user's computer and Google. Say so explicitly in the submission. If Google still assigns an assessment, desktop-app assessments currently cost about US$600–800 per year from authorized labs.

## Verification package

### App description

> Mindy is an open-source (MIT) desktop email client for Windows, macOS and Linux. It reads, organizes and sends the user's own email over the standard IMAP and SMTP protocols. There is no Mindy server: the application connects directly from the user's computer to the user's email provider, and the developers never receive any user data.

### Justification for `https://mail.google.com/`

> Mindy is a full-featured email client. It accesses Gmail only through Google's IMAP and SMTP servers, authenticated with XOAUTH2. Google's documentation states that IMAP, POP and SMTP access with OAuth requires the `https://mail.google.com/` scope; no narrower scope works with these protocols. The scope is used to list folders and messages, read messages the user opens, search, move, flag, archive and delete messages, save drafts, and send mail the user writes, all on the user's computer. No Gmail data is sent to the developers or to any third party, and no Gmail data is stored on any server. Message content is held in memory only; an optional, user-erasable, encrypted header index is stored locally on the user's device.

### Justification for `openid`, `email`, `profile`

> Used once at sign-in to read the address and name of the Google account, so Mindy can label the account and pass the address as the XOAUTH2 user name.

### Data handling statement (no server, no CASA trigger)

> Mindy has no backend. OAuth tokens are exchanged directly between the desktop app and Google (PKCE, loopback redirect) and stored in the operating system's credential store (Windows Credential Manager, macOS Keychain or Secret Service). The Gmail data accessed with the restricted scope never leaves the user's device except to Google itself. Source code: https://github.com/xmasdv/mindy.

### Demo video script (3–5 minutes, unlisted on YouTube)

Record in English, at 1080p. Show the whole screen, including the browser address bar.

1. **Intro (10 s):** "This is Mindy, an open-source desktop email client. I'll show how it uses Google sign-in and the Gmail scope."
2. **Start the sign-in:** Mindy → **Add account** → **Gmail** → **Sign in with Google**. The browser opens.
3. **Consent screen:** zoom in on the address bar until the `client_id=` value is readable, and check it matches the Cloud project's client ID. Pick the account, then show the **complete** consent screen with the app name, the logo and each requested scope. Click **Continue**.
4. **Back in Mindy:** the account appears in the sidebar.
5. **Scope in use:**
   - Read: open the Inbox and a message.
   - Organize: flag a message, move one to a folder, archive one and delete one.
   - Search: search the mailbox.
   - Write: write and send a message, then show it arriving.
   - Drafts: save a draft and show it in Drafts.
6. **Privacy:**
   - Open **Settings → Privacy and security** and show the local header index switch and the **Erase** button.
   - Remove the account in **Settings → Accounts**.
   - Show that <https://myaccount.google.com/permissions> lets the user revoke Mindy.
7. **Close (10 s):** "All Gmail data stays on the user's computer. Mindy has no server."

## After approval

- Keep the homepage, privacy policy, Search Console `TXT` record and repository public and unchanged in URL.
- Expect annual re-verification emails for the restricted scope.
- Adding a scope later (Contacts, #231) requires a new verification round for that scope.

## Related documents

[Releasing](RELEASING.md) | [Security](SECURITY.md) | [Privacy policy source](../site/privacy.html)
