// Messages between the two windows. The contacts window hands an action to the main window ("write" or
// "searchMail" an address), and the main window hands one to the contacts window ("show" a person, "search").
// A new contacts window is not listening until it has mounted, so the main window keeps its action pending
// until the contacts window announces `ready` (or sends it at once when that window is open and ready), and
// drops it silently after READY_TIMEOUT_MS. The contacts window says `gone` when it unmounts or hides.
// Desktop: Tauri events (the contacts capability may emit them). Browser preview: a BroadcastChannel between
// the two tabs. Nothing is stored; a missing listener simply drops the message.
import { emit, listen } from "@tauri-apps/api/event";
import { isTauri } from "../api";
import type { Address } from "../types";

export const CONTACTS_ACTION_EVENT = "contacts:action";
export const CONTACTS_CHANGED_EVENT = "contacts:changed";
const CHANNEL = "mindy-contacts";
const CHANGED_CHANNEL = "mindy-contacts-changed";
const WINDOW_TOKEN = `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`;
/** How long an action waits for the contacts window to announce that it is listening. */
export const READY_TIMEOUT_MS = 5000;

/** Actions a user can ask for; the handler in each window acts on the ones it owns. */
export type ContactsAction =
  | { kind: "write" | "searchMail" | "show"; address: Address }
  | { kind: "search"; query: string };

/** The contacts window's state: `ready` once its listener is registered, `gone` when it unmounts or hides. */
export interface WindowState {
  kind: "ready" | "gone";
}

type Message = ContactsAction | WindowState;

function isMessage(value: unknown): value is Message {
  if (!value || typeof value !== "object") return false;
  const v = value as { kind?: unknown; query?: unknown; address?: unknown };
  if (v.kind === "ready" || v.kind === "gone") return true;
  if (v.kind === "search") return typeof v.query === "string";
  if (v.kind !== "write" && v.kind !== "searchMail" && v.kind !== "show") return false;
  const address = v.address;
  return !!address && typeof address === "object" && typeof (address as { email?: unknown }).email === "string";
}

function isContactsAction(message: Message): message is ContactsAction {
  return message.kind !== "ready" && message.kind !== "gone";
}

function post(message: Message): void {
  if (isTauri) {
    void emit(CONTACTS_ACTION_EVENT, message);
  } else if (typeof BroadcastChannel !== "undefined") {
    const channel = new BroadcastChannel(CHANNEL);
    channel.postMessage(message);
    channel.close();
  }
}

/** Calls `handle` for each valid message. Returns a function that stops listening. */
function subscribe(handle: (message: Message) => void): () => void {
  if (isTauri) {
    let off: (() => void) | undefined;
    let stopped = false;
    void listen<unknown>(CONTACTS_ACTION_EVENT, (event) => {
      if (isMessage(event.payload)) handle(event.payload);
    }).then((unlisten) => {
      if (stopped) unlisten();
      else off = unlisten;
    });
    return () => {
      stopped = true;
      off?.();
    };
  }
  if (typeof BroadcastChannel === "undefined") return () => {};
  const channel = new BroadcastChannel(CHANNEL);
  channel.onmessage = (event: MessageEvent<unknown>) => {
    if (isMessage(event.data)) handle(event.data);
  };
  return () => channel.close();
}

/** Sends an action to the other window now (the events reach every window; each one ignores the kinds it does not handle). */
export function sendContactsAction(action: ContactsAction): void {
  post(action);
}

/** Calls `handler` for each valid action sent by the other window. Returns a function that stops listening. */
export function onContactsAction(handler: (action: ContactsAction) => void): () => void {
  return subscribe((message) => {
    if (isContactsAction(message)) handler(message);
  });
}

/** The contacts window announces that its listener is registered (`ready`) or that it is going away (`gone`). */
export function announceContactsWindow(state: WindowState["kind"]): void {
  post({ kind: state });
}

// Main-window side of the handshake. Module state: one per window.
let open = false;
let pending: { action: ContactsAction; timer: ReturnType<typeof setTimeout> } | null = null;

function onState(message: Message): void {
  if (message.kind === "ready") {
    open = true;
    if (!pending) return;
    const { action, timer } = pending;
    clearTimeout(timer);
    pending = null;
    post(action);
  } else if (message.kind === "gone") {
    open = false;
  }
}

/**
 * Main window: listens for the contacts window's `ready` and `gone`. Install it once, at the window's start, so
 * a `ready` sent before the first action is not missed. Returns a function that stops listening.
 */
export function watchContactsWindow(): () => void {
  return subscribe(onState);
}

/**
 * Main window: sends an action to the contacts window once it is listening. When it is open and ready the
 * action goes out at once; otherwise it waits for `ready`. A newer pending action replaces an older one. After
 * `timeoutMs` without `ready` the pending action is dropped silently.
 */
export function sendWhenContactsReady(action: ContactsAction, timeoutMs = READY_TIMEOUT_MS): void {
  if (open) {
    post(action);
    return;
  }
  if (pending) clearTimeout(pending.timer);
  const timer: ReturnType<typeof setTimeout> = setTimeout(() => {
    if (pending?.timer === timer) pending = null;
  }, timeoutMs);
  pending = { action, timer };
}

/** Clears the handshake state of this window. For tests only. */
export function resetContactsWindowState(): void {
  if (pending) clearTimeout(pending.timer);
  pending = null;
  open = false;
}

/** Announces to other windows that the address book changed on disk, so their lists update live. */
export function notifyContactsChanged(): void {
  const payload = { sender: WINDOW_TOKEN };
  if (isTauri) {
    void emit(CONTACTS_CHANGED_EVENT, payload);
  } else if (typeof BroadcastChannel !== "undefined") {
    const channel = new BroadcastChannel(CHANGED_CHANNEL);
    channel.postMessage(payload);
    channel.close();
  }
}

/** Runs `handler` whenever another window notifies that the address book changed. */
export function onContactsChanged(handler: () => void): () => void {
  const accept = (value: unknown) => {
    if (!value || typeof value !== "object") return;
    if ((value as { sender?: unknown }).sender === WINDOW_TOKEN) return;
    handler();
  };
  if (isTauri) {
    let off: (() => void) | undefined;
    let stopped = false;
    void listen<unknown>(CONTACTS_CHANGED_EVENT, (event) => accept(event.payload)).then((unlisten) => {
      if (stopped) unlisten();
      else off = unlisten;
    });
    return () => {
      stopped = true;
      off?.();
    };
  }
  if (typeof BroadcastChannel === "undefined") return () => {};
  const channel = new BroadcastChannel(CHANGED_CHANNEL);
  channel.onmessage = (event: MessageEvent<unknown>) => accept(event.data);
  return () => channel.close();
}
