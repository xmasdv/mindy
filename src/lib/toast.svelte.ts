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
}

class Toasts {
  items = $state<Toast[]>([]);
  private nextId = 1;
  private tickers = new Map<number, ReturnType<typeof setInterval>>();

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
    this.tickers.set(id, ticker);
    return id;
  }

  error(message: string) {
    return this.show("error", message);
  }

  success(message: string) {
    return this.show("success", message);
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
    const ticker = this.tickers.get(id);
    if (ticker !== undefined) {
      clearInterval(ticker);
      this.tickers.delete(id);
    }
    const i = this.items.findIndex((t) => t.id === id);
    if (i >= 0) this.items.splice(i, 1);
  }
}

export const toasts = new Toasts();
