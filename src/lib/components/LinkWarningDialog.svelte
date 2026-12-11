<script lang="ts">
  import { tr } from "#lib/locale.svelte";
  import Modal from "./Modal.svelte";

  interface Props {
    shownHost: string;
    realHost: string;
    onconfirm: () => void;
    oncancel: () => void;
  }
  let { shownHost, realHost, onconfirm, oncancel }: Props = $props();
  const title = tr("This link doesn’t go where it says", "Este enlace no lleva a donde dice");
</script>

<Modal label={title} width="420px" onrequestclose={oncancel}>
  <div class="confirm" role="alertdialog" aria-labelledby="lw-title" aria-describedby="lw-message">
    <h2 id="lw-title">{title}</h2>
    <div id="lw-message" class="hosts">
      <p>{tr("The text says:", "El texto dice:")} <strong>{shownHost}</strong></p>
      <p>{tr("It goes to:", "Lleva a:")} <strong>{realHost}</strong></p>
    </div>
    <div class="actions">
      <!-- svelte-ignore a11y_autofocus -->
      <button class="btn" type="button" onclick={oncancel} autofocus>{tr("Cancel", "Cancelar")}</button>
      <button class="btn danger" type="button" onclick={onconfirm}>{tr("Open anyway", "Abrir igual")}</button>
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
  .hosts {
    margin: 0 0 var(--space-5);
    color: var(--text-secondary);
    line-height: 1.5;
    overflow-wrap: anywhere;
  }
  p {
    margin: 0;
  }
  strong {
    color: var(--text-primary, inherit);
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
  }
</style>
