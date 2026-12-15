<script lang="ts">
  import { SvelteSet } from "svelte/reactivity";
  import { scrollEdge } from "#lib/actions/scroll-edge";
  import { t, type MessageKey } from "#lib/i18n";
  import ThemedSelect from "./ThemedSelect.svelte";
  import { api, openExternal } from "#lib/api";
  import { errorDetail, userMessage } from "#lib/errors";
  import { isValidEmail } from "#lib/format";
  import { mail } from "#lib/store.svelte";
  import type { Account, Security } from "#lib/types";
  import { SERVER_FIELDS, clearAutoFilled, discoveryPatch, emailDomain, isMicrosoftPersonalDomain, lookupBlocksSubmit, patchFields, presetKeptEdits, presetPatch, type DiscoverField, type DiscoverFormValues, type LookupState } from "#lib/autodiscover";
  import { REPO_URL } from "#lib/about";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";

  const PRIVACY_URL = "https://mindy.becominds.com/privacy.html";

  type PresetId = "google" | "microsoft" | "gmail" | "icloud" | "yahoo" | "fastmail" | "custom";
  interface HelpStep {
    textKey: MessageKey;
  }
  interface HelpPrerequisite {
    textKey: MessageKey;
    linkLabelKey: MessageKey;
    url: string;
  }
  /** How to get an app password: a plain explanation, the provider's page and the steps there. */
  interface AppPasswordHelp {
    /** Who issues the password: the company, not the mail service. */
    site: string;
    introKey: MessageKey;
    prerequisite?: HelpPrerequisite;
    url: string;
    steps: HelpStep[];
  }
  interface Preset {
    id: PresetId;
    label: string;
    imap: [string, number, Security];
    smtp: [string, number, Security];
    appPassword?: AppPasswordHelp;
  }

  const PASTE_STEP: HelpStep = {
    textKey: "addAccount.appPassword.pasteStep",
  };

  const PRESETS: Preset[] = [
    {
      id: "gmail",
      label: "Gmail",
      imap: ["imap.gmail.com", 993, "tls"],
      smtp: ["smtp.gmail.com", 465, "tls"],
      appPassword: {
        introKey: "addAccount.appPassword.gmail.intro",
        site: "Google",
        prerequisite: {
          textKey: "addAccount.appPassword.gmail.prerequisite",
          linkLabelKey: "addAccount.appPassword.gmail.twoStepLink",
          url: "https://myaccount.google.com/signinoptions/twosv",
        },
        url: "https://myaccount.google.com/apppasswords",
        steps: [
          { textKey: "addAccount.appPassword.gmail.step1" },
          { textKey: "addAccount.appPassword.gmail.step2" },
          { textKey: "addAccount.appPassword.gmail.step3" },
          { textKey: "addAccount.appPassword.gmail.step4" },
        ],
      },
    },
    {
      id: "icloud",
      label: "iCloud",
      imap: ["imap.mail.me.com", 993, "tls"],
      smtp: ["smtp.mail.me.com", 587, "starttls"],
      appPassword: {
        introKey: "addAccount.appPassword.icloud.intro",
        site: "Apple",
        url: "https://account.apple.com/",
        steps: [
          { textKey: "addAccount.appPassword.icloud.step1" },
          { textKey: "addAccount.appPassword.icloud.step2" },
          { textKey: "addAccount.appPassword.icloud.step3" },
          PASTE_STEP,
        ],
      },
    },
    {
      id: "yahoo",
      label: "Yahoo",
      imap: ["imap.mail.yahoo.com", 993, "tls"],
      smtp: ["smtp.mail.yahoo.com", 465, "tls"],
      appPassword: {
        introKey: "addAccount.appPassword.yahoo.intro",
        site: "Yahoo",
        url: "https://login.yahoo.com/myaccount/security",
        steps: [
          { textKey: "addAccount.appPassword.yahoo.step1" },
          { textKey: "addAccount.appPassword.yahoo.step2" },
          { textKey: "addAccount.appPassword.yahoo.step3" },
          PASTE_STEP,
        ],
      },
    },
    {
      id: "fastmail",
      label: "Fastmail",
      imap: ["imap.fastmail.com", 993, "tls"],
      smtp: ["smtp.fastmail.com", 465, "tls"],
      appPassword: {
        introKey: "addAccount.appPassword.fastmail.intro",
        site: "Fastmail",
        url: "https://app.fastmail.com/settings/security",
        steps: [
          { textKey: "addAccount.appPassword.fastmail.step1" },
          { textKey: "addAccount.appPassword.fastmail.step2" },
          { textKey: "addAccount.appPassword.fastmail.step3" },
          PASTE_STEP,
        ],
      },
    },
    { id: "custom", label: "Custom", imap: ["", 993, "tls"], smtp: ["", 465, "tls"] },
  ];

  const DOMAIN_PRESETS: Record<string, PresetId> = {
    "gmail.com": "gmail",
    "googlemail.com": "gmail",
    "icloud.com": "icloud",
    "me.com": "icloud",
    "mac.com": "icloud",
    "yahoo.com": "yahoo",
    "ymail.com": "yahoo",
    "fastmail.com": "fastmail",
    "fastmail.fm": "fastmail",
  };

  const uid = $props.id();
  let { onclose }: { onclose: () => void } = $props();

  let googleAvailable = $state(false);
  let microsoftAvailable = $state(false);
  let oauthWaiting = $state<"google" | "microsoft" | null>(null);
  let oauthError = $state<string | null>(null);
  let copiedQuestion = $state(false);
  let copyTimer: ReturnType<typeof setTimeout> | undefined;

  let displayName = $state("");
  let email = $state("");
  let password = $state("");
  let username = $state("");
  let presetId = $state<PresetId>("custom");
  let presetTouched = $state(false);
  let advanced = $state(false);
  let imapHost = $state("");
  let imapPort = $state(993);
  const SECURITY_OPTIONS = [
    { value: "tls", label: "TLS" },
    { value: "starttls", label: "STARTTLS" },
  ];
  let imapSecurity = $state<Security>("tls");
  let smtpHost = $state("");
  let smtpPort = $state(465);
  let smtpSecurity = $state<Security>("tls");

  let submitting = $state(false);
  let submitError = $state<string | null>(null);
  let attempted = $state(false);

  const preset = $derived(PRESETS.find((p) => p.id === presetId) ?? PRESETS[4]);
  const isSignInPreset = $derived(presetId === "google" || presetId === "microsoft");
  const busy = $derived(submitting || oauthWaiting !== null);

  $effect(() => {
    api
      .googleSignInAvailable()
      .then((available) => (googleAvailable = available))
      .catch(() => (googleAvailable = false));
    api
      .microsoftSignInAvailable()
      .then((available) => (microsoftAvailable = available))
      .catch(() => (microsoftAvailable = false));
  });

  /** Exact Yahoo mail domains; a look-alike or typo never selects Yahoo's servers. */
  const YAHOO_DOMAINS = new Set([
    "yahoo.com", "ymail.com", "rocketmail.com", "yahoo.com.ar", "yahoo.com.br", "yahoo.com.mx", "yahoo.com.co", "yahoo.cl", "yahoo.com.pe", "yahoo.com.ve",
    "yahoo.es", "yahoo.co.uk", "yahoo.fr", "yahoo.de", "yahoo.it", "yahoo.ca", "yahoo.com.au", "yahoo.co.in", "yahoo.co.jp", "yahoo.in",
  ]);

  let keptPreset = $state<PresetId | null>(null);

  function presetServers(p: Preset) {
    return { imap: { host: p.imap[0], port: p.imap[1], security: p.imap[2] }, smtp: { host: p.smtp[0], port: p.smtp[1], security: p.smtp[2] } };
  }

  /** Fills only fields the user has not edited and never touches the username. */
  function applyPreset(id: PresetId, chosen = false) {
    presetId = id;
    keptPreset = null;
    const p = PRESETS.find((x) => x.id === id);
    if (!p) return;
    if (id === "custom") {
      advanced = true;
      return;
    }
    fillFrom(presetPatch(presetServers(p), edited));
    if (chosen && presetKeptEdits(edited)) keptPreset = id;
  }

  function choosePreset(id: PresetId) {
    presetTouched = true;
    if (id === "google" || id === "microsoft") {
      cancelDiscovery();
      discoverState = "idle";
      keptPreset = null;
      presetId = id;
      return;
    }
    if (id !== "custom") {
      // An explicit provider choice wins: no pending or later lookup may replace it.
      cancelDiscovery();
      discoverState = "idle";
      lastDiscovered = email.trim().toLowerCase();
    }
    applyPreset(id, true);
  }

  /** Explicit: replaces the server fields the user edited with the provider's. */
  function replaceWithPreset() {
    const p = PRESETS.find((x) => x.id === keptPreset);
    if (!p) return;
    for (const f of SERVER_FIELDS) edited.delete(f);
    fillFrom(presetPatch(presetServers(p), edited));
    keptPreset = null;
  }

  // ---- Autodiscovery ----
  const edited = new SvelteSet<DiscoverField>(); // typed or chosen by the user
  const auto = new SvelteSet<DiscoverField>(); // filled by detection or an address-based preset
  let discoverState = $state<LookupState>("idle");
  let discoverDomain = $state("");
  let discoverRun = 0;
  let discoverTimer: ReturnType<typeof setTimeout> | undefined;
  let lastDiscovered = "";
  const lookupPending = $derived(lookupBlocksSubmit(discoverState));
  /** Microsoft refuses passwords for these accounts: adding one would always fail. */
  const microsoftAccount = $derived(isMicrosoftPersonalDomain(emailDomain(email)));

  function fillFrom(patch: Partial<DiscoverFormValues>) {
    if (patch.username !== undefined) username = patch.username;
    if (patch.imapHost !== undefined) imapHost = patch.imapHost;
    if (patch.imapPort !== undefined) imapPort = patch.imapPort;
    if (patch.imapSecurity !== undefined) imapSecurity = patch.imapSecurity;
    if (patch.smtpHost !== undefined) smtpHost = patch.smtpHost;
    if (patch.smtpPort !== undefined) smtpPort = patch.smtpPort;
    if (patch.smtpSecurity !== undefined) smtpSecurity = patch.smtpSecurity;
    for (const f of patchFields(patch)) auto.add(f);
  }

  function touch(field: DiscoverField) {
    edited.add(field);
    auto.delete(field);
  }

  function cancelDiscovery() {
    clearTimeout(discoverTimer);
    discoverRun++;
    if (lookupBlocksSubmit(discoverState)) discoverState = "idle";
  }

  function onEmailBlur() {
    if (isSignInPreset) return;
    const address = email.trim();
    if (!isValidEmail(address) || address.toLowerCase() === lastDiscovered) return;
    cancelDiscovery();
    const run = discoverRun;
    discoverDomain = emailDomain(address);
    discoverState = "pending";
    discoverTimer = setTimeout(() => void runDiscovery(address, run), 300);
  }

  async function runDiscovery(address: string, run: number) {
    discoverState = "detecting";
    let found = null;
    try {
      found = await api.discoverMailSettings(address);
    } catch {
      found = null;
    }
    if (run !== discoverRun) return; // stale: the email changed meanwhile
    lastDiscovered = address.toLowerCase();
    if (!found) {
      discoverState = "failed";
      advanced = true;
      return;
    }
    fillFrom(discoveryPatch(found, edited));
    discoverState = "found";
  }

  function onEmailInput() {
    cancelDiscovery();
    lastDiscovered = "";
    discoverState = "idle";
    // Nothing detected for the previous address may stay paired with this one.
    const cleared = clearAutoFilled(auto, edited);
    auto.clear();
    keptPreset = null;
    if (cleared.username !== undefined) username = cleared.username;
    if (cleared.imapHost !== undefined) imapHost = cleared.imapHost;
    if (cleared.imapPort !== undefined) imapPort = cleared.imapPort;
    if (cleared.imapSecurity !== undefined) imapSecurity = cleared.imapSecurity;
    if (cleared.smtpHost !== undefined) smtpHost = cleared.smtpHost;
    if (cleared.smtpPort !== undefined) smtpPort = cleared.smtpPort;
    if (cleared.smtpSecurity !== undefined) smtpSecurity = cleared.smtpSecurity;
    if (presetTouched) return;
    presetId = "custom";
    const domain = email.split("@")[1]?.trim().toLowerCase() ?? "";
    const detected = DOMAIN_PRESETS[domain] ?? (YAHOO_DOMAINS.has(domain) ? "yahoo" : null);
    if (detected) applyPreset(detected);
  }

  const errors = $derived.by(() => {
    const e: Record<string, string> = {};
    if (!email.trim()) e.email = t("addAccount.error.emailRequired");
    else if (!isValidEmail(email)) e.email = t("addAccount.error.emailInvalid");
    if (!password) e.password = t("addAccount.error.passwordRequired");
    if (!imapHost.trim()) e.imapHost = t("account.error.imapHost");
    if (!smtpHost.trim()) e.smtpHost = t("account.error.smtpHost");
    if (!Number.isInteger(imapPort) || imapPort < 1 || imapPort > 65535) e.imapPort = t("account.error.port");
    if (!Number.isInteger(smtpPort) || smtpPort < 1 || smtpPort > 65535) e.smtpPort = t("account.error.port");
    return e;
  });

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (presetId === "google" || presetId === "microsoft") {
      void signInWithOAuth(presetId);
      return;
    }
    if (lookupPending || microsoftAccount) return;
    attempted = true;
    submitError = null;
    if (Object.keys(errors).length) {
      if (errors.imapHost || errors.smtpHost || errors.imapPort || errors.smtpPort) advanced = true;
      return;
    }
    submitting = true;
    try {
      const trimmedEmail = email.trim();
      const account = await api.addPasswordAccount({
        displayName: displayName.trim() || trimmedEmail,
        email: trimmedEmail,
        username: username.trim() || null,
        password,
        imap: { host: imapHost.trim(), port: imapPort, security: imapSecurity },
        smtp: { host: smtpHost.trim(), port: smtpPort, security: smtpSecurity },
      });
      password = "";
      await finish(account);
    } catch (e) {
      submitError = userMessage(e);
    } finally {
      submitting = false;
    }
  }

  async function signInWithOAuth(provider: "google" | "microsoft") {
    oauthError = null;
    oauthWaiting = provider;
    try {
      const hint = isValidEmail(email) ? email.trim() : undefined;
      const account = provider === "google"
        ? await api.addGoogleAccount(hint)
        : await api.addMicrosoftAccount(hint);
      await finish(account);
    } catch (e) {
      // Cancelling is the user's own choice, so it is not reported as a failure.
      if (errorDetail(e) !== "cancelled") oauthError = userMessage(e);
    } finally {
      oauthWaiting = null;
    }
  }

  async function finish(account: Account) {
    onclose();
    await mail.accountAdded(account);
  }

  /** Ends the browser sign-in in progress (nothing is added); the waiting state then clears. */
  function cancelOAuth() {
    void api.cancelSignIn().catch(() => {});
  }

  async function copyAiQuestion() {
    try {
      await navigator.clipboard.writeText(t("addAccount.googleSignIn.aiQuestion"));
      copiedQuestion = true;
      clearTimeout(copyTimer);
      copyTimer = setTimeout(() => (copiedQuestion = false), 2500);
    } catch {
      /* clipboard unavailable */
    }
  }

  function requestClose() {
    if (submitting) return;
    clearTimeout(copyTimer);
    // Closing while a browser sign-in waits cancels it, so nothing runs on after the dialog.
    if (oauthWaiting) cancelOAuth();
    onclose();
  }
