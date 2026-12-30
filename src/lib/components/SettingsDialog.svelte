<script lang="ts">
  import { t, type MessageKey } from "#lib/i18n";
  import { scrollEdge } from "#lib/actions/scroll-edge";
  import { SETTINGS_CATEGORIES, SETTINGS_GROUPS, getLastCategory, moveCategory, setLastCategory, subscribeCategory, type SettingsCategory, type SettingsGroup } from "#lib/settings-nav";
  import { onMount, tick } from "svelte";
  import ThemedSelect from "./ThemedSelect.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";
  import AddOnReplySettings from "./AddOnReplySettings.svelte";
  import AttachmentCheckSettings from "./AttachmentCheckSettings.svelte";
  import PhoneCountrySettings from "./PhoneCountrySettings.svelte";
  import SignaturesSettings from "./SignaturesSettings.svelte";
  import IdentitiesSettings from "./IdentitiesSettings.svelte";
  import GeneralSettings from "./GeneralSettings.svelte";
  import ReadingSettings from "./ReadingSettings.svelte";
  import AppearanceSettings from "./AppearanceSettings.svelte";
  import NotificationSettings from "./NotificationSettings.svelte";
  import AboutSettings from "./AboutSettings.svelte";
  import PrivacySettings from "./PrivacySettings.svelte";
  import RulesSettings from "./RulesSettings.svelte";
  import AccountsSettings from "./AccountsSettings.svelte";
  import Card from "./settings/Card.svelte";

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
    signatures: { icon: "card", titleKey: "settings.cat.signatures", descKey: "settings.cat.signaturesDesc" },
    composing: { icon: "compose", titleKey: "settings.cat.composing", descKey: "settings.cat.composingDesc" },
    rules: { icon: "move", titleKey: "settings.cat.rules", descKey: "settings.cat.rulesDesc" },
    privacy: { icon: "lock", titleKey: "settings.cat.privacy", descKey: "settings.cat.privacyDesc" },
    about: { icon: "info", titleKey: "settings.cat.about", descKey: "settings.cat.aboutDesc" },
  };

  const GROUP_KEYS: Record<SettingsGroup, MessageKey> = {
    mail: "settings.group.mail",
    app: "settings.group.app",
    system: "settings.group.system",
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
    <div class="layout">
      <aside class="sidebar-col">
        <div class="sidebar-head">
          <h2 id="{uid}-title">{t("sidebar.settings")}</h2>
        </div>
        <ThemedSelect class="compact-nav" variant="field" label={t("settings.category")} value={current} options={SETTINGS_CATEGORIES.map((c) => ({ value: c, label: t(META[c].titleKey) }))} onchange={(v) => select(v as SettingsCategory)} />
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -- the nav only adds arrow-key movement between its real buttons -->
        <nav class="nav" aria-label={t("settings.categories")} onkeydown={onnavkeydown} use:scrollEdge>
          {#each SETTINGS_GROUPS as group (group.id)}
            <div class="group" role="group" aria-labelledby={`settings-group-${group.id}`}>
              <span class="group-title" id={`settings-group-${group.id}`}>{t(GROUP_KEYS[group.id])}</span>
              {#each group.categories as c (c)}
                <button
                  type="button"
                  id={`settings-tab-${c}`}
                  class={["item", current === c && "active"]}
                  aria-current={current === c ? "page" : undefined}
                  tabindex={current === c ? 0 : -1}
                  onclick={() => select(c)}
                >
                  <span class="item-ico" aria-hidden="true"><Icon name={META[c].icon} size={16} /></span>
                  <span>{t(META[c].titleKey)}</span>
                </button>
              {/each}
            </div>
          {/each}
        </nav>
      </aside>
      <div class="content-col">
        <header class="pane-head">
          <div class="pane-titles">
            <h3 id="settings-pane-title">{t(META[current].titleKey)}</h3>
            <p class="desc">{t(META[current].descKey)}</p>
          </div>
          <button class="icon-btn close-btn" type="button" aria-label={t("common.close")} onclick={onclose}><Icon name="x" size={16} /></button>
        </header>
        <main class="pane" aria-labelledby="settings-pane-title" use:scrollEdge>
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
            <Card>
              <AttachmentCheckSettings />
              <AddOnReplySettings />
              <PhoneCountrySettings />
            </Card>
          {:else if current === "signatures"}
            <SignaturesSettings />
            <IdentitiesSettings />
          {:else if current === "rules"}
            <RulesSettings />
          {:else if current === "privacy"}
            <PrivacySettings />
          {:else}
            <AboutSettings />
          {/if}
        </main>
      </div>
    </div>
  </div>
</Modal>

<style>
  .dialog {
    display: flex;
    flex-direction: column;
    height: min(720px, calc(100vh - var(--window-clip-bottom, 0px) - 48px));
  }
  .layout {
    flex: 1;
    min-height: 0;
    display: grid;
    /* Wide enough for the longest label ("Privacidad y seguridad" in Spanish, bold when active) so nav items never wrap. */
    grid-template-columns: 244px 1fr;
  }
  .sidebar-col {
    display: flex;
    flex-direction: column;
    min-height: 0;
    border-right: 1px solid var(--border-subtle);
    background: var(--surface-subtle);
  }
  .sidebar-head {
    flex: none;
    padding: 20px 18px 12px;
  }
  .sidebar-head h2 {
    margin: 0;
    font-size: var(--text-lg);
    font-weight: 600;
    letter-spacing: -0.01em;
    color: var(--text-primary);
  }
  .layout :global(.compact-nav) {
    display: none;
  }
  .nav {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    padding: 2px 10px 14px;
    overflow-y: auto;
    --scroll-fade-bg: var(--surface-subtle);
    --scroll-fade-inset-x: 10px;
  }
  .group {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .group-title {
    padding: 0 10px 4px;
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }
  .item {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 10px;
    border: 0;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--text-secondary);
    font-weight: 500;
    text-align: left;
    cursor: pointer;
    transition:
      background-color var(--dur-fast) var(--ease),
      color var(--dur-fast) var(--ease);
  }
  .item-ico {
    display: grid;
    place-items: center;
    flex: none;
    color: var(--text-secondary);
    transition: color var(--dur-fast) var(--ease);
  }
  .item:hover {
    background: var(--action-quiet-hover);
    color: var(--text-primary);
  }
  .item:hover .item-ico {
    color: var(--text-primary);
  }
  .item.active {
    background: var(--selection-rest);
    color: var(--text-primary);
    font-weight: 600;
  }
  .item.active .item-ico {
    color: var(--action-primary);
  }
  .item:focus-visible {
    outline: 2px solid var(--border-focus);
    outline-offset: -2px;
  }
  .content-col {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    background: var(--surface-overlay);
  }
  .pane-head {
    flex: none;
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-4);
    padding: 20px 20px 16px 28px;
    border-bottom: 1px solid var(--border-subtle);
  }
  .pane-titles {
    min-width: 0;
  }
  .pane-head h3 {
    margin: 0;
    font-size: var(--text-lg);
    font-weight: 600;
    letter-spacing: -0.01em;
    color: var(--text-primary);
  }
  .desc {
    margin: 3px 0 0;
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }
  .close-btn {
    flex: none;
    margin-top: -2px;
  }
  .pane {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 20px 28px 24px;
    --scroll-fade-bg: var(--surface-overlay);
    --scroll-fade-inset-x: 28px;
  }
  /* One height for every control of a section. */
  .pane :global(.themed-select.field),
  .pane :global(.input) {
    min-height: 32px;
  }
  .pane :global(.themed-select.field) {
    padding-block: 5px;
  }
  @media (max-width: 640px) {
    .layout {
      grid-template-columns: 1fr;
      grid-template-rows: auto 1fr;
    }
    .sidebar-col {
      border-right: 0;
      border-bottom: 1px solid var(--border-subtle);
      padding-bottom: var(--space-3);
    }
    .sidebar-head {
      padding: 16px 16px 10px;
    }
    .nav {
      display: none;
    }
    .layout :global(.compact-nav) {
      display: flex;
      width: auto;
      margin: 0 var(--space-4);
    }
    .pane-head {
      padding: 14px 16px 12px;
    }
    .pane {
      padding: 16px;
      --scroll-fade-inset-x: 16px;
    }
  }
</style>
