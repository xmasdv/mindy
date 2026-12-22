export type ToastKind = "error" | "success" | "info";

export interface ToastAction {
  label: string;
  run: () => void;
}

export interface Toast {
  id: number;
  kind: ToastKind;
  message: string;
  /** A button shown in the toast (undo). */
  action?: ToastAction;
  /** Seconds left of a countdown toast. */
  remaining?: number;
  /** A small pill with one action: no close button, it leaves on its own. */
  pill?: boolean;
}

class Toasts {
  items = $state<Toast[]>([]);
  private nextId = 1;
  /** Stops whatever keeps a toast alive (a countdown ticker or a pill's timer). */
  private stoppers = new Map<number, () => void>();

  show(kind: ToastKind, message: string, timeout = kind === "error" ? 7000 : 3500) {
    const id = this.nextId++;
    this.items.push({ id, kind, message });
    if (this.items.length > 4) this.dismiss(this.items[0].id);
    setTimeout(() => this.dismiss(id), timeout);
    return id;
  }

  /**
   * A toast with an action that counts down once a second. `message` is rendered
   * for the remaining seconds; the toast disappears at zero (`onExpire` runs) or
   * when the action is used or the toast is dismissed.
   */
  countdown(message: (seconds: number) => string, seconds: number, action: ToastAction, onExpire?: () => void) {
    const id = this.nextId++;
    this.items.push({
      id,
      kind: "info",
      message: message(seconds),
      remaining: seconds,
      action: { label: action.label, run: () => { this.dismiss(id); action.run(); } },
    });
    if (this.items.length > 4) this.dismiss(this.items[0].id);
    const ticker = setInterval(() => {
      const toast = this.items.find((t) => t.id === id);
      if (!toast || toast.remaining === undefined) {
        this.dismiss(id);
        return;
      }
      toast.remaining -= 1;
      if (toast.remaining <= 0) {
        this.dismiss(id);
        onExpire?.();
      } else {
        toast.message = message(toast.remaining);
      }
    }, 1000);
    this.stoppers.set(id, () => clearInterval(ticker));
    return id;
  }

  /** A small pill with one action that leaves after `ms`. It has no close button: closing it would not stop what it offers to undo. */
  pill(message: string, action: ToastAction, ms: number) {
    const id = this.nextId++;
    this.items.push({
      id,
      kind: "info",
      message,
      pill: true,
      action: { label: action.label, run: () => { this.dismiss(id); action.run(); } },
    });
    if (this.items.length > 4) this.dismiss(this.items[0].id);
    const timer = setTimeout(() => this.dismiss(id), ms);
    this.stoppers.set(id, () => clearTimeout(timer));
    return id;
  }

  error(message: string) {
    return this.show("error", message);
  }

  success(message: string) {
    return this.show("success", message);
  }

  /** A message with one action button that the user may take; it leaves on its own after `timeout`. */
  offer(message: string, action: ToastAction, timeout = 8000, kind: ToastKind = "info") {
    const id = this.nextId++;
    this.items.push({ id, kind, message, action: { label: action.label, run: () => { this.dismiss(id); action.run(); } } });
    if (this.items.length > 4) this.dismiss(this.items[0].id);
    const timer = setTimeout(() => this.dismiss(id), timeout);
    this.stoppers.set(id, () => clearTimeout(timer));
    return id;
  }

  info(message: string) {
    return this.show("info", message);
  }

  /** Replaces the text of a toast that is still showing (progress). */
  update(id: number, message: string) {
    const toast = this.items.find((t) => t.id === id);
    if (toast) toast.message = message;
  }

  dismiss(id: number) {
    this.stoppers.get(id)?.();
    this.stoppers.delete(id);
    const i = this.items.findIndex((t) => t.id === id);
    if (i >= 0) this.items.splice(i, 1);
  }
}

export const toasts = new Toasts();
