<script lang="ts">
  import { onMount } from "svelte";
  import { t } from "#lib/i18n";
  import type { UpdateProgress, UpdateState } from "#lib/update";
  import { subscribeUpdates } from "#lib/update-client";
  import { isMainWindow, openUpdatesSettings } from "#lib/update-notice";
  import Icon from "./Icon.svelte";

  let { mainWindow = isMainWindow() }: { mainWindow?: boolean } = $props();

  let updateState = $state<UpdateState>({ status: "unconfigured" });

  onMount(() => {
    if (!mainWindow) return;
    return subscribeUpdates((value) => {
      updateState = value;
    });
  });

  const visible = $derived(
    mainWindow &&
      (updateState.status === "available" ||
        updateState.status === "installing" ||
        updateState.status === "installed"),
  );

  $effect(() => {
    if (visible) {
      document.documentElement.setAttribute("data-update-notice", "");
    } else {
      document.documentElement.removeAttribute("data-update-notice");
    }
    return () => {
      document.documentElement.removeAttribute("data-update-notice");
    };
  });

  function installingLabel(progress: UpdateProgress): string {
    if (progress.phase === "applying") return t("updates.noticeApplying");
    if (progress.total && progress.total > 0) {
      const percent = Math.min(100, Math.round((progress.downloaded / progress.total) * 100));
      return t("updates.downloading", { percent });
    }
    return t("updates.installing");
  }

  const label = $derived.by(() => {
    if (updateState.status === "available") return t("updates.noticeAvailable");
    if (updateState.status === "installing") return installingLabel(updateState.progress);
    if (updateState.status === "installed") return t("updates.noticeInstalled");
    return "";
  });

  const ariaLabel = $derived.by(() => {
    if (updateState.status === "available") {
      return t("updates.noticeAriaAvailable", { version: updateState.version });
    }
    if (updateState.status === "installing") {
      return updateState.progress.phase === "applying"
        ? t("updates.applying")
        : installingLabel(updateState.progress);
    }
    if (updateState.status === "installed") return t("updates.installed");
    return "";
  });
</script>

{#if visible}
  <button
    type="button"
    class={["update-notice", updateState.status]}
    aria-label={ariaLabel}
    title={ariaLabel}
    onclick={openUpdatesSettings}
  >
    <Icon name={updateState.status === "installed" ? "refresh" : "download"} size={14} />
    <span>{label}</span>
  </button>
{/if}

<style>
  .update-notice {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 26px;
    max-width: 210px;
    padding: 0 10px;
    border-radius: var(--radius-pill);
    font-size: var(--text-xs);
    font-weight: 600;
    line-height: 1;
    white-space: nowrap;
    cursor: pointer;
    flex: none;
  }
  .update-notice span {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .update-notice.available {
    border: 1px solid var(--action-primary);
    background: var(--action-primary);
    color: var(--action-primary-text);
  }
  .update-notice.available:hover {
    border-color: var(--action-primary-hover);
    background: var(--action-primary-hover);
  }
  .update-notice.installing,
  .update-notice.installed {
    border: 1px solid var(--border-default);
    background: var(--surface-overlay);
    color: var(--text-primary);
  }
  .update-notice.installing:hover,
  .update-notice.installed:hover {
    background: var(--surface-sunken);
  }
  .update-notice:focus-visible {
    outline: 2px solid var(--border-focus);
    outline-offset: 2px;
  }
</style>
