<script lang="ts">
  import { api } from "#lib/api";
  import { userMessage } from "#lib/errors";
  import { t } from "#lib/i18n";
  import { scrollEdge } from "#lib/actions/scroll-edge";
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
  const uid = $props.id();
  let { accountId, focus = null, asking = false, onclose }: Props = $props();

  const account = $derived(mail.accounts.find(accountId));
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
      { value: "", label: t("specialFolders.automatic", { detected: detected ?? t("specialFolders.notDetected") }) },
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

<Modal labelledby="{uid}-title" width="540px" onrequestclose={() => !saving && onclose(false)}>
  <form class="special" onsubmit={(event) => { event.preventDefault(); void save(); }}>
    <h2 id="{uid}-title">{t("specialFolders.title")}</h2>
    <p class="who">{account?.email ?? ""}</p>
    <div class="body" use:scrollEdge>
      {#if asking && focus}
        <p class="ask" role="status">{roleQuestion(focus, account?.email ?? "")}</p>
      {:else}
        <p class="hint">{t("specialFolders.hint")}</p>
      {/if}
      {#if loadError}
        <p class="error" role="alert">{loadError}</p>
      {:else if !info}
        <p class="hint">{t("common.loadingFolders")}</p>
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
    </div>
    <div class="actions">
      <button class="btn" type="button" disabled={saving} onclick={() => onclose(false)}>{t("common.cancel")}</button>
      <button class="btn primary" type="submit" disabled={!canSave}>{asking ? t("specialFolders.saveAndContinue") : t("common.save")}</button>
    </div>
  </form>
</Modal>

<style>
  .special { display: flex; flex-direction: column; flex: 1; min-height: 0; padding: var(--space-5) var(--space-6) var(--space-4); }
  h2 { flex: none; margin: 0 0 var(--space-1); font-size: var(--text-lg); }
  .who { flex: none; margin: 0 0 var(--space-3); color: var(--text-secondary); font-size: var(--text-sm); }
  .body { flex: 1; min-height: 0; overflow-y: auto; padding-bottom: var(--space-2); --scroll-fade-bg: var(--surface-overlay); }
  .hint { color: var(--text-secondary); font-size: var(--text-sm); }
  .ask { margin: 0 0 var(--space-3); padding: var(--space-2) var(--space-3); border-radius: var(--radius-md); background: var(--surface-subtle); }
  .error { color: var(--status-danger); font-size: var(--text-sm); }
  .rows { display: flex; flex-direction: column; gap: var(--space-2); margin-top: var(--space-3); }
  .row { display: grid; grid-template-columns: 9rem 1fr; align-items: center; gap: var(--space-3); padding: var(--space-1) var(--space-2); border-radius: var(--radius-md); }
  .row.focus { outline: 2px solid var(--border-focus); outline-offset: 0; }
  .actions { flex: none; display: flex; justify-content: flex-end; gap: var(--space-2); margin-top: var(--space-4); }
</style>
