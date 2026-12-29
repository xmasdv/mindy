<script lang="ts">
  import { onMount } from "svelte";
  import { isTauri } from "#lib/api";
  import { t } from "#lib/i18n";
  import { isMacOS } from "#lib/platform";
  import { bottomClip } from "#lib/window-geometry";
  import UpdateNotice from "./UpdateNotice.svelte";

  // The native frame is gone (decorations: false) on Windows/Linux. There is no separate bar: the existing pane
  // headers (sidebar brand row, list toolbar, reader toolbar) carry data-tauri-drag-region on their
  // empty areas (Tauri handles drag and double-click maximize), and only the three window controls
  // float at the right end of the reader's toolbar row. On macOS, native Overlay traffic lights are used instead.
  const macOS = isMacOS();
  let maximized = $state(false);
  let win: import("@tauri-apps/api/window").Window | null = null;

  onMount(() => {
    if (macOS) {
      document.documentElement.setAttribute("data-traffic-lights", "");
      return () => {
        document.documentElement.removeAttribute("data-traffic-lights");
      };
    }

    document.documentElement.setAttribute("data-window-controls", "");
    let off: (() => void) | undefined;
    let dead = false;
    let syncSeq = 0;

    const syncGeometry = async (w: import("@tauri-apps/api/window").Window) => {
      const seq = ++syncSeq;
      const isMax = await w.isMaximized();
      if (dead || seq !== syncSeq) return;
      maximized = isMax;

      // The bottom-clip measure is best effort: when the window APIs are unavailable (browser
      // preview) or fail, the layout keeps its full height and the window controls keep working.
      let measured;
      try {
        const { currentMonitor } = await import("@tauri-apps/api/window");
        const [innerPosition, innerSize, scaleFactor, monitor] = await Promise.all([
          w.innerPosition(),
          w.innerSize(),
          w.scaleFactor(),
          currentMonitor(),
        ]);
        measured = { innerPosition, innerSize, scaleFactor, monitor };
      } catch {
        return;
      }
      if (dead || seq !== syncSeq) return;
      const { innerPosition, innerSize, scaleFactor, monitor } = measured;

      const workArea = monitor?.workArea ?? {
        position: { x: innerPosition.x, y: innerPosition.y },
        size: { width: innerSize.width, height: innerSize.height },
      };
      const innerHeightCss = window.innerHeight;
      const dpr = window.devicePixelRatio || scaleFactor;
      const clip = bottomClip({
        innerPosition,
        innerSize,
        scaleFactor,
        workArea,
        innerHeightCss,
        devicePixelRatio: dpr,
        maximized: isMax,
      });
      document.documentElement.style.setProperty("--window-clip-bottom", `${clip}px`);
    };

    if (isTauri) {
      void (async () => {
        const { getCurrentWindow } = await import("@tauri-apps/api/window");
        const w = getCurrentWindow();
        // The controls work as soon as the window is known, whatever the geometry measure does.
        win = w;
        const un = await w.onResized(() => void syncGeometry(w).catch(() => {}));
        if (dead) { un(); return; }
        off = un;
        await syncGeometry(w).catch(() => {});
      })();
    }

    return () => {
      dead = true;
      off?.();
      document.documentElement.style.removeProperty("--window-clip-bottom");
      document.documentElement.removeAttribute("data-window-controls");
    };
  });

  const minimize = () => void win?.minimize();
  const toggle = () => void win?.toggleMaximize();
  const close = () => void win?.close();
  const noFocus = (event: MouseEvent) => event.preventDefault();
</script>


