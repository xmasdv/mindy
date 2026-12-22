<script lang="ts">
  import { tick } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import { scrollEdge } from "#lib/actions/scroll-edge";
  import { t, type MessageKey } from "#lib/i18n";
  import ThemedSelect from "./ThemedSelect.svelte";
  import { api, openExternal } from "#lib/api";
  import { errorDetail, userMessage } from "#lib/errors";
  import { isValidEmail } from "#lib/format";
  import { mail } from "#lib/store.svelte";
  import type { Account, Security } from "#lib/types";
  import { clearAutoFilled, discoveryPatch, emailDomain, isMicrosoftPersonalDomain, lookupBlocksSubmit, patchFields, presetPatch, type DiscoverField, type DiscoverFormValues, type LookupState } from "#lib/autodiscover";
  import { REPO_URL } from "#lib/about";
  import { providerOf } from "#lib/providers";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";
  import ProviderIcon, { type ProviderIconKind } from "./ProviderIcon.svelte";
  import Segmented from "./settings/Segmented.svelte";

  const PRIVACY_URL = "https://mindy.becominds.com/privacy.html";

  type Step = "pick" | "gmail" | "gmail-password" | "outlook" | "icloud" | "yahoo" | "custom";
  type PresetId = "gmail" | "icloud" | "yahoo" | "fastmail" | "custom";

  interface HelpStep {
    textKey: MessageKey;
  }
  interface HelpPrerequisite {
    textKey: MessageKey;
    linkLabelKey: MessageKey;
    url: string;
  }
  interface AppPasswordHelp {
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
    "fastmail.com": "fastmail",
    "fastmail.fm": "fastmail",
  };

  const SECURITY_OPTIONS = [
    { value: "tls", label: "TLS" },
    { value: "starttls", label: "STARTTLS" },
  ];

  const uid = $props.id();
  let { onclose }: { onclose: (added?: boolean) => void } = $props();

  let googleAvailable = $state(false);
  let microsoftAvailable = $state(false);

  let step = $state<Step>("pick");
  let microsoftKind = $state<"personal" | "work">("personal");
  let whyOpen = $state(false);
  let showPassword = $state(false);
  let routedFromCustom = $state(false);
  let passwordFromSignIn = $state(false);

  let oauthWaiting = $state<"google" | "microsoft" | null>(null);
  let oauthError = $state<{ provider: "google" | "microsoft"; message: string } | null>(null);
  let addedAccount = $state<Account | null>(null);
  let copiedQuestion = $state(false);
  let copyTimer: ReturnType<typeof setTimeout> | undefined;

  let displayName = $state("");
  let email = $state("");
  let password = $state("");
  let username = $state("");
  let presetId = $state<PresetId>("custom");
  let advanced = $state(false);
  let imapHost = $state("");
  let imapPort = $state(993);
  let imapSecurity = $state<Security>("tls");
  let smtpHost = $state("");
  let smtpPort = $state(465);
  let smtpSecurity = $state<Security>("tls");

  let submitting = $state(false);
  let submitError = $state<string | null>(null);
  let attempted = $state(false);

  let headingEl = $state<HTMLHeadingElement>();
  let mounted = false;

  const preset = $derived(PRESETS.find((p) => p.id === presetId) ?? PRESETS[4]);
  const busy = $derived(submitting || oauthWaiting !== null);
  const isPasswordStep = $derived(step === "gmail-password" || step === "icloud" || step === "yahoo" || step === "custom");

  // ---- Autodiscovery ----
  const edited = new SvelteSet<DiscoverField>();
  const auto = new SvelteSet<DiscoverField>();
  let discoverState = $state<LookupState>("idle");
  let discoverDomain = $state("");
  let discoverRun = 0;
  let discoverTimer: ReturnType<typeof setTimeout> | undefined;
  let lastDiscovered = "";
  const lookupPending = $derived(step === "custom" && lookupBlocksSubmit(discoverState));
  const microsoftAccount = $derived(step === "custom" && isMicrosoftPersonalDomain(emailDomain(email)));

  const viewKey = $derived(
    addedAccount
      ? "success"
      : oauthWaiting
        ? `waiting-${oauthWaiting}`
        : oauthError
          ? `error-${oauthError.provider}`
          : step,
  );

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

  $effect(() => {
    void viewKey;
    if (!mounted) {
      mounted = true;
      return;
    }
    void tick().then(() => headingEl?.focus());
  });

  const headerTitle = $derived.by(() => {
    if (addedAccount) return t("addAccount.title.ready");
    if (oauthWaiting === "google" || oauthError?.provider === "google") return t("addAccount.title.gmail");
    if (oauthWaiting === "microsoft" || oauthError?.provider === "microsoft") return t("addAccount.title.outlook");
    switch (step) {
      case "pick":
        return t("addAccount.step1.title");
      case "gmail":
      case "gmail-password":
        return t("addAccount.title.gmail");
      case "outlook":
        return t("addAccount.title.outlook");
      case "icloud":
        return t("addAccount.title.icloud");
      case "yahoo":
        return t("addAccount.title.yahoo");
      case "custom":
        return t("addAccount.title.custom");
    }
  });

  const headerIcon = $derived.by((): ProviderIconKind | null => {
    if (addedAccount) return null;
    if (oauthWaiting === "google" || oauthError?.provider === "google") return "gmail";
    if (oauthWaiting === "microsoft" || oauthError?.provider === "microsoft") return "outlook";
    switch (step) {
      case "pick":
        return null;
      case "gmail":
      case "gmail-password":
        return "gmail";
      case "outlook":
        return "outlook";
      case "icloud":
        return "icloud";
      case "yahoo":
        return "yahoo";
      case "custom":
        return "custom";
    }
  });

  const showBack = $derived(!addedAccount && !oauthWaiting && (step !== "pick" || oauthError !== null));

  const addedProviderLabel = $derived.by(() => {
    if (!addedAccount) return "";
    const kind = providerOf(addedAccount.imap.host);
    if (kind === "gmail") return "Gmail";
    if (kind === "outlook") return "Outlook";
    const domain = emailDomain(addedAccount.email);
    return domain || addedAccount.imap.host;
  });

  const addedProviderIcon = $derived.by((): ProviderIconKind => {
    if (!addedAccount) return "custom";
    const kind = providerOf(addedAccount.imap.host);
    if (kind === "gmail" || kind === "outlook") return kind;
    const domain = emailDomain(addedAccount.email);
    if (domain === "icloud.com" || domain === "me.com" || domain === "mac.com") return "icloud";
    if (domain.startsWith("yahoo.") || domain === "ymail.com") return "yahoo";
    return "custom";
  });

  function presetServers(p: Preset) {
    return {
      imap: { host: p.imap[0], port: p.imap[1], security: p.imap[2] },
      smtp: { host: p.smtp[0], port: p.smtp[1], security: p.smtp[2] },
    };
  }

  function clearServerFields() {
    edited.clear();
    auto.clear();
    username = "";
    imapHost = "";
    imapPort = 993;
    imapSecurity = "tls";
    smtpHost = "";
    smtpPort = 465;
    smtpSecurity = "tls";
  }

  function applyPreset(id: PresetId) {
    presetId = id;
    const p = PRESETS.find((x) => x.id === id);
    if (!p || id === "custom") return;
    fillFrom(presetPatch(presetServers(p), edited));
  }

  function chooseProvider(target: "gmail" | "outlook" | "icloud" | "yahoo" | "custom") {
    if (busy) return;
    submitError = null;
    attempted = false;
    showPassword = false;
    oauthError = null;
    routedFromCustom = false;
    cancelDiscovery();
    discoverState = "idle";
    lastDiscovered = "";

    if (target === "gmail") {
      if (googleAvailable) {
        whyOpen = false;
        step = "gmail";
      } else {
        passwordFromSignIn = false;
        clearServerFields();
        applyPreset("gmail");
        step = "gmail-password";
      }
      return;
    }
    if (target === "outlook") {
      microsoftKind = "personal";
      step = "outlook";
      return;
    }
    clearServerFields();
    advanced = false;
    if (target === "icloud" || target === "yahoo") {
      applyPreset(target);
      step = target;
      return;
    }
    presetId = "custom";
    step = "custom";
  }

  function openGmailAppPassword(fromSignIn: boolean) {
    oauthError = null;
    submitError = null;
    attempted = false;
    showPassword = false;
    passwordFromSignIn = fromSignIn;
    clearServerFields();
    applyPreset("gmail");
    step = "gmail-password";
  }

  function goBack() {
    if (busy) return;
    submitError = null;
    attempted = false;
    showPassword = false;
    if (oauthError) {
      oauthError = null;
      return;
    }
    if (step === "gmail-password" && passwordFromSignIn && googleAvailable) {
      passwordFromSignIn = false;
      step = "gmail";
      return;
    }
    if (step === "outlook" && routedFromCustom) {
      routedFromCustom = false;
      step = "custom";
      return;
    }
    cancelDiscovery();
    discoverState = "idle";
    routedFromCustom = false;
    passwordFromSignIn = false;
    microsoftKind = "personal";
    whyOpen = false;
    step = "pick";
  }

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

  function routeMicrosoftFromCustomIfReady() {
    if (step !== "custom" || !microsoftAvailable) return false;
    const address = email.trim();
    if (!isValidEmail(address) || !isMicrosoftPersonalDomain(emailDomain(address))) return false;
    cancelDiscovery();
    discoverState = "idle";
    routedFromCustom = true;
    microsoftKind = "personal";
    step = "outlook";
    return true;
  }

  function onEmailBlur() {
    if (step !== "custom") return;
    if (routeMicrosoftFromCustomIfReady()) return;
    const address = email.trim();
    if (!isValidEmail(address) || address.toLowerCase() === lastDiscovered) return;
    if (DOMAIN_PRESETS[emailDomain(address)]) return;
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
    if (run !== discoverRun) return;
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
    if (step !== "custom") return;
    cancelDiscovery();
    lastDiscovered = "";
    discoverState = "idle";
    const cleared = clearAutoFilled(auto, edited);
    auto.clear();
    if (cleared.username !== undefined) username = cleared.username;
    if (cleared.imapHost !== undefined) imapHost = cleared.imapHost;
    if (cleared.imapPort !== undefined) imapPort = cleared.imapPort;
    if (cleared.imapSecurity !== undefined) imapSecurity = cleared.imapSecurity;
    if (cleared.smtpHost !== undefined) smtpHost = cleared.smtpHost;
    if (cleared.smtpPort !== undefined) smtpPort = cleared.smtpPort;
    if (cleared.smtpSecurity !== undefined) smtpSecurity = cleared.smtpSecurity;
    presetId = "custom";
    const domain = emailDomain(email);
    const detected = DOMAIN_PRESETS[domain];
    if (detected) {
      applyPreset(detected);
      discoverDomain = domain;
      discoverState = "found";
    }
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
    if (step === "custom" && routeMicrosoftFromCustomIfReady()) return;
    if (!isPasswordStep || lookupPending || microsoftAccount) return;
    attempted = true;
    submitError = null;
    if (Object.keys(errors).length) {
      if (step === "custom" && (errors.imapHost || errors.smtpHost || errors.imapPort || errors.smtpPort)) {
        advanced = true;
      }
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
      addedAccount = account;
      void mail.accountAdded(account);
    } catch (e) {
      submitError = userMessage(e);
    } finally {
      submitting = false;
    }
  }

  async function signInWithProvider(provider: "google" | "microsoft") {
    oauthError = null;
    oauthWaiting = provider;
    try {
      const hint = isValidEmail(email) ? email.trim() : undefined;
      const account = provider === "google"
        ? await api.addGoogleAccount(hint)
        : await api.addMicrosoftAccount(hint, microsoftKind);
      addedAccount = account;
      void mail.accountAdded(account);
    } catch (e) {
      // Cancelling is the user's own choice, so it is not reported as a failure.
      if (errorDetail(e) !== "cancelled") {
        oauthError = { provider, message: userMessage(e) };
      }
    } finally {
      oauthWaiting = null;
    }
  }

  async function reopenBrowserSignIn(provider: "google" | "microsoft") {
    await api.cancelSignIn().catch(() => {});
    await signInWithProvider(provider);
  }

  function cancelSignIn() {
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
    cancelDiscovery();
    if (oauthWaiting) cancelSignIn();
    onclose(addedAccount !== null);
  }

  const emailPlaceholder = $derived.by(() => {
    if (step === "icloud") return "you@icloud.com";
    if (step === "yahoo") return "you@yahoo.com";
    if (step === "gmail-password") return "you@gmail.com";
    return "you@example.com";
  });

  const passwordLabel = $derived(
    step === "icloud" || step === "yahoo" || step === "gmail-password"
      ? t("addAccount.appPasswordLabel")
      : t("common.password"),
  );
