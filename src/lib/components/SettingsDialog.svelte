<script lang="ts">
  import { t, type MessageKey } from "#lib/i18n";
  import { scrollEdge } from "#lib/actions/scroll-edge";
  import { SETTINGS_CATEGORIES, getLastCategory, moveCategory, setLastCategory, subscribeCategory, type SettingsCategory } from "#lib/settings-nav";
  import { onMount, tick } from "svelte";
  import ThemedSelect from "./ThemedSelect.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";
  import AddOnReplySettings from "./AddOnReplySettings.svelte";
  import AttachmentCheckSettings from "./AttachmentCheckSettings.svelte";
  import PhoneCountrySettings from "./PhoneCountrySettings.svelte";
  import SignaturesSettings from "./SignaturesSettings.svelte";
  import IdentitiesSettings from "./IdentitiesSettings.svelte";
  import UpdateSettings from "./UpdateSettings.svelte";
  import GeneralSettings from "./GeneralSettings.svelte";
  import ReadingSettings from "./ReadingSettings.svelte";
  import AppearanceSettings from "./AppearanceSettings.svelte";
  import NotificationSettings from "./NotificationSettings.svelte";
  import AboutSettings from "./AboutSettings.svelte";
  import PrivacySettings from "./PrivacySettings.svelte";
  import RulesSettings from "./RulesSettings.svelte";
  import AccountsSettings from "./AccountsSettings.svelte";

  /** Optional category to open; otherwise the last one used this session. */
  const uid = $props.id();
  let { onclose, category: initial }: { onclose: () => void; category?: SettingsCategory } = $props();

  // svelte-ignore state_referenced_locally -- the prop only seeds the initial category
  let current = $state<SettingsCategory>(setLastCategory(initial ?? getLastCategory()));

  const META: Record<SettingsCategory, { icon: string; titleKey: MessageKey; descKey: MessageKey }> = {
    accounts: { icon: "user", titleKey: "settings.cat.accounts", descKey: "settings.cat.accountsDesc" },
    general: { icon: "settings", titleKey: "settings.cat.general", descKey: "settings.cat.generalDesc" },
    appearance: { icon: "palette", titleKey: "settings.cat.appearance", descKey: "settings.cat.appearanceDesc" },
    reading: { icon: "mail", titleKey: "settings.cat.reading", descKey: "settings.cat.readingDesc" },
    notifications: { icon: "bell", titleKey: "settings.cat.notifications", descKey: "settings.cat.notificationsDesc" },
    composing: { icon: "compose", titleKey: "settings.cat.composing", descKey: "settings.cat.composingDesc" },
    rules: { icon: "move", titleKey: "settings.cat.rules", descKey: "settings.cat.rulesDesc" },
    privacy: { icon: "lock", titleKey: "settings.cat.privacy", descKey: "settings.cat.privacyDesc" },
    updates: { icon: "download", titleKey: "settings.cat.updates", descKey: "settings.cat.updatesDesc" },
    about: { icon: "info", titleKey: "settings.cat.about", descKey: "settings.cat.aboutDesc" },
  };

  function select(next: SettingsCategory) {
    current = setLastCategory(next);
  }

  onMount(() => subscribeCategory((next) => { current = next; }));

  async function onnavkeydown(e: KeyboardEvent) {
    const next = moveCategory(current, e.key);
    if (!next) return;
    e.preventDefault();
    select(next);
    await tick();
    document.getElementById(`settings-tab-${next}`)?.focus();
  }
</script>

