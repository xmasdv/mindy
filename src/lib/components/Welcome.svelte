<script lang="ts">
  import { mail } from "#lib/store.svelte";
  import ThemedSelect from "./ThemedSelect.svelte";
  import { t } from "#lib/i18n";
  import { currentLocale, setLocale } from "#lib/locale.svelte";
  import Icon from "./Icon.svelte";
  import Logo from "./Logo.svelte";
  const LOCALE_OPTIONS = [
    { value: "es-419", label: "Español (Latinoamérica)" },
    { value: "en", label: "English" },
  ];
</script>

<main class="welcome">
  <div class="panel">
    <span class="logo"><Logo size={56} /></span>
    <h1>{t("welcome.title")}</h1>
    <label>{t("welcome.language")}
      <ThemedSelect variant="field" label={t("welcome.language")} value={currentLocale()} options={LOCALE_OPTIONS} onchange={(v) => setLocale(v as "en" | "es-419")} />
    </label>
    <p>
      {t("welcome.description")}
    </p>
    {#if mail.accounts.error}
      <div class="alert" role="alert"><Icon name="alert" /> <span>{mail.accounts.error}</span></div>
    {/if}
    <button class="btn primary" type="button" onclick={() => mail.ui.openAddAccount()}>
      <Icon name="plus" size={15} /> {t("common.addAccount")}
    </button>
    <p class="fine">{t("welcome.providers")}</p>
  </div>
</main>

<style>
  .welcome {
    display: grid;
    place-items: center;
    height: calc(100vh - var(--window-clip-bottom, 0px));
    padding: var(--space-6);
    background: var(--canvas-content);
  }
  .panel {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-4);
    max-width: 440px;
    text-align: center;
  }
  .logo {
    color: var(--brand-navy-950);
  }
  :global(:root[data-theme="dark"]) .logo {
    color: var(--text-primary);
  }
  h1 {
    margin: 0;
    font-family: var(--font-display);
    font-size: var(--text-2xl);
    font-weight: 600;
  }
  p {
    margin: 0;
    color: var(--text-secondary);
    font-size: var(--text-lg);
    line-height: 1.5;
  }
  .btn {
    min-height: 38px;
    padding: 8px 18px;
  }
  .fine {
    font-size: var(--text-sm);
  }
</style>
