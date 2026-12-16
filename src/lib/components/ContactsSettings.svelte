<script lang="ts">
  import { t, tp } from "#lib/i18n";
  import { contacts } from "#lib/stores/contacts.svelte";
  import { toasts } from "#lib/toast.svelte";
  import { userMessage } from "#lib/errors";
  import type { VcardVersion } from "#lib/ipc-types.generated";
  import ContactsView from "./ContactsView.svelte";
  import ThemedSelect from "./ThemedSelect.svelte";

  // Settings > Contacts: the address book itself, and a plain export. The file written is vCard text,
  // not encrypted: the dialog in the backend is the user's choice of where it goes.
  let version = $state<VcardVersion>("4.0");
  let busy = $state(false);

  async function exportAll() {
    busy = true;
    try {
      const result = await contacts.exportVcf(null, version);
      if (result) toasts.success(tp("contacts.export.done", result.written));
    } catch (e) {
      toasts.error(t("contacts.export.failed", { reason: userMessage(e) }));
    } finally {
      busy = false;
    }
  }
</script>

<div class="stack">
  <ContactsView />
  <div class="export">
    <p class="hint">{t("contacts.export.hint")}</p>
    <div class="controls">
      <ThemedSelect variant="field" label={t("contacts.export.version")} value={version} options={[{ value: "4.0", label: t("contacts.export.v40") }, { value: "3.0", label: t("contacts.export.v30") }]} onchange={(v) => (version = v as VcardVersion)} />
      <button class="btn" type="button" disabled={busy || contacts.book.contacts.length === 0} onclick={exportAll}>{t("contacts.export.action")}</button>
    </div>
  </div>
</div>

<style>
  .stack { display: flex; flex-direction: column; gap: var(--space-4); padding-bottom: var(--space-4); }
  .export { display: flex; flex-direction: column; gap: var(--space-2); padding-top: var(--space-3); border-top: 1px solid var(--border-subtle); }
  .hint { margin: 0; font-size: var(--text-sm); color: var(--text-secondary); }
  .controls { display: flex; align-items: center; gap: var(--space-2); flex-wrap: wrap; }
</style>
