<script lang="ts">
  import { mail } from "#lib/store.svelte";
  import { tr, currentLocale, setLocale } from "#lib/locale.svelte";
  import { theme, type ThemePref } from "#lib/theme.svelte";
  import { onMount } from "svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";
  import SignaturesSettings from "./SignaturesSettings.svelte";
  import IdentitiesSettings from "./IdentitiesSettings.svelte";
  import UpdateSettings from "./UpdateSettings.svelte";
  import GeneralSettings from "./GeneralSettings.svelte";
  import ReadingSettings from "./ReadingSettings.svelte";
  import ViewSettings from "./ViewSettings.svelte";
  import PrivacySettings from "./PrivacySettings.svelte";

  let { onclose }: { onclose: () => void } = $props();

  const THEMES: { value: ThemePref; label: string; es: string; hint: string; hintEs: string }[] = [
    { value: "system", label: "System", es: "Sistema", hint: "Follow Windows", hintEs: "Seguir Windows" },
    { value: "light", label: "Light", es: "Claro", hint: "Warm canvas", hintEs: "Fondo cálido" },
    { value: "dark", label: "Dark", es: "Oscuro", hint: "Navy", hintEs: "Azul marino" },
  ];

  let removing = $state<string | null>(null);

  onMount(() => void mail.loadTrustedSenders());

  async function remove(email: string) {
    removing = email;
    await mail.untrustSender(email);
    removing = null;
  }
</script>

<Modal label={tr("Settings", "Configuración")} width="820px" onrequestclose={onclose}>
  <div class="dialog">
    <header>
      <h2>{tr("Settings", "Configuración")}</h2>
      <button class="icon-btn" type="button" aria-label={tr("Close", "Cerrar")} onclick={onclose}><Icon name="x" /></button>
    </header>
    <div class="body">
      <GeneralSettings />
      <section aria-labelledby="language-heading">
        <h3 id="language-heading">{tr("Language", "Idioma")}</h3>
        <select class="select" aria-labelledby="language-heading" value={currentLocale()} onchange={(event) => setLocale(event.currentTarget.value as "en" | "es-419")}>
          <option value="es-419">Español (Latinoamérica)</option>
          <option value="en">English</option>
        </select>
      </section>
      <section aria-labelledby="appearance">
        <h3 id="appearance">{tr("Appearance", "Apariencia")}</h3>
        <div class="themes" role="radiogroup" aria-label={tr("Theme", "Tema")}>
          {#each THEMES as t (t.value)}
            <label class={["theme", theme.pref === t.value && "selected"]}>
              <input type="radio" name="theme" value={t.value} checked={theme.pref === t.value} onchange={() => theme.set(t.value)} />
              <span class="name">{tr(t.label, t.es)}</span>
              <span class="hint">{tr(t.hint, t.hintEs)}</span>
            </label>
          {/each}
        </div>
      </section>

      <ReadingSettings />
      <ViewSettings />

      <section aria-labelledby="privacy">
        <h3 id="privacy">{tr("Privacy", "Privacidad")}</h3>
        <p class="hint">{tr("Remote images are blocked by default. Images from these senders are always shown.", "Las imágenes remotas se bloquean por defecto. Las imágenes de estos remitentes siempre se muestran.")}</p>
        {#if mail.trustedSenders.length}
          <ul class="senders" aria-label={tr("Trusted senders", "Remitentes de confianza")}>
            {#each mail.trustedSenders as email (email)}
              <li>
                <span class="email" title={email}>{email}</span>
                <button class="btn small" type="button" disabled={removing === email} aria-label={tr(`Remove ${email}`, `Quitar ${email}`)} onclick={() => remove(email)}>{tr("Remove", "Quitar")}</button>
              </li>
            {/each}
          </ul>
        {:else}
          <p class="empty">{tr("No trusted senders yet.", "Todavía no hay remitentes de confianza.")}</p>
        {/if}
        <PrivacySettings />
      </section>

      <IdentitiesSettings />
      <SignaturesSettings />
      <UpdateSettings />
    </div>
  </div>
</Modal>

<style>
  .dialog {
    display: flex;
    flex-direction: column;
    max-height: calc(100vh - 48px);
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
  .body {
    overflow-y: auto;
    padding: var(--space-2) var(--space-5) var(--space-5);
  }
  h3 {
    margin: var(--space-4) 0 var(--space-2);
    font-size: var(--text-md);
    font-weight: 600;
  }
  .themes {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: var(--space-2);
  }
  .theme {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: var(--space-2) var(--space-3);
    border: 1px solid var(--border-default);
    border-radius: var(--radius-md);
    background: var(--surface-base);
  }
  .theme:hover {
    border-color: var(--border-strong);
  }
  .theme.selected {
    border-color: var(--selection-edge);
    background: var(--selection-rest);
  }
  .theme:has(input:focus-visible) {
    outline: 2px solid var(--border-focus);
    outline-offset: 1px;
  }
  .theme input {
    position: absolute;
    opacity: 0;
    inset: 0;
    margin: 0;
  }
  .name {
    font-weight: 600;
  }
  .hint {
    margin: 0;
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }
  .theme .hint {
    margin: 0;
  }
  .empty {
    margin: var(--space-2) 0 0;
    color: var(--text-secondary);
  }
  .senders {
    margin: var(--space-2) 0 0;
    padding: 0;
    list-style: none;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
  }
  .senders li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    padding: 6px 6px 6px var(--space-3);
  }
  .senders li + li {
    border-top: 1px solid var(--border-subtle);
  }
  .email {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .btn.small {
    min-height: 26px;
    padding: 2px 10px;
    font-size: var(--text-sm);
  }
</style>
