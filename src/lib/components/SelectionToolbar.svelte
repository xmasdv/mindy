<script lang="ts">
  import { folderLabel } from "#lib/format";
  import { mail } from "#lib/store.svelte";
  import { tr } from "#lib/locale.svelte";
  import Icon from "./Icon.svelte";
  import Menu, { type MenuItem } from "./Menu.svelte";

  let menu = $state<{ x: number; y: number; items: MenuItem[] } | null>(null);

  const count = $derived(mail.selectedRows.length);
  const busy = $derived(mail.batchBusy || mail.specialBusy);
  const account = $derived(mail.selectionAccount);
  const moveDisabledTip = $derived(account ? "" : tr("Selected messages are from different accounts", "Los mensajes seleccionados son de cuentas distintas"));

  const moveItems = $derived.by((): MenuItem[] => {
    if (!account) return [];
    return (mail.folders[account] ?? [])
      .filter((f) => f.selectable)
      .map((f) => ({
        label: f.role ? folderLabel(f) : f.delimiter ? f.path.split(f.delimiter).join(" / ") : folderLabel(f),
        icon: f.role ?? "folder",
        run: () => void mail.moveSelected(account, f.path),
      }));
  });

  function openMove(event: MouseEvent) {
    if (!account) return;
    if (!mail.folders[account] && !mail.foldersLoading[account]) void mail.loadFolders(account);
    const r = (event.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { x: r.left, y: r.bottom + 4, items: moveItems };
  }
</script>

<div class="batch" role="toolbar" aria-label={tr("Selected message actions", "Acciones de mensajes seleccionados")}>
  <span class="count" aria-live="polite">{tr(`${count} selected`, `${count} seleccionados`)}</span>
  <button class="tb" type="button" title={tr("Archive", "Archivar")} disabled={busy} onclick={() => mail.moveToSpecial("archive")}><Icon name="archive" size={16} /><span class="lbl">{tr("Archive", "Archivar")}</span></button>
  <button class="tb" type="button" title={tr("Mark as junk", "Marcar como correo no deseado")} disabled={busy} onclick={() => mail.moveToSpecial("junk")}><Icon name="junk" size={16} /><span class="lbl">{tr("Junk", "No deseado")}</span></button>
  <button class="tb" type="button" title={tr("Mark as read", "Marcar como leído")} aria-label={tr("Mark as read", "Marcar como leído")} disabled={mail.batchBusy} onclick={() => mail.setSelectedSeen(true)}><Icon name="check" size={16} /><span class="lbl">{tr("Read", "Leído")}</span></button>
  <button class="tb" type="button" title={tr("Mark as unread", "Marcar como no leído")} aria-label={tr("Mark as unread", "Marcar como no leído")} disabled={mail.batchBusy} onclick={() => mail.setSelectedSeen(false)}><Icon name="mail" size={16} /><span class="lbl">{tr("Unread", "No leído")}</span></button>
  <button class="tb" type="button" title={account ? tr("Move to…", "Mover a…") : moveDisabledTip} aria-label={tr("Move to…", "Mover a…")} aria-haspopup="menu" disabled={mail.batchBusy || !account} onclick={openMove}><Icon name="move" size={16} /><span class="lbl">{tr("Move to…", "Mover a…")}</span></button>
  <button class="tb danger" type="button" title={tr("Delete (Del)", "Eliminar (Del)")} aria-label={tr("Delete", "Eliminar")} disabled={mail.batchBusy} onclick={() => mail.requestDelete()}><Icon name="trash" size={16} /><span class="lbl">{tr("Delete", "Eliminar")}</span></button>
  <button class="tb" type="button" title={tr("Clear selection (Esc)", "Quitar selección (Esc)")} aria-label={tr("Clear selection", "Quitar selección")} onclick={() => mail.clearSelection()}><Icon name="x" size={16} /></button>
</div>

{#if menu}
  <Menu x={menu.x} y={menu.y} label={tr("Move to…", "Mover a…")} items={menu.items} onclose={() => (menu = null)} />
{/if}

<style>
  .batch {
    container-type: inline-size;
    display: flex;
    align-items: center;
    flex-wrap: nowrap;
    gap: 2px;
    padding: var(--space-1) var(--space-2);
    font-size: var(--text-sm);
  }
  .count {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 600;
    padding-inline-start: var(--space-1);
  }
  .tb {
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 30px;
    padding: 0 8px;
    border: 0;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--text-secondary);
    font-size: var(--text-sm);
    white-space: nowrap;
  }
  .tb:hover:not(:disabled) {
    background: var(--surface-sunken);
    color: var(--text-primary);
  }
  .tb:focus-visible {
    outline: 2px solid var(--border-focus);
    outline-offset: -2px;
  }
  .tb:disabled {
    opacity: 0.45;
  }
  .tb.danger:hover:not(:disabled) {
    color: var(--status-danger);
  }
  /* Icon-only unless every label fits on the one row. */
  .lbl {
    display: none;
  }
  @container (min-width: 600px) {
    .lbl {
      display: inline;
    }
  }
</style>
