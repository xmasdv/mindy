<script lang="ts" module>
  export interface ContextItem {
    label: string;
    icon?: string;
    danger?: boolean;
    disabled?: boolean;
    /** A non-interactive group title inside a submenu (e.g. an account). */
    heading?: boolean;
    /** Draw a divider above this item. */
    separator?: boolean;
    run?: () => void;
    /** Opens a submenu instead of running. */
    submenu?: ContextItem[];
    /** Shown when a submenu has no entries. */
    emptyLabel?: string;
  }
</script>

<script lang="ts">
  import { tr } from "#lib/locale.svelte";
  import Icon from "./Icon.svelte";

  interface Props {
    x: number;
    y: number;
    items: ContextItem[];
    label: string;
    onclose: () => void;
  }
  let { x, y, items, label, onclose }: Props = $props();

  let el = $state<HTMLDivElement>();
  let left = $state(-9999);
  let top = $state(-9999);
  let openSub = $state<number | null>(null);
  let flip = $state(false);

  // Position inside the window, take focus, and close on outside interaction.
  $effect(() => {
    if (!el) return;
    const previous = document.activeElement as HTMLElement | null;
    const rect = el.getBoundingClientRect();
    left = Math.max(4, Math.min(x, window.innerWidth - rect.width - 8));
    top = Math.max(4, Math.min(y, window.innerHeight - rect.height - 8));
    flip = left + rect.width + 230 > window.innerWidth;
    first(el)?.focus();
    const away = (event: PointerEvent) => {
      if (!el?.contains(event.target as Node)) onclose();
    };
    const dismiss = () => onclose();
    document.addEventListener("pointerdown", away, true);
    window.addEventListener("blur", dismiss);
    window.addEventListener("resize", dismiss);
    window.addEventListener("wheel", dismiss, { passive: true });
    return () => {
      document.removeEventListener("pointerdown", away, true);
      window.removeEventListener("blur", dismiss);
      window.removeEventListener("resize", dismiss);
      window.removeEventListener("wheel", dismiss);
      if (previous?.isConnected && !document.activeElement?.closest("dialog, [role=dialog]")) previous.focus?.();
    };
  });

  /** The enabled item buttons that belong directly to one menu level. */
  function levelItems(menu: Element): HTMLButtonElement[] {
    return [...menu.querySelectorAll<HTMLButtonElement>(":scope > [role=menuitem], :scope > .wrap > [role=menuitem]")].filter((b) => !b.disabled);
  }
  const first = (menu: Element) => levelItems(menu)[0];

  function onkeydown(event: KeyboardEvent) {
    const active = document.activeElement as HTMLElement | null;
    const menu = active?.closest("[role=menu]") ?? el;
    if (!menu || !el) return;
    const buttons = levelItems(menu);
    const i = buttons.indexOf(active as HTMLButtonElement);
    const move = (to: number) => {
      event.preventDefault();
      buttons[(to + buttons.length) % buttons.length]?.focus();
    };
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      onclose();
    } else if (event.key === "ArrowDown") move(i + 1);
    else if (event.key === "ArrowUp") move(i < 0 ? -1 : i - 1);
    else if (event.key === "Home") move(0);
    else if (event.key === "End") move(-1);
    else if (event.key === "ArrowRight" && active?.dataset.sub !== undefined) {
      event.preventDefault();
      openSubmenu(Number(active.dataset.sub), true);
    } else if (event.key === "ArrowLeft" && menu !== el) {
      event.preventDefault();
      const owner = openSub;
      openSub = null;
      el.querySelector<HTMLElement>(`[data-sub="${owner}"]`)?.focus();
    } else if (event.key === "Tab") {
      event.preventDefault();
      onclose();
    }
  }

  function openSubmenu(index: number, focus = false) {
    openSub = index;
    if (focus) {
      queueMicrotask(() => {
        const sub = el?.querySelector(`[data-sub="${index}"]`)?.parentElement?.querySelector(":scope > [role=menu]");
        if (sub) first(sub)?.focus();
      });
    }
  }

  function choose(item: ContextItem, index: number) {
    if (item.submenu) return openSubmenu(index, true);
    onclose();
    item.run?.();
  }
