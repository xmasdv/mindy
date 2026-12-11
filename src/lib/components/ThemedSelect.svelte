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
    variant?: "bare" | "field";
    placeholder?: string;
    id?: string;
    class?: string;
    onchange: (value: string) => void;
  }
  let { value, options, label, disabled = false, variant = "bare", placeholder = "", id, class: className = "", onchange }: Props = $props();

  let trigger: HTMLButtonElement;
  let menu = $state<{ x: number; y: number; width: number } | null>(null);

  const selected = $derived(options.find((o) => o.value === value));
  const current = $derived(selected?.label ?? placeholder);
  const items = $derived(
    options.map((o): MenuItem => ({ label: o.label, icon: o.value === value ? "check" : "blank", run: () => onchange(o.value) })),
  );

  function open() {
    if (disabled) return;
    const rect = trigger.getBoundingClientRect();
    menu = { x: rect.left, y: rect.bottom + 4, width: rect.width };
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
  {id}
  class={["themed-select", variant, className]}
  aria-label={label}
  aria-haspopup="listbox"
  aria-expanded={menu !== null}
  {disabled}
  onclick={open}
  {onkeydown}
>
  <span class={["value", !selected && placeholder && "placeholder"]}>{current}</span>
  <Icon name="chevronDown" size={14} />
</button>
{#if menu}
  <Menu x={menu.x} y={menu.y} minWidth={variant === "field" ? menu.width : undefined} {items} {label} onclose={close} />
{/if}

<style>
  .themed-select {
    /* Explicit: a parent `.field` class must not turn the row into a column. */
    flex-direction: row;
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
  .themed-select.field {
    flex: none;
    width: 100%;
    min-height: 32px;
    height: auto;
    padding: 6px 10px;
    border: 1px solid var(--border-default);
    border-radius: var(--radius-sm);
    background: var(--surface-base);
    transition:
      border-color var(--dur-fast) var(--ease),
      box-shadow var(--dur-fast) var(--ease);
  }
  .themed-select.field:hover:not(:disabled) {
    border-color: var(--border-strong);
  }
  .themed-select.field:focus-visible {
    outline: none;
    border-color: var(--border-focus);
    box-shadow: 0 0 0 1px var(--border-focus);
  }
  .value.placeholder {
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
