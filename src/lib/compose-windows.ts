// Cross-window coordination for separate OS compose windows:
// - Send handoff from a compose window to the main window (which owns the undo pill, delivery, reopen, and quit guard)
// - Drafts folder refresh notifications after save/delete/send in a compose window
// - Tracking which server draft each compose window is currently editing (to avoid duplicate opens)
// - Graceful quit check across all open compose windows
import { invoke } from "@tauri-apps/api/core";
import { emit, listen } from "@tauri-apps/api/event";
import { api, isTauri } from "./api";
import type { ComposeHandoff } from "./compose-handoff";
import type { ComposeDraft } from "./format";
import { t } from "#lib/i18n";
import { isClosing, startPendingSend, type PendingSend, type SendSource } from "./pending-send";
import { toasts } from "./toast.svelte";
import { sameRef, type DraftRef } from "./types";

export const COMPOSE_HANDOFF_SEND = "compose:handoff-send";
export const COMPOSE_HANDOFF_ACK = "compose:handoff-ack";
export const COMPOSE_DRAFTS_CHANGED = "compose:drafts-changed";
export const COMPOSE_DRAFT_EDITING = "compose:draft-editing";
export const COMPOSE_WINDOW_CLOSED = "compose:window-closed";
export const COMPOSE_QUIT_REQUESTED = "compose:quit-requested";
export const COMPOSE_QUIT_READY = "compose:quit-ready";
export const HANDOFF_ACK_TIMEOUT_MS = 5_000;

export interface HandoffSendPayload {
  handoffId: string;
  draft: ComposeDraft;
  recipients: { to: string[]; cc: string[]; bcc: string[] };
  body: { html: string; text: string };
  identityId: string | null;
  saved: DraftRef | null;
  source: SendSource;
  restore: Pick<ComposeHandoff, "signatureId" | "signatureTouched" | "showCcBcc">;
}

export interface HandoffAckPayload {
  handoffId: string;
  accepted: boolean;
  reason?: string;
}

export interface QuitReadyPayload {
  requestId: string;
  windowLabel: string;
  ok: boolean;
}

const openDrafts = new Map<string, DraftRef>();
const handledHandoffs = new Map<string, { accepted: boolean; reason?: string }>();

