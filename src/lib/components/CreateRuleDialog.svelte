<script lang="ts">
  import { onMount } from "svelte";
  import { api, errorMessage } from "#lib/api";
  import { tr } from "#lib/locale.svelte";
  import { targetLabel } from "#lib/move-targets";
  import { appliedText, buildQuickRule, targetFolders, type RuleSeed } from "#lib/rules";
  import { mail } from "#lib/store.svelte";
  import { toasts } from "#lib/toast.svelte";
  import Modal from "./Modal.svelte";

  let { seed, onclose }: { seed: RuleSeed; onclose: () => void } = $props();

  // svelte-ignore state_referenced_locally -- the seed is fixed while the dialog is open
  const accountId = seed.accountId;
  const account = $derived(mail.accounts.find((a) => a.id === accountId));
  const folders = $derived(targetFolders(mail.folders[accountId]));
  let folder = $state("");
  let applyExisting = $state(false);
  let markRead = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);

  onMount(() => {
    if (!mail.folders[accountId]) void mail.loadFolders(accountId);
  });

  async function save() {
    if (!folder || busy) return;
    busy = true;
    error = null;
    try {
      const saved = await api.saveRule(buildQuickRule({ accountId, email: seed.email, folder, markRead }));
      toasts.success(tr("Rule created. It runs while Mindy is open.", "Regla creada. Se ejecuta mientras Mindy está abierto."));
      onclose();
      if (applyExisting) {
        try {
          const result = await api.applyRuleNow(saved.id);
          toasts.success(appliedText(result.matched, result.moved));
          if (result.moved || result.matched) void mail.refresh();
        } catch (e) {
          toasts.error(tr(`Could not apply the rule to existing mail: ${errorMessage(e)}`, `No se pudo aplicar la regla al correo existente: ${errorMessage(e)}`));
        }
      }
    } catch (e) {
      error = errorMessage(e);
      busy = false;
    }
  }
</script>

<Modal label={tr("Create rule", "Crear regla")} width="460px" onrequestclose={onclose}>
  <form class="rule-dialog" onsubmit={(e) => { e.preventDefault(); void save(); }}>
    <h2>{tr("Create rule", "Crear regla")}</h2>
    <p class="when">
      {tr("If the sender is", "Si el remitente es")} <strong>{seed.email}</strong>
      {#if account}<span class="hint">· {account.email}</span>{/if}
    </p>
    <div class="field">
      <label for="rule-folder">{tr("Move to", "Mover a")}</label>
      <select id="rule-folder" class="select" bind:value={folder} disabled={busy}>
        <option value="" disabled>{folders.length || !mail.foldersLoading[accountId] ? tr("Choose a folder…", "Elige una carpeta…") : tr("Loading folders…", "Cargando carpetas…")}</option>
        {#each folders as f (f.path)}<option value={f.path}>{targetLabel(f)}</option>{/each}
      </select>
    </div>
    <label class="check"><input type="checkbox" bind:checked={markRead} disabled={busy} /> <span>{tr("Mark as read", "Marcar como leído")}</span></label>
    <label class="check"><input type="checkbox" bind:checked={applyExisting} disabled={busy} /> <span>{tr("Also apply to existing messages", "Aplicar también a los correos existentes")}</span></label>
    <p class="hint note">{tr("Rules only run while Mindy is open.", "Las reglas solo se ejecutan mientras Mindy está abierto.")}</p>
    {#if error}<div class="alert" role="alert">{error}</div>{/if}
    <div class="actions">
      <button class="btn" type="button" onclick={onclose} disabled={busy}>{tr("Cancel", "Cancelar")}</button>
      <button class="btn primary" type="submit" disabled={!folder || busy}>
        {#if busy}<span class="spinner"></span>{/if}
        {tr("Save", "Guardar")}
      </button>
    </div>
  </form>
</Modal>

<style>
  .rule-dialog {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-5) var(--space-6) var(--space-4);
  }
  h2 {
    margin: 0;
    font-size: var(--text-lg);
    font-weight: 600;
  }
  .when {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .check {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    cursor: pointer;
  }
  .note {
    margin: 0;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
    margin-top: var(--space-2);
  }
</style>
