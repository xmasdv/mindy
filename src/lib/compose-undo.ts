// The "message is about to be sent" toast: a countdown with a Deshacer/Undo action.
import { tr } from "#lib/locale.svelte";
import { toasts } from "./toast.svelte";
import { UNDO_SEND_SECONDS } from "./undo-send";

/** Shows the countdown; `cancel` runs when the user presses Undo. Returns the toast id. */
export function showUndoSendToast(cancel: () => void): number {
  return toasts.countdown(
    (seconds) => tr(`Sending in ${seconds} s`, `Enviando en ${seconds} s`),
    UNDO_SEND_SECONDS,
    { label: tr("Undo", "Deshacer"), run: cancel },
  );
}
