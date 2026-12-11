<script lang="ts">
  import { tr } from "#lib/locale.svelte";
  import { onMount } from "svelte";
  import { userMessage } from "#lib/errors";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import { updates, subscribeUpdates } from "#lib/update-client";
  import type { UpdateState } from "#lib/update";
  let updateState: UpdateState = $state({ status: "unconfigured" });
  onMount(() => subscribeUpdates(value => { updateState = value; }));
  let confirming = $state(false);
  function install() {
    confirming = false;
    void updates.install();
  }
</script>

<section class="updates" aria-label={tr("Updates", "Actualizaciones")}>
  {#if updateState.status === "unconfigured"}
    <p>{tr("Updates are unavailable in this build. No trusted update source is configured.", "Las actualizaciones no están disponibles en esta versión. No hay una fuente de actualizaciones confiable configurada.")}</p>
  {:else if updateState.status === "checking"}
    <p>{tr("Checking for updates…", "Buscando actualizaciones…")}</p>
  {:else if updateState.status === "available"}
    <p>{tr(`Version ${updateState.version} is available.`, `La versión ${updateState.version} está disponible.`)}</p>
    <button class="btn primary" type="button" onclick={() => (confirming = true)}>{tr("Install update…", "Instalar actualización…")}</button>
  {:else if updateState.status === "current"}
    <p>{tr("Mindy is up to date.", "Mindy está actualizado.")}</p>
  {:else if updateState.status === "installing"}
    <p>{tr("Downloading and installing the verified update…", "Descargando e instalando la actualización verificada…")}</p>
  {:else if updateState.status === "installed"}
    <p>{tr("Update installed. Restart Mindy if it did not restart automatically.", "Actualización instalada. Reinicia Mindy si no se reinició automáticamente.")}</p>
  {:else if updateState.status === "error"}
    <p role="alert">{userMessage(updateState.error)}</p>
  {/if}
  <button class="btn" type="button" onclick={() => void updates.check()} disabled={updateState.status === "unconfigured" || updateState.status === "checking" || updateState.status === "installing"}>{tr("Check for updates", "Buscar actualizaciones")}</button>
</section>
{#if confirming && updateState.status === "available"}
  <ConfirmDialog
    title={tr("Install update?", "¿Instalar la actualización?")}
    message={tr(`Install Mindy ${updateState.version}? The application may close.`, `¿Instalar Mindy ${updateState.version}? La aplicación podría cerrarse.`)}
    confirmLabel={tr("Install", "Instalar")}
    onconfirm={install}
    oncancel={() => (confirming = false)}
  />
{/if}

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
