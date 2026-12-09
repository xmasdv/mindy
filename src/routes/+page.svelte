<script lang="ts">
  import AddAccountDialog from "$lib/components/AddAccountDialog.svelte";
  import Composer from "$lib/components/Composer.svelte";
  import MessageList from "$lib/components/MessageList.svelte";
  import Reader from "$lib/components/Reader.svelte";
  import SettingsDialog from "$lib/components/SettingsDialog.svelte";
  import Sidebar from "$lib/components/Sidebar.svelte";
  import Toasts from "$lib/components/Toasts.svelte";
  import Welcome from "$lib/components/Welcome.svelte";
  import { mail } from "$lib/store.svelte";
  import { onMount } from "svelte";

  // UI preferences only (pane widths). Mail data is never written to storage (S4).
  const PREFS_KEY = "mindy.ui.panes";
  let sidebarWidth = $state(248);
  let listWidth = $state(380);
  let searchInput = $state<HTMLInputElement>();

  onMount(() => {
    try {
      const saved = JSON.parse(localStorage.getItem(PREFS_KEY) ?? "null") as { sidebar?: number; list?: number } | null;
      if (saved?.sidebar) sidebarWidth = clamp(saved.sidebar, 180, 420);
      if (saved?.list) listWidth = clamp(saved.list, 280, 640);
    } catch {
      /* ignore malformed preferences */
    }
    void mail.init();
  });

  function clamp(v: number, min: number, max: number) {
    return Math.min(max, Math.max(min, v));
  }

  function savePrefs() {
    try {
      localStorage.setItem(PREFS_KEY, JSON.stringify({ sidebar: sidebarWidth, list: listWidth }));
    } catch {
      /* storage unavailable */
    }
  }

  function startResize(which: "sidebar" | "list", event: PointerEvent) {
    event.preventDefault();
    const handle = event.currentTarget as HTMLElement;
    handle.setPointerCapture(event.pointerId);
    const startX = event.clientX;
    const startWidth = which === "sidebar" ? sidebarWidth : listWidth;
    const move = (e: PointerEvent) => {
      const w = startWidth + e.clientX - startX;
      if (which === "sidebar") sidebarWidth = clamp(w, 180, 420);
      else listWidth = clamp(w, 280, 640);
    };
    const up = () => {
      handle.removeEventListener("pointermove", move);
      handle.removeEventListener("pointerup", up);
      handle.removeEventListener("pointercancel", up);
      savePrefs();
    };
    handle.addEventListener("pointermove", move);
    handle.addEventListener("pointerup", up);
    handle.addEventListener("pointercancel", up);
  }

  function resizeByKey(which: "sidebar" | "list", event: KeyboardEvent) {
    const step = event.shiftKey ? 40 : 10;
    const delta = event.key === "ArrowLeft" ? -step : event.key === "ArrowRight" ? step : 0;
    if (!delta) return;
    event.preventDefault();
    if (which === "sidebar") sidebarWidth = clamp(sidebarWidth + delta, 180, 420);
    else listWidth = clamp(listWidth + delta, 280, 640);
    savePrefs();
  }

  function isEditable(target: EventTarget | null) {
    const el = target as HTMLElement | null;
    return !!el?.closest?.("input, textarea, select, [contenteditable=''], [contenteditable='true']");
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.defaultPrevented || event.ctrlKey || event.metaKey || event.altKey) return;
    if (mail.compose || mail.addAccountOpen || mail.settingsOpen || document.querySelector("dialog[open]")) return;
    const target = event.target as HTMLElement | null;
    if (isEditable(target) || target?.closest?.("[role=menu]")) return;
    const onControl = !!target?.closest?.("button, a, summary, [role=slider]");
    const cursor = mail.cursorUid ?? mail.openUid;

    switch (event.key) {
      case "j":
      case "ArrowDown":
      case "k":
      case "ArrowUp": {
        if (event.key.startsWith("Arrow") && onControl) return;
        event.preventDefault();
        mail.moveCursor(event.key === "j" || event.key === "ArrowDown" ? 1 : -1);
        break;
      }
      case "Enter":
        if (onControl || mail.cursorUid === null) return;
        event.preventDefault();
        void mail.open(mail.cursorUid);
        break;
      case "r":
        if (mail.detail) mail.startCompose("reply");
        break;
      case "a":
        if (mail.detail) mail.startCompose("replyAll");
        break;
      case "f":
        if (mail.detail) mail.startCompose("forward");
        break;
      case "c":
        event.preventDefault();
        mail.startCompose("new");
        break;
      case "Delete":
      case "#":
        if (cursor !== null) {
          event.preventDefault();
          void mail.deleteMessage(cursor);
        }
        break;
      case "/":
        event.preventDefault();
        searchInput?.focus();
        searchInput?.select();
        break;
      case "Escape":
        if (mail.openUid !== null) mail.closeReader();
        break;
    }
  }
</script>

<svelte:window {onkeydown} />

{#if !mail.accountsLoaded}
  <div class="boot" aria-busy="true" aria-label="Loading Mindy"></div>
{:else if !mail.accounts.length}
  <Welcome />
{:else}
  <div class="shell" style:grid-template-columns="{sidebarWidth}px 0 {listWidth}px 0 minmax(320px, 1fr)">
    <Sidebar />
    <!-- Focusable window splitter (ARIA separator pattern). -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
    <div
      class="splitter"
      role="separator"
      aria-orientation="vertical"
      aria-label="Resize folder pane"
      aria-valuenow={sidebarWidth}
      aria-valuemin={180}
      aria-valuemax={420}
      tabindex="0"
      onpointerdown={(e) => startResize("sidebar", e)}
      onkeydown={(e) => resizeByKey("sidebar", e)}
    ></div>
    <MessageList bind:searchInput />
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
    <div
      class="splitter"
      role="separator"
      aria-orientation="vertical"
      aria-label="Resize message list"
      aria-valuenow={listWidth}
      aria-valuemin={280}
      aria-valuemax={640}
      tabindex="0"
      onpointerdown={(e) => startResize("list", e)}
      onkeydown={(e) => resizeByKey("list", e)}
    ></div>
    <Reader />
  </div>
{/if}

{#if mail.addAccountOpen}
  <AddAccountDialog onclose={() => (mail.addAccountOpen = false)} />
{/if}

{#if mail.settingsOpen}
  <SettingsDialog onclose={() => (mail.settingsOpen = false)} />
{/if}

{#if mail.compose}
  {#key mail.compose}
    <Composer draft={mail.compose} />
  {/key}
{/if}

<Toasts />

<style>
  .boot {
    height: 100vh;
    background: var(--canvas-content);
  }
  .shell {
    display: grid;
    height: 100vh;
    overflow: hidden;
  }
  .shell > :global(*) {
    min-height: 0;
  }
  .splitter {
    position: relative;
    z-index: 2;
    width: 0;
    border-inline-start: 1px solid var(--border-subtle);
    outline: none;
  }
  .splitter::after {
    content: "";
    position: absolute;
    top: 0;
    bottom: 0;
    left: -4px;
    width: 8px;
    cursor: col-resize;
    transition: background-color var(--dur-fast) var(--ease);
  }
  .splitter:hover::after,
  .splitter:focus-visible::after {
    background: color-mix(in srgb, var(--selection-edge) 35%, transparent);
  }
</style>
