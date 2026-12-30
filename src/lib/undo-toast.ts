// One "Undo" toast for a run of undoable actions (archive, move, junk, Trash). Archiving five messages in a
// row shows one toast instead of five; undoing the latest offers the one before, so none loses its undo.
import { t } from "#lib/i18n";
import { toasts } from "./toast.svelte";
import type { UndoMoveStack } from "./undo-move";

const UNDO_TOAST_MS = 8000;

interface Step {
  text: string;
  /** Backend group id that identifies the entry in the undo stack. */
  id: number;
}

export class UndoToast {
  private steps: Step[] = [];
  private toastId: number | null = null;
  private undoing = false;

  constructor(private readonly stack: UndoMoveStack) {}

  private get visible(): boolean {
    return this.toastId !== null && toasts.items.some((toast) => toast.id === this.toastId);
  }

  /** Offers to undo one more action, in place of the toast already on screen. */
  offer(text: string, id: number, undo: (id: number) => Promise<void>) {
    // The previous toast left or was closed: its actions are over (Ctrl+Z still reaches them).
    if (!this.visible && !this.undoing) this.steps = [];
    this.steps.push({ text, id });
    this.present(undo);
  }

  /** Ctrl+Z undid an action from outside the toast: stop offering it. */
  sync(undo: (id: number) => Promise<void>) {
    if (this.visible) this.present(undo);
  }

  private present(undo: (id: number) => Promise<void>) {
    if (this.toastId !== null) toasts.dismiss(this.toastId);
    this.toastId = null;
    this.steps = this.steps.filter((step) => this.stack.has(step.id));
    const step = this.steps[this.steps.length - 1];
    if (!step) return;
    this.toastId = toasts.offer(step.text, { label: t("common.undo"), run: () => void this.run(step.id, undo) }, UNDO_TOAST_MS, "success");
  }

  private async run(id: number, undo: (id: number) => Promise<void>) {
    this.undoing = true;
    try {
      await undo(id);
    } finally {
      this.undoing = false;
      this.present(undo);
    }
  }
}
