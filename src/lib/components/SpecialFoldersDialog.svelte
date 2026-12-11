<script lang="ts">
  import { api } from "#lib/api";
  import { userMessage } from "#lib/errors";
  import { tr } from "#lib/locale.svelte";
  import { mail } from "#lib/store.svelte";
  import { duplicateError, mappableFolders, roleLabel, roleQuestion, SPECIAL_ROLES, withRole } from "#lib/special-folders";
  import type { Folder, SpecialFolders, SpecialFoldersInfo, SpecialRole } from "#lib/types";
  import Modal from "./Modal.svelte";
  import ThemedSelect from "./ThemedSelect.svelte";

  interface Props {
    accountId: string;
    /** The role to highlight and focus (the one an action is waiting for). */
    focus?: SpecialRole | null;
    /** An action is waiting: explain why it asks and require the focused role to be resolved. */
    asking?: boolean;
    /** The dialog closed; `saved` is true only when a mapping was stored. */
    onclose: (saved: boolean) => void;
  }
  let { accountId, focus = null, asking = false, onclose }: Props = $props();

  const account = $derived(mail.accounts.find((a) => a.id === accountId));
  let info = $state<SpecialFoldersInfo | null>(null);
  let folders = $state<Folder[]>([]);
  let draft = $state<SpecialFolders>({});
  let loadError = $state("");
  let saveError = $state("");
  let saving = $state(false);

  $effect(() => {
    const id = accountId;
    info = null;
    loadError = "";
    void Promise.all([api.getSpecialFolders(id), api.listFolders(id)]).then(
      ([loaded, list]) => {
        if (id !== accountId) return;
        info = loaded;
        folders = mappableFolders(list);
        draft = { ...loaded.mapping };
      },
      (error) => { loadError = userMessage(error); },
    );
  });

  $effect(() => {
    if (info && focus) document.getElementById(`special-${focus}`)?.focus();
  });

  const changed = $derived(info !== null && SPECIAL_ROLES.some((r) => (draft[r] ?? "") !== (info?.mapping[r] ?? "")));
  const resolved = (role: SpecialRole) => !!(draft[role] || info?.detected[role]);
  const duplicate = $derived(duplicateError(draft));
  const canSave = $derived(info !== null && !saving && !duplicate && (asking && focus ? resolved(focus) && (changed || !!info.detected[focus]) : changed));

  function options(role: SpecialRole) {
    const detected = info?.detected[role];
    return [
      { value: "", label: tr(`Automatic (${detected ?? "not detected"})`, `Automático (${detected ?? "no detectada"})`) },
      ...folders.map((f) => ({ value: f.path, label: f.path })),
    ];
  }

  async function save() {
    if (!canSave) return;
    saving = true;
    saveError = "";
    try {
      if (changed) await mail.saveSpecialFolders(accountId, draft);
      onclose(true);
    } catch (error) {
      saveError = userMessage(error);
    } finally {
      saving = false;
    }
  }
</script>

<Modal label={tr("Special folders", "Carpetas especiales")} width="540px" onrequestclose={() => !saving && onclose(false)}>
  <form class="special" onsubmit={(event) => { event.preventDefault(); void save(); }}>
    <h2>{tr("Special folders", "Carpetas especiales")}</h2>
    <p class="who">{account?.email ?? ""}</p>
    {#if asking && focus}
      <p class="ask" role="status">{roleQuestion(focus, account?.email ?? "")}</p>
    {:else}
      <p class="hint">{tr("Tell Mindy which folder plays each role. “Automatic” uses what the server says or the folder name.", "Indicá qué carpeta cumple cada función. «Automático» usa lo que informa el servidor o el nombre de la carpeta.")}</p>
    {/if}
    {#if loadError}
      <p class="error" role="alert">{loadError}</p>
    {:else if !info}
      <p class="hint">{tr("Loading folders…", "Cargando carpetas…")}</p>
    {:else}
      <div class="rows">
        {#each SPECIAL_ROLES as role (role)}
          <div class={["row", focus === role && "focus"]}>
            <label for={`special-${role}`}>{roleLabel(role)}</label>
            <ThemedSelect
              id={`special-${role}`}
              variant="field"
              label={roleLabel(role)}
              value={draft[role] ?? ""}
              options={options(role)}
              disabled={saving}
              onchange={(value) => (draft = withRole(draft, role, value))}
            />
          </div>
        {/each}
      </div>
    {/if}
    {#if duplicate}<p class="error" role="alert">{duplicate}</p>{/if}
    {#if saveError}<p class="error" role="alert">{saveError}</p>{/if}
    <div class="actions">
      <button class="btn" type="button" disabled={saving} onclick={() => onclose(false)}>{tr("Cancel", "Cancelar")}</button>
      <button class="btn primary" type="submit" disabled={!canSave}>{asking ? tr("Save and continue", "Guardar y continuar") : tr("Save", "Guardar")}</button>
    </div>
  </form>
</Modal>

<style>
  .special { padding: var(--space-5) var(--space-6) var(--space-4); }
  h2 { margin: 0 0 var(--space-1); font-size: var(--text-lg); }
  .who { margin: 0 0 var(--space-3); color: var(--text-secondary); font-size: var(--text-sm); }
  .hint { color: var(--text-secondary); font-size: var(--text-sm); }
  .ask { margin: 0 0 var(--space-3); padding: var(--space-2) var(--space-3); border-radius: var(--radius-md, 8px); background: var(--surface-2, rgba(127, 127, 127, 0.12)); }
  .error { color: var(--status-danger); font-size: var(--text-sm); }
  .rows { display: flex; flex-direction: column; gap: var(--space-2); margin-top: var(--space-3); }
  .row { display: grid; grid-template-columns: 9rem 1fr; align-items: center; gap: var(--space-3); padding: var(--space-1) var(--space-2); border-radius: var(--radius-md, 8px); }
  .row.focus { outline: 2px solid var(--accent, currentColor); outline-offset: 0; }
  .actions { display: flex; justify-content: flex-end; gap: var(--space-2); margin-top: var(--space-4); }
</style>
