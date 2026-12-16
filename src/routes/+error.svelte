<script lang="ts">
  import { page } from "$app/state";
  import { t } from "#lib/i18n";
  import Icon from "#lib/components/Icon.svelte";

  // Fallback for unhandled route errors so frameless desktop windows keep their title bar and offer recovery.
  $effect(() => {
    console.error("[mindy] route error", page.status, page.error?.message ?? "unknown");
  });

  function reload() {
    window.location.reload();
  }
</script>

<main class="error-page" role="alert">
  <div class="card">
    <Icon name="alert" size={24} />
    <h1>{t("error.page.title")}</h1>
    <p>{t("error.page.body")}</p>
    <button class="btn primary" type="button" onclick={reload}>{t("error.page.reload")}</button>
  </div>
</main>

<style>
  .error-page {
    display: grid;
    place-items: center;
    height: calc(100vh - var(--window-clip-bottom, 0px));
    padding: var(--space-6);
    box-sizing: border-box;
    background: var(--surface-base);
    color: var(--text-primary);
  }
  .card {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-3);
    max-width: 38ch;
    text-align: center;
  }
  h1 {
    margin: 0;
    font-size: var(--text-lg);
    font-weight: 600;
  }
  p {
    margin: 0;
    color: var(--text-secondary);
    font-size: var(--text-sm);
  }
</style>
