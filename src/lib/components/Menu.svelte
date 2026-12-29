<script lang="ts" module>
  export interface MenuItem {
    label: string;
    icon?: string;
    danger?: boolean;
    disabled?: boolean;
    /** A non-interactive group title (e.g. an account) above the items that follow. */
    heading?: boolean;
    /** Draw a divider above this item. */
    separator?: boolean;
    /** Optional keyboard shortcut hint shown muted on the right. */
    shortcut?: string;
    run?: () => void;
    /** Opens a submenu instead of running. */
    submenu?: MenuItem[];
  }
</script>

<script lang="ts">
  import { untrack } from "svelte";
  import { modals } from "#lib/modal-state.svelte";
  import { createTypeahead, dismissOnOutside, isTypeaheadKey, placeInViewport } from "#lib/popup";
  import Icon from "./Icon.svelte";

  // The one menu primitive: action menus, context menus and submenus.
  interface Props {
    x: number;
    y: number;
    items: MenuItem[];
    label: string;
    /** Optional minimum width in px (e.g. the width of the trigger). */
    minWidth?: number;
    /** Shown inside a submenu that has no entries. */
    emptyLabel?: string;
    onclose: () => void;
  }
  let { x, y, items, label, minWidth, emptyLabel, onclose }: Props = $props();

  let el = $state<HTMLDivElement>();
  let left = $state(-9999);
  let top = $state(-9999);
  let openSub = $state<number | null>(null);
  let flip = $state(false);
  const typeahead = createTypeahead();
  // Submenus are absolutely positioned, so only submenu-less menus may scroll (overflow would clip them).
  const hasSubmenu = $derived(items.some((item) => item.submenu));
  // Reserve the icon column only when some entry has an icon.
  const hasIcons = $derived(items.some((item) => item.icon || item.submenu?.some((sub) => sub.icon)));

  // Keep the menu inside the window.
  $effect(() => {
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const placed = placeInViewport(x, y, rect.width, rect.height, { width: window.innerWidth, height: window.innerHeight });
    left = placed.left;
    top = placed.top;
    flip = placed.left + rect.width + 230 > window.innerWidth;
  });

  // The page's shortcuts stand aside while a menu is open.
  $effect(() => modals.registerMenu());

  // Take focus, dismiss on outside interaction, give focus back to the opener on close.
  $effect(() => {
    const menu = el;
    if (!menu) return;
    const opener = document.activeElement as HTMLElement | null;
    // Focusing the menu can synchronously blur another widget (e.g. the rich-text editor) whose
    // blur handler updates $state; untrack keeps that side effect from re-triggering this effect.
    untrack(() => levelItems(menu)[0]?.focus());
    const stop = dismissOnOutside(menu, onclose);
    return () => {
      stop();
      const active = document.activeElement;
      const lost = !active || active === document.body || menu.contains(active);
      if (lost && opener?.isConnected) opener.focus?.();
    };
  });

  /** The enabled item buttons that belong directly to one menu level. */
  function levelItems(menu: Element): HTMLButtonElement[] {
    return [...menu.querySelectorAll<HTMLButtonElement>(":scope > [role=menuitem], :scope > .wrap > [role=menuitem]")].filter((b) => !b.disabled);
  }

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
    const pressed = event.key;
    if (pressed === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      onclose();
    } else if (pressed === "ArrowDown") move(i + 1);
    else if (pressed === "ArrowUp") move(i < 0 ? -1 : i - 1);
    else if (pressed === "Home") move(0);
    else if (pressed === "End") move(-1);
    else if (pressed === "ArrowRight" && active?.dataset.sub !== undefined) {
      event.preventDefault();
      openSubmenu(Number(active.dataset.sub), true);
    } else if (pressed === "ArrowLeft" && menu !== el) {
      event.preventDefault();
      const owner = openSub;
      openSub = null;
      el.querySelector<HTMLElement>(`[data-sub="${owner}"]`)?.focus();
    } else if (pressed === "Tab") {
      event.preventDefault();
      onclose();
    } else if (isTypeaheadKey(event)) {
      const hit = typeahead(pressed, buttons.map((b) => b.textContent?.trim() ?? ""), i);
      if (hit >= 0) {
        event.preventDefault();
        buttons[hit]?.focus();
      }
    }
  }

  function openSubmenu(index: number, focus = false) {
    openSub = index;
    if (focus) {
      queueMicrotask(() => {
        const sub = el?.querySelector(`[data-sub="${index}"]`)?.parentElement?.querySelector(":scope > [role=menu]");
        if (sub) levelItems(sub)[0]?.focus();
      });
    }
  }

  function choose(item: MenuItem, index: number) {
    if (item.submenu) return openSubmenu(index, true);
    onclose();
    item.run?.();
  }
</script>

