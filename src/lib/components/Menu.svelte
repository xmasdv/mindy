<script lang="ts" module>
  export interface MenuItem {
    label: string;
    icon?: string;
    danger?: boolean;
    disabled?: boolean;
    /** A non-interactive group title (e.g. an account) above the items that follow. */
    heading?: boolean;
    run: () => void;
  }
</script>

<script lang="ts">
  import Icon from "./Icon.svelte";

  interface Props {
    x: number;
    y: number;
    items: MenuItem[];
    label: string;
    /** Optional minimum width in px (e.g. the width of the trigger). */
    minWidth?: number;
    onclose: () => void;
  }
  let { x, y, items, label, minWidth, onclose }: Props = $props();

  let el: HTMLDivElement;
  let left = $state(0);
  let top = $state(0);

  $effect(() => {
    // Keep the menu inside the window.
    const rect = el.getBoundingClientRect();
    left = Math.min(x, window.innerWidth - rect.width - 8);
    top = Math.min(y, window.innerHeight - rect.height - 8);
    el.querySelector<HTMLElement>("[role=menuitem]:not(:disabled)")?.focus();
    const away = (event: PointerEvent) => {
      if (!el.contains(event.target as Node)) onclose();
    };
    const blur = () => onclose();
    document.addEventListener("pointerdown", away, true);
    window.addEventListener("blur", blur);
    window.addEventListener("resize", blur);
    return () => {
      document.removeEventListener("pointerdown", away, true);
      window.removeEventListener("blur", blur);
      window.removeEventListener("resize", blur);
    };
  });

  function onkeydown(event: KeyboardEvent) {
    const buttons = [...el.querySelectorAll<HTMLButtonElement>("[role=menuitem]:not(:disabled)")];
    const i = buttons.indexOf(document.activeElement as HTMLButtonElement);
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      onclose();
    } else if (event.key === "ArrowDown") {
      event.preventDefault();
      buttons[(i + 1) % buttons.length]?.focus();
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      buttons[(i - 1 + buttons.length) % buttons.length]?.focus();
    } else if (event.key === "Tab") {
      onclose();
    }
  }
</script>

<div bind:this={el} class="menu" role="menu" aria-label={label} tabindex="-1" style:left="{left}px" style:top="{top}px" style:min-width={minWidth ? `${minWidth}px` : undefined} {onkeydown}>
  {#each items as item, index (index)}
    {#if item.heading}
      <div class="heading" role="presentation">{item.label}</div>
    {:else}
    <button
      type="button"
      role="menuitem"
      class={["item", item.danger && "danger"]}
      disabled={item.disabled}
      onclick={() => {
        onclose();
        item.run();
      }}
    >
      {#if item.icon}<Icon name={item.icon} size={15} />{/if}
      {item.label}
    </button>
    {/if}
  {/each}
</div>

<style>
  .menu {
    position: fixed;
    z-index: 50;
    min-width: 190px;
    max-height: 60vh;
    overflow: auto;
    padding: var(--space-1);
    border: 1px solid var(--border-default);
    border-radius: var(--radius-lg);
    background: var(--surface-overlay);
    color: var(--text-primary);
    box-shadow: var(--overlay-shadow);
    animation: menu-in var(--dur-fast) var(--ease);
  }
  @keyframes menu-in {
    from {
      opacity: 0;
      transform: translateY(-2px);
    }
  }
  .item {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    width: 100%;
    padding: 6px 10px;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    text-align: start;
    white-space: nowrap;
  }
  .item:hover:not(:disabled),
  .item:focus-visible {
    background: var(--selection-rest);
    outline: none;
  }
  .heading {
    padding: 6px 10px 2px;
    color: var(--text-secondary);
    font-size: 0.75rem;
    font-weight: 600;
    white-space: nowrap;
  }
  .item:disabled {
    color: var(--text-disabled);
  }
  .item.danger {
    color: var(--status-danger);
  }
</style>