</script>

<Modal labelledby="{uid}-title" width="520px" onrequestclose={requestClose}>
  <div class="dialog">
    <header>
      <h2 id="{uid}-title">{t("common.addAccount")}</h2>
      <button class="icon-btn" type="button" aria-label={t("common.close")} onclick={requestClose} disabled={submitting}>
        <Icon name="x" />
      </button>
    </header>

    <div class="body" use:scrollEdge>
      <form id="{uid}-form" novalidate onsubmit={submit}>
        <div class="presets" role="radiogroup" aria-label={t("addAccount.provider")}>
          {#if googleAvailable}
            <button
              type="button"
              role="radio"
              aria-checked={presetId === "google"}
              class={["chip", presetId === "google" && "on"]}
              disabled={busy}
              onclick={() => choosePreset("google")}>{t("addAccount.googleChip")}</button
            >
          {/if}
          {#if microsoftAvailable}
            <button
              type="button"
              role="radio"
              aria-checked={presetId === "microsoft"}
              class={["chip", presetId === "microsoft" && "on"]}
              disabled={busy}
              onclick={() => choosePreset("microsoft")}>{t("addAccount.microsoftChip")}</button
            >
          {/if}
          {#each PRESETS as p (p.id)}
            <button
              type="button"
              role="radio"
              aria-checked={presetId === p.id}
              class={["chip", presetId === p.id && "on"]}
              disabled={busy}
              onclick={() => choosePreset(p.id)}>{p.id === "custom" ? t("addAccount.custom") : p.label}</button
            >
          {/each}
        </div>

        {#if oauthWaiting || oauthError}
          <section class="oauth" aria-live="polite">
            {#if oauthWaiting}
              <div class="waiting">
                <span class="spinner"></span>
                <div>
                  <strong>{t("addAccount.oauth.waitingTitle")}</strong>
                  <p class="hint">
                    {#if oauthWaiting === "microsoft"}
                      {t("addAccount.oauth.waitingMicrosoft")}
                    {:else}
                      {t("addAccount.oauth.waitingGoogle")}
                    {/if}
                  </p>
                </div>
                <button class="btn" type="button" onclick={cancelOAuth}>{t("common.cancel")}</button>
              </div>
            {/if}
            {#if oauthError}
              <div class="alert" role="alert"><Icon name="alert" /> <span>{oauthError}</span></div>
            {/if}
          </section>
        {/if}

        {#if !isSignInPreset && keptPreset}
          {@const keptLabel = PRESETS.find((x) => x.id === keptPreset)?.label ?? ""}
          <p class="hint kept">
            {t("addAccount.keptEdits")}
            <button class="linklike" type="button" onclick={replaceWithPreset} disabled={busy}>{t("addAccount.usePreset", { provider: keptLabel })}</button>
          </p>
        {/if}

        {#if !isSignInPreset}
          <div class="field">
            <label for="acc-name">{t("common.displayName")}</label>
            <input id="acc-name" class="input" bind:value={displayName} placeholder="Ada Lovelace" autocomplete="name" disabled={busy} />
          </div>
        {/if}

        <div class="field">
          <label for="acc-email">{isSignInPreset ? t("addAccount.emailOptional") : t("addAccount.email")}</label>
          <input
            id="acc-email"
            class="input"
            type="email"
            bind:value={email}
            oninput={onEmailInput}
            onblur={onEmailBlur}
            placeholder="you@example.com"
            autocomplete="email"
            spellcheck="false"
            aria-invalid={!isSignInPreset && attempted && !!errors.email}
            aria-describedby={!isSignInPreset && attempted && errors.email ? "acc-email-err" : undefined}
            disabled={busy}
          />
          {#if isSignInPreset}
            <span class="hint">{t("addAccount.emailHintSignIn")}</span>
          {:else}
            {#if attempted && errors.email}<span id="acc-email-err" class="field-error"><Icon name="alert" size={14} />{errors.email}</span>{/if}
            <span class="hint" role="status" aria-live="polite">
              {#if discoverState === "detecting"}<span class="spinner"></span> {t("addAccount.detecting")}
              {:else if discoverState === "found"}{t("addAccount.detected", { domain: discoverDomain })}
              {:else if discoverState === "failed"}{t("addAccount.detectFailed")}{/if}
            </span>
            {#if microsoftAccount}
              {#if microsoftAvailable}
                <div class="alert ms-action" role="status">
                  <Icon name="alert" />
                  <div>
                    <span>{t("addAccount.microsoftRequiresOAuth")}</span>
                    <button class="linklike" type="button" onclick={() => void signInWithOAuth("microsoft")} disabled={busy}>
                      {t("addAccount.oauth.microsoft")}
                    </button>
                  </div>
                </div>
              {:else}
                <div class="alert" role="status">
                  <Icon name="alert" />
                  <span>{t("addAccount.microsoftUnavailable")}</span>
                </div>
              {/if}
            {/if}
          {/if}
        </div>

        {#if presetId === "google"}
          {@const [noticeIntro, ...noticeSteps] = t("addAccount.googleSignIn.unverifiedNotice").split("\n")}
          <section class="explainer" aria-labelledby="{uid}-explainer-title">
            <h3 id="{uid}-explainer-title">{t("addAccount.googleSignIn.title")}</h3>
            <p>{t("addAccount.googleSignIn.intro")}</p>
            <div class="explainer-notice">
              <p>{noticeIntro}</p>
              <ol>
                {#each noticeSteps as step, i (i)}
                  <li>{step}</li>
                {/each}
              </ol>
            </div>
            <p>
              {t("addAccount.googleSignIn.privacy")}
              <button type="button" class="linklike" onclick={() => void openExternal(PRIVACY_URL)}>
                {t("addAccount.googleSignIn.privacyLink")}
              </button>
            </p>
            <p>{t("addAccount.googleSignIn.trustPrompt")}</p>
            <div class="explainer-actions">
              <button type="button" class="btn" onclick={() => void copyAiQuestion()} disabled={busy}>
                {copiedQuestion ? t("addAccount.googleSignIn.copied") : t("addAccount.googleSignIn.copyQuestion")}
              </button>
              <button type="button" class="btn" onclick={() => void openExternal(REPO_URL)} disabled={busy}>
                {t("addAccount.googleSignIn.viewCode")}
              </button>
            </div>
          </section>
        {:else if presetId === "microsoft"}
          <section class="explainer" aria-labelledby="{uid}-explainer-title">
            <h3 id="{uid}-explainer-title">{t("addAccount.microsoftSignIn.title")}</h3>
            <p>{t("addAccount.microsoftSignIn.intro")}</p>
            <p>{t("addAccount.microsoftSignIn.privacy")}</p>
          </section>
        {:else}
          <div class="field">
            <label for="acc-password">{t("common.password")}</label>
            <input
              id="acc-password"
              class="input"
              type="password"
              bind:value={password}
              autocomplete="current-password"
              aria-invalid={attempted && !!errors.password}
              aria-describedby="acc-password-hint"
              disabled={busy}
            />
            {#if attempted && errors.password}<span class="field-error"><Icon name="alert" size={14} />{errors.password}</span>{/if}
            <span id="acc-password-hint" class="hint">
              {#if preset.appPassword}
                {t(preset.appPassword.introKey)}
              {:else}
                {t("addAccount.passwordDefaultHint")}
              {/if}
              {t("addAccount.passwordKeychainHint")}
            </span>
            {#if preset.appPassword}
              {@const help = preset.appPassword}
              {#if help.prerequisite}
                {@const prereq = help.prerequisite}
                <p class="hint prerequisite">
                  {t(prereq.textKey)}
                  <button type="button" class="linklike" onclick={() => void openExternal(prereq.url)}>
                    {t(prereq.linkLabelKey)}
                  </button>
                </p>
              {/if}
              <button type="button" class="linklike help-link" onclick={() => void openExternal(help.url)}>
                {t("addAccount.appPasswordLink", { site: help.site })}
              </button>
              <details class="help">
                <summary>{t("addAccount.appPasswordHow")}</summary>
                <ol>
                  {#each help.steps as step, i (i)}
                    <li>{t(step.textKey)}</li>
                  {/each}
                </ol>
              </details>
            {/if}
          </div>

          <details class="advanced" bind:open={advanced}>
            <summary>{t("addAccount.serverSettings")}</summary>
            <div class="grid">
              <div class="field span2">
                <label for="acc-user">{t("addAccount.username")}</label>
                <input id="acc-user" class="input" bind:value={username} oninput={() => touch("username")} placeholder={t("addAccount.usernamePlaceholder")} spellcheck="false" disabled={busy} />
              </div>

              <div class="field">
                <label for="imap-host">{t("addAccount.imapServer")}</label>
                <input id="imap-host" class="input" bind:value={imapHost} oninput={() => touch("imapHost")} placeholder="imap.example.com" spellcheck="false" aria-invalid={attempted && !!errors.imapHost} disabled={busy} />
                {#if attempted && errors.imapHost}<span class="field-error">{errors.imapHost}</span>{/if}
              </div>
              <div class="pair">
                <div class="field">
                  <label for="imap-port">{t("common.port")}</label>
                  <input id="imap-port" class="input num" type="number" min="1" max="65535" bind:value={imapPort} oninput={() => touch("imapPort")} aria-invalid={attempted && !!errors.imapPort} disabled={busy} />
                </div>
                <div class="field">
                  <label for="imap-sec">{t("common.security")}</label>
                  <ThemedSelect id="imap-sec" variant="field" label={t("common.security")} value={imapSecurity} options={SECURITY_OPTIONS} disabled={busy} onchange={(v) => { touch("imapSecurity"); imapSecurity = v as Security; }} />
                </div>
              </div>
              {#if attempted && errors.imapPort}<span class="field-error span2">{errors.imapPort}</span>{/if}

              <div class="field">
                <label for="smtp-host">{t("addAccount.smtpServer")}</label>
                <input id="smtp-host" class="input" bind:value={smtpHost} oninput={() => touch("smtpHost")} placeholder="smtp.example.com" spellcheck="false" aria-invalid={attempted && !!errors.smtpHost} disabled={busy} />
                {#if attempted && errors.smtpHost}<span class="field-error">{errors.smtpHost}</span>{/if}
              </div>
              <div class="pair">
                <div class="field">
                  <label for="smtp-port">{t("common.port")}</label>
                  <input id="smtp-port" class="input num" type="number" min="1" max="65535" bind:value={smtpPort} oninput={() => touch("smtpPort")} aria-invalid={attempted && !!errors.smtpPort} disabled={busy} />
                </div>
                <div class="field">
                  <label for="smtp-sec">{t("common.security")}</label>
                  <ThemedSelect id="smtp-sec" variant="field" label={t("common.security")} value={smtpSecurity} options={SECURITY_OPTIONS} disabled={busy} onchange={(v) => { touch("smtpSecurity"); smtpSecurity = v as Security; }} />
                </div>
              </div>
              {#if attempted && errors.smtpPort}<span class="field-error span2">{errors.smtpPort}</span>{/if}
            </div>
          </details>
        {/if}

        {#if !isSignInPreset && submitError}
          <div class="alert" role="alert"><Icon name="alert" /> <span>{submitError}</span></div>
        {/if}
      </form>
    </div>

    <footer>
      <span class="hint lock"><Icon name="lock" size={14} /> {t("addAccount.footerNote")}</span>
      <button class="btn" type="button" onclick={requestClose} disabled={submitting}>{t("common.cancel")}</button>
      <button class="btn primary" type="submit" form="{uid}-form" disabled={isSignInPreset ? busy : busy || lookupPending || microsoftAccount}>
        {#if presetId === "google"}
          {t("addAccount.continueGoogle")}
        {:else if presetId === "microsoft"}
          {t("addAccount.continueMicrosoft")}
        {:else if submitting}
          <span class="spinner"></span> {t("addAccount.connecting")}
        {:else}
          {t("common.addAccount")}
        {/if}
      </button>
    </footer>
  </div>
</Modal>

<style>
  .dialog {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
    max-height: calc(100vh - var(--window-clip-bottom, 0px) - 48px);
  }
  header {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: var(--space-4) var(--space-4) var(--space-2) var(--space-6);
  }
  h2 {
    margin: 0;
    font-size: var(--text-xl);
    font-weight: 600;
    font-family: var(--font-display);
  }
  .body {
    flex: 1;
    min-height: 0;
    padding: var(--space-2) var(--space-6) 0;
    overflow-y: auto;
    --scroll-fade-bg: var(--surface-overlay);
    --scroll-fade-inset-x: var(--space-6);
  }
  .oauth {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }
  .explainer {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-4);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    background: var(--surface-subtle);
    font-size: var(--text-md);
    line-height: 1.5;
  }
  .explainer h3 {
    margin: 0;
    font-size: var(--text-md);
    font-weight: 600;
    color: var(--text-primary);
  }
  .explainer p {
    margin: 0;
    color: var(--text-secondary);
  }
  .explainer-notice {
    padding: var(--space-2) var(--space-3);
    border: 1px solid var(--border-default);
    border-radius: var(--radius-sm);
    background: var(--surface-base);
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }
  .explainer-notice ol {
    margin: 0;
    padding-left: 1.3em;
    display: grid;
    gap: var(--space-1);
    color: var(--text-primary);
  }
  .explainer-actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
  .ms-action > div {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--space-1);
  }
  .waiting {
    display: flex;
    gap: var(--space-3);
    align-items: flex-start;
    padding: var(--space-3) var(--space-4);
    border: 1px solid var(--border-default);
    border-radius: var(--radius-md);
    background: var(--surface-subtle);
    color: var(--action-primary);
  }
  .waiting strong {
    color: var(--text-primary);
    font-weight: 600;
  }
  .waiting p {
    margin: 2px 0 0;
  }
  .waiting .spinner {
    margin-top: 3px;
  }
  form {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }
  .presets {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .chip {
    padding: 4px 12px;
    border-radius: var(--radius-pill);
    border: 1px solid var(--border-default);
    background: var(--surface-base);
    color: var(--text-primary);
    font-size: var(--text-md);
    transition:
      background-color var(--dur-fast) var(--ease),
      border-color var(--dur-fast) var(--ease);
  }
  .chip:hover:not(:disabled) {
    border-color: var(--border-strong);
  }
  .chip.on {
    background: var(--selection-active);
    border-color: var(--selection-edge);
    font-weight: 500;
  }
  .advanced {
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    background: var(--surface-subtle);
  }
  .advanced summary {
    padding: var(--space-2) var(--space-3);
    font-weight: 500;
    cursor: default;
    user-select: none;
    border-radius: var(--radius-md);
  }
  .advanced summary:hover {
    background: var(--action-quiet-hover);
  }
  .grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-3) var(--space-3);
  }
  .span2 {
    grid-column: span 2;
  }
  .pair {
    display: grid;
    grid-template-columns: 80px 1fr;
    gap: var(--space-2);
  }
  footer {
    flex: none;
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-6) var(--space-4);
    border-top: 1px solid var(--border-subtle);
  }
  .kept {
    margin: calc(var(--space-2) * -1) 0 0;
  }
  .linklike {
    background: none;
    border: 0;
    padding: 0;
    color: var(--action-primary);
    text-decoration: underline;
    cursor: pointer;
    font: inherit;
  }
  .prerequisite {
    margin: 0;
  }
  .help-link {
    align-self: flex-start;
  }
  .help {
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    background: var(--surface-subtle);
  }
  .help summary {
    padding: var(--space-1) var(--space-3);
    cursor: default;
    user-select: none;
    border-radius: var(--radius-md);
  }
  .help summary:hover {
    background: var(--action-quiet-hover);
  }
  .help ol {
    margin: 0;
    padding: 0 var(--space-3) var(--space-2) calc(var(--space-3) + 1.2em);
    display: grid;
    gap: var(--space-1);
  }
  .lock {
    flex: 1;
    display: flex;
    gap: 6px;
    align-items: center;
  }
</style>