export function createHandoffId(): string {
  return typeof crypto !== "undefined" && typeof crypto.randomUUID === "function"
    ? crypto.randomUUID()
    : `handoff-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
}

export function setComposeWindowDraft(windowLabel: string, draft: DraftRef | null): void {
  if (draft) openDrafts.set(windowLabel, draft);
  else openDrafts.delete(windowLabel);
}

export function clearComposeWindow(windowLabel: string): void {
  openDrafts.delete(windowLabel);
}

export function clearComposeWindows(): void {
  openDrafts.clear();
  handledHandoffs.clear();
}

/** Returns the label of the compose window currently editing `draft`, or null. */
export function findWindowEditingDraft(draft: DraftRef): string | null {
  for (const [label, current] of openDrafts.entries()) {
    if (sameRef(current, draft)) return label;
  }
  return null;
}

/** Starts a pending send in the main window for a message handed off from a compose window. */
export function receiveHandoffSend(payload: HandoffSendPayload): PendingSend | null {
  if (handledHandoffs.has(payload.handoffId)) return null;
  const handle = startPendingSend({
    draft: payload.draft,
    recipients: payload.recipients,
    body: payload.body,
    identityId: payload.identityId,
    saved: payload.saved,
    files: payload.source.files,
    forwarded: payload.source.forwarded,
    source: Promise.resolve(payload.source),
    restore: payload.restore,
    inline: false,
    hostRef: null,
  });
  if (!handle) {
    toasts.error(isClosing() ? t("send.quitWait") : t("send.pending"));
  }
  return handle;
}

/** Handles an incoming send handoff with idempotent deduplication by handoffId (even when saved === null). */
export function handleHandoffSend(payload: HandoffSendPayload): { accepted: boolean; reason?: string; handle: PendingSend | null } {
  const existing = handledHandoffs.get(payload.handoffId);
  if (existing) return { ...existing, handle: null };

  const handle = receiveHandoffSend(payload);
  const outcome = handle
    ? { accepted: true }
    : { accepted: false, reason: isClosing() ? t("send.quitWait") : t("send.pending") };
  handledHandoffs.set(payload.handoffId, outcome);
  return { ...outcome, handle };
}

/** Emits a send handoff to main and waits for its ACK with a bounded timeout; rejects if rejected or unacknowledged. */
export async function sendHandoffWithAck(
  payload: HandoffSendPayload,
  emitSend: (p: HandoffSendPayload) => Promise<void> = (p) =>
    isTauri ? emit(COMPOSE_HANDOFF_SEND, p) : Promise.resolve(),
  listenAck: (onAck: (ack: HandoffAckPayload) => void) => Promise<() => void> = async (onAck) => {
    if (!isTauri) return () => {};
    return listen<HandoffAckPayload>(COMPOSE_HANDOFF_ACK, (e) => onAck(e.payload));
  },
  timeoutMs = HANDOFF_ACK_TIMEOUT_MS,
): Promise<void> {
  return new Promise<void>((resolve, reject) => {
    let settled = false;
    let off = () => {};
    const timer = setTimeout(() => {
      finish(new Error(t("compose.error.handoffTimeout")));
    }, timeoutMs);

    function finish(err?: Error) {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      off();
      if (err) reject(err);
      else resolve();
    }

    void listenAck((ack) => {
      if (ack.handoffId !== payload.handoffId) return;
      if (ack.accepted) finish();
      else finish(new Error(ack.reason || t("send.pending")));
    }).then(
      (unlisten) => {
        if (settled) {
          unlisten();
          return;
        }
        off = unlisten;
        void emitSend(payload).catch((e: unknown) => {
          finish(e instanceof Error ? e : new Error(String(e)));
        });
      },
      (e: unknown) => {
        finish(e instanceof Error ? e : new Error(String(e)));
      },
    );
  });
}

/** Asks all open compose windows to save/close before quitting; false if any refused or timed out. */
export async function prepareComposeWindowsForQuit(
  listWindows: () => Promise<string[]> = () => (isTauri ? api.listComposeWindows() : Promise.resolve([])),
  emitQuit: (requestId: string) => Promise<void> = (requestId) =>
    isTauri ? emit(COMPOSE_QUIT_REQUESTED, { requestId }) : Promise.resolve(),
  listenReady: (onReady: (p: QuitReadyPayload) => void, onClosed: (label: string) => void) => Promise<() => void> = async (
    onReady,
    onClosed,
  ) => {
    if (!isTauri) return () => {};
    const offs = await Promise.all([
      listen<QuitReadyPayload>(COMPOSE_QUIT_READY, (e) => onReady(e.payload)),
      listen<string>(COMPOSE_WINDOW_CLOSED, (e) => onClosed(e.payload)),
    ]);
    return () => offs.forEach((off) => off());
  },
  timeoutMs = 10_000,
): Promise<boolean> {
  const windows = await listWindows();
  if (windows.length === 0) return true;

  const pending = new Set(windows);
  const requestId = `quit-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;

  return new Promise<boolean>((resolve) => {
    let settled = false;
    let off = () => {};
    const timer = setTimeout(() => finish(false), timeoutMs);

    function finish(ok: boolean) {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      off();
      resolve(ok);
    }

    void listenReady(
      (payload) => {
        if (payload.requestId !== requestId || !pending.has(payload.windowLabel)) return;
        if (!payload.ok) {
          finish(false);
          return;
        }
        pending.delete(payload.windowLabel);
        if (pending.size === 0) finish(true);
      },
      (label) => {
        pending.delete(label);
        if (pending.size === 0) finish(true);
      },
    ).then((unlisten) => {
      if (settled) {
        unlisten();
        return;
      }
      off = unlisten;
      void emitQuit(requestId).catch(() => finish(false));
    });
  });
}

/** Subscribes the main window to compose-window events; returns cleanup. */
export async function connectComposeWindows(
  onDraftsChanged: (accountId: string) => void,
): Promise<() => void> {
  if (!isTauri) return () => {};
  const offs = await Promise.all([
    listen<HandoffSendPayload>(COMPOSE_HANDOFF_SEND, (e) => {
      const res = handleHandoffSend(e.payload);
      if (res.accepted) {
        // Show main if hidden in the tray so the Undo pill, Sent-folder dialog, and send errors are visible.
        void invoke("cancel_quit").catch(() => {});
      }
      void emit(COMPOSE_HANDOFF_ACK, {
        handoffId: e.payload.handoffId,
        accepted: res.accepted,
        ...(res.reason ? { reason: res.reason } : {}),
      } satisfies HandoffAckPayload).catch(() => {});
    }),
    listen<{ accountId: string }>(COMPOSE_DRAFTS_CHANGED, (e) => {
      onDraftsChanged(e.payload.accountId);
    }),
    listen<{ windowLabel: string; draft: DraftRef | null }>(COMPOSE_DRAFT_EDITING, (e) => {
      setComposeWindowDraft(e.payload.windowLabel, e.payload.draft);
    }),
    listen<string>(COMPOSE_WINDOW_CLOSED, (e) => {
      clearComposeWindow(e.payload);
    }),
  ]);
  return () => offs.forEach((off) => off());
}
