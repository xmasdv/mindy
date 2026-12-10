import { describe, expect, it } from "vitest";
import { createHeightGuard, createMeasureScheduler, frameHeight, shouldResize } from "./frame-size";

describe("frameHeight", () => {
  it("uses the larger of body height and scroll height", () => {
    expect(frameHeight({ bodyHeight: 300, bodyScrollHeight: 420.2, viewportHeight: 500, rootClientHeight: 500 })).toBe(421);
  });
  it("adds the horizontal scrollbar so no vertical scrollbar is needed", () => {
    expect(frameHeight({ bodyHeight: 300, bodyScrollHeight: 300, viewportHeight: 315, rootClientHeight: 300 })).toBe(315);
  });
  it("returns 0 when nothing is measurable", () => {
    expect(frameHeight({ bodyHeight: 0, bodyScrollHeight: 0, viewportHeight: 120, rootClientHeight: 120 })).toBe(0);
    expect(frameHeight({ bodyHeight: Number.NaN, bodyScrollHeight: 0, viewportHeight: 1, rootClientHeight: 1 })).toBe(0);
  });
});

describe("shouldResize", () => {
  it("ignores changes up to 2px and invalid heights", () => {
    expect(shouldResize(100, 102)).toBe(false);
    expect(shouldResize(100, 98)).toBe(false);
    expect(shouldResize(100, 103)).toBe(true);
    expect(shouldResize(100, 0)).toBe(false);
  });
});

describe("createHeightGuard", () => {
  it("applies real changes and skips jitter", () => {
    const g = createHeightGuard(120);
    expect(g.next(121)).toBeNull();
    expect(g.next(400)).toBe(400);
    expect(g.next(401)).toBeNull();
  });
  it("settles on the larger height when the layout oscillates", () => {
    const g = createHeightGuard(120);
    expect(g.next(400)).toBe(400);
    expect(g.next(415)).toBe(415);
    expect(g.next(400)).toBeNull();
    expect(g.next(415)).toBeNull();
  });
  it("reset starts a new layout", () => {
    const g = createHeightGuard(120);
    g.next(400);
    g.reset(120);
    expect(g.next(400)).toBe(400);
  });
});

describe("createMeasureScheduler", () => {
  function fakeRaf() {
    const queue: (() => void)[] = [];
    return { raf: (cb: () => void) => queue.push(cb), cancel: (id: number) => void (queue[id - 1] = () => {}), flush() { queue.splice(0).forEach((cb) => cb()); }, queue };
  }
  it("coalesces requests into one run per frame", () => {
    const f = fakeRaf();
    let runs = 0;
    const s = createMeasureScheduler(() => runs++, f.raf, f.cancel);
    s.schedule();
    s.schedule();
    s.schedule();
    expect(f.queue).toHaveLength(1);
    f.flush();
    expect(runs).toBe(1);
  });
  it("defers a request made during a run to the next frame", () => {
    const f = fakeRaf();
    let runs = 0;
    const s = createMeasureScheduler(() => { runs++; s.schedule(); }, f.raf, f.cancel);
    s.schedule();
    f.flush();
    expect(runs).toBe(1);
    expect(f.queue).toHaveLength(1);
  });
  it("cancel drops the pending run", () => {
    const f = fakeRaf();
    let runs = 0;
    const s = createMeasureScheduler(() => runs++, f.raf, f.cancel);
    s.schedule();
    s.cancel();
    f.flush();
    expect(runs).toBe(0);
  });
});
