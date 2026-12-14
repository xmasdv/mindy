<script lang="ts">
  import { ComposeController } from "#lib/compose-controller.svelte";
  import type { ComposeDraft } from "#lib/format";
  import { t } from "#lib/i18n";
  import { onMount, untrack } from "svelte";
  import ComposerDialogs from "./ComposerDialogs.svelte";
  import ComposerForm from "./ComposerForm.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";

  // The modal composer: a dialog over the page that keeps its own undo for the send.
  const uid = $props.id();
  let { draft }: { draft: ComposeDraft } = $props();
  const c = untrack(() => new ComposeController(draft, false));
  onMount(() => c.mount());
</script>

{#if c.active}
  <Modal labelledby="{uid}-title" width="760px" onrequestclose={() => c.requestClose()}>
    <ComposerForm {c} titleId="{uid}-title">
      {#snippet header()}
        <header>
          <h2 id="{uid}-title">{c.titles[c.draft.mode]}</h2>
          <span class="grow"></span>
          <button class="icon-btn" type="button" aria-label={t("common.close")} onclick={() => c.requestClose()} disabled={c.closing}><Icon name="x" /></button>
        </header>
      {/snippet}
    </ComposerForm>
  </Modal>
{/if}

<ComposerDialogs {c} />

<style>
  header {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-3) var(--space-2) var(--space-5);
  }
  h2 {
    margin: 0;
    font-size: var(--text-lg);
    font-weight: 600;
    font-family: var(--font-display);
  }
  .grow {
    flex: 1;
  }
</style>
