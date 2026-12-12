<script lang="ts">
  import { moveGroups } from "#lib/move-targets";
  import { mail } from "#lib/store.svelte";
  import { tr } from "#lib/locale.svelte";
  import Icon from "./Icon.svelte";
  import { spamActions } from "#lib/spam";
  import Menu, { type MenuItem } from "./Menu.svelte";

  let menu = $state<{ x: number; y: number } | null>(null);

  const count = $derived(mail.selection.selected.size);
  const busy = $derived(mail.selection.batchBusy || mail.selection.specialBusy);
  const spam = $derived(spamActions([...mail.selection.selected].map((r) => mail.roleOfRow(r))));
  // Folders of every account, grouped by account (a heading only when there are several).
  const moveItems = $derived.by((): MenuItem[] => {
    const groups = moveGroups(mail.accounts.items, mail.accounts.folders);
    if (!groups.length) return [{ label: tr("Loading folders…", "Cargando carpetas…"), disabled: true, run: () => {} }];
    return groups.flatMap((g): MenuItem[] => [
      ...(groups.length > 1 ? [{ label: g.account, heading: true, run: () => {} }] : []),
      ...g.targets.map((t) => ({ label: t.label, icon: t.icon, run: () => void mail.moveSelected(t.accountId, t.path) })),
    ]);
  });

  function openMove(event: MouseEvent) {
    mail.loadMissingFolders();
    const r = (event.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { x: r.left, y: r.bottom + 4 };
  }
</script>

<div class="batch" role="toolbar" aria-label={tr("Selected message actions", "Acciones de mensajes seleccionados")}>
  <span class="count" aria-live="polite">{tr(`${count} selected`, `${count} seleccionados`)}</span>
  <button class="tb" type="button" title={tr("Archive", "Archivar")} disabled={busy} onclick={() => mail.moveToSpecial("archive")}><Icon name="archive" size={16} /><span class="lbl">{tr("Archive", "Archivar")}</span></button>
  {#if spam.spam}
    <button class="tb" type="button" title={tr("Report spam (moves to Junk)", "Es spam (mueve a no deseado)")} disabled={busy} onclick={() => mail.reportSpam(true)}><Icon name="junk" size={16} /><span class="lbl">{tr("Spam", "Es spam")}</span></button>
  {/if}
  {#if spam.notSpam}
    <button class="tb" type="button" title={tr("Not spam", "No es spam")} disabled={busy} onclick={() => mail.reportSpam(false)}><Icon name="junk" size={16} /><span class="lbl">{tr("Not spam", "No es spam")}</span></button>
  {/if}
  <button class="tb" type="button" title={tr("Mark as read", "Marcar como leído")} aria-label={tr("Mark as read", "Marcar como leído")} disabled={mail.selection.batchBusy} onclick={() => mail.setSeen([...mail.selection.selected], true)}><Icon name="check" size={16} /><span class="lbl">{tr("Read", "Leído")}</span></button>
  <button class="tb" type="button" title={tr("Mark as unread", "Marcar como no leído")} aria-label={tr("Mark as unread", "Marcar como no leído")} disabled={mail.selection.batchBusy} onclick={() => mail.setSeen([...mail.selection.selected], false)}><Icon name="mail" size={16} /><span class="lbl">{tr("Unread", "No leído")}</span></button>
  <button class="tb" type="button" title={tr("Move to…", "Mover a…")} aria-label={tr("Move to…", "Mover a…")} aria-haspopup="menu" disabled={mail.selection.batchBusy} onclick={openMove}><Icon name="move" size={16} /><span class="lbl">{tr("Move to…", "Mover a…")}</span></button>
  <button class="tb danger" type="button" title={tr("Delete (Del)", "Eliminar (Del)")} aria-label={tr("Delete", "Eliminar")} disabled={mail.selection.batchBusy} onclick={() => mail.requestDelete()}><Icon name="trash" size={16} /><span class="lbl">{tr("Delete", "Eliminar")}</span></button>
  <button class="tb" type="button" title={tr("Clear selection (Esc)", "Quitar selección (Esc)")} aria-label={tr("Clear selection", "Quitar selección")} onclick={() => mail.clearSelection()}><Icon name="x" size={16} /></button>
</div>

{#if menu}
  <Menu x={menu.x} y={menu.y} label={tr("Move to…", "Mover a…")} items={moveItems} onclose={() => (menu = null)} />
{/if}

<style>
  .batch {
    container-type: inline-size;
    display: flex;
    align-items: center;
    flex-wrap: nowrap;
    gap: 2px;
    height: 48px;
    flex: none;
    padding: 0 var(--space-2);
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
    color: var(--text-disabled);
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
