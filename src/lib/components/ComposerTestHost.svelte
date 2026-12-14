<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { ComposeController } from "#lib/compose-controller.svelte";
  import type { ComposeHandoff } from "#lib/compose-handoff";
  import type { ComposeDraft } from "#lib/format";
  import ComposerDialogs from "./ComposerDialogs.svelte";
  import ComposerForm from "./ComposerForm.svelte";

  const uid = $props.id();
  let { draft, handoff = null, onClose }: { draft: ComposeDraft; handoff?: ComposeHandoff | null; onClose?: () => void } = $props();
  let open = $state(true);
  const c = untrack(
    () =>
      new ComposeController(draft, false, {
        windowMode: true,
        handoff,
        onClose: () => {
          open = false;
          onClose?.();
        },
      }),
  );
  onMount(() => c.mount());
</script>

{#if open}
  <main aria-labelledby="{uid}-title">
    <ComposerForm {c} titleId="{uid}-title" windowMode={true} />
  </main>
{/if}

<ComposerDialogs {c} />
