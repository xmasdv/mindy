<script lang="ts">
  import { t } from "#lib/i18n";
  import { scrollEdge } from "#lib/actions/scroll-edge";
  import Modal from "./Modal.svelte";

  interface Props {
    shownHost: string;
    realHost: string;
    onconfirm: () => void;
    oncancel: () => void;
  }
  let { shownHost, realHost, onconfirm, oncancel }: Props = $props();
  const uid = $props.id();
</script>

<Modal role="alertdialog" labelledby="{uid}-title" describedby="{uid}-message" width="420px" onrequestclose={oncancel}>
  <div class="confirm">
    <h2 id="{uid}-title">{t("linkWarning.title")}</h2>
    <div class="body" use:scrollEdge>
      <div id="{uid}-message" class="hosts">
        <p>{t("linkWarning.shown")} <strong>{shownHost}</strong></p>
        <p>{t("linkWarning.real")} <strong>{realHost}</strong></p>
      </div>
    </div>
    <div class="actions">
      <!-- svelte-ignore a11y_autofocus -- the warning opens on its safe choice (Cancel) so a stray Enter cannot open the link -->
      <button class="btn" type="button" onclick={oncancel} autofocus>{t("common.cancel")}</button>
      <button class="btn danger" type="button" onclick={onconfirm}>{t("linkWarning.openAnyway")}</button>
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
  .hosts {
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
    flex: none;
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
  }
</style>
