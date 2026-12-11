<script lang="ts">
  import { tr, currentLocale, setLocale } from "#lib/locale.svelte";
  import { SETTINGS_CATEGORIES, getLastCategory, moveCategory, setLastCategory, type SettingsCategory } from "#lib/settings-nav";
  import { tick } from "svelte";
  import ThemedSelect from "./ThemedSelect.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";
  import Card from "./settings/Card.svelte";
  import Row from "./settings/Row.svelte";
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
  let { onclose, category: initial }: { onclose: () => void; category?: SettingsCategory } = $props();

  const LOCALE_OPTIONS = [
    { value: "es-419", label: "Español (Latinoamérica)" },
    { value: "en", label: "English" },
  ];

  // svelte-ignore state_referenced_locally -- the prop only seeds the initial category
  let current = $state<SettingsCategory>(setLastCategory(initial ?? getLastCategory()));

  const META: Record<SettingsCategory, { icon: string; title: () => string; desc: () => string }> = {
    accounts: { icon: "globe", title: () => tr("Accounts", "Cuentas"), desc: () => tr("Edit, reorder, add or remove your mail accounts.", "Edita, ordena, agrega o elimina tus cuentas de correo.") },
    general: { icon: "settings", title: () => tr("General", "General"), desc: () => tr("Startup, tray, keyboard and language.", "Inicio, bandeja, teclado e idioma.") },
    appearance: { icon: "all", title: () => tr("Appearance", "Apariencia"), desc: () => tr("Theme, list density and reading pane.", "Tema, densidad de la lista y panel de lectura.") },
    reading: { icon: "mail", title: () => tr("Reading", "Lectura"), desc: () => tr("When messages are marked as read and how remote images behave.", "Cuándo se marcan como leídos los mensajes y cómo se tratan las imágenes remotas.") },
    notifications: { icon: "bell", title: () => tr("Notifications", "Notificaciones"), desc: () => tr("Desktop alerts for new mail.", "Avisos de escritorio para correo nuevo.") },
    composing: { icon: "compose", title: () => tr("Composing", "Redacción"), desc: () => tr("Signatures and sender identities.", "Firmas e identidades de remitente.") },
    rules: { icon: "move", title: () => tr("Rules", "Reglas"), desc: () => tr("Sort incoming mail automatically. Rules only run while Mindy is open.", "Ordena el correo entrante automáticamente. Las reglas solo se ejecutan mientras Mindy está abierto.") },
    privacy: { icon: "lock", title: () => tr("Privacy and security", "Privacidad y seguridad"), desc: () => tr("Trusted senders and the encrypted local index.", "Remitentes de confianza e índice local cifrado.") },
    updates: { icon: "download", title: () => tr("Updates", "Actualizaciones"), desc: () => tr("Check for and install new versions.", "Busca e instala versiones nuevas.") },
    about: { icon: "alert", title: () => tr("About", "Acerca de"), desc: () => tr("Version, license and support.", "Versión, licencia y soporte.") },
  };

  function select(next: SettingsCategory) {
    current = setLastCategory(next);
  }

  async function onnavkeydown(e: KeyboardEvent) {
    const next = moveCategory(current, e.key);
    if (!next) return;
    e.preventDefault();
    select(next);
    await tick();
    document.getElementById(`settings-tab-${next}`)?.focus();
  }
</script>

<Modal label={tr("Settings", "Configuración")} width="880px" onrequestclose={onclose}>
  <div class="dialog">
    <header>
      <h2>{tr("Settings", "Configuración")}</h2>
      <button class="icon-btn" type="button" aria-label={tr("Close", "Cerrar")} onclick={onclose}><Icon name="x" /></button>
    </header>
    <div class="layout">
      <ThemedSelect class="compact-nav" variant="field" label={tr("Settings category", "Categoría de configuración")} value={current} options={SETTINGS_CATEGORIES.map((c) => ({ value: c, label: META[c].title() }))} onchange={(v) => select(v as SettingsCategory)} />
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <nav class="nav" aria-label={tr("Settings categories", "Categorías de configuración")} onkeydown={onnavkeydown}>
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
            <span>{META[c].title()}</span>
          </button>
        {/each}
      </nav>
      <main class="pane" aria-labelledby="settings-pane-title">
        <h3 id="settings-pane-title">{META[current].title()}</h3>
        <p class="desc">{META[current].desc()}</p>
        {#if current === "accounts"}
          <AccountsSettings />
        {:else if current === "general"}
          <GeneralSettings />
          <Card>
            <Row label={tr("Language", "Idioma")} hint={tr("Applies immediately, including notification text.", "Se aplica de inmediato, incluido el texto de las notificaciones.")}>
              <ThemedSelect variant="field" label={tr("Language", "Idioma")} value={currentLocale()} options={LOCALE_OPTIONS} onchange={(v) => setLocale(v as "en" | "es-419")} />
            </Row>
          </Card>
        {:else if current === "appearance"}
          <AppearanceSettings />
        {:else if current === "reading"}
          <ReadingSettings />
        {:else if current === "notifications"}
          <NotificationSettings />
        {:else if current === "composing"}
          <div class="stack">
            <SignaturesSettings />
            <IdentitiesSettings />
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
    height: min(620px, calc(100vh - 48px));
  }
  header {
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
    grid-template-columns: 220px 1fr;
  }
  .layout :global(.compact-nav) {
    display: none;
  }
  .nav {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: var(--space-3);
    overflow-y: auto;
    border-right: 1px solid var(--border-subtle);
    background: var(--surface-sunken, var(--surface-base));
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
    padding: var(--space-4) var(--space-5) var(--space-5);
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