</script>

<Modal labelledby="{uid}-title" width="528px" onrequestclose={requestClose}>
  <div class="dialog">
    <header class="modal-header">
      {#if showBack}
        <button class="icon-btn" type="button" aria-label={t("addAccount.back")} onclick={goBack} disabled={busy}>
          <svg width="16" height="16" viewBox="0 0 16 16" fill="none" aria-hidden="true" focusable="false">
            <path d="M10 3.5 5.5 8 10 12.5" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" />
          </svg>
        </button>
      {/if}
      <div class="modal-title-group">
        {#if headerIcon}
          <ProviderIcon provider={headerIcon} size={22} />
        {/if}
        <h2 id="{uid}-title" bind:this={headingEl} tabindex="-1" class="modal-title">{headerTitle}</h2>
      </div>
      <button class="icon-btn" type="button" aria-label={t("common.close")} onclick={requestClose} disabled={submitting}>
        <Icon name="x" />
      </button>
    </header>

    <div class="modal-body" use:scrollEdge>
      {#if addedAccount}
        <div class="centered-state" role="status" aria-live="polite">
          <div class="state-badge success">
            <svg width="22" height="22" viewBox="0 0 16 16" fill="none" aria-hidden="true" focusable="false">
              <circle cx="8" cy="8" r="6.5" stroke="currentColor" stroke-width="1.5" />
              <path d="M5.3 8.1 7.1 9.9l3.6-3.8" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" />
            </svg>
          </div>
          <h3 class="state-heading">{t("addAccount.success.heading")}</h3>
          <div class="account-pill">
            <ProviderIcon provider={addedProviderIcon} size={20} />
            <span>{addedAccount.email}</span>
          </div>
          <p class="state-desc">{t("addAccount.success.desc", { provider: addedProviderLabel })}</p>
        </div>
      {:else if oauthWaiting}
        <div class="centered-state" role="status" aria-live="polite">
          <div class="state-badge waiting">
            <div class="spinner-ring" aria-hidden="true"></div>
            <ProviderIcon provider={oauthWaiting === "google" ? "gmail" : "outlook"} size={24} />
          </div>
          <h3 class="state-heading">{t("addAccount.waiting.title")}</h3>
          <p class="state-desc">
            {oauthWaiting === "google" ? t("addAccount.waiting.google") : t("addAccount.waiting.microsoft")}
          </p>
          <button type="button" class="text-link-btn centered-link" onclick={() => void reopenBrowserSignIn(oauthWaiting!)}>
            {oauthWaiting === "google" ? t("addAccount.waiting.reopenGoogle") : t("addAccount.waiting.reopenMicrosoft")}
          </button>
        </div>
      {:else if oauthError}
        <div class="status-inline danger" role="alert">
          <svg width="16" height="16" viewBox="0 0 16 16" fill="none" aria-hidden="true" focusable="false">
            <path d="M8 2.2 14.2 13H1.8L8 2.2Z" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round" />
            <path d="M8 6.2v3.3" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" />
            <circle cx="8" cy="11.3" r=".75" fill="currentColor" />
          </svg>
          <div>
            <strong>
              {oauthError.provider === "google" ? t("addAccount.signInError.googleTitle") : t("addAccount.signInError.microsoftTitle")}
            </strong>
            <div class="error-detail">{oauthError.message} {t("addAccount.signInError.nothingSaved")}</div>
          </div>
        </div>
        <p class="lead">
          {oauthError.provider === "google" ? t("addAccount.signInError.googleRecovery") : t("addAccount.signInError.microsoftRecovery")}
        </p>
        <button type="button" class="btn primary block" onclick={() => void signInWithProvider(oauthError!.provider)}>
          {oauthError.provider === "google" ? t("addAccount.signInError.retryGoogle") : t("addAccount.signInError.retryMicrosoft")}
        </button>
        {#if oauthError.provider === "google"}
          <button type="button" class="text-link-btn" onclick={() => openGmailAppPassword(true)}>
            {t("addAccount.signInError.useAppPassword")}
          </button>
        {/if}
      {:else if step === "pick"}
        <div class="provider-grid" role="group" aria-label={t("addAccount.step1.providersLabel")}>
          <button type="button" class="provider-tile" onclick={() => chooseProvider("gmail")}>
            <ProviderIcon provider="gmail" size={24} />
            <span class="provider-tile-text">
              <span class="provider-tile-name">{t("addAccount.provider.gmail")}</span>
              <span class="provider-tile-sub">
                {googleAvailable ? t("addAccount.provider.gmailSub") : t("addAccount.provider.gmailSubApp")}
              </span>
            </span>
            <span class="provider-tile-chevron"><Icon name="chevronRight" size={14} /></span>
          </button>

          {#if microsoftAvailable}
            <button type="button" class="provider-tile" onclick={() => chooseProvider("outlook")}>
              <ProviderIcon provider="outlook" size={24} />
              <span class="provider-tile-text">
                <span class="provider-tile-name">{t("addAccount.provider.outlook")}</span>
                <span class="provider-tile-sub">{t("addAccount.provider.outlookSub")}</span>
              </span>
              <span class="provider-tile-chevron"><Icon name="chevronRight" size={14} /></span>
            </button>
          {/if}

          <button type="button" class="provider-tile" onclick={() => chooseProvider("icloud")}>
            <ProviderIcon provider="icloud" size={24} />
            <span class="provider-tile-text">
              <span class="provider-tile-name">{t("addAccount.provider.icloud")}</span>
              <span class="provider-tile-sub">{t("addAccount.provider.icloudSub")}</span>
            </span>
            <span class="provider-tile-chevron"><Icon name="chevronRight" size={14} /></span>
          </button>

          <button type="button" class="provider-tile" onclick={() => chooseProvider("yahoo")}>
            <ProviderIcon provider="yahoo" size={24} />
            <span class="provider-tile-text">
              <span class="provider-tile-name">{t("addAccount.provider.yahoo")}</span>
              <span class="provider-tile-sub">{t("addAccount.provider.yahooSub")}</span>
            </span>
            <span class="provider-tile-chevron"><Icon name="chevronRight" size={14} /></span>
          </button>

          <button type="button" class="provider-tile full" onclick={() => chooseProvider("custom")}>
            <ProviderIcon provider="custom" size={24} />
            <span class="provider-tile-text">
              <span class="provider-tile-name">{t("addAccount.provider.custom")}</span>
              <span class="provider-tile-sub">{t("addAccount.provider.customSub")}</span>
            </span>
            <span class="provider-tile-chevron"><Icon name="chevronRight" size={14} /></span>
          </button>
        </div>

        <div class="reassurance-line">
          <Icon name="lock" size={13} />
          <span>{t("addAccount.step1.reassurance")}</span>
        </div>
      {:else if step === "gmail"}
        {@const [noticeIntro, ...noticeSteps] = t("addAccount.googleSignIn.unverifiedNotice").split("\n")}
        <p class="lead">{t("addAccount.googleSignIn.lead")}</p>
        <button type="button" class="btn primary block" onclick={() => void signInWithProvider("google")}>
          {t("addAccount.continueGoogle")}
        </button>

        <!-- Single removal point: Google unverified-app notice (temporary while Google reviews Mindy) -->
        <div class="notice-card">
          <div class="notice-summary">
            <div class="notice-summary-text">
              <Icon name="info" size={15} />
              <span>{t("addAccount.googleSignIn.unverifiedSummary")}</span>
            </div>
            <button
              type="button"
              class="disclosure-btn"
              aria-expanded={whyOpen}
              aria-controls="{uid}-why-panel"
              onclick={() => (whyOpen = !whyOpen)}
            >
              <span>{whyOpen ? t("addAccount.googleSignIn.hide") : t("addAccount.googleSignIn.why")}</span>
              <Icon name="chevronDown" size={14} />
            </button>
          </div>
          {#if whyOpen}
            <div class="disclosure-panel" id="{uid}-why-panel">
              <div>
                <p class="disclosure-lead">{noticeIntro}</p>
                <ol>
                  {#each noticeSteps as stepText, i (i)}
                    <li>{stepText}</li>
                  {/each}
                </ol>
              </div>
              <p>
                <strong>{t("addAccount.googleSignIn.permissionWhyTitle")}</strong>
                {t("addAccount.googleSignIn.permissionWhyBody")}
              </p>
              <p>
                <strong>{t("addAccount.googleSignIn.noServersTitle")}</strong>
                {t("addAccount.googleSignIn.noServersBody")}
                <button type="button" class="inline-link" onclick={() => void openExternal(PRIVACY_URL)}>
                  {t("addAccount.googleSignIn.privacyLink")}
                </button>
              </p>
              <div class="trust-actions">
                <button type="button" class="btn sm" onclick={() => void copyAiQuestion()}>
                  <svg width="14" height="14" viewBox="0 0 16 16" fill="none" aria-hidden="true" focusable="false">
                    <rect x="5.5" y="5.5" width="7.5" height="8.5" rx="1.5" stroke="currentColor" stroke-width="1.4" />
                    <path d="M3.5 10.5H3A1.5 1.5 0 0 1 1.5 9V3A1.5 1.5 0 0 1 3 1.5h6A1.5 1.5 0 0 1 10.5 3v.5" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" />
                  </svg>
                  {copiedQuestion ? t("addAccount.googleSignIn.copied") : t("addAccount.googleSignIn.copyQuestion")}
                </button>
                <button type="button" class="btn sm" onclick={() => void openExternal(REPO_URL)}>
                  <svg width="14" height="14" viewBox="0 0 16 16" fill="none" aria-hidden="true" focusable="false">
                    <path d="M6.5 3.5H4a1.5 1.5 0 0 0-1.5 1.5v7A1.5 1.5 0 0 0 4 13.5h7a1.5 1.5 0 0 0 1.5-1.5V9.5M9.5 2.5h4v4M13.2 2.8 7.5 8.5" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" />
                  </svg>
                  {t("addAccount.googleSignIn.viewCode")}
                </button>
              </div>
            </div>
          {/if}
        </div>

        <button type="button" class="text-link-btn" onclick={() => openGmailAppPassword(true)}>
          {t("addAccount.googleSignIn.preferAppPassword")}
        </button>
      {:else if step === "outlook"}
        {#if routedFromCustom}
          <div class="status-inline warn" role="status">
            <Icon name="info" size={15} />
            <span>{t("addAccount.microsoftRequiresSignIn")}</span>
          </div>
          {#if isValidEmail(email)}
            <div class="account-pill routed-email">
              <ProviderIcon provider="outlook" size={18} />
              <span>{email.trim()}</span>
            </div>
          {/if}
        {:else}
          <Segmented
            name="microsoft-kind"
            label={t("addAccount.microsoftKind.label")}
            value={microsoftKind}
            options={[
              { value: "personal", label: t("addAccount.microsoftKind.personal") },
              { value: "work", label: t("addAccount.microsoftKind.work") },
            ]}
            onchange={(v) => (microsoftKind = v)}
          />
        {/if}
        <p class="lead">
          {microsoftKind === "work" ? t("addAccount.microsoftSignIn.workLead") : t("addAccount.microsoftSignIn.lead")}
        </p>
        <button type="button" class="btn primary block" onclick={() => void signInWithProvider("microsoft")}>
          {t("addAccount.continueMicrosoft")}
        </button>
        <p class="hint">{t("addAccount.microsoftSignIn.privacy")}</p>
      {:else}
        <form id="{uid}-form" novalidate onsubmit={submit}>
          <div class="field">
            <label for="acc-email">{t("addAccount.email")}</label>
            <input
              id="acc-email"
              class="input"
              type="email"
              bind:value={email}
              oninput={onEmailInput}
              onblur={onEmailBlur}
              placeholder={emailPlaceholder}
              autocomplete="email"
              spellcheck="false"
              aria-invalid={attempted && !!errors.email}
              aria-describedby={attempted && errors.email ? "acc-email-err" : undefined}
              disabled={busy}
            />
            {#if attempted && errors.email}
              <span id="acc-email-err" class="field-error"><Icon name="alert" size={14} />{errors.email}</span>
            {/if}
          </div>

          {#if step === "custom"}
            {#if discoverState === "detecting"}
              <div class="status-inline info" role="status" aria-live="polite">
                <span class="spinner"></span>
                <span>{t("addAccount.detecting")}</span>
              </div>
            {:else if discoverState === "found"}
              <div class="status-inline ok" role="status" aria-live="polite">
                <svg width="16" height="16" viewBox="0 0 16 16" fill="none" aria-hidden="true" focusable="false">
                  <circle cx="8" cy="8" r="6.5" stroke="currentColor" stroke-width="1.5" />
                  <path d="M5.3 8.1 7.1 9.9l3.6-3.8" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" />
                </svg>
                <span>{t("addAccount.detected", { domain: discoverDomain })}</span>
              </div>
            {:else if discoverState === "failed"}
              <div class="status-inline warn" role="status" aria-live="polite">
                <svg width="16" height="16" viewBox="0 0 16 16" fill="none" aria-hidden="true" focusable="false">
                  <path d="M8 2.2 14.2 13H1.8L8 2.2Z" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round" />
                  <path d="M8 6.2v3.3" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" />
                  <circle cx="8" cy="11.3" r=".75" fill="currentColor" />
                </svg>
                <span>{t("addAccount.detectFailed")}</span>
              </div>
            {/if}

            {#if microsoftAccount}
              <div class="status-inline warn" role="status">
                <Icon name="alert" size={15} />
                <div>
                  {#if microsoftAvailable}
                    <span>{t("addAccount.microsoftRequiresSignIn")}</span>
                    <button type="button" class="inline-link" onclick={() => void routeMicrosoftFromCustomIfReady()}>
                      {t("addAccount.continueMicrosoft")}
                    </button>
                  {:else}
                    <span>{t("addAccount.microsoftUnavailable")}</span>
                  {/if}
                </div>
              </div>
            {/if}
          {/if}

          <div class="field">
            <label for="acc-password">{passwordLabel}</label>
            <div class="input-wrap">
              <input
                id="acc-password"
                class="input with-eye"
                type={showPassword ? "text" : "password"}
                bind:value={password}
                placeholder={step === "custom" ? t("addAccount.passwordPlaceholder") : undefined}
                autocomplete="current-password"
                aria-invalid={attempted && !!errors.password}
                aria-describedby="acc-password-hint"
                disabled={busy}
              />
              <button
                type="button"
                class="eye-btn"
                aria-label={showPassword ? t("addAccount.hidePassword") : t("addAccount.showPassword")}
                onclick={() => (showPassword = !showPassword)}
                disabled={busy}
              >
                {#if showPassword}
                  <svg width="15" height="15" viewBox="0 0 16 16" fill="none" aria-hidden="true" focusable="false">
                    <path d="M2 2l12 12M6.7 6.7a1.8 1.8 0 0 0 2.6 2.6M4.3 4.5C2.8 5.6 1.8 8 1.8 8s2.3 4.2 6.2 4.2c1.4 0 2.6-.5 3.6-1.2M7 3.9c.3-.1.7-.1 1-.1 3.9 0 6.2 4.2 6.2 4.2s-.7 1.3-1.8 2.4" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" />
                  </svg>
                {:else}
                  <svg width="15" height="15" viewBox="0 0 16 16" fill="none" aria-hidden="true" focusable="false">
                    <path d="M1.8 8s2.3-4.2 6.2-4.2S14.2 8 14.2 8s-2.3 4.2-6.2 4.2S1.8 8 1.8 8Z" stroke="currentColor" stroke-width="1.4" />
                    <circle cx="8" cy="8" r="1.8" stroke="currentColor" stroke-width="1.4" />
                  </svg>
                {/if}
              </button>
            </div>
            {#if attempted && errors.password}
              <span class="field-error"><Icon name="alert" size={14} />{errors.password}</span>
            {/if}
            <span id="acc-password-hint" class="hint">{t("addAccount.passwordKeychainHint")}</span>
          </div>

          {#if preset.appPassword}
            {@const help = preset.appPassword}
            {#if help.prerequisite}
              {@const prereq = help.prerequisite}
              <p class="hint prerequisite">
                {t(prereq.textKey)}
                <button type="button" class="inline-link" onclick={() => void openExternal(prereq.url)}>
                  {t(prereq.linkLabelKey)}
                </button>
              </p>
            {/if}
            <details class="compact-details">
              <summary>
                <span>{t("addAccount.appPasswordHow")}</span>
                <Icon name="chevronDown" size={14} />
              </summary>
              <div class="details-body">
                <p>{t(help.introKey)}</p>
                <ol>
                  {#each help.steps as helpStep, i (i)}
                    <li>{t(helpStep.textKey)}</li>
                  {/each}
                </ol>
                <button type="button" class="inline-link help-link" onclick={() => void openExternal(help.url)}>
                  {t("addAccount.appPasswordLink", { site: help.site })}
                </button>
              </div>
            </details>
          {/if}

          <div class="field">
            <label for="acc-name">
              {t("addAccount.displayNameOptional")}
              <span class="optional">{t("addAccount.optionalTag")}</span>
            </label>
            <input
              id="acc-name"
              class="input"
              bind:value={displayName}
              placeholder={t("addAccount.displayNamePlaceholder")}
              autocomplete="name"
              disabled={busy}
            />
          </div>

          {#if step === "custom"}
            <details class="compact-details" bind:open={advanced}>
              <summary>
                <span>{discoverState === "failed" ? t("addAccount.serverSettings") : t("addAccount.advancedOptions")}</span>
                <Icon name="chevronDown" size={14} />
              </summary>
              <div class="details-body">
                {#if discoverState === "found"}
                  <p class="hint">{t("addAccount.autoFilledNote")}</p>
                {/if}
                <div class="field">
                  <label for="acc-user">{t("addAccount.username")}</label>
                  <input
                    id="acc-user"
                    class="input"
                    bind:value={username}
                    oninput={() => touch("username")}
                    placeholder={t("addAccount.usernamePlaceholder")}
                    spellcheck="false"
                    disabled={busy}
                  />
                </div>
                <div class="server-grid">
                  <div class="field">
                    <label for="imap-host">{t("addAccount.imapServer")}</label>
                    <input
                      id="imap-host"
                      class="input"
                      bind:value={imapHost}
                      oninput={() => touch("imapHost")}
                      placeholder="imap.example.com"
                      spellcheck="false"
                      aria-invalid={attempted && !!errors.imapHost}
                      disabled={busy}
                    />
                    {#if attempted && errors.imapHost}<span class="field-error">{errors.imapHost}</span>{/if}
                  </div>
                  <div class="field">
                    <label for="imap-port">{t("addAccount.portAndSecurity")}</label>
                    <div class="port-sec">
                      <input
                        id="imap-port"
                        class="input num"
                        type="number"
                        min="1"
                        max="65535"
                        bind:value={imapPort}
                        oninput={() => touch("imapPort")}
                        aria-invalid={attempted && !!errors.imapPort}
                        disabled={busy}
                      />
                      <ThemedSelect
                        id="imap-sec"
                        variant="field"
                        label={t("addAccount.imapSecurity")}
                        value={imapSecurity}
                        options={SECURITY_OPTIONS}
                        disabled={busy}
                        onchange={(v) => { touch("imapSecurity"); imapSecurity = v as Security; }}
                      />
                    </div>
                    {#if attempted && errors.imapPort}<span class="field-error">{errors.imapPort}</span>{/if}
                  </div>
                  <div class="field">
                    <label for="smtp-host">{t("addAccount.smtpServer")}</label>
                    <input
                      id="smtp-host"
                      class="input"
                      bind:value={smtpHost}
                      oninput={() => touch("smtpHost")}
                      placeholder="smtp.example.com"
                      spellcheck="false"
                      aria-invalid={attempted && !!errors.smtpHost}
                      disabled={busy}
                    />
                    {#if attempted && errors.smtpHost}<span class="field-error">{errors.smtpHost}</span>{/if}
                  </div>
                  <div class="field">
                    <label for="smtp-port">{t("addAccount.portAndSecurity")}</label>
                    <div class="port-sec">
                      <input
                        id="smtp-port"
                        class="input num"
                        type="number"
                        min="1"
                        max="65535"
                        bind:value={smtpPort}
                        oninput={() => touch("smtpPort")}
                        aria-invalid={attempted && !!errors.smtpPort}
                        disabled={busy}
                      />
                      <ThemedSelect
                        id="smtp-sec"
                        variant="field"
                        label={t("addAccount.smtpSecurity")}
                        value={smtpSecurity}
                        options={SECURITY_OPTIONS}
                        disabled={busy}
                        onchange={(v) => { touch("smtpSecurity"); smtpSecurity = v as Security; }}
                      />
                    </div>
                    {#if attempted && errors.smtpPort}<span class="field-error">{errors.smtpPort}</span>{/if}
                  </div>
                </div>
              </div>
            </details>
          {/if}

          {#if submitError}
            <div class="status-inline danger" role="alert">
              <Icon name="alert" size={15} />
              <span>{submitError}</span>
            </div>
          {/if}
        </form>
      {/if}
    </div>

    <footer class="modal-footer">
      {#if addedAccount}
        <button class="btn primary" type="button" onclick={requestClose}>{t("addAccount.success.goToInbox")}</button>
      {:else if oauthWaiting}
        <button class="btn" type="button" onclick={cancelSignIn}>{t("common.cancel")}</button>
      {:else}
        <button class="btn" type="button" onclick={requestClose} disabled={submitting}>{t("common.cancel")}</button>
        {#if isPasswordStep}
          <button class="btn primary" type="submit" form="{uid}-form" disabled={busy || lookupPending || microsoftAccount}>
            {#if submitting}
              <span class="spinner"></span> {t("addAccount.connecting")}
            {:else}
              {t("common.addAccount")}
            {/if}
          </button>
        {/if}
      {/if}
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
  .modal-header {
    flex: none;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 16px 20px 14px;
    border-bottom: 1px solid var(--border-subtle);
  }
  .modal-title-group {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .modal-title {
    margin: 0;
    font-family: var(--font-display);
    font-size: 17px;
    font-weight: 600;
    line-height: 1.25;
    color: var(--text-primary);
  }
  .modal-title:focus {
    outline: none;
  }
  .modal-body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 18px 20px 20px;
    display: flex;
    flex-direction: column;
    gap: 14px;
    --scroll-fade-bg: var(--surface-overlay);
    --scroll-fade-inset-x: 20px;
  }
  .modal-footer {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
    padding: 12px 20px 14px;
    border-top: 1px solid var(--border-subtle);
    background: var(--surface-overlay);
  }

  .lead {
    margin: 0;
    font-size: 14px;
    color: var(--text-secondary);
    line-height: 1.5;
  }
  .hint {
    margin: 0;
    font-size: 12px;
    color: var(--text-secondary);
    line-height: 1.45;
  }
  .reassurance-line {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--text-secondary);
    padding-top: 2px;
  }

  .btn.block {
    width: 100%;
    min-height: 40px;
    font-size: 14px;
  }
  .btn.sm {
    min-height: 30px;
    padding: 5px 10px;
    font-size: 12px;
  }

  .text-link-btn {
    background: none;
    border: 0;
    padding: 4px 2px;
    color: var(--text-link);
    font-family: inherit;
    font-size: 13px;
    font-weight: 500;
    cursor: pointer;
    text-decoration: underline;
    text-underline-offset: 2px;
    align-self: flex-start;
  }
  .text-link-btn.centered-link {
    align-self: center;
  }
  .text-link-btn:hover {
    color: var(--action-primary-hover);
  }
  .inline-link {
    background: none;
    border: 0;
    padding: 0;
    color: var(--text-link);
    font: inherit;
    font-weight: 500;
    text-decoration: underline;
    text-underline-offset: 2px;
    cursor: pointer;
  }
  .inline-link:hover {
    color: var(--action-primary-hover);
  }

  .provider-grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
  }
  .provider-tile {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px;
    min-height: 62px;
    border: 1px solid var(--border-default);
    border-radius: var(--radius-md);
    background: var(--surface-base);
    color: var(--text-primary);
    text-align: left;
    cursor: pointer;
    font-family: inherit;
    transition:
      border-color var(--dur-fast) var(--ease),
      background-color var(--dur-fast) var(--ease);
  }
  .provider-tile:hover {
    border-color: var(--selection-edge);
    background: var(--surface-subtle);
  }
  .provider-tile:focus-visible,
  .disclosure-btn:focus-visible,
  .text-link-btn:focus-visible,
  .inline-link:focus-visible,
  .eye-btn:focus-visible,
  .compact-details summary:focus-visible {
    outline: 2px solid var(--border-focus);
    outline-offset: 2px;
  }
  .provider-tile.full {
    grid-column: span 2;
  }
  .provider-tile-text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .provider-tile-name {
    font-size: 14px;
    font-weight: 600;
    color: var(--text-primary);
  }
  .provider-tile-sub {
    font-size: 12px;
    color: var(--text-secondary);
  }
  .provider-tile-chevron {
    color: var(--text-secondary);
    flex: none;
  }

  .notice-card {
    border: 1px solid var(--border-default);
    border-radius: var(--radius-md);
    background: var(--surface-subtle);
    padding: 11px 13px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .notice-summary {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 10px;
  }
  .notice-summary-text {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    font-size: 13px;
    color: var(--text-primary);
    line-height: 1.4;
  }
  .notice-summary-text :global(svg) {
    flex: none;
    margin-top: 2px;
    color: var(--text-secondary);
  }
  .disclosure-btn {
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    border: 1px solid var(--border-default);
    border-radius: var(--radius-sm);
    padding: 3px 8px;
    background: var(--surface-base);
    color: var(--text-link);
    font-family: inherit;
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    white-space: nowrap;
  }
  .disclosure-btn:hover {
    border-color: var(--border-strong);
  }
  .disclosure-panel {
    border-top: 1px solid var(--border-default);
    padding-top: 10px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    font-size: 13px;
    color: var(--text-secondary);
    line-height: 1.48;
  }
  .disclosure-lead {
    margin: 0 0 6px;
    color: var(--text-primary);
    font-weight: 500;
  }
  .disclosure-panel ol {
    margin: 0;
    padding-left: 18px;
    display: grid;
    gap: 4px;
    color: var(--text-primary);
  }
  .disclosure-panel p {
    margin: 0;
  }
  .trust-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    padding-top: 2px;
  }

  form {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }
  .field label {
    font-size: 13px;
    font-weight: 500;
    color: var(--text-primary);
  }
  .optional {
    font-weight: 400;
    color: var(--text-secondary);
  }
  .input-wrap {
    position: relative;
    display: flex;
    align-items: center;
  }
  .input.with-eye {
    padding-right: 36px;
  }
  .eye-btn {
    position: absolute;
    right: 4px;
    width: 28px;
    height: 28px;
    display: grid;
    place-items: center;
    border: 0;
    background: transparent;
    color: var(--text-secondary);
    border-radius: var(--radius-sm);
    cursor: pointer;
  }
  .eye-btn:hover {
    background: var(--action-quiet-hover);
    color: var(--text-primary);
  }

  .status-inline {
    display: flex;
    align-items: center;
    gap: 7px;
    font-size: 12px;
    font-weight: 500;
    padding: 7px 10px;
    border-radius: var(--radius-sm);
  }
  .status-inline.info {
    background: var(--status-info-bg);
    border: 1px solid var(--status-info-border);
    color: var(--status-info);
  }
  .status-inline.ok {
    background: var(--status-success-bg);
    border: 1px solid var(--status-success-border);
    color: var(--status-success);
  }
  .status-inline.warn {
    background: var(--status-warning-bg);
    border: 1px solid color-mix(in srgb, var(--status-warning) 35%, transparent);
    color: var(--status-warning);
  }
  .status-inline.danger {
    background: var(--status-danger-bg);
    border: 1px solid var(--status-danger-border);
    color: var(--status-danger);
    align-items: flex-start;
    padding: 10px 12px;
    font-size: 13px;
  }
  .error-detail {
    margin-top: 3px;
    font-weight: 400;
  }

  .compact-details {
    border: 1px solid var(--border-default);
    border-radius: var(--radius-md);
    background: var(--surface-subtle);
  }
  .compact-details summary {
    list-style: none;
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 9px 12px;
    font-size: 13px;
    font-weight: 500;
    color: var(--text-primary);
    cursor: pointer;
    border-radius: var(--radius-md);
  }
  .compact-details summary::-webkit-details-marker {
    display: none;
  }
  .compact-details summary:hover {
    background: var(--action-quiet-hover);
  }
  .details-body {
    border-top: 1px solid var(--border-default);
    padding: 10px 12px 12px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    font-size: 12.5px;
    color: var(--text-secondary);
  }
  .details-body p {
    margin: 0;
  }
  .details-body ol {
    margin: 0;
    padding-left: 18px;
    display: grid;
    gap: 4px;
    color: var(--text-primary);
  }
  .help-link {
    align-self: flex-start;
  }
  .prerequisite {
    margin: 0;
  }

  .server-grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
  }
  .port-sec {
    display: grid;
    grid-template-columns: 74px 1fr;
    gap: 6px;
  }

  .centered-state {
    padding: 14px 6px 8px;
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: 10px;
  }
  .state-badge {
    width: 48px;
    height: 48px;
    border-radius: 50%;
    display: grid;
    place-items: center;
  }
  .state-badge.waiting {
    background: var(--surface-subtle);
    border: 1px solid var(--border-default);
    position: relative;
  }
  .spinner-ring {
    position: absolute;
    inset: -3px;
    border-radius: 50%;
    border: 2px solid transparent;
    border-top-color: var(--action-primary);
    animation: spin 0.9s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .spinner-ring {
      animation: none;
      border-color: var(--action-primary);
      opacity: 0.5;
    }
  }
  .state-badge.success {
    background: var(--status-success-bg);
    border: 1px solid var(--status-success-border);
    color: var(--status-success);
  }
  .state-heading {
    margin: 0;
    font-size: 16px;
    font-weight: 600;
    color: var(--text-primary);
  }
  .state-desc {
    margin: 0;
    font-size: 13.5px;
    color: var(--text-secondary);
    max-width: 38ch;
    line-height: 1.5;
  }
  .account-pill {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    padding: 8px 14px;
    border: 1px solid var(--border-default);
    border-radius: var(--radius-md);
    background: var(--surface-subtle);
    font-size: 13.5px;
    font-weight: 500;
  }
  .routed-email {
    align-self: flex-start;
  }
</style>
