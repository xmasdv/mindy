<script lang="ts">
  import { tr } from "#lib/locale.svelte";
  import type { ComposeController } from "#lib/compose-controller.svelte";
  import Icon from "./Icon.svelte";

  // The overlay shown while files are dragged over the composer; it sits over the form, which is positioned.
  let { c }: { c: ComposeController } = $props();
</script>

{#if c.dragging}
  <div class="drop" aria-hidden="true"><Icon name="paperclip" size={20} /> {tr("Drop files to attach", "Suelta archivos para adjuntarlos")}</div>
{/if}

<style>
  .drop {
    position: absolute;
    inset: 0;
    z-index: 5;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-2);
    border: 2px dashed var(--border-focus);
    border-radius: var(--radius-lg);
    background: color-mix(in srgb, var(--surface-base) 88%, transparent);
    color: var(--text-primary);
    font-size: var(--text-lg);
    pointer-events: none;
  }
</style>
