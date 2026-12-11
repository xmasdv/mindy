<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "#lib/api";
  import { problemMessage, userMessage } from "#lib/errors";
  import { tr } from "#lib/locale.svelte";
    import { appliedPartially, appliedText, describeRule, dropIds, emptyRule, MAX_RULE_ITEMS, reorderedIds, ruleFolderLabel, ruleProblem, targetFolders } from "#lib/rules";
  import { reorderItem } from "#lib/reorder";
  import { mail } from "#lib/store.svelte";
  import { toasts } from "#lib/toast.svelte";
  import type { InvalidRule, Rule, RuleAction } from "#lib/types";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import Icon from "./Icon.svelte";
  import Menu, { type MenuItem } from "./Menu.svelte";
  import Card from "./settings/Card.svelte";
  import Switch from "./settings/Switch.svelte";
  import ThemedSelect from "./ThemedSelect.svelte";
  let accountId = $state("");
  let rules = $state<Rule[]>([]);
  let invalid = $state<InvalidRule[]>([]);
  let loading = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let editing = $state<Rule | null>(null);
  let applyExisting = $state(false);
  let editorError = $state<string | null>(null);
  let deleting = $state<Rule | null>(null);
  let dragFrom = $state<number | null>(null);
  let dragOver = $state<number | null>(null);
  let listEl = $state<HTMLDivElement>();
  let menu = $state<{ rule: Rule; index: number; x: number; y: number } | null>(null);
  let token = 0;

  function openMenu(e: MouseEvent, rule: Rule, index: number) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { rule, index, x: r.right - 180, y: r.bottom + 4 };
  }

  function menuItems(rule: Rule, index: number): MenuItem[] {
    return [
      { label: tr("Edit", "Editar"), icon: "compose", run: () => startEdit(rule) },
      { label: tr("Apply now", "Aplicar ahora"), icon: "refresh", run: () => void runNow(rule) },
      { label: tr("Move up", "Subir"), disabled: index === 0, run: () => void reorder(reorderedIds(rules, index, -1)) },
      { label: tr("Move down", "Bajar"), disabled: index === rules.length - 1, run: () => void reorder(reorderedIds(rules, index, 1)) },
      { label: tr("Delete", "Eliminar"), icon: "trash", danger: true, run: () => (deleting = rule) },
    ];
  }

  const folders = $derived(targetFolders(mail.folders[accountId]));

  async function load(id: string) {
    const mine = ++token;
    accountId = id;
    editing = null;
    rules = [];
    invalid = [];
    error = null;
    if (!id) return;
    loading = true;
    if (!mail.folders[id]) void mail.loadFolders(id);
    try {
      const list = await api.listRules(id);
      if (mine === token) {
        rules = list.rules;
        invalid = list.invalid;
      }
    } catch (e) {
      if (mine === token) error = userMessage(e);
    } finally {
      if (mine === token) loading = false;
    }
  }

  onMount(() => {
    if (mail.accounts[0]) void load(mail.accounts[0].id);
  });

  async function guarded(work: () => Promise<void>) {
    if (busy) return;
    busy = true;
    error = null;
    try {
      await work();
    } catch (e) {
      error = userMessage(e);
    } finally {
      busy = false;
    }
  }

  const setEnabled = (rule: Rule, enabled: boolean) =>
    guarded(async () => {
      const saved = await api.saveRule({ ...rule, enabled });
      rules = rules.map((r) => (r.id === saved.id ? saved : r));
    });

  const reorder = (ids: string[] | null) =>
    ids &&
    guarded(async () => {
      rules = await api.reorderRules(accountId, ids);
    });

  const runNow = (rule: Rule) =>
    guarded(async () => {
      const result = await api.applyRuleNow(rule.id);
      toasts[appliedPartially(result) ? "error" : "success"](appliedText(result));
      if (result.matched) void mail.refresh();
    });

  const confirmDelete = () =>
    guarded(async () => {
      const rule = deleting;
      deleting = null;
      if (!rule) return;
      await api.deleteRule(accountId, rule.id);
      rules = rules.filter((r) => r.id !== rule.id);
      if (editing?.id === rule.id) editing = null;
    });

  function startNew() {
    editing = emptyRule(accountId);
    applyExisting = false;
    editorError = null;
  }

  function startEdit(rule: Rule) {
    editing = structuredClone($state.snapshot(rule));
    applyExisting = false;
    editorError = null;
  }

  async function saveEditing() {
    if (!editing || busy) return;
    const problem = ruleProblem(editing);
    if (problem) {
      editorError = userMessage(problem);
      return;
    }
    busy = true;
    editorError = null;
    try {
      const wasNew = !editing.id;
      const saved = await api.saveRule($state.snapshot(editing) as Rule);
      rules = wasNew ? [...rules, saved] : rules.map((r) => (r.id === saved.id ? saved : r));
      editing = null;
      if (applyExisting) {
        try {
          const result = await api.applyRuleNow(saved.id);
          toasts[appliedPartially(result) ? "error" : "success"](appliedText(result));
          if (result.matched) void mail.refresh();
        } catch (e) {
          toasts.error(tr(`Could not apply the rule to existing mail: ${userMessage(e)}`, `No se pudo aplicar la regla al correo existente: ${userMessage(e)}`));
        }
      }
    } catch (e) {
      editorError = userMessage(e);
    } finally {
      busy = false;
    }
  }

  function setActionType(index: number, type: RuleAction["type"]) {
    if (!editing) return;
    editing.actions[index] = type === "move" ? { type, folder: "" } : ({ type } as RuleAction);
  }

  function addCondition() {
    editing?.conditions.push({ field: "from", op: "contains", value: "" });
  }

  function addAction() {
    editing?.actions.push({ type: "markRead" });
  }

  function folderOptions(current: string) {
    const known = folders.some((f) => f.path === current);
    return { known, list: folders };
  }