<div bind:this={el} class={["menu", !hasSubmenu && "scroll"]} role="menu" aria-label={label} tabindex="-1" style:left="{left}px" style:top="{top}px" style:min-width={minWidth ? `${minWidth}px` : undefined} {onkeydown}>
  {#each items as item, index (index)}
    {#if item.heading}
      <div class="heading" role="presentation">{item.label}</div>
    {:else}
      {#if item.separator}<div class="sep" role="separator"></div>{/if}
      <div
        class="wrap"
        role="none"
        onpointerleave={(event) => {
          if (item.submenu && openSub === index && !event.currentTarget.contains(document.activeElement)) openSub = null;
        }}
      >
        <button
          type="button"
          role="menuitem"
          class={["item", item.danger && "danger", openSub === index && "active"]}
          disabled={item.disabled}
          data-sub={item.submenu ? index : undefined}
          aria-haspopup={item.submenu ? "menu" : undefined}
          aria-expanded={item.submenu ? openSub === index : undefined}
          onpointerenter={() => {
            if (!item.disabled) openSub = item.submenu ? index : null;
          }}
          onclick={() => choose(item, index)}
        >
          {#if hasIcons}<span class="ico">{#if item.icon}<Icon name={item.icon} size={15} />{/if}</span>{/if}
          <span class="text">{item.label}</span>
          {#if item.shortcut}<span class="shortcut" aria-hidden="true">{item.shortcut}</span>{/if}
          {#if item.submenu}<span class="chev" aria-hidden="true"><Icon name="chevronRight" size={13} /></span>{/if}
        </button>
        {#if item.submenu && openSub === index}
          <div class={["menu sub", flip && "flip"]} role="menu" aria-label={item.label}>
            {#each item.submenu as sub, subIndex (subIndex)}
              {#if sub.heading}
                <div class="heading" role="presentation">{sub.label}</div>
              {:else}
                <button type="button" role="menuitem" class="item" disabled={sub.disabled} onclick={() => choose(sub, index)}>
                  {#if hasIcons}<span class="ico">{#if sub.icon}<Icon name={sub.icon} size={15} />{/if}</span>{/if}
                  <span class="text">{sub.label}</span>
                  {#if sub.shortcut}<span class="shortcut" aria-hidden="true">{sub.shortcut}</span>{/if}
                </button>
              {/if}
            {:else}
              {#if emptyLabel}<div class="empty">{emptyLabel}</div>{/if}
            {/each}
          </div>
        {/if}
      </div>
    {/if}
  {/each}
</div>

<style>
  .menu {
    position: fixed;
    z-index: 60;
    min-width: 196px;
    padding: 5px;
    border: 1px solid var(--border-default);
    border-radius: var(--radius-popover);
    background: var(--surface-overlay);
    color: var(--text-primary);
    box-shadow: var(--overlay-shadow);
    animation: menu-in var(--dur-fast) var(--ease);
    outline: none;
  }
  .menu.scroll {
    max-height: 60vh;
    overflow-y: auto;
  }
  .menu.sub {
    position: absolute;
    z-index: auto;
    inset-inline-start: calc(100% - 2px);
    top: -6px;
    max-height: min(60vh, 360px);
    overflow-y: auto;
    min-width: 204px;
    max-width: 280px;
  }
  .menu.sub.flip {
    inset-inline-start: auto;
    inset-inline-end: calc(100% - 2px);
  }
  @keyframes menu-in {
    from {
      opacity: 0;
      transform: translateY(-2px) scale(0.985);
    }
  }
  .wrap {
    position: relative;
  }
  .heading {
    padding: 6px 10px 4px;
    color: var(--text-secondary);
    font-size: var(--text-xs);
    font-weight: 600;
    letter-spacing: 0.03em;
    text-transform: uppercase;
    white-space: nowrap;
  }
  .sep {
    height: 1px;
    margin: 5px 6px;
    background: var(--border-subtle);
  }
  .item {
    display: flex;
    align-items: center;
    gap: 9px;
    width: 100%;
    padding: 7px 10px;
    border: 0;
    border-radius: calc(var(--radius-popover) - 4px);
    background: transparent;
    color: inherit;
    text-align: start;
    white-space: nowrap;
    transition:
      background-color var(--dur-fast) var(--ease),
      color var(--dur-fast) var(--ease);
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
  .shortcut {
    margin-inline-start: auto;
    padding-inline-start: var(--space-3);
    font-size: var(--text-xs);
    color: var(--text-secondary);
    font-variant-numeric: tabular-nums;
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
  .item:disabled .ico,
  .item:disabled .shortcut {
    color: var(--text-disabled);
  }
  .item.danger,
  .item.danger .ico {
    color: var(--status-danger);
  }
  .item.danger:hover:not(:disabled),
  .item.danger:focus-visible {
    background: var(--status-danger-bg);
  }
  .empty {
    padding: 7px 10px;
    color: var(--text-secondary);
    font-size: var(--text-sm);
  }
</style>
