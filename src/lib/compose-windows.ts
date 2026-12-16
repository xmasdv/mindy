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
export const COMPOSE_POPOUT_REQUEST = "compose:popout-request";
export const COMPOSE_POPOUT_DATA = "compose:popout-data";
export const COMPOSE_POPOUT_TAKEN = "compose:popout-taken";
export const HANDOFF_ACK_TIMEOUT_MS = 5_000;
export const WINDOW_HANDOFF_TIMEOUT_MS = 10_000;

export interface ComposeWindowInit {
  draft: ComposeDraft;
  handoff: ComposeHandoff | null;
}

export interface PopoutRequestPayload {
  handoffId: string;
  windowLabel: string;
}

export interface PopoutDataPayload {
  handoffId: string;
  init: ComposeWindowInit;
}

export interface PopoutTakenPayload {
  handoffId: string;
  windowLabel: string;
  ok: boolean;
  reason?: string;
}

export interface PopoutTransport {
  emit<T>(event: string, payload: T): Promise<void>;
  listen<T>(event: string, handler: (payload: T) => void): Promise<() => void>;
}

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

const POPOUT_CHANNEL = "mindy:compose-popout";

function defaultPopoutTransport(): PopoutTransport {
  if (isTauri) {
    return {
      emit: (event, payload) => emit(event, payload),
      listen: (event, handler) => listen(event, (e) => handler(e.payload as never)),
    };
  }
  if (typeof BroadcastChannel !== "undefined") {
    return {
      emit: async (event, payload) => {
        const ch = new BroadcastChannel(POPOUT_CHANNEL);
        try {
          ch.postMessage({ event, payload });
        } finally {
          ch.close();
        }
      },
      listen: async (event, handler) => {
        const ch = new BroadcastChannel(POPOUT_CHANNEL);
        const onMessage = (e: MessageEvent<{ event?: string; payload?: unknown }>) => {
          if (e.data?.event === event) handler(e.data.payload as never);
        };
        ch.addEventListener("message", onMessage);
        return () => {
          ch.removeEventListener("message", onMessage);
          ch.close();
        };
      },
    };
  }
  return {
    emit: async () => {},
    listen: async () => () => {},
  };
}

/**
 * Opens a compose window and hands it `init` with an acknowledgement: resolves
 * only after the new window confirms it took the state, so the caller can keep
 * an inline reply open if the window fails to open or acknowledge.
 */
export async function openComposeWithHandoff(
  init: ComposeWindowInit,
  openWindow: (accountId: string, handoffId: string) => Promise<string> = (accountId, handoffId) =>
    api.openComposeWindow(accountId, { handoffId }),
  transport: PopoutTransport = defaultPopoutTransport(),
  timeoutMs = WINDOW_HANDOFF_TIMEOUT_MS,
): Promise<string> {
  const handoffId = createHandoffId();
  return new Promise<string>((resolve, reject) => {
    let settled = false;
    let offs: Array<() => void> = [];
    const timer = setTimeout(() => {
      finish(new Error(t("compose.error.popoutTimeout")));
    }, timeoutMs);

    function finish(err?: Error, windowLabel = "") {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      offs.forEach((off) => off());
      offs = [];
      if (err) reject(err);
      else resolve(windowLabel);
    }

    void Promise.all([
      transport.listen<PopoutRequestPayload>(COMPOSE_POPOUT_REQUEST, (req) => {
        if (req.handoffId !== handoffId) return;
        void transport.emit<PopoutDataPayload>(COMPOSE_POPOUT_DATA, { handoffId, init }).catch((e: unknown) => {
          finish(e instanceof Error ? e : new Error(String(e)));
        });
      }),
      transport.listen<PopoutTakenPayload>(COMPOSE_POPOUT_TAKEN, (ack) => {
        if (ack.handoffId !== handoffId) return;
        if (!ack.ok) {
          finish(new Error(ack.reason || t("compose.error.popoutTimeout")));
          return;
        }
        if (init.handoff?.saved) setComposeWindowDraft(ack.windowLabel, init.handoff.saved);
        finish(undefined, ack.windowLabel);
      }),
    ]).then(
      (unsubs) => {
        if (settled) {
          unsubs.forEach((off) => off());
          return;
        }
        offs = unsubs;
        void openWindow(init.draft.accountId, handoffId).catch((e: unknown) => {
          finish(e instanceof Error ? e : new Error(String(e)));
        });
      },
      (e: unknown) => {
        finish(e instanceof Error ? e : new Error(String(e)));
      },
    );
  });
}

/**
 * Requests `handoffId` from the opener window and waits for its state; the
 * returned `confirm(ok, reason)` sends the ACK once the compose window has
 * mounted the controller.
 */
export async function receiveComposeHandoff(
  handoffId: string,
  windowLabel: string,
  transport: PopoutTransport = defaultPopoutTransport(),
  timeoutMs = WINDOW_HANDOFF_TIMEOUT_MS,
): Promise<{ init: ComposeWindowInit; confirm: (ok: boolean, reason?: string) => Promise<void> }> {
  const init = await new Promise<ComposeWindowInit>((resolve, reject) => {
    let settled = false;
    let off = () => {};
    const timer = setTimeout(() => {
      finish(new Error(t("compose.error.popoutTimeout")));
    }, timeoutMs);

    function finish(err?: Error, value?: ComposeWindowInit) {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      off();
      if (err) reject(err);
      else resolve(value!);
    }

    void transport
      .listen<PopoutDataPayload>(COMPOSE_POPOUT_DATA, (data) => {
        if (data.handoffId !== handoffId) return;
        finish(undefined, data.init);
      })
      .then(
        (unsub) => {
          if (settled) {
            unsub();
            return;
          }
          off = unsub;
          void transport.emit<PopoutRequestPayload>(COMPOSE_POPOUT_REQUEST, { handoffId, windowLabel }).catch((e: unknown) => {
            finish(e instanceof Error ? e : new Error(String(e)));
          });
        },
        (e: unknown) => {
          finish(e instanceof Error ? e : new Error(String(e)));
        },
      );
  });

  return {
    init,
    confirm: (ok: boolean, reason?: string) =>
      transport.emit<PopoutTakenPayload>(COMPOSE_POPOUT_TAKEN, {
        handoffId,
        windowLabel,
        ok,
        ...(reason ? { reason } : {}),
      }),
  };
}
