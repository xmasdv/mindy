<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "#lib/api";
  import { userMessage } from "#lib/errors";
  import { tr } from "#lib/locale.svelte";
  import { appliedPartially, appliedText, buildQuickRule, defaultQuickField, quickAddress, quickFields, ruleFolderLabel, targetFolders, type QuickField, type RuleSeed } from "#lib/rules";
  import { mail } from "#lib/store.svelte";
  import { toasts } from "#lib/toast.svelte";
  import Modal from "./Modal.svelte";
  import ThemedSelect from "./ThemedSelect.svelte";
  import Segmented from "./settings/Segmented.svelte";

  const uid = $props.id();
  let { seed, onclose }: { seed: RuleSeed; onclose: () => void } = $props();

  // svelte-ignore state_referenced_locally -- the seed is fixed while the dialog is open
  const accountId = seed.accountId;
  const account = $derived(mail.accounts.find(accountId));
  const folders = $derived(targetFolders(mail.accounts.folders[accountId]));
  // svelte-ignore state_referenced_locally -- the seed is fixed while the dialog is open
  let field = $state<QuickField>(defaultQuickField(seed));
  const address = $derived(quickAddress(seed, field));
  const fieldOptions = $derived(
    quickFields(seed).map((f) => ({ value: f, label: f === "fromAddress" ? tr("Sender", "Remitente") : tr("Recipient", "Destinatario") })),
  );
  let folder = $state("");
  let applyExisting = $state(false);
  let markRead = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);

  onMount(() => {
    if (!mail.accounts.folders[accountId]) void mail.loadFolders(accountId);
  });

  async function save() {
    if (!folder || !address || busy) return;
    busy = true;
    error = null;
    try {
      const saved = await api.saveRule(buildQuickRule({ accountId, email: address, folder, markRead, field }));
      toasts.success(tr("Rule created. It runs while Mindy is open.", "Regla creada. Se ejecuta mientras Mindy está abierto."));
      onclose();
      if (applyExisting) {
        try {
          const result = await api.applyRuleNow(saved.id);
          toasts[appliedPartially(result) ? "error" : "success"](appliedText(result));
          if (result.moved || result.matched) void mail.refresh();
        } catch (e) {
          toasts.error(tr(`Could not apply the rule to existing mail: ${userMessage(e)}`, `No se pudo aplicar la regla al correo existente: ${userMessage(e)}`));
        }
      }
    } catch (e) {
      error = userMessage(e);
      busy = false;
    }
  }
</script>

<Modal labelledby="{uid}-title" width="460px" onrequestclose={onclose}>
  <form class="rule-dialog" onsubmit={(e) => { e.preventDefault(); void save(); }}>
    <h2 id="{uid}-title">{tr("Create rule", "Crear regla")}</h2>
    <div class="field">
      <span class="field-label">{tr("Match the address of the", "Coincidir con la dirección del")}</span>
      <Segmented options={fieldOptions} name="rule-field" label={tr("Sender or recipient", "Remitente o destinatario")} value={field} onchange={(f) => (field = f)} />
    </div>
    <p class="when">
      {field === "fromAddress" ? tr("If the sender is", "Si el remitente es") : tr("If the recipient is", "Si el destinatario es")} <strong>{address}</strong>
      {#if account}<span class="hint">· {account.email}</span>{/if}
    </p>
    <div class="field">
      <label for="rule-folder">{tr("Move to", "Mover a")}</label>
      <ThemedSelect
        id="rule-folder"
        variant="field"
        label={tr("Move to", "Mover a")}
        value={folder}
        options={folders.map((f) => ({ value: f.path, label: ruleFolderLabel(f) }))}
        placeholder={folders.length || !mail.accounts.foldersLoading[accountId] ? tr("Choose a folder…", "Elige una carpeta…") : tr("Loading folders…", "Cargando carpetas…")}
        disabled={busy}
        onchange={(v) => (folder = v)}
      />
    </div>
    <label class="check"><input type="checkbox" bind:checked={markRead} disabled={busy} /> <span>{tr("Mark as read", "Marcar como leído")}</span></label>
    <label class="check"><input type="checkbox" bind:checked={applyExisting} disabled={busy} /> <span>{tr("Also apply to existing messages", "Aplicar también a los correos existentes")}</span></label>
    <p class="hint note">{tr("Rules only run while Mindy is open.", "Las reglas solo se ejecutan mientras Mindy está abierto.")}</p>
    {#if error}<div class="alert" role="alert">{error}</div>{/if}
    <div class="actions">
      <button class="btn" type="button" onclick={onclose} disabled={busy}>{tr("Cancel", "Cancelar")}</button>
      <button class="btn primary" type="submit" disabled={!folder || !address || busy}>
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
