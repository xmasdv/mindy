<script lang="ts">
  import Icon from "./Icon.svelte";
  import Menu, { type MenuItem } from "./Menu.svelte";

  interface Option {
    value: string;
    label: string;
  }
  interface Props {
    value: string;
    options: Option[];
    label: string;
    disabled?: boolean;
    onchange: (value: string) => void;
  }
  let { value, options, label, disabled = false, onchange }: Props = $props();

  let trigger: HTMLButtonElement;
  let menu = $state<{ x: number; y: number } | null>(null);

  const current = $derived(options.find((o) => o.value === value)?.label ?? "");
  const items = $derived(
    options.map((o): MenuItem => ({ label: o.label, icon: o.value === value ? "check" : "blank", run: () => onchange(o.value) })),
  );

  function open() {
    if (disabled) return;
    const rect = trigger.getBoundingClientRect();
    menu = { x: rect.left, y: rect.bottom + 4 };
  }
  function close() {
    menu = null;
    trigger?.focus();
  }
  function onkeydown(event: KeyboardEvent) {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      open();
    }
  }
</script>

<button
  bind:this={trigger}
  type="button"
  class="themed-select"
  aria-label={label}
  aria-haspopup="listbox"
  aria-expanded={menu !== null}
  {disabled}
  onclick={open}
  {onkeydown}
>
  <span class="value">{current}</span>
  <Icon name="chevronDown" size={14} />
</button>
{#if menu}
  <Menu x={menu.x} y={menu.y} {items} {label} onclose={close} />
{/if}

<style>
  .themed-select {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: var(--space-2);
    height: 36px;
    padding: 0 6px 0 0;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-primary);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .themed-select:hover:not(:disabled) {
    color: var(--text-primary);
  }
  .themed-select:focus-visible {
    outline: 2px solid var(--action-primary);
    outline-offset: 2px;
  }
  .themed-select:disabled {
    cursor: default;
    opacity: 0.6;
  }
  .themed-select :global(svg) {
    flex: none;
    color: var(--text-secondary);
  }
  .value {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