</script>

<div bind:this={el} class="menu" role="menu" aria-label={label} tabindex="-1" style:left="{left}px" style:top="{top}px" {onkeydown}>
  {#each items as item, index (item.label)}
    {#if item.separator}<div class="sep" role="separator"></div>{/if}
    <div class="wrap" role="none" onpointerleave={(event) => { if (item.submenu && openSub === index && !event.currentTarget.contains(document.activeElement)) openSub = null; }}>
      <button
        type="button"
        role="menuitem"
        class={["item", item.danger && "danger", openSub === index && "active"]}
        disabled={item.disabled}
        data-sub={item.submenu ? index : undefined}
        aria-haspopup={item.submenu ? "menu" : undefined}
        aria-expanded={item.submenu ? openSub === index : undefined}
        onpointerenter={() => { if (!item.disabled) openSub = item.submenu ? index : null; }}
        onclick={() => choose(item, index)}
      >
        <span class="ico">{#if item.icon}<Icon name={item.icon} size={15} />{/if}</span>
        <span class="text">{item.label}</span>
        {#if item.submenu}<span class="chev" aria-hidden="true"><Icon name="chevronRight" size={13} /></span>{/if}
      </button>
      {#if item.submenu && openSub === index}
        <div class={["menu sub", flip && "flip"]} role="menu" aria-label={item.label}>
          {#each item.submenu as sub, subIndex (subIndex)}
            {#if sub.heading}
              <div class="heading" role="presentation">{sub.label}</div>
            {:else}
            <button type="button" role="menuitem" class="item" disabled={sub.disabled} onclick={() => choose(sub, index)}>
              <span class="ico">{#if sub.icon}<Icon name={sub.icon} size={15} />{/if}</span>
              <span class="text">{sub.label}</span>
            </button>
            {/if}
          {:else}
            <div class="empty">{item.emptyLabel ?? tr("No folders", "Sin carpetas")}</div>
          {/each}
        </div>
      {/if}
    </div>
  {/each}
</div>

<style>
  .heading {
    padding: 6px 10px 2px;
    color: var(--text-secondary);
    font-size: 0.75rem;
    font-weight: 600;
    white-space: nowrap;
  }
  .menu {
    position: fixed;
    z-index: 60;
    min-width: 220px;
    padding: var(--space-1);
    border: 1px solid var(--border-default);
    border-radius: var(--radius-lg);
    background: var(--surface-overlay);
    color: var(--text-primary);
    box-shadow: var(--overlay-shadow);
    animation: menu-in var(--dur-fast) var(--ease);
    outline: none;
  }
  .menu.sub {
    position: absolute;
    inset-inline-start: calc(100% - 2px);
    top: -5px;
    max-height: min(60vh, 360px);
    overflow-y: auto;
    min-width: 200px;
    max-width: 280px;
  }
  .menu.sub.flip {
    inset-inline-start: auto;
    inset-inline-end: calc(100% - 2px);
  }
  @keyframes menu-in {
    from {
      opacity: 0;
      transform: translateY(-2px);
    }
  }
  .wrap {
    position: relative;
  }
  .sep {
    height: 1px;
    margin: var(--space-1) var(--space-2);
    background: var(--border-subtle);
  }
  .item {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    width: 100%;
    padding: 6px 10px 6px 8px;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: inherit;
    text-align: start;
    white-space: nowrap;
  }
  .ico {
    display: grid;
    place-items: center;
    flex: none;
    width: 16px;
    color: var(--text-secondary);
  }
  .text {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .chev {
    display: grid;
    color: var(--text-secondary);
  }
  .item:hover:not(:disabled),
  .item:focus-visible,
  .item.active {
    background: var(--selection-rest);
    outline: none;
  }
  .item:disabled {
    color: var(--text-disabled);
  }
  .item:disabled .ico {
    color: var(--text-disabled);
  }
  .item.danger,
  .item.danger .ico {
    color: var(--status-danger);
  }
  .empty {
    padding: 6px 10px;
    color: var(--text-secondary);
    font-size: var(--text-sm);
  }
</style>
