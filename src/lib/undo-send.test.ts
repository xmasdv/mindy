import { describe, expect, it, vi } from "vitest";
import { createUndoSend } from "./undo-send";

describe("undo send boundary", () => {
  it("cancels before dispatch and preserves the snapshot", async () => {
    vi.useFakeTimers();
    const transport = vi.fn(async (_message: object) => {});
    const message = { accountId: "alias", attachments: [{ path: "file" }], body: "hello" };
    const send = createUndoSend(transport, 5000);
    const result = send.start(message);
    expect(send.cancel()).toBe(true);
    await vi.advanceTimersByTimeAsync(5000);
    expect(await result).toBe("cancelled");
    expect(transport).not.toHaveBeenCalled();
    expect(message).toEqual({ accountId: "alias", attachments: [{ path: "file" }], body: "hello" });
    vi.useRealTimers();
  });

  it("dispatches once after expiry and cannot cancel in flight", async () => {
    vi.useFakeTimers();
    let resolve!: () => void;
    const transport = vi.fn(() => new Promise<void>((done) => { resolve = done; }));
    const send = createUndoSend(transport, 5000);
    const result = send.start({ body: "hello" });
    expect(() => send.start({ body: "duplicate" })).toThrow();
    await vi.advanceTimersByTimeAsync(5000);
    expect(transport).toHaveBeenCalledTimes(1);
    expect(send.cancel()).toBe(false);
    resolve();
    expect(await result).toBe("sent");
    await vi.advanceTimersByTimeAsync(5000);
    expect(transport).toHaveBeenCalledTimes(1);
    vi.useRealTimers();
  });

  it("does not retry a failed dispatch, but permits an explicit new attempt", async () => {
    vi.useFakeTimers();
    const transport = vi.fn().mockRejectedValueOnce(new Error("unknown delivery")).mockResolvedValueOnce(undefined);
    const send = createUndoSend(transport, 5000);
    const message = { body: "preserved" };
    const first = send.start(message);
    const failure = expect(first).rejects.toThrow("unknown delivery");
    await vi.advanceTimersByTimeAsync(5000);
    await failure;
    await vi.advanceTimersByTimeAsync(10000);
    expect(transport).toHaveBeenCalledTimes(1);
    const second = send.start(message);
    await vi.advanceTimersByTimeAsync(5000);
    expect(await second).toBe("sent");
    expect(transport).toHaveBeenCalledTimes(2);
    vi.useRealTimers();
  });
});
