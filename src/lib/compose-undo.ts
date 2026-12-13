// The "message is being sent" pill: a small Undo button shown for the whole undo window.
import { t } from "#lib/i18n";
import { toasts } from "./toast.svelte";
import { UNDO_SEND_MS } from "./undo-send";

/** Shows the pill; `cancel` runs when the user presses Undo. Returns the toast id. */
export function showUndoSendToast(cancel: () => void): number {
  return toasts.pill(t("send.sending"), { label: t("common.undo"), run: cancel }, UNDO_SEND_MS);
}
