<script lang="ts">
  import { t } from "#lib/i18n";
  import { onMount, tick, type Snippet } from "svelte";
  import { consumeUpdateFocus } from "#lib/settings-nav";
  import { userMessage } from "#lib/errors";
  import { formatSize } from "#lib/format";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import { updates, subscribeUpdates } from "#lib/update-client";
  import type { UpdateProgress, UpdateState } from "#lib/update";
  import Card from "./settings/Card.svelte";

  // The first card of About: the app and its version (`header`), then the state of updates.
  let { header }: { header?: Snippet } = $props();
  let updateState: UpdateState = $state({ status: "unconfigured" });
  let installBtn: HTMLButtonElement | undefined = $state();
  let checkBtn: HTMLButtonElement | undefined = $state();
  onMount(() => {
    const unsub = subscribeUpdates(value => { updateState = value; });
    if (consumeUpdateFocus()) {
      void tick().then(() => {
        const target = installBtn ?? checkBtn;
        target?.scrollIntoView({ block: "nearest" });
        target?.focus();
      });
    }
    return unsub;
  });
  let confirming = $state(false);
  function install() {
    confirming = false;
    void updates.install();
  }
  function progressPercent(progress: UpdateProgress): number | null {
    if (progress.phase === "applying") return 100;
    if (!progress.total || progress.total <= 0) return null;
    return Math.min(100, Math.round((progress.downloaded / progress.total) * 100));
  }
  function progressLabel(progress: UpdateProgress): string {
    if (progress.phase === "applying") return t("updates.applying");
    const percent = progressPercent(progress);
    if (percent !== null) return t("updates.downloading", { percent });
    if (progress.downloaded > 0) return t("updates.downloadingBytes", { downloaded: formatSize(progress.downloaded) });
    return t("updates.installing");
  }
</script>

<Card>
  {@render header?.()}
  <section class="updates" aria-label={t("updates.title")}>
    <div class="line">
      <div class="status">
        {#if updateState.status === "unconfigured"}
          <p>{t("updates.unconfigured")}</p>
        {:else if updateState.status === "checking"}
          <p>{t("updates.checking")}</p>
        {:else if updateState.status === "available"}
          <p>{t("updates.available", { version: updateState.version })}</p>
        {:else if updateState.status === "current"}
          <p>{t("updates.current")}</p>
        {:else if updateState.status === "installing"}
          <p>{progressLabel(updateState.progress)}</p>
        {:else if updateState.status === "installed"}
          <p>{t("updates.installed")}</p>
        {:else if updateState.status === "error"}
          <p role="alert">{userMessage(updateState.error)}</p>
        {/if}
      </div>
      {#if updateState.status === "available"}
        <button bind:this={installBtn} class="btn primary" type="button" onclick={() => (confirming = true)}>{t("updates.installEllipsis")}</button>
      {/if}
      <button bind:this={checkBtn} class="btn" type="button" onclick={() => void updates.check()} disabled={updateState.status === "unconfigured" || updateState.status === "checking" || updateState.status === "installing"}>{t("updates.check")}</button>
    </div>
    {#if updateState.status === "installing"}
      {@const percent = progressPercent(updateState.progress)}
      <div
        class="progress-track"
        role="progressbar"
        aria-label={progressLabel(updateState.progress)}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={percent ?? undefined}
      >
        <div
          class="progress-fill"
          class:indeterminate={percent === null}
          style:width={percent !== null ? `${percent}%` : undefined}
        ></div>
      </div>
    {/if}
  </section>
</Card>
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
    padding: 12px 16px;
  }
  .line {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: var(--space-2);
  }
  .status {
    flex: 1 1 12rem;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .status p {
    margin: 0;
  }
  .progress-track {
    position: relative;
    overflow: hidden;
    height: 6px;
    margin: var(--space-3) 0 0;
    border-radius: var(--radius-sm);
    background: var(--border-subtle);
  }
  .progress-fill {
    height: 100%;
    border-radius: var(--radius-sm);
    background: var(--action-primary);
    transition: width 120ms ease-out;
  }
  .progress-fill.indeterminate {
    position: absolute;
    width: 35%;
    animation: update-progress 1.2s ease-in-out infinite;
  }
  @keyframes update-progress {
    0% { left: -35%; }
    100% { left: 100%; }
  }
  @media (prefers-reduced-motion: reduce) {
    .progress-fill {
      transition: none;
    }
    .progress-fill.indeterminate {
      animation: none;
      left: 0;
      width: 100%;
      opacity: 0.45;
    }
  }
</style>
