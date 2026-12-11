<script lang="ts">
  import { mail } from "#lib/store.svelte";
  import ThemedSelect from "./ThemedSelect.svelte";
  import { tr, currentLocale, setLocale } from "#lib/locale.svelte";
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
    <h1>{tr("Welcome to Mindy", "Te damos la bienvenida a Mindy")}</h1>
    <label>{tr("Language", "Idioma")}
      <ThemedSelect variant="field" label={tr("Language", "Idioma")} value={currentLocale()} options={LOCALE_OPTIONS} onchange={(v) => setLocale(v as "en" | "es-419")} />
    </label>
    <p>
      {tr("A fast, calm mail client that works directly with your mail server. Nothing is downloaded to this computer — your mail stays online.", "Un cliente de correo rápido y sencillo que se conecta directamente a tu servidor. No se descarga nada a esta computadora: tu correo permanece en línea.")}
    </p>
    {#if mail.accountsError}
      <div class="alert" role="alert"><Icon name="alert" /> <span>{mail.accountsError}</span></div>
    {/if}
    <button class="btn primary" type="button" onclick={() => (mail.addAccountOpen = true)}>
      <Icon name="plus" size={15} /> {tr("Add account", "Agregar cuenta")}
    </button>
    <p class="fine">{tr("Gmail, iCloud, Yahoo, Fastmail, or any IMAP server. Passwords are kept in your system keychain.", "Gmail, iCloud, Yahoo, Fastmail o cualquier servidor IMAP. Las contraseñas se guardan en el llavero del sistema.")}</p>
  </div>
</main>

<style>
  .welcome {
    display: grid;
    place-items: center;
    height: 100vh;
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
