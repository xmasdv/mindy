<script lang="ts">
  import { createTypeahead, dismissOnOutside, isTypeaheadKey, placeInViewport } from "#lib/popup";
  import Icon from "./Icon.svelte";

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

  const uid = $props.id();
  const listId = `${uid}-list`;
  const optionId = (index: number) => `${uid}-opt-${index}`;

  let trigger = $state<HTMLButtonElement>();
  let list = $state<HTMLUListElement>();
  let open = $state<{ x: number; y: number; width: number } | null>(null);
  let active = $state(0);
  let left = $state(-9999);
  let top = $state(-9999);
  const typeahead = createTypeahead();

  const selected = $derived(options.find((o) => o.value === value));
  const current = $derived(selected?.label ?? placeholder);

  function show() {
    if (disabled || !trigger) return;
    const rect = trigger.getBoundingClientRect();
    active = Math.max(0, options.findIndex((o) => o.value === value));
    open = { x: rect.left, y: rect.bottom + 4, width: rect.width };
  }
  function close(restoreFocus = true) {
    open = null;
    if (restoreFocus) trigger?.focus();
  }
  function choose(index: number) {
    const option = options[index];
    close();
    if (option) onchange(option.value);
  }

  // Place the listbox, move focus into it, and dismiss on outside interaction.
  $effect(() => {
    if (!open || !list) return;
    const rect = list.getBoundingClientRect();
    const placed = placeInViewport(open.x, open.y, rect.width, rect.height, { width: window.innerWidth, height: window.innerHeight });
    left = placed.left;
    top = placed.top;
    list.focus();
    return dismissOnOutside(list, () => close(false), trigger);
  });
  // Keep the active option visible while navigating.
  $effect(() => {
    if (open && list) list.querySelector<HTMLElement>(`#${CSS.escape(optionId(active))}`)?.scrollIntoView?.({ block: "nearest" });
  });

  function onTriggerKeydown(event: KeyboardEvent) {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      show();
    }
  }

  function onListKeydown(event: KeyboardEvent) {
    const last = options.length - 1;
    const pressed = event.key;
    if (pressed === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      close();
    } else if (pressed === "ArrowDown") {
      event.preventDefault();
      active = active >= last ? 0 : active + 1;
    } else if (pressed === "ArrowUp") {
      event.preventDefault();
      active = active <= 0 ? last : active - 1;
    } else if (pressed === "Home") {
      event.preventDefault();
      active = 0;
    } else if (pressed === "End") {
      event.preventDefault();
      active = last;
    } else if (pressed === "Enter" || pressed === " ") {
      event.preventDefault();
      choose(active);
    } else if (pressed === "Tab") {
      close();
    } else if (isTypeaheadKey(event)) {
      const hit = typeahead(pressed, options.map((o) => o.label), active);
      if (hit >= 0) {
        event.preventDefault();
        active = hit;
      }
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
  aria-expanded={open !== null}
  aria-controls={open ? listId : undefined}
  {disabled}
  onclick={() => (open ? close() : show())}
  onkeydown={onTriggerKeydown}
>
  <span class={["value", !selected && placeholder && "placeholder"]}>{current}</span>
  <Icon name="chevronDown" size={14} />
</button>
{#if open}
  <ul
    bind:this={list}
    id={listId}
    class="listbox"
    role="listbox"
    aria-label={label}
    tabindex="-1"
    aria-activedescendant={optionId(active)}
    style:left="{left}px"
    style:top="{top}px"
    style:min-width={variant === "field" ? `${open.width}px` : undefined}
    onkeydown={onListKeydown}
  >
    {#each options as option, index (index)}
      <!-- Keyboard operation lives on the listbox (aria-activedescendant); options only need the pointer. -->
      <!-- svelte-ignore a11y_click_events_have_key_events -- keyboard selection is done by the listbox (aria-activedescendant); the option only adds the click -->
      <li
        id={optionId(index)}
        role="option"
        class={["option", index === active && "active"]}
        aria-selected={option.value === value}
        onpointermove={() => (active = index)}
        onclick={() => choose(index)}
      >
        <span class="ico">{#if option.value === value}<Icon name="check" size={15} />{/if}</span>
        <span class="text">{option.label}</span>
      </li>
    {/each}
  </ul>
{/if}

<style>
  .listbox {
    position: fixed;
    z-index: 60;
    min-width: 196px;
    max-height: 60vh;
    overflow-y: auto;
    margin: 0;
    padding: 5px;
    list-style: none;
    border: 1px solid var(--border-default);
    border-radius: var(--radius-popover);
    background: var(--surface-overlay);
    color: var(--text-primary);
    box-shadow: var(--overlay-shadow);
    animation: listbox-in var(--dur-fast) var(--ease);
    outline: none;
  }
  @keyframes listbox-in {
    from {
      opacity: 0;
      transform: translateY(-2px) scale(0.985);
    }
  }
  .option {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 7px 10px;
    border-radius: calc(var(--radius-popover) - 4px);
    white-space: nowrap;
    cursor: default;
    transition: background-color var(--dur-fast) var(--ease);
  }
  .option.active {
    background: var(--selection-rest);
  }
  .ico {
    display: grid;
    place-items: center;
    flex: none;
    width: 16px;
    color: var(--text-secondary);
  }
  .option[aria-selected="true"] .ico {
    color: var(--action-primary);
  }
  .text {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }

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
    outline: 2px solid var(--border-focus);
    outline-offset: 2px;
  }
  .themed-select:disabled {
    cursor: default;
    opacity: 0.6;
  }
  .themed-select :global(svg) {
    flex: none;
    color: var(--text-secondary);
    transition: transform var(--dur-fast) var(--ease);
  }
  .themed-select[aria-expanded="true"] :global(svg) {
    transform: rotate(180deg);
  }
  .themed-select.field {
    flex: none;
    width: 100%;
    min-height: 34px;
    height: auto;
    padding: 6px 10px 6px 11px;
    border: 1px solid var(--border-default);
    border-radius: var(--radius-md);
    background: var(--action-secondary);
    box-shadow: var(--btn-shadow);
    transition:
      background-color var(--dur-fast) var(--ease),
      border-color var(--dur-fast) var(--ease),
      box-shadow var(--dur-fast) var(--ease);
  }
  .themed-select.field:hover:not(:disabled) {
    background: var(--action-secondary-hover);
    border-color: var(--border-strong);
    box-shadow: var(--btn-shadow-hover);
  }
  .themed-select.field:focus-visible {
    outline: none;
    border-color: var(--border-focus);
    box-shadow: 0 0 0 3px var(--focus-ring);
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
