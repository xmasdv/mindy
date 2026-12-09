<script lang="ts">
  import { onMount } from "svelte";
  import { api, errorMessage } from "$lib/api";
  import { IdentitySelection, type IdentitySelectionState } from "$lib/identity-selection";
  import { mail } from "$lib/store.svelte";
  import type { Identity } from "$lib/types";

  let view = $state<IdentitySelectionState>({ accountId: "", selectedId: "", identities: [], error: null, loading: false });
  const selection = new IdentitySelection(api.listIdentities, (state) => { view = state; });
  let editing = $state("");
  let displayName = $state("");
  let email = $state("");
  let replyTo = $state("");
  let busy = $state(false);
  let error = $state<string | null>(null);

  function clear() { editing = ""; displayName = ""; email = ""; replyTo = ""; error = null; }
  function switchAccount(id: string) { clear(); void selection.switchAccount(id); }
  function edit(identity: Identity) {
    editing = identity.id; displayName = identity.displayName; email = identity.email; replyTo = identity.replyTo ?? ""; error = null;
  }
  async function save() {
    if (!view.accountId || busy) return;
    busy = true; error = null;
    try {
      await api.saveIdentity(view.accountId, { id: editing, displayName, email, replyTo: replyTo.trim() || null });
      clear();
      await selection.switchAccount(view.accountId);
    } catch (e) { error = errorMessage(e); }
    finally { busy = false; }
  }
  async function remove(id: string) {
    if (!view.accountId || busy) return;
    busy = true; error = null;
    try {
      await api.deleteIdentity(view.accountId, id);
      if (editing === id) clear();
      await selection.switchAccount(view.accountId);
    } catch (e) { error = errorMessage(e); }
    finally { busy = false; }
  }
  onMount(() => { if (mail.accounts[0]) switchAccount(mail.accounts[0].id); });
</script>

<section aria-labelledby="identities-title">
  <h3 id="identities-title">Sender identities</h3>
  <p>Configure aliases for an account. Your provider must allow the sender address. Only settings you enter are saved.</p>
  {#if mail.accounts.length}
    <label class="field"><span>Account</span>
      <select class="select" aria-label="Identity account" value={view.accountId} disabled={busy} onchange={(e) => switchAccount(e.currentTarget.value)}>
        {#each mail.accounts as account (account.id)}<option value={account.id}>{account.email}</option>{/each}
      </select>
    </label>
    {#if view.loading}<p>Loading identities…</p>{/if}
    {#if view.error}<div class="alert" role="alert">Could not load identities: {view.error}</div>{/if}
    <ul aria-label="Sender identities">
      {#each view.identities as identity (identity.id)}
        <li><span>{identity.displayName} &lt;{identity.email}&gt;{identity.replyTo ? ` · Reply-To: ${identity.replyTo}` : ""}</span>
          <button type="button" class="btn" disabled={busy} onclick={() => edit(identity)}>Edit</button>
          <button type="button" class="btn danger" disabled={busy} onclick={() => remove(identity.id)}>Delete</button>
        </li>
      {/each}
    </ul>
    <div class="fields">
      <h4>{editing ? "Edit identity" : "New identity"}</h4>
      <label class="field"><span>Display name</span><input class="input" bind:value={displayName} disabled={busy} /></label>
      <label class="field"><span>Sender address</span><input class="input" type="email" bind:value={email} disabled={busy} /></label>
      <label class="field"><span>Reply-To (optional)</span><input class="input" type="email" bind:value={replyTo} disabled={busy} /></label>
      {#if error}<div class="alert" role="alert">{error}</div>{/if}
      <div class="actions"><button class="btn primary" type="button" disabled={busy || view.loading || !email.trim()} onclick={save}>Save identity</button>
        {#if editing}<button class="btn" type="button" disabled={busy} onclick={clear}>Cancel edit</button>{/if}</div>
    </div>
  {:else}<p>Add an account to configure identities.</p>{/if}
</section>

<style>
  section { padding: var(--space-4) var(--space-5); }
  h3 { margin: 0; font-size: var(--text-lg); }
  h4 { margin: var(--space-3) 0 0; }
  p { color: var(--text-secondary); }
  .field { display: flex; flex-direction: column; gap: 4px; }
  .fields { display: flex; flex-direction: column; gap: var(--space-2); }
  ul { padding: 0; list-style: none; }
  li, .actions { display: flex; align-items: center; gap: var(--space-2); }
  li { padding: 4px 0; }
  li span { flex: 1; overflow-wrap: anywhere; }
</style>
