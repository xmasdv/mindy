import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { toasts } from "./toast.svelte";
import { UndoMoveStack } from "./undo-move";
import { UndoToast } from "./undo-toast";

vi.mock("#lib/i18n", () => ({ t: (key: string) => key }));

const flush = async () => { for (let i = 0; i < 5; i++) await Promise.resolve(); };

describe("UndoToast", () => {
  let stack: UndoMoveStack;
  let toast: UndoToast;
  const undone: number[] = [];
  const undo = async (id: number) => { if (stack.takeById(id)) undone.push(id); };
  const act = (id: number) => {
    stack.push({ ids: [id], accounts: ["a"], folders: [] });
    toast.offer(`action ${id}`, id, undo);
  };
  const shown = () => toasts.items.map((item) => item.message);

  beforeEach(() => {
    vi.useFakeTimers();
    toasts.items.splice(0);
    undone.length = 0;
    stack = new UndoMoveStack();
    toast = new UndoToast(stack);
  });
  afterEach(() => vi.useRealTimers());

  it("shows one toast for several actions and undoes them one by one, latest first", async () => {
    act(1); act(2); act(3);
    expect(shown()).toEqual(["action 3"]);
    for (const left of [["action 2"], ["action 1"], []]) {
      toasts.items[0].action!.run();
      await flush();
      expect(shown()).toEqual(left);
    }
    expect(undone).toEqual([3, 2, 1]);
  });

  it("restarts the time on each action and starts over once the toast has left", async () => {
    act(1);
    vi.advanceTimersByTime(5000);
    act(2);
    vi.advanceTimersByTime(5000);
    expect(shown()).toEqual(["action 2"]);
    vi.advanceTimersByTime(3000);
    expect(shown()).toEqual([]);
    act(3);
    toasts.items[0].action!.run();
    await flush();
    expect(shown()).toEqual([]);
    expect(stack.size).toBe(2);
  });

  it("stops offering what Ctrl+Z already undid", () => {
    act(1); act(2);
    stack.pop();
    toast.sync(undo);
    expect(shown()).toEqual(["action 1"]);
    stack.pop();
    toast.sync(undo);
    expect(shown()).toEqual([]);
  });

  it("keeps earlier actions when a new one arrives while an undo is running", async () => {
    let finish = () => {};
    const slow = async (id: number) => { stack.takeById(id); await new Promise<void>((r) => { finish = r; }); };
    stack.push({ ids: [1], accounts: ["a"], folders: [] });
    toast.offer("action 1", 1, slow);
    stack.push({ ids: [2], accounts: ["a"], folders: [] });
    toast.offer("action 2", 2, slow);
    toasts.items[0].action!.run();
    stack.push({ ids: [3], accounts: ["a"], folders: [] });
    toast.offer("action 3", 3, slow);
    finish();
    await flush();
    expect(shown()).toEqual(["action 3"]);
    toasts.items[0].action!.run();
    finish();
    await flush();
    expect(shown()).toEqual(["action 1"]);
  });
});