<div class="chrome-right">
  <UpdateNotice />
  {#if !macOS}
    <div class={["controls", maximized && "max"]} role="toolbar" aria-label={t("window.controls")}>
      <button type="button" class="ctl" disabled={!isTauri} aria-label={t("window.minimize")} onmousedown={noFocus} onclick={minimize}>
        <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d="M0 5h10" stroke="currentColor" stroke-width="1" fill="none" /></svg>
      </button>
      <button type="button" class="ctl" disabled={!isTauri} aria-label={maximized ? t("window.restore") : t("window.maximize")} onmousedown={noFocus} onclick={toggle}>
        {#if maximized}
          <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d="M2.5 2.5V.5h7v7h-2M.5 2.5h7v7h-7z" stroke="currentColor" stroke-width="1" fill="none" /></svg>
        {:else}
          <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><rect x=".5" y=".5" width="9" height="9" stroke="currentColor" stroke-width="1" fill="none" /></svg>
        {/if}
      </button>
      <button type="button" class="ctl close" disabled={!isTauri} aria-label={t("common.close")} onmousedown={noFocus} onclick={close}>
        <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d="M0 0l10 10M10 0L0 10" stroke="currentColor" stroke-width="1" fill="none" /></svg>
      </button>
    </div>
  {/if}
</div>


<style>
  /* Same row, height and shape as the reader toolbar's buttons (.toolbar padding-top + 32px .tb),
     so the controls sit on the toolbar's line and not above it. */
  .chrome-right {
    position: fixed;
    /* Themes with floating panes (Aire, Cristal) inset the reader; follow it. */
    top: calc(var(--pane-inset, 0px) + var(--space-3));
    right: calc(var(--pane-inset, 0px) + var(--space-2));
    z-index: 60;
    display: flex;
    align-items: center;
    gap: var(--space-2);
    height: 32px;
    pointer-events: none;
  }
  .chrome-right > :global(*) {
    pointer-events: auto;
  }
  .controls {
    display: flex;
    gap: 2px;
    height: 32px;
    background: transparent;
    color: var(--text-secondary);
  }
  .ctl {
    position: relative;
    width: 36px;
    height: 32px;
    display: grid;
    place-items: center;
    padding: 0;
    border: 0;
    border-radius: var(--radius-md);
    background: transparent;
    color: inherit;
    cursor: default;
  }
  /* Maximized: the buttons look the same, but their hit area reaches the screen edge, so throwing
     the pointer into the top-right corner still closes the window. */
  .controls.max .ctl::after {
    content: "";
    position: absolute;
    left: -1px;
    right: -1px;
    bottom: 100%;
    height: calc(var(--pane-inset, 0px) + var(--space-3));
  }
  .controls.max .ctl.close::after {
    top: calc(-1 * (var(--pane-inset, 0px) + var(--space-3)));
    bottom: 0;
    left: 100%;
    right: auto;
    width: calc(var(--pane-inset, 0px) + var(--space-2));
    height: auto;
  }
  .controls.max .ctl.close::before {
    content: "";
    position: absolute;
    left: 0;
    right: 0;
    bottom: 100%;
    height: calc(var(--pane-inset, 0px) + var(--space-3));
  }
  .ctl:disabled { opacity: 0.45; pointer-events: none; }
  .ctl:hover { background: var(--surface-sunken); color: var(--text-primary); }
  .ctl:focus-visible { outline: 2px solid var(--border-focus); outline-offset: -2px; }
  .ctl.close:hover { background: var(--window-close-bg); color: var(--window-close-text); }

  /* Keep the header content that reaches the window corner (reader, Subscriptions, and the list without a pane beside it) clear of the three controls (3 x 36px, gaps, edge inset). */
  :global(html[data-window-controls] .reader > .toolbar),
  :global(html[data-window-controls] .subscriptions-view > .header),
  :global(html[data-window-controls] .at-window-edge header.toolbar) {
    padding-inline-end: 128px;
  }
  :global(html[data-window-controls][data-update-notice] .reader > .toolbar),
  :global(html[data-window-controls][data-update-notice] .subscriptions-view > .header),
  :global(html[data-window-controls][data-update-notice] .at-window-edge header.toolbar) {
    padding-inline-end: 344px;
  }
  :global(html[data-traffic-lights][data-update-notice] .reader > .toolbar),
  :global(html[data-traffic-lights][data-update-notice] .subscriptions-view > .header),
  :global(html[data-traffic-lights][data-update-notice] .at-window-edge header.toolbar) {
    padding-inline-end: 224px;
  }
</style>
