<script lang="ts">
  import { tr } from "#lib/locale.svelte";
  import { onMount } from "svelte";
  import { updates, subscribeUpdates } from "#lib/update-client";
  import type { UpdateState } from "#lib/update";
  let state: UpdateState = $state({ status: "unconfigured" });
  onMount(() => subscribeUpdates(value => { state = value; }));
  function install() {
    if (state.status === "available" && window.confirm(tr(`Install Mindy ${state.version}? The application may close.`, `¿Instalar Mindy ${state.version}? La aplicación podría cerrarse.`))) {
      void updates.install();
    }
  }
</script>

<section class="updates" aria-label={tr("Updates", "Actualizaciones")}>
  {#if state.status === "unconfigured"}
    <p>{tr("Updates are unavailable in this build. No trusted update source is configured.", "Las actualizaciones no están disponibles en esta versión. No hay una fuente de actualizaciones confiable configurada.")}</p>
  {:else if state.status === "checking"}
    <p>{tr("Checking for updates…", "Buscando actualizaciones…")}</p>
  {:else if state.status === "available"}
    <p>{tr(`Version ${state.version} is available.`, `La versión ${state.version} está disponible.`)}</p>
    <button class="btn primary" type="button" onclick={install}>{tr("Install update…", "Instalar actualización…")}</button>
  {:else if state.status === "current"}
    <p>{tr("Mindy is up to date.", "Mindy está actualizado.")}</p>
  {:else if state.status === "installing"}
    <p>{tr("Downloading and installing the verified update…", "Descargando e instalando la actualización verificada…")}</p>
  {:else if state.status === "installed"}
    <p>{tr("Update installed. Restart Mindy if it did not restart automatically.", "Actualización instalada. Reinicia Mindy si no se reinició automáticamente.")}</p>
  {:else if state.status === "error"}
    <p role="alert">{tr("Update failed:", "No se pudo actualizar:")} {state.message}</p>
  {/if}
  <button class="btn" type="button" onclick={() => void updates.check()} disabled={state.status === "unconfigured" || state.status === "checking" || state.status === "installing"}>{tr("Check for updates", "Buscar actualizaciones")}</button>
</section>

<style>
  .updates {
    padding: var(--space-4);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    background: var(--surface-base);
  }
  .updates p {
    margin: 0 0 var(--space-3);
  }
</style>
