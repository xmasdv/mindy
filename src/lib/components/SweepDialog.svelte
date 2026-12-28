<script lang="ts">
  import { folderLabel } from "#lib/format";
  import { t, tp } from "#lib/i18n";
  import { mail } from "#lib/store.svelte";
  import { subscriptionsUi } from "#lib/stores/subscriptions.svelte";
  import Modal from "./Modal.svelte";

  const uid = $props.id();
  const prompt = $derived(subscriptionsUi.sweepPrompt);

  const affectedCount = $derived.by(() => {
    if (!prompt) return 0;
    const total = prompt.preview.totalCount;
    return prompt.keepLatest ? Math.max(0, total - 1) : total;
  });

  const targetFolders = $derived.by(() => {
    if (!prompt || prompt.mode !== "move") return [];
    const list = mail.accounts.folders[prompt.preview.accountId] ?? [];
    return list.filter((f) => f.selectable);
  });

  const canConfirm = $derived(
    !!prompt &&
      !prompt.busy &&
      affectedCount > 0 &&
      (prompt.mode === "delete" || !!prompt.targetFolder),
  );
</script>

{#if prompt}
  <Modal
    role="alertdialog"
    labelledby="{uid}-title"
    describedby="{uid}-message"
    width="440px"
    onrequestclose={() => subscriptionsUi.cancelSweep()}
  >
    <div class="dialog">
      <h2 id="{uid}-title">
        {prompt.mode === "delete"
          ? t("subscriptions.sweepDeleteTitle", { email: prompt.preview.senderEmail })
          : t("subscriptions.sweepMoveTitle", { email: prompt.preview.senderEmail })}
      </h2>
      <div class="body" id="{uid}-message">
        <p>
          {tp("subscriptions.sweepCount", prompt.preview.totalCount, {
            email: prompt.preview.senderEmail,
          })}
        </p>

        {#if !prompt.preview.complete}
          <p class="hint">{t("subscriptions.sweepIncomplete")}</p>
        {/if}

        <label class="keep-latest">
          <input
            type="checkbox"
            checked={prompt.keepLatest}
            disabled={prompt.busy || prompt.preview.totalCount <= 1}
            onchange={(e) => {
              if (subscriptionsUi.sweepPrompt) {
                subscriptionsUi.sweepPrompt.keepLatest = (e.currentTarget as HTMLInputElement).checked;
              }
            }}
          />
          <span>{t("subscriptions.keepLatest")}</span>
        </label>

        {#if prompt.keepLatest}
          <p class="hint">{tp("subscriptions.keepLatestHint", affectedCount)}</p>
        {/if}

        {#if prompt.mode === "move"}
          <label class="folder-field">
            <span>{t("subscriptions.targetFolder")}</span>
            <select
              value={prompt.targetFolder}
              disabled={prompt.busy}
              onchange={(e) => {
                if (subscriptionsUi.sweepPrompt) {
                  subscriptionsUi.sweepPrompt.targetFolder = (e.currentTarget as HTMLSelectElement).value;
                }
              }}
            >
              {#each targetFolders as folder (folder.path)}
                <option value={folder.path}>{folderLabel(folder)}</option>
              {/each}
            </select>
          </label>
        {/if}
      </div>

      <div class="actions">
        <!-- svelte-ignore a11y_autofocus -- confirmation opens on safe default (Cancel) -->
        <button
          class="btn"
          type="button"
          disabled={prompt.busy}
          onclick={() => subscriptionsUi.cancelSweep()}
          autofocus
        >
          {t("common.cancel")}
        </button>
        <button
          class={["btn", prompt.mode === "delete" ? "danger" : "primary"]}
          type="button"
          disabled={!canConfirm}
          onclick={() => void subscriptionsUi.confirmSweep()}
        >
          {#if prompt.busy}<span class="spinner"></span>{/if}
          {prompt.mode === "delete"
            ? t("subscriptions.sweepDeleteConfirm", { count: affectedCount })
            : t("subscriptions.sweepMoveConfirm", { count: affectedCount })}
        </button>
      </div>
    </div>
  </Modal>
{/if}

<style>
  .dialog {
    display: flex;
    flex-direction: column;
    padding: var(--space-5) var(--space-6) var(--space-4);
  }
  h2 {
    margin: 0 0 var(--space-2);
    font-size: var(--text-lg);
    font-weight: 600;
  }
  .body {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    margin-bottom: var(--space-5);
  }
  p {
    margin: 0;
    color: var(--text-secondary);
    line-height: 1.5;
  }
  .hint {
    font-size: var(--text-sm);
    color: var(--text-muted);
  }
  .keep-latest {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    font-size: var(--text-sm);
    color: var(--text-primary);
    cursor: pointer;
  }
  .folder-field {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }
  .folder-field select {
    height: 32px;
    padding: 0 var(--space-2);
    border-radius: var(--radius-md);
    border: 1px solid var(--border-default);
    background: var(--surface-base);
    color: var(--text-primary);
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
  }
</style>
