// Cross-window coordination for standalone OS message reader windows (/message):
// - Building and parsing percent-encoded /message?... routes from a MessageRef
// - Tracking which message each open message-* window displays so double-clicking focuses an existing window
// - Emitting mail:changed to the main window when the reader marks a message read, flags, moves, archives, or deletes
import { emit, listen } from "@tauri-apps/api/event";
import { api, isTauri } from "./api";
import { sameRef, type MessageRef } from "./types";

export const MESSAGE_WINDOW_CLOSED = "message:window-closed";
export const MAIL_CHANGED_EVENT = "mail:changed";

const openMessages = new Map<string, MessageRef>();

/** Builds the /message route for a MessageRef with all string fields percent-encoded. */
export function buildMessageRoute(ref: MessageRef): string {
  const params = new URLSearchParams({
    accountId: ref.accountId,
    folder: ref.folder,
    uidValidity: String(ref.uidValidity),
    uid: String(ref.uid),
  });
  return `/message?${params.toString()}`;
}

/** Parses a /message query string back into a validated MessageRef, or null if invalid. */
export function parseMessageRoute(search: string): MessageRef | null {
  const params = new URLSearchParams(search.startsWith("?") ? search.slice(1) : search);
  const accountId = params.get("accountId") ?? "";
  const folder = params.get("folder") ?? "";
  const uidValidityRaw = params.get("uidValidity") ?? "";
  const uidRaw = params.get("uid") ?? "";
  if (!accountId || !folder) return null;
  if (!/^\d+$/.test(uidValidityRaw) || !/^\d+$/.test(uidRaw)) return null;
  const uidValidity = Number(uidValidityRaw);
  const uid = Number(uidRaw);
  if (!Number.isSafeInteger(uidValidity) || uidValidity <= 0 || !Number.isSafeInteger(uid) || uid <= 0) {
    return null;
  }
  return { accountId, folder, uidValidity, uid };
}

const LOCAL_EML_ID_RE = /^[A-Za-z0-9_-]{1,128}$/;

/** Parses a /message?localEmlId=... route for a read-only local .eml reader window. */
export function parseLocalEmlRoute(search: string): string | null {
  const params = new URLSearchParams(search.startsWith("?") ? search.slice(1) : search);
  const id = (params.get("localEmlId") ?? "").trim();
  if (!id || !LOCAL_EML_ID_RE.test(id)) return null;
  return id;
}

export function setMessageWindowRef(windowLabel: string, ref: MessageRef | null): void {
  if (ref) openMessages.set(windowLabel, ref);
  else openMessages.delete(windowLabel);
}

export function clearMessageWindow(windowLabel: string): void {
  openMessages.delete(windowLabel);
}

export function clearMessageWindows(): void {
  openMessages.clear();
}

/** Returns the label of the message window currently showing `ref`, or null. */
export function findWindowShowingMessage(ref: MessageRef): string | null {
  for (const [label, current] of openMessages.entries()) {
    if (sameRef(current, ref)) return label;
  }
  return null;
}

/** Opens a message in its own OS window, or focuses its existing window if already open. */
export async function openMessageInWindow(
  ref: MessageRef,
  ops: {
    open: (message: MessageRef) => Promise<string>;
    focus: (label: string) => Promise<boolean>;
  } = {
    open: (message) => api.openMessageWindow(message),
    focus: (label) => api.focusMessageWindow(label),
  },
): Promise<string> {
  const existing = findWindowShowingMessage(ref);
  if (existing) {
    const focused = await ops.focus(existing).catch(() => false);
    if (focused) return existing;
    clearMessageWindow(existing);
  }
  const label = await ops.open(ref);
  setMessageWindowRef(label, ref);
  return label;
}

/** Notifies the main window that a folder changed so its message list and unread badges refresh. */
export async function notifyMailChanged(accountId: string, folder: string): Promise<void> {
  if (!isTauri) return;
  await emit(MAIL_CHANGED_EVENT, { accountId, folder }).catch(() => {});
}

/** Subscribes to message-window close events to keep the open-window registry clean. */
export async function connectMessageWindows(): Promise<() => void> {
  if (!isTauri) return () => {};
  const off = await listen<string>(MESSAGE_WINDOW_CLOSED, (e) => {
    clearMessageWindow(e.payload);
  });
  return off;
}
