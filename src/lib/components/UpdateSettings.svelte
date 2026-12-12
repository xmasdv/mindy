<script lang="ts">
  import { t } from "#lib/i18n";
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

<section class="updates" aria-label={t("settings.cat.updates")}>
  {#if updateState.status === "unconfigured"}
    <p>{t("updates.unconfigured")}</p>
  {:else if updateState.status === "checking"}
    <p>{t("updates.checking")}</p>
  {:else if updateState.status === "available"}
    <p>{t("updates.available", { version: updateState.version })}</p>
    <button class="btn primary" type="button" onclick={() => (confirming = true)}>{t("updates.installEllipsis")}</button>
  {:else if updateState.status === "current"}
    <p>{t("updates.current")}</p>
  {:else if updateState.status === "installing"}
    <p>{t("updates.installing")}</p>
  {:else if updateState.status === "installed"}
    <p>{t("updates.installed")}</p>
  {:else if updateState.status === "error"}
    <p role="alert">{userMessage(updateState.error)}</p>
  {/if}
  <button class="btn" type="button" onclick={() => void updates.check()} disabled={updateState.status === "unconfigured" || updateState.status === "checking" || updateState.status === "installing"}>{t("updates.check")}</button>
</section>
{#if confirming && updateState.status === "available"}
  <ConfirmDialog
    title={t("updates.confirmTitle")}
    message={t("updates.confirmMessage", { version: updateState.version })}
    confirmLabel={t("updates.install")}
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
