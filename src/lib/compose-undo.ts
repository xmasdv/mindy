// The "message is about to be sent" toast: a countdown with a Deshacer/Undo action.
import { t } from "#lib/i18n";
import { toasts } from "./toast.svelte";
import { UNDO_SEND_SECONDS } from "./undo-send";

/** Shows the countdown; `cancel` runs when the user presses Undo. Returns the toast id. */
export function showUndoSendToast(cancel: () => void): number {
  return toasts.countdown(
    (seconds) => t("send.undoCountdown", { seconds }),
    UNDO_SEND_SECONDS,
    { label: t("common.undo"), run: cancel },
  );
}