<Modal labelledby="{uid}-title" width="880px" onrequestclose={onclose}>
  <div class="dialog">
    <header>
      <h2 id="{uid}-title">{t("sidebar.settings")}</h2>
      <button class="icon-btn" type="button" aria-label={t("common.close")} onclick={onclose}><Icon name="x" /></button>
    </header>
    <div class="layout">
      <ThemedSelect class="compact-nav" variant="field" label={t("settings.category")} value={current} options={SETTINGS_CATEGORIES.map((c) => ({ value: c, label: t(META[c].titleKey) }))} onchange={(v) => select(v as SettingsCategory)} />
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -- the nav only adds arrow-key movement between its real buttons -->
      <nav class="nav" aria-label={t("settings.categories")} onkeydown={onnavkeydown} use:scrollEdge>
        {#each SETTINGS_CATEGORIES as c (c)}
          <button
            type="button"
            id={`settings-tab-${c}`}
            class={["item", current === c && "active"]}
            aria-current={current === c ? "page" : undefined}
            tabindex={current === c ? 0 : -1}
            onclick={() => select(c)}
          >
            <Icon name={META[c].icon} size={16} />
            <span>{t(META[c].titleKey)}</span>
          </button>
        {/each}
      </nav>
      <main class="pane" aria-labelledby="settings-pane-title" use:scrollEdge>
        <h3 id="settings-pane-title">{t(META[current].titleKey)}</h3>
        <p class="desc">{t(META[current].descKey)}</p>
        {#if current === "accounts"}
          <AccountsSettings />
        {:else if current === "general"}
          <GeneralSettings />
        {:else if current === "appearance"}
          <AppearanceSettings />
        {:else if current === "reading"}
          <ReadingSettings />
        {:else if current === "notifications"}
          <NotificationSettings />
        {:else if current === "composing"}
          <div class="stack">
            <AttachmentCheckSettings />
            <SignaturesSettings />
            <IdentitiesSettings />
            <PhoneCountrySettings />
            <AddOnReplySettings />
          </div>
        {:else if current === "rules"}
          <RulesSettings />
        {:else if current === "privacy"}
          <PrivacySettings />
        {:else if current === "updates"}
          <UpdateSettings />
        {:else}
          <AboutSettings />
        {/if}
      </main>
    </div>
  </div>
</Modal>

<style>
  .dialog {
    display: flex;
    flex-direction: column;
    height: min(620px, calc(100vh - var(--window-clip-bottom, 0px) - 48px));
  }
  header {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: var(--space-3) var(--space-3) var(--space-3) var(--space-5);
    border-bottom: 1px solid var(--border-subtle);
  }
  h2 {
    margin: 0;
    font-size: var(--text-lg);
    font-weight: 600;
  }
  .layout {
    flex: 1;
    min-height: 0;
    display: grid;
    /* Wide enough for the longest label ("Privacidad y seguridad" in Spanish, bold when active) so nav items never wrap. */
    grid-template-columns: 248px 1fr;
  }
  .layout :global(.compact-nav) {
    display: none;
  }
  .nav {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: var(--space-3);
    margin-bottom: var(--radius-lg);
    overflow-y: auto;
    border-right: 1px solid var(--border-subtle);
    background: var(--surface-sunken, var(--surface-base));
    --scroll-fade-bg: var(--surface-sunken, var(--surface-base));
    --scroll-fade-inset-x: var(--space-3);
  }
  .item {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: 8px var(--space-3);
    border: 0;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--text-primary);
    text-align: left;
    cursor: pointer;
  }
  .item:hover {
    background: var(--selection-rest);
  }
  .item.active {
    background: var(--selection-rest);
    font-weight: 600;
    box-shadow: inset 3px 0 0 var(--selection-edge);
  }
  .item:focus-visible {
    outline: 2px solid var(--border-focus);
    outline-offset: -2px;
  }
  .pane {
    overflow-y: auto;
    margin-bottom: var(--radius-lg);
    padding: var(--space-4) var(--space-5) 0;
    --scroll-fade-bg: var(--surface-overlay);
    --scroll-fade-inset-x: var(--space-5);
  }
  .pane h3 {
    margin: 0;
    font-size: var(--text-lg);
    font-weight: 600;
  }
  .desc {
    margin: 2px 0 var(--space-4);
    color: var(--text-secondary);
  }
  .stack {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }
  @media (max-width: 640px) {
    .layout {
      grid-template-columns: 1fr;
      grid-template-rows: auto 1fr;
    }
    .nav {
      display: none;
    }
    .layout :global(.compact-nav) {
      display: flex;
      margin: var(--space-3) var(--space-4) 0;
    }
    .pane {
      padding: var(--space-3) var(--space-4) var(--space-4);
    }
  }
</style>
