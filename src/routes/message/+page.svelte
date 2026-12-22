<script lang="ts">
  import { onMount } from "svelte";
  import { isTauri } from "#lib/api";
  import { t } from "#lib/i18n";
  import { parseLocalEmlRoute, parseMessageRoute } from "#lib/message-windows";
  import { modals } from "#lib/modal-state.svelte";
  import { blocksWebViewDefault } from "#lib/shortcuts";
  import type { MessageRef } from "#lib/types";
  import Icon from "#lib/components/Icon.svelte";
  import MessageWindow from "#lib/components/MessageWindow.svelte";
  import Toasts from "#lib/components/Toasts.svelte";

  let ref = $state<MessageRef | null>(null);
  let localEmlId = $state<string | null>(null);
  let ready = $state(false);
  let win: import("@tauri-apps/api/window").Window | null = null;

  function closeWindow() {
    if (win) void win.close();
    else window.close();
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.defaultPrevented) return;
    if (event.key === "Escape" && !modals.open) {
      event.preventDefault();
      closeWindow();
      return;
    }
    if (blocksWebViewDefault(event)) event.preventDefault();
  }

  onMount(() => {
    localEmlId = parseLocalEmlRoute(window.location.search);
    ref = localEmlId ? null : parseMessageRoute(window.location.search);
    ready = true;
    if (isTauri) {
      void import("@tauri-apps/api/window").then(({ getCurrentWindow }) => {
        win = getCurrentWindow();
      });
    }
  });
</script>

<svelte:window {onkeydown} />

{#if localEmlId}
  <main class="message-window">
    <MessageWindow {localEmlId} onclose={closeWindow} />
  </main>
{:else if ref}
  <main class="message-window">
    <MessageWindow {ref} onclose={closeWindow} />
  </main>
{:else if ready}
  <main class="message-window invalid">
    <div class="error" role="alert">
      <Icon name="alert" size={22} />
      <p class="title">{t("reader.openErrorTitle")}</p>
    </div>
  </main>
{:else}
  <main class="message-window boot" aria-busy="true"></main>
{/if}

<Toasts />

<style>
  .message-window {
    height: calc(100vh - var(--window-clip-bottom, 0px));
    overflow: hidden;
    background: var(--surface-base);
    padding: var(--pane-inset, 0px);
    box-sizing: border-box;
  }
  .invalid {
    display: grid;
    place-items: center;
  }
  .error {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-2);
    color: var(--text-secondary);
  }
  .error :global(svg) {
    color: var(--status-danger);
  }
  .title {
    margin: 0;
    font-weight: 600;
    color: var(--text-primary);
  }
</style>
