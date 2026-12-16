// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { emit as tauriEmit } from "@tauri-apps/api/event";
import {
  READY_TIMEOUT_MS,
  announceContactsWindow,
  onContactsAction,
  resetContactsWindowState,
  sendContactsAction,
  sendWhenContactsReady,
  watchContactsWindow,
} from "./window-bridge";

// The desktop path: Tauri events, replaced by an in-memory bus so delivery is synchronous and deterministic.
const bus = vi.hoisted(() => ({ listeners: new Set<(event: { payload: unknown }) => void>() }));
vi.mock("@tauri-apps/api/event", () => ({
  emit: vi.fn(async (_name: string, payload: unknown) => {
    for (const listener of [...bus.listeners]) listener({ payload });
  }),
  listen: vi.fn(async (_name: string, handler: (event: { payload: unknown }) => void) => {
    bus.listeners.add(handler);
    return () => bus.listeners.delete(handler);
  }),
}));
vi.mock("../api", () => ({ isTauri: true }));

const ADA = { name: "Ada", email: "ada@acme.example" };

/** What the handler of the other window receives: the actions only (ready/gone never reach it). */
function receiver() {
  const handler = vi.fn();
  const stop = onContactsAction(handler);
  return { handler, stop };
}

let stopWatching: () => void;

beforeEach(() => {
  bus.listeners.clear();
  resetContactsWindowState();
  stopWatching = watchContactsWindow();
});

afterEach(() => {
  stopWatching();
  resetContactsWindowState();
  vi.useRealTimers();
});

describe("contacts window handshake", () => {
  it("keeps an action sent before the window is ready and delivers it once ready arrives", () => {
    sendWhenContactsReady({ kind: "show", address: ADA });
    // The window mounts afterwards and registers its handler only now.
    const { handler } = receiver();
    expect(handler).not.toHaveBeenCalled();
    announceContactsWindow("ready");
    expect(handler).toHaveBeenCalledOnce();
    expect(handler).toHaveBeenCalledWith({ kind: "show", address: ADA });
  });

  it("sends at once when the window is already open and ready", () => {
    announceContactsWindow("ready");
    const { handler } = receiver();
    sendWhenContactsReady({ kind: "search", query: "ada" });
    expect(handler).toHaveBeenCalledWith({ kind: "search", query: "ada" });
  });

  it("waits again after the window says it is gone", () => {
    announceContactsWindow("ready");
    announceContactsWindow("gone");
    const { handler } = receiver();
    sendWhenContactsReady({ kind: "show", address: ADA });
    expect(handler).not.toHaveBeenCalled();
    announceContactsWindow("ready");
    expect(handler).toHaveBeenCalledOnce();
  });

  it("drops a pending action silently after the timeout, even if ready comes later", () => {
    vi.useFakeTimers();
    sendWhenContactsReady({ kind: "show", address: ADA });
    vi.advanceTimersByTime(READY_TIMEOUT_MS);
    const { handler } = receiver();
    announceContactsWindow("ready");
    expect(handler).not.toHaveBeenCalled();
  });

  it("delivers a pending action that is still inside the timeout", () => {
    vi.useFakeTimers();
    sendWhenContactsReady({ kind: "show", address: ADA });
    vi.advanceTimersByTime(READY_TIMEOUT_MS - 1);
    const { handler } = receiver();
    announceContactsWindow("ready");
    expect(handler).toHaveBeenCalledOnce();
  });

  it("a newer pending action replaces the older one", () => {
    sendWhenContactsReady({ kind: "show", address: ADA });
    sendWhenContactsReady({ kind: "search", query: "bo" });
    const { handler } = receiver();
    announceContactsWindow("ready");
    expect(handler).toHaveBeenCalledOnce();
    expect(handler).toHaveBeenCalledWith({ kind: "search", query: "bo" });
  });

  it("delivers a pending action once, not again on the next ready", () => {
    sendWhenContactsReady({ kind: "show", address: ADA });
    const { handler } = receiver();
    announceContactsWindow("ready");
    announceContactsWindow("gone");
    announceContactsWindow("ready");
    expect(handler).toHaveBeenCalledOnce();
  });

  it("the plain send still goes out immediately, whatever the handshake state", () => {
    const { handler } = receiver();
    sendContactsAction({ kind: "write", address: ADA });
    expect(handler).toHaveBeenCalledWith({ kind: "write", address: ADA });
  });
});

describe("isAction", () => {
  it("accepts well-formed actions and the handshake states", async () => {
    const { handler } = receiver();
    await tauriEmit("contacts:action", { kind: "show", address: ADA });
    await tauriEmit("contacts:action", { kind: "search", query: "ada" });
    await tauriEmit("contacts:action", { kind: "write", address: ADA });
    expect(handler.mock.calls.map(([action]) => action)).toEqual([
      { kind: "show", address: ADA },
      { kind: "search", query: "ada" },
      { kind: "write", address: ADA },
    ]);
  });

  it("rejects malformed payloads: no handler call, no throw", async () => {
    const { handler } = receiver();
    const malformed: unknown[] = [
      null,
      "show",
      42,
      { kind: "show" },
      { kind: "show", address: null },
      { kind: "show", address: {} },
      { kind: "show", address: { email: 7 } },
      { kind: "write" },
      { kind: "searchMail", address: "ada@acme.example" },
      { kind: "search" },
      { kind: "search", query: 3 },
      { kind: "bogus", address: ADA },
      {},
    ];
    for (const payload of malformed) await tauriEmit("contacts:action", payload);
    expect(handler).not.toHaveBeenCalled();
  });

  it("never passes ready or gone to the action handler", async () => {
    const { handler } = receiver();
    await tauriEmit("contacts:action", { kind: "ready" });
    await tauriEmit("contacts:action", { kind: "gone" });
    expect(handler).not.toHaveBeenCalled();
  });
});
