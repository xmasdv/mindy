<script lang="ts">
  import { tr } from "#lib/locale.svelte";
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
    <p id="{uid}-message">{message}</p>
    <div class="actions">
      <!-- Safe default focus: Cancel comes first and receives initial focus. -->
      <!-- svelte-ignore a11y_autofocus -- a confirmation opens on its safe choice (Cancel) so a stray Enter cannot confirm -->
      <button class="btn" type="button" onclick={oncancel} autofocus>{tr("Cancel", "Cancelar")}</button>
      <button class={["btn", danger ? "danger" : "primary"]} type="button" disabled={busy} onclick={onconfirm}>
        {#if busy}<span class="spinner"></span>{/if}
        {confirmLabel}
      </button>
    </div>
  </div>
</Modal>

<style>
  .confirm {
    padding: var(--space-5) var(--space-6) var(--space-4);
  }
  h2 {
    margin: 0 0 var(--space-2);
    font-size: var(--text-lg);
    font-weight: 600;
  }
  p {
    margin: 0 0 var(--space-5);
    color: var(--text-secondary);
    line-height: 1.5;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
  }
</style>
