<script lang="ts">
  import { tr } from "#lib/locale.svelte";
  import { avatarColor, initials } from "#lib/avatar";
  import { extractEmail, isValidEmail, parseAddressList } from "#lib/format";
  import type { Address } from "#lib/types";
  import { untrack } from "svelte";
  import Icon from "./Icon.svelte";
  import RecipientInput from "./RecipientInput.svelte";

  // One recipient field as removable chips plus an input for the next one.
  // `value` stays the comma-separated string the draft stores (typed text included).
  let { label, id, value = $bindable(), input = $bindable(), memory, accountId, disabled = false, placeholder = "" }: {
    label: string; id: string; value: string; input?: HTMLInputElement; memory: Record<string, Address[]>; accountId: string; disabled?: boolean; placeholder?: string;
  } = $props();

  let chips = $state<string[]>(untrack(() => parseAddressList(value)));
  let pending = $state("");

  $effect(() => {
    const next = [...chips, ...parseAddressList(pending)].join(", ");
    if (next !== untrack(() => value)) value = next;
  });

  function parts(entry: string): { name: string; email: string } {
    const email = extractEmail(entry);
    const m = entry.match(/^\s*(.*?)\s*<[^>]*>\s*$/);
    const name = m ? m[1].replace(/^"(.*)"$/, "$1").replace(/\\(["\\])/g, "$1") : "";
    return { name: name || email, email };
  }

  function commit(all = true) {
    const list = parseAddressList(pending);
    if (!list.length) {
      pending = "";
      return;
    }
    const keep = all ? [] : list.slice(-1);
    chips.push(...list.slice(0, list.length - keep.length));
    pending = keep.join(", ");
  }

  function oninput() {
    // A separator typed or pasted closes the entries before it.
    if (/[,;\n]\s*$/.test(pending)) commit();
    else if (/[,;\n]/.test(pending) && parseAddressList(pending).length > 1) commit(false);
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.defaultPrevented) return;
    if (event.key === "Enter" && !event.ctrlKey && !event.metaKey && pending.trim()) {
      event.preventDefault();
      commit();
    } else if (event.key === "Backspace" && !pending && chips.length) {
      chips.pop();
    }
  }

  function remove(index: number) {
    chips.splice(index, 1);
    input?.focus();
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -- the wrapper only delegates input and key events of the real fields inside it (chips editor) -->
<div class="chips" {oninput} {onkeydown} onfocusout={() => commit()}>
  {#each chips as chip, i (chip + i)}
    {@const p = parts(chip)}
    <span class={["chip", !isValidEmail(p.email) && "bad"]} title={p.email}>
      <span class="av" aria-hidden="true" style:background={avatarColor(p.email)}>{initials({ name: p.name === p.email ? "" : p.name, email: p.email })}</span>
      <span class="name">{p.name}</span>
      <button type="button" class="x" {disabled} aria-label={`${tr("Remove", "Quitar")} ${p.name}`} onclick={() => remove(i)}><Icon name="x" size={12} /></button>
    </span>
  {/each}
  <RecipientInput {label} {id} bind:input bind:value={pending} {memory} {accountId} {disabled} {placeholder} oncommit={() => commit()} />
</div>

<style>
  .chips { display: flex; flex: 1; flex-wrap: wrap; align-items: center; gap: 4px 6px; min-width: 0; padding: 4px 0; }
  .chips :global(.recipient-input) { flex: 1 1 140px; }
  .chip { display: inline-flex; align-items: center; gap: 6px; height: 28px; padding: 0 4px 0 3px; border-radius: var(--radius-pill); background: var(--surface-sunken); font-weight: 500; max-width: 100%; }
  .chip.bad { background: var(--status-danger-bg); color: var(--status-danger); }
  .av { flex: none; display: grid; place-items: center; width: 22px; height: 22px; border-radius: 50%; color: var(--avatar-text); font-size: 10px; font-weight: 600; }
  .name { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .x { display: grid; place-items: center; width: 20px; height: 20px; padding: 0; border: 0; border-radius: 50%; background: transparent; color: var(--text-secondary); }
  .x:hover:not(:disabled) { background: var(--action-quiet-hover); color: var(--text-primary); }
</style>
