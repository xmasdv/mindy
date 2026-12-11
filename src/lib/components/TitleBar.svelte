<script lang="ts">
  import { onMount } from "svelte";
  import { isTauri } from "#lib/api";
  import { tr } from "#lib/locale.svelte";

  // The native frame is gone (decorations: false). There is no separate bar: the existing pane
  // headers (sidebar brand row, list toolbar, reader toolbar) carry data-tauri-drag-region on their
  // empty areas (Tauri handles drag and double-click maximize), and only the three window controls
  // float in the top-right corner over the reader's header. In the browser preview they are inert.
  let maximized = $state(false);
  let win: import("@tauri-apps/api/window").Window | null = null;

  onMount(() => {
    document.documentElement.setAttribute("data-window-controls", "");
    let off: (() => void) | undefined;
    let dead = false;

    if (isTauri) {
      void (async () => {
        const { getCurrentWindow } = await import("@tauri-apps/api/window");
        const w = getCurrentWindow();
        maximized = await w.isMaximized();
        const un = await w.onResized(async () => { maximized = await w.isMaximized(); });
        if (dead) { un(); return; }
        win = w;
        off = un;
      })();
    }

    return () => {
      dead = true;
      off?.();
      document.documentElement.removeAttribute("data-window-controls");
    };
  });

  const minimize = () => void win?.minimize();
  const toggle = () => void win?.toggleMaximize();
  const close = () => void win?.close();
</script>


  <div class="controls" role="toolbar" aria-label={tr("Window controls", "Controles de ventana")}>
    <button type="button" class="ctl" disabled={!isTauri} aria-label={tr("Minimize", "Minimizar")} onclick={minimize}>
      <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d="M0 5h10" stroke="currentColor" stroke-width="1" fill="none" /></svg>
    </button>
    <button type="button" class="ctl" disabled={!isTauri} aria-label={maximized ? tr("Restore", "Restaurar") : tr("Maximize", "Maximizar")} onclick={toggle}>
      {#if maximized}
        <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d="M2.5 2.5V.5h7v7h-2M.5 2.5h7v7h-7z" stroke="currentColor" stroke-width="1" fill="none" /></svg>
      {:else}
        <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><rect x=".5" y=".5" width="9" height="9" stroke="currentColor" stroke-width="1" fill="none" /></svg>
      {/if}
    </button>
    <button type="button" class="ctl close" disabled={!isTauri} aria-label={tr("Close", "Cerrar")} onclick={close}>
      <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d="M0 0l10 10M10 0L0 10" stroke="currentColor" stroke-width="1" fill="none" /></svg>
    </button>
  </div>


<style>
  .controls {
    position: fixed;
    top: 0;
    right: 0;
    z-index: 60;
    display: flex;
    height: 32px;
    background: transparent;
    color: var(--text-primary);
  }
  .ctl {
    width: 46px;
    height: 32px;
    display: grid;
    place-items: center;
    padding: 0;
    border: 0;
    border-radius: 0;
    background: transparent;
    color: inherit;
    cursor: default;
  }
  .ctl:disabled { opacity: 0.45; pointer-events: none; }
  .ctl:hover { background: var(--surface-sunken); }
  .ctl:focus-visible { outline: 2px solid var(--border-focus); outline-offset: -2px; }
  .ctl.close:hover { background: var(--window-close-bg); color: var(--window-close-text); }

  /* Keep the reader's header content clear of the three controls (3 x 46px). */
  :global(html[data-window-controls] .reader > .toolbar) {
    padding-inline-end: 146px;
  }
</style>
