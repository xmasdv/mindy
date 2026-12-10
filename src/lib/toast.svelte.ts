export type ToastKind = "error" | "success" | "info";

export interface Toast {
  id: number;
  kind: ToastKind;
  message: string;
}

class Toasts {
  items = $state<Toast[]>([]);
  private nextId = 1;

  show(kind: ToastKind, message: string, timeout = kind === "error" ? 7000 : 3500) {
    const id = this.nextId++;
    this.items.push({ id, kind, message });
    if (this.items.length > 4) this.items.shift();
    setTimeout(() => this.dismiss(id), timeout);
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
    const i = this.items.findIndex((t) => t.id === id);
    if (i >= 0) this.items.splice(i, 1);
  }
}

export const toasts = new Toasts();
