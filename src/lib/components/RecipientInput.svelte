<script lang="ts">
  import { t, tp } from "#lib/i18n";
  import { tick } from "svelte";
  import { insertSuggestion, insertAddresses, recipientRange } from "#lib/recipient-suggestions";
  import { rankRecipients, type Suggestion } from "#lib/contacts/rank";
  import { contacts } from "#lib/stores/contacts.svelte";
  import type { Address } from "#lib/types";
  import ConfirmDialog from "./ConfirmDialog.svelte";

  let { label, id, value = $bindable(), input = $bindable(), memory, accountId, disabled = false, placeholder = "", oncommit }: {
    label: string; id: string; value: string; input?: HTMLInputElement; memory: Record<string, Address[]>; accountId: string; disabled?: boolean; placeholder?: string; oncommit?: () => void;
  } = $props();
  /** A group this big is inserted only after the user confirms. */
  const CONFIRM_ABOVE = 50;
  const listId = $derived(`recipients-${id}`);
  let focused = $state(false);
  let dismissed = $state(false);
  let cursor = $state(0);
  let active = $state(0);
  let askFor = $state<Extract<Suggestion, { kind: "group" }> | null>(null);

  $effect(() => {
    void contacts.ensureLoaded();
  });

  // Address book first, then the addresses this session has written to (the existing memory).
  const matches = $derived.by(() => {
    const [start, end] = recipientRange(value, cursor);
    const recent = Object.hasOwn(memory, accountId) ? memory[accountId] : [];
    return rankRecipients(contacts.book, value.slice(start, end), recent).slice(0, 8);
  });
  const open = $derived(focused && !dismissed && matches.length > 0 && !disabled);

  function update() {
    cursor = input?.selectionStart ?? value.length;
    dismissed = false;
    active = 0;
  }

  /** Puts the chosen text in the field and moves the caret after it. */
  async function place(result: { value: string; cursor: number }) {
    value = result.value;
    dismissed = true;
    await tick();
    input?.focus();
    input?.setSelectionRange(result.cursor, result.cursor);
    cursor = result.cursor;
    oncommit?.();
  }

  async function choose(suggestion: Suggestion) {
    if (suggestion.kind === "group") {
      if (suggestion.members.length > CONFIRM_ABOVE) {
        askFor = suggestion;
        return;
      }
      return insertGroup(suggestion);
    }
    await place(insertSuggestion(value, cursor, suggestion.address));
  }

  function insertGroup(group: Extract<Suggestion, { kind: "group" }>) {
    askFor = null;
    return place(insertAddresses(value, cursor, group.members));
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

  function rowKey(s: Suggestion): string {
    return s.kind === "group" ? `group:${s.group.id}` : `mail:${s.address.email}`;
  }
</script>

<div class="recipient-input">
  <input bind:this={input} bind:value {disabled} {placeholder} aria-label={label} role="combobox" aria-autocomplete="list" aria-expanded={open} aria-controls={listId} aria-activedescendant={open ? `${listId}-${active}` : undefined} spellcheck="false" autocomplete="off" onfocus={() => { focused = true; update(); }} onblur={() => (focused = false)} oninput={update} onclick={update} onkeyup={(event) => { if (event.key === "ArrowLeft" || event.key === "ArrowRight" || event.key === "Home" || event.key === "End") update(); }} onkeydown={keydown} />
  {#if open}
    <ul id={listId} role="listbox" aria-label={t("compose.recipientSuggestions", { label })}>
      {#each matches as suggestion, i (rowKey(suggestion))}
        <li id={`${listId}-${i}`} role="option" aria-selected={i === active} onpointerdown={(event) => { event.preventDefault(); void choose(suggestion); }}>
          {#if suggestion.kind === "group"}
            <strong class="name">{suggestion.group.name}</strong><span class="address">{tp("contacts.recipients.members", suggestion.members.length)}</span>
          {:else}
            {#if suggestion.address.name}<strong class="name">{suggestion.address.name}</strong>{/if}<span class="address">{suggestion.address.email}</span>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
</div>

{#if askFor}
  <ConfirmDialog
    title={t("contacts.recipients.bigGroupTitle", { name: askFor.group.name })}
    message={tp("contacts.recipients.bigGroupMessage", askFor.members.length)}
    confirmLabel={t("contacts.recipients.insertAll")}
    onconfirm={() => askFor && insertGroup(askFor)}
    oncancel={() => (askFor = null)}
  />
{/if}

<style>
  .recipient-input { position: relative; flex: 1; min-width: 0; }
  input { width: 100%; border: 0; outline: 0; background: transparent; color: inherit; font: inherit; }
  ul { position: absolute; z-index: 20; top: 100%; left: 0; right: 0; margin: 0; padding: 4px; list-style: none; background: var(--surface-overlay); color: var(--text-primary); border: 1px solid var(--border-default); border-radius: var(--radius-sm); box-shadow: var(--overlay-shadow); max-height: 220px; overflow: auto; }
  li { display: flex; align-items: baseline; gap: 8px; min-width: 0; padding: 6px 8px; cursor: pointer; }
  .name { flex: none; max-width: 60%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .address { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--text-secondary); }
  li[aria-selected="true"], li:hover { background: var(--selection-rest); color: var(--text-primary); }
</style>
