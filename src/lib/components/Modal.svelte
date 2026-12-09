<script lang="ts">
  import type { Snippet } from "svelte";

  interface Props {
    label: string;
    width?: string;
    /** Escape or the close button asked to close; the owner decides. */
    onrequestclose: () => void;
    children: Snippet;
  }
  let { label, width = "480px", onrequestclose, children }: Props = $props();

  let dialog: HTMLDialogElement;
  let unmounting = false;

  $effect(() => {
    const previous = document.activeElement as HTMLElement | null;
    dialog.showModal();
    return () => {
      unmounting = true;
      if (dialog.open) dialog.close();
      // Return focus to the invoker.
      if (previous && document.contains(previous)) previous.focus();
    };
  });

  function onkeydown(event: KeyboardEvent) {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      onrequestclose();
    }
  }

  function oncancel(event: Event) {
    event.preventDefault();
    onrequestclose();
  }

  function onclose() {
    // Browsers may force-close on repeated Escape; keep the owner in control.
    if (!unmounting && !dialog.open) dialog.showModal();
  }
</script>

<dialog bind:this={dialog} class="modal" aria-label={label} style:width {onkeydown} {oncancel} {onclose}>
  {@render children()}
</dialog>
