<script lang="ts">
  import { moveGroups } from "#lib/move-targets";
  import { folderLabel } from "#lib/format";
  import { actionScopeText, conversationScopeCount, hasGroupedConversation } from "#lib/mail/conversations";
  import { rowAccountId, rowFolderName } from "#lib/mail/rows";
  import { mail } from "#lib/store.svelte";
  import { t } from "#lib/i18n";
  import type { ListRow } from "#lib/types";
  import Icon from "./Icon.svelte";
  import { spamActions } from "#lib/spam";
  import Menu, { type MenuItem } from "./Menu.svelte";

  let menu = $state<{ x: number; y: number } | null>(null);

  const count = $derived(mail.selection.selected.size);
  const selectedRows = $derived([...mail.selection.selected].map((id) => mail.list.find(id)).filter((r): r is ListRow => !!r));
  const scopeText = $derived.by(() => {
    if (!hasGroupedConversation(selectedRows)) return null;
    const first = selectedRows[0];
    const f = first ? mail.accounts.folder(rowAccountId(first), rowFolderName(first)) : mail.currentFolder;
    const folderName = f ? folderLabel(f) : (first ? rowFolderName(first) : "");
    return folderName ? actionScopeText(conversationScopeCount(selectedRows), folderName) : null;
  });
  const busy = $derived(mail.selection.batchBusy || mail.selection.specialBusy);
  const spam = $derived(spamActions([...mail.selection.selected].map((r) => mail.roleOfRow(r))));
  // Folders of every account, grouped by account (a heading only when there are several).
  const moveItems = $derived.by((): MenuItem[] => {
    const groups = moveGroups(mail.accounts.items, mail.accounts.folders);
    if (!groups.length) return [{ label: t("common.loadingFolders"), disabled: true, run: () => {} }];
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

<div class="batch" role="toolbar" aria-label={t("selection.toolbar")}>
  <div class="summary" aria-live="polite">
    <span class="count">{t("selection.count", { count })}</span>
    {#if scopeText}<span class="scope">{scopeText}</span>{/if}
  </div>
  <button class="tb" type="button" title={t("common.archive")} disabled={busy} onclick={() => mail.moveToSpecial("archive")}><Icon name="archive" size={18} /><span class="lbl">{t("common.archive")}</span></button>
  {#if spam.spam}
    <button class="tb" type="button" title={t("selection.spamTitle")} disabled={busy} onclick={() => mail.reportSpam(true)}><Icon name="junk" size={18} /><span class="lbl">{t("selection.spam")}</span></button>
  {/if}
  {#if spam.notSpam}
    <button class="tb" type="button" title={t("common.notSpam")} disabled={busy} onclick={() => mail.reportSpam(false)}><Icon name="junk" size={18} /><span class="lbl">{t("common.notSpam")}</span></button>
  {/if}
  <button class="tb" type="button" title={t("common.markAsRead")} aria-label={t("common.markAsRead")} disabled={mail.selection.batchBusy} onclick={() => mail.setSeen([...mail.selection.selected], true)}><Icon name="check" size={18} /><span class="lbl">{t("selection.read")}</span></button>
  <button class="tb" type="button" title={t("common.markAsUnread")} aria-label={t("common.markAsUnread")} disabled={mail.selection.batchBusy} onclick={() => mail.setSeen([...mail.selection.selected], false)}><Icon name="mail" size={18} /><span class="lbl">{t("selection.unread")}</span></button>
  <button class="tb" type="button" title={t("common.moveTo")} aria-label={t("common.moveTo")} aria-haspopup="menu" disabled={mail.selection.batchBusy} onclick={openMove}><Icon name="move" size={18} /><span class="lbl">{t("common.moveTo")}</span></button>
  <button class="tb danger" type="button" title={t("common.deleteShortcut")} aria-label={t("common.delete")} disabled={mail.selection.batchBusy} onclick={() => mail.requestDelete()}><Icon name="trash" size={18} /><span class="lbl">{t("common.delete")}</span></button>
  <button class="tb" type="button" title={t("selection.clearTitle")} aria-label={t("selection.clear")} onclick={() => mail.clearSelection()}><Icon name="x" size={18} /></button>
</div>

{#if menu}
  <Menu x={menu.x} y={menu.y} label={t("common.moveTo")} items={moveItems} onclose={() => (menu = null)} />
{/if}

<style>
  /* A solid band in the primary colour: acting on several messages must not look like the one-message buttons of the reader. */
  .batch {
    container-type: inline-size;
    display: flex;
    align-items: center;
    flex-wrap: nowrap;
    height: 48px;
    flex: none;
    padding: 0 var(--space-1);
    background: var(--action-primary);
    color: var(--action-primary-text);
    font-size: var(--text-sm);
  }
  .summary {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    padding-inline-start: var(--space-2);
  }
  .count {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 600;
  }
  .scope {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--text-xs);
  }
  .tb {
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 34px;
    padding: 0 7px;
    border: 0;
    border-radius: var(--radius-md);
    background: transparent;
    color: inherit;
    font-size: var(--text-sm);
    font-weight: 600;
    white-space: nowrap;
  }
  .tb:hover:not(:disabled) {
    background: color-mix(in srgb, currentColor 18%, transparent);
  }
  .tb:focus-visible {
    outline: 2px solid currentColor;
    outline-offset: -2px;
  }
  .tb:disabled {
    opacity: 0.5;
  }
  .tb.danger:hover:not(:disabled) {
    background: var(--surface-base);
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
