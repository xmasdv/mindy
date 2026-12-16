<script lang="ts">
  import { contacts } from "#lib/stores/contacts.svelte";
  import ContactCard from "./ContactCard.svelte";
  import ContactEditor from "./ContactEditor.svelte";
  import AddOnReplyDialog from "./AddOnReplyDialog.svelte";

  // Mounted once in the main window: the floating card (anchored, no backdrop) and the editor dialog, opened
  // from the store by any name or address. The contacts window edits in its own pane and does not mount this.
  const card = $derived(contacts.card);
  const editor = $derived(contacts.editor);
</script>

{#if card}
  <ContactCard {card} onclose={() => contacts.closeCard()} />
{/if}

{#if editor}
  <ContactEditor contactId={editor.id} prefill={editor.prefill} onclose={() => contacts.closeEditor()} />
{/if}

<AddOnReplyDialog />
