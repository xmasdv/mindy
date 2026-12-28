<script lang="ts">
  import type { Snippet } from "svelte";
  import { modals } from "#lib/modal-state.svelte";

  /** The one dialog primitive: modal semantics, labelling, focus trap, Escape and focus restore. */
  interface Props {
    /** Accessible name. Prefer `labelledby` when the dialog shows its own visible title. */
    label?: string;
    /** id of the element that titles the dialog (instead of `label`). */
    labelledby?: string;
    describedby?: string;
    /** `alertdialog` for confirmations that interrupt the user. */
    role?: "dialog" | "alertdialog";
    width?: string;
    /** Close when clicking directly on the dialog backdrop outside the panel. */
    dismissOnBackdrop?: boolean;
    /** Escape or the close button asked to close; the owner decides. */
    onrequestclose: () => void;
    children: Snippet;
  }
  let { label, labelledby, describedby, role = "dialog", width = "480px", dismissOnBackdrop = false, onrequestclose, children }: Props = $props();

  let dialog: HTMLDialogElement;
  let unmounting = false;

  $effect(() => {
    const previous = document.activeElement as HTMLElement | null;
    dialog.showModal();
    const release = modals.register();
    // Browsers focus the autofocus/first control themselves; make that explicit so focus is always inside.
    if (!dialog.contains(document.activeElement)) (dialog.querySelector<HTMLElement>("[autofocus]") ?? tabbables()[0] ?? dialog).focus();
    return () => {
      unmounting = true;
      release();
      if (dialog.open) dialog.close();
      // Return focus to the invoker.
      if (previous && document.contains(previous)) previous.focus();
    };
  });

  const FOCUSABLE = 'a[href], button, input, select, textarea, summary, [tabindex], [contenteditable=""], [contenteditable="true"]';

  /** Tab order inside the dialog: visible, enabled, not removed from the tab order. */
  function tabbables(): HTMLElement[] {
    return [...dialog.querySelectorAll<HTMLElement>(FOCUSABLE)].filter(
      (el) => !el.hasAttribute("disabled") && el.getAttribute("tabindex") !== "-1" && el.getAttribute("type") !== "hidden" && !el.closest("[hidden], [inert]"),
    );
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      onrequestclose();
    } else if (event.key === "Tab") {
      // Focus trap: wrap at both ends so Tab never leaves the dialog.
      const items = tabbables();
      if (items.length === 0) {
        event.preventDefault();
        dialog.focus();
        return;
      }
      const first = items[0];
      const last = items[items.length - 1];
      const active = document.activeElement;
      if (event.shiftKey && (active === first || active === dialog)) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && active === last) {
        event.preventDefault();
        first.focus();
      }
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
  function onclick(event: MouseEvent) {
    if (dismissOnBackdrop && event.target === dialog) {
      onrequestclose();
    }
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -- native <dialog> backdrop click dismisses when dismissOnBackdrop is enabled; Escape already closes via onkeydown/oncancel -->
<dialog bind:this={dialog} class="modal" {role} aria-modal="true" aria-label={labelledby ? undefined : label} aria-labelledby={labelledby} aria-describedby={describedby} tabindex="-1" style:width {onclick} {onkeydown} {oncancel} {onclose}>
  {@render children()}
</dialog>
