<script lang="ts">
  import { tr } from "#lib/locale.svelte";
  import { tick } from "svelte";
  import { suggestionsForAccount, insertSuggestion, recipientRange } from "#lib/recipient-suggestions";
  import type { Address } from "#lib/types";

  let { label, id, value = $bindable(), input = $bindable(), memory, accountId, disabled = false, placeholder = "", oncommit }: {
    label: string; id: string; value: string; input?: HTMLInputElement; memory: Record<string, Address[]>; accountId: string; disabled?: boolean; placeholder?: string; oncommit?: () => void;
  } = $props();
  const listId = $derived(`recipients-${id}`);
  let focused = $state(false);
  let dismissed = $state(false);
  let cursor = $state(0);
  let active = $state(0);
  const matches = $derived.by(() => {
    const [start, end] = recipientRange(value, cursor);
    return suggestionsForAccount(memory, accountId, value.slice(start, end)).slice(0, 8);
  });
  const open = $derived(focused && !dismissed && matches.length > 0 && !disabled);

  function update() {
    cursor = input?.selectionStart ?? value.length;
    dismissed = false;
    active = 0;
  }
  async function choose(address: Address) {
    const result = insertSuggestion(value, cursor, address);
    value = result.value;
    dismissed = true;
    await tick();
    input?.focus();
    input?.setSelectionRange(result.cursor, result.cursor);
    cursor = result.cursor;
    oncommit?.();
  }
  function keydown(event: KeyboardEvent) {
    if (!open) return;
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      active = (active + (event.key === "ArrowDown" ? 1 : -1) + matches.length) % matches.length;
    } else if (event.key === "Enter" && !event.ctrlKey && !event.metaKey) {
      event.preventDefault();
      void choose(matches[active] ?? matches[0]);
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      dismissed = true;
    }
  }
</script>

<div class="recipient-input">
  <input bind:this={input} bind:value {disabled} {placeholder} aria-label={label} role="combobox" aria-autocomplete="list" aria-expanded={open} aria-controls={listId} aria-activedescendant={open ? `${listId}-${active}` : undefined} spellcheck="false" autocomplete="off" onfocus={() => { focused = true; update(); }} onblur={() => (focused = false)} oninput={update} onclick={update} onkeyup={(event) => { if (event.key === "ArrowLeft" || event.key === "ArrowRight" || event.key === "Home" || event.key === "End") update(); }} onkeydown={keydown} />
  {#if open}
    <ul id={listId} role="listbox" aria-label={tr(`${label} suggestions`, `Sugerencias para ${label}`)}>
      {#each matches as address, i (address.email)}
        <li id={`${listId}-${i}`} role="option" aria-selected={i === active} onpointerdown={(event) => { event.preventDefault(); void choose(address); }}>
          {#if address.name}<strong class="name">{address.name}</strong>{/if}<span class="address">{address.email}</span>
        </li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  .recipient-input { position: relative; flex: 1; min-width: 0; }
  input { width: 100%; border: 0; outline: 0; background: transparent; color: inherit; font: inherit; }
  ul { position: absolute; z-index: 20; top: 100%; left: 0; right: 0; margin: 0; padding: 4px; list-style: none; background: var(--surface-overlay); color: var(--text-primary); border: 1px solid var(--border-default); border-radius: var(--radius-sm); box-shadow: var(--overlay-shadow); max-height: 220px; overflow: auto; }
  li { display: flex; align-items: baseline; gap: 8px; min-width: 0; padding: 6px 8px; cursor: pointer; }
  .name { flex: none; max-width: 60%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .address { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--text-secondary); }
  li[aria-selected="true"], li:hover { background: var(--selection-rest); color: var(--text-primary); }
</style>
