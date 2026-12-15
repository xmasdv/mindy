<script lang="ts">
  import { t } from "#lib/i18n";
  import { scrollEdge } from "#lib/actions/scroll-edge";
  import Modal from "./Modal.svelte";

  interface Props {
    title: string;
    message: string;
    confirmLabel: string;
    danger?: boolean;
    busy?: boolean;
    onconfirm: () => void;
    oncancel: () => void;
  }
  const uid = $props.id();
  let { title, message, confirmLabel, danger = false, busy = false, onconfirm, oncancel }: Props = $props();
</script>

<Modal role="alertdialog" labelledby="{uid}-title" describedby="{uid}-message" width="400px" onrequestclose={oncancel}>
  <div class="confirm">
    <h2 id="{uid}-title">{title}</h2>
    <div class="body" use:scrollEdge>
      <p id="{uid}-message">{message}</p>
    </div>
    <div class="actions">
      <!-- Safe default focus: Cancel comes first and receives initial focus. -->
      <!-- svelte-ignore a11y_autofocus -- a confirmation opens on its safe choice (Cancel) so a stray Enter cannot confirm -->
      <button class="btn" type="button" onclick={oncancel} autofocus>{t("common.cancel")}</button>
      <button class={["btn", danger ? "danger" : "primary"]} type="button" disabled={busy} onclick={onconfirm}>
        {#if busy}<span class="spinner"></span>{/if}
        {confirmLabel}
      </button>
    </div>
  </div>
</Modal>

<style>
  .confirm {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
    padding: var(--space-5) var(--space-6) var(--space-4);
  }
  h2 {
    flex: none;
    margin: 0 0 var(--space-2);
    font-size: var(--text-lg);
    font-weight: 600;
  }
  .body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    margin-bottom: var(--space-5);
    --scroll-fade-bg: var(--surface-overlay);
  }
  p {
    margin: 0;
    color: var(--text-secondary);
    line-height: 1.5;
  }
  .actions {
    flex: none;
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
  }
</style>
