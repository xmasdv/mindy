<script lang="ts">
  import { t } from "#lib/i18n";
  import { formatSize } from "#lib/format";
  import { toasts } from "#lib/toast.svelte";
  import type { ComposeController } from "#lib/compose-controller.svelte";
  import Icon from "./Icon.svelte";

  // Status lines and attachment chips shared by both composers. `inline` sits flush in the reader's panel.
  let { c, inline = false }: { c: ComposeController; inline?: boolean } = $props();
</script>

{#if toasts.items.some((toast) => toast.message === t("send.quitWait"))}
  <p class="note" class:flush={inline} role="status">{t("send.quitWait")}</p>
{/if}
{#if c.files.length || c.forwarded.length}
  <ul class="chips" class:flush={inline} aria-label={t("common.attachments")}>
    {#each c.forwarded as chip (chip.index)}
      <li class="chip">
        <Icon name="paperclip" size={13} />
        <span class="chip-name" title={chip.filename}>{chip.filename}</span>
        <span class="chip-size">{formatSize(chip.size)}</span>
        <button type="button" class="chip-x" aria-label={t("common.removeItem", { name: chip.filename })} disabled={c.sending} onclick={() => void c.removeForwarded(chip.index)}><Icon name="x" size={12} /></button>
      </li>
    {/each}
    {#each c.files as file (file.path)}
      <li class="chip">
        <Icon name="paperclip" size={13} />
        <span class="chip-name" title={file.path}>{file.name}</span>
        <span class="chip-size">{formatSize(file.size)}</span>
        <button type="button" class="chip-x" aria-label={t("common.removeItem", { name: file.name })} disabled={c.sending} onclick={() => void c.removeFile(file.path)}><Icon name="x" size={12} /></button>
      </li>
    {/each}
  </ul>
{/if}
{#if c.overLimit}
  <p class="note warn" class:flush={inline}><Icon name="alert" size={14} /> {t("compose.notice.overLimit", { size: formatSize(c.attachmentBytes) })}</p>
{/if}
{#if c.imagesBlocked}
  <div class="note" class:flush={inline} role="status">
    <Icon name="alert" size={14} />
    <span>{t("compose.notice.imagesBlocked")}</span>
    <button class="btn small" type="button" onclick={() => void c.showImages()} disabled={c.imagesBusy || c.stateKey() !== c.savedKey}>{t("common.showImages")}</button>
    <button class="btn small" type="button" onclick={() => c.removeImages()}>{t("compose.notice.removeImages")}</button>
  </div>
{/if}
{#if c.error}
  <div class="alert" class:flush={inline} role="alert"><Icon name="alert" /> <span>{c.error}</span></div>
{/if}

<style>
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    margin: 0;
    padding: var(--space-2) var(--space-5);
    list-style: none;
    border-top: 1px solid var(--border-subtle);
    max-height: 96px;
    overflow-y: auto;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    max-width: 260px;
    padding: 2px 4px 2px 8px;
    border: 1px solid var(--border-default);
    border-radius: var(--radius-pill);
    background: var(--surface-subtle);
    font-size: var(--text-sm);
  }
  .chip-name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .chip-size {
    flex: none;
    color: var(--text-secondary);
  }
  .chip-x {
    display: grid;
    place-items: center;
    width: 20px;
    height: 20px;
    border: 0;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--text-secondary);
  }
  .chip-x:hover:not(:disabled) {
    background: var(--action-quiet-hover);
    color: var(--text-primary);
  }
  .warn {
    color: var(--status-danger);
  }
  .note {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0 var(--space-5) var(--space-2);
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }
  .alert {
    margin: 0 var(--space-5) var(--space-2);
  }
  /* Inline reply: the chips and notes sit flush with the panel's edges. */
  .chips.flush {
    margin: 0;
    padding: var(--space-2) 0 0;
    border-top: 0;
    max-height: none;
    overflow: visible;
  }
  .note.flush,
  .alert.flush {
    margin-left: 0;
    margin-right: 0;
  }
</style>