</script>

<div class="rules">
  {#if mail.accounts.length}
    {#if mail.accounts.length > 1}
      <label class="field">
        <span class="field-label">{tr("Account", "Cuenta")}</span>
        <ThemedSelect variant="field" label={tr("Rules account", "Cuenta de las reglas")} value={accountId} options={mail.accounts.map((a) => ({ value: a.id, label: a.email }))} disabled={busy} onchange={(v) => void load(v)} />
      </label>
    {/if}

    {#if error}<div class="alert" role="alert">{error}</div>{/if}

    <div class="head">
      <h4>{tr("Rules", "Reglas")}</h4>
      {#if !editing}
        <button class="btn quiet" type="button" disabled={busy || loading || !accountId} onclick={startNew}>+ {tr("New rule", "Nueva regla")}</button>
      {/if}
    </div>

    {#if loading}
      <p class="hint">{tr("Loading rules…", "Cargando reglas…")}</p>
    {:else if rules.length}
      <p class="hint">{tr("Rules run from top to bottom on each new message in the Inbox. Drag a rule or use its ⋯ menu to change the order.", "Las reglas se ejecutan de arriba abajo en cada mensaje nuevo de la bandeja de entrada. Arrastra una regla o usa su menú ⋯ para cambiar el orden.")}</p>
      <Card>
       <div class="reorder" bind:this={listEl}>
        {#each rules as rule, index (rule.id)}
          <div
            data-reorder-item
            class={["item", rules.length > 1 && "draggable", dragFrom === index && "dragging", dragOver === index && dragFrom !== index && "over"]}
            {@attach reorderItem(index, () => listEl, {
              enabled: () => !busy && rules.length > 1,
              onover: (to) => { dragOver = to; dragFrom = to === null ? null : index; },
              onmove: (from, to) => void reorder(dropIds(rules, from, to)),
            })}
          >
            <div class="rrow">
              <Switch checked={rule.enabled} disabled={busy} label={tr(`Enable rule ${rule.name}`, `Activar la regla ${rule.name}`)} onchange={(v) => setEnabled(rule, v)} />
              <span class="rtext"><span class="rname">{rule.name}</span><span class="rdesc">{describeRule(rule)}</span></span>
              <button class="btn quiet icon" type="button" aria-label={tr(`Options for ${rule.name}`, `Opciones de ${rule.name}`)} aria-haspopup="menu" disabled={busy} onclick={(e) => openMenu(e, rule, index)}><Icon name="more" size={16} /></button>
            </div>
          </div>
        {/each}
       </div>
      </Card>
    {:else}
      <p class="hint empty">{tr("No rules for this account yet. Right-click a message and choose “Create rule…”, or add one here.", "Aún no hay reglas para esta cuenta. Haz clic derecho en un mensaje y elige “Crear regla…”, o agrega una aquí.")}</p>
    {/if}

    {#if invalid.length}
      <div class="alert" role="alert">
        <strong>{tr("Some saved rules cannot run and were skipped:", "Algunas reglas guardadas no se pueden ejecutar y se omitieron:")}</strong>
        <ul class="skipped">
          {#each invalid as item, i (i)}
            <li>
              <span>{item.name || tr("(unnamed rule)", "(regla sin nombre)")} — {problemMessage(item.reason)}</span>
              {#if item.id}
                <button class="btn quiet small" type="button" disabled={busy} onclick={() => guarded(async () => { await api.deleteRule(accountId, item.id); invalid = invalid.filter((x) => x !== item); })}>{tr("Delete", "Eliminar")}</button>
              {/if}
            </li>
          {/each}
        </ul>
      </div>
    {/if}

    {#if editing}
      <form class="editor" onsubmit={(e) => { e.preventDefault(); void saveEditing(); }} aria-label={editing.id ? tr("Edit rule", "Editar regla") : tr("New rule", "Nueva regla")}>
        <h4>{editing.id ? tr("Edit rule", "Editar regla") : tr("New rule", "Nueva regla")}</h4>
        <label class="field">
          <span class="field-label">{tr("Name", "Nombre")}</span>
          <input class="input" bind:value={editing.name} disabled={busy} maxlength="100" />
        </label>

        <fieldset>
          <legend>{tr("Conditions", "Condiciones")}</legend>
          {#if editing.conditions.length > 1}
            <ThemedSelect
              variant="field"
              class="inline"
              label={tr("How conditions combine", "Cómo se combinan las condiciones")}
              value={editing.match}
              options={[
                { value: "all", label: tr("Match all conditions", "Cumplir todas las condiciones") },
                { value: "any", label: tr("Match any condition", "Cumplir cualquier condición") },
              ]}
              disabled={busy}
              onchange={(v) => editing && (editing.match = v as Rule["match"])}
            />
          {/if}
          {#each editing.conditions as condition, i (i)}
            <div class="line">
              <ThemedSelect
                variant="field"
                label={tr("Field", "Campo")}
                value={condition.field}
                options={[
                  { value: "from", label: tr("Sender", "Remitente") },
                  { value: "to", label: tr("Recipient", "Destinatario") },
                  { value: "subject", label: tr("Subject", "Asunto") },
                  { value: "fromAddress", label: tr("Sender address (exact)", "Dirección del remitente (exacta)") },
                  { value: "toAddress", label: tr("Recipient address (exact)", "Dirección del destinatario (exacta)") },
                ]}
                disabled={busy}
                onchange={(v) => (condition.field = v as typeof condition.field)}
              />
              {#if condition.field === "fromAddress" || condition.field === "toAddress"}
                <span class="exact">{tr("is", "es")}</span>
              {:else}
                <ThemedSelect
                  variant="field"
                  label={tr("Comparison", "Comparación")}
                  value={condition.op}
                  options={[
                    { value: "contains", label: tr("contains", "contiene") },
                    { value: "equals", label: tr("is", "es") },
                  ]}
                  disabled={busy}
                  onchange={(v) => (condition.op = v as typeof condition.op)}
                />
              {/if}
              <input class="input grow" aria-label={tr("Value", "Valor")} bind:value={condition.value} disabled={busy} maxlength="256" />
              <button class="btn quiet small" type="button" aria-label={tr("Remove condition", "Quitar condición")} disabled={busy || editing.conditions.length === 1} onclick={() => editing?.conditions.splice(i, 1)}>✕</button>
            </div>
          {/each}
          <div><button class="btn small" type="button" disabled={busy || editing.conditions.length >= MAX_RULE_ITEMS} onclick={addCondition}>+ {tr("Condition", "Condición")}</button></div>
        </fieldset>

        <fieldset>
          <legend>{tr("Actions", "Acciones")}</legend>
          {#each editing.actions as action, i (i)}
            <div class="line">
              <ThemedSelect
                variant="field"
                label={tr("Action", "Acción")}
                value={action.type}
                options={[
                  { value: "move", label: tr("Move to folder", "Mover a la carpeta") },
                  { value: "markRead", label: tr("Mark as read", "Marcar como leído") },
                  { value: "flag", label: tr("Flag", "Destacar") },
                  { value: "junk", label: tr("Mark as junk", "Marcar como no deseado") },
                ]}
                disabled={busy}
                onchange={(v) => setActionType(i, v as RuleAction["type"])}
              />
              {#if action.type === "move"}
                <ThemedSelect
                  variant="field"
                  class="grow"
                  label={tr("Folder", "Carpeta")}
                  value={action.folder}
                  options={[
                    ...(action.folder && !folderOptions(action.folder).known ? [{ value: action.folder, label: action.folder }] : []),
                    ...folders.map((f) => ({ value: f.path, label: ruleFolderLabel(f) })),
                  ]}
                  placeholder={tr("Choose a folder…", "Elige una carpeta…")}
                  disabled={busy}
                  onchange={(v) => (action.folder = v)}
                />
              {/if}
              <button class="btn quiet small" type="button" aria-label={tr("Remove action", "Quitar acción")} disabled={busy || editing.actions.length === 1} onclick={() => editing?.actions.splice(i, 1)}>✕</button>
            </div>
          {/each}
          <div><button class="btn small" type="button" disabled={busy || editing.actions.length >= MAX_RULE_ITEMS} onclick={addAction}>+ {tr("Action", "Acción")}</button></div>
        </fieldset>

        <label class="check"><input type="checkbox" bind:checked={editing.stopProcessing} disabled={busy} /> <span>{tr("Stop processing more rules when this one matches", "Dejar de procesar más reglas cuando esta coincida")}</span></label>
        <label class="check"><input type="checkbox" bind:checked={applyExisting} disabled={busy} /> <span>{tr("Also apply to existing messages in the Inbox", "Aplicar también a los correos existentes de la bandeja de entrada")}</span></label>
        {#if editorError}<div class="alert" role="alert">{editorError}</div>{/if}
        <div class="actions">
          <button class="btn primary" type="submit" disabled={busy}>{tr("Save rule", "Guardar regla")}</button>
          <button class="btn" type="button" disabled={busy} onclick={() => (editing = null)}>{tr("Cancel", "Cancelar")}</button>
        </div>
      </form>
    {/if}
  {:else}
    <p class="hint">{tr("Add an account to create rules.", "Agrega una cuenta para crear reglas.")}</p>
  {/if}
</div>

{#if menu}
  <Menu x={menu.x} y={menu.y} label={tr("Rule options", "Opciones de la regla")} items={menuItems(menu.rule, menu.index)} onclose={() => (menu = null)} />
{/if}

{#if deleting}
  <ConfirmDialog
    title={tr("Delete rule?", "¿Eliminar la regla?")}
    message={tr(`“${deleting.name}” will stop sorting new mail. Messages already moved stay where they are.`, `“${deleting.name}” dejará de ordenar el correo nuevo. Los mensajes ya movidos se quedan donde están.`)}
    confirmLabel={tr("Delete", "Eliminar")}
    danger
    {busy}
    onconfirm={confirmDelete}
    oncancel={() => (deleting = null)}
  />
{/if}

<style>
  .rules {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }
  .skipped {
    margin: var(--space-2) 0 0;
    padding-left: var(--space-4);
  }
  .skipped li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    overflow-wrap: anywhere;
  }
  .exact {
    padding: 0 var(--space-2);
  }
  .hint {
    margin: 0;
  }
  .reorder > :global(* + *) {
    border-top: 1px solid var(--border-subtle);
  }
  .item.over {
    background: var(--selection-hover);
  }
  .item.draggable {
    touch-action: none;
    cursor: grab;
  }
  .item.dragging {
    opacity: 0.5;
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
  }
  .head h4 {
    margin: 0;
    font-size: var(--text-md);
  }
  .rrow {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-4);
  }
  .rtext {
    display: flex;
    flex-direction: column;
    gap: 2px;
    flex: 1;
    min-width: 0;
  }
  .rname {
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .rdesc {
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .icon {
    flex: none;
  }
  .small {
    min-height: 28px;
    padding: 2px 8px;
  }
  .editor {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-4);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    background: var(--surface-base);
  }
  .editor h4 {
    margin: 0;
    font-size: var(--text-md);
  }
  fieldset {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    margin: 0;
    padding: var(--space-3);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
  }
  legend {
    padding: 0 var(--space-1);
    font-weight: 600;
  }
  .line {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }
  .line .input.grow {
    flex: 1 1 160px;
    width: auto;
    min-width: 0;
  }
  .line :global(.themed-select.field) {
    width: auto;
  }
  .line :global(.themed-select.field.grow) {
    flex: 1 1 160px;
    width: auto;
    min-width: 0;
  }
  .rules :global(.themed-select.field.inline) {
    width: auto;
    align-self: flex-start;
  }
  .check {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    cursor: pointer;
  }
  .actions {
    display: flex;
    gap: var(--space-2);
  }
</style>
