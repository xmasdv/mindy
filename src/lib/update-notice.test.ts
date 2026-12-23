// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
vi.mock("#lib/locale.svelte", () => ({ tr: (en: string) => en, currentLocale: () => "en" }));
import { createUpdater, type UpdateState } from "./update";
import { createUpdateService } from "./update-service";
import {
  ANNOUNCED_VERSION_KEY,
  UPDATE_CHECK_INTERVAL_MS,
  createUpdateNoticeController,
  isMainWindow,
} from "./update-notice";

describe("isMainWindow", () => {
  it("identifies the main window and excludes compose, message, and contacts windows", () => {
    expect(isMainWindow("/")).toBe(true);
    expect(isMainWindow("/index.html")).toBe(true);
    expect(isMainWindow("/compose")).toBe(false);
    expect(isMainWindow("/compose?draft=1")).toBe(false);
    expect(isMainWindow("/message")).toBe(false);
    expect(isMainWindow("/contacts")).toBe(false);
  });
});

describe("background check silence and preservation", () => {
  it("preserves an already known available version when a background check fails", async () => {
    const checkMock = vi.fn<() => Promise<{ version: string } | null>>()
      .mockResolvedValueOnce({ version: "1.7.0" })
      .mockRejectedValueOnce(new Error("offline"));
    const states: UpdateState[] = [];
    const updater = createUpdater(
      { configured: true, check: checkMock, install: async () => {} },
      (s) => states.push(s),
    );

    await updater.check();
    expect(updater.state).toEqual({ status: "available", version: "1.7.0" });

    await updater.check({ background: true });
    expect(updater.state).toEqual({ status: "available", version: "1.7.0" });
    expect(states.some((s) => s.status === "error")).toBe(false);
  });

  it("stays silent on background check failure from current state via createUpdateService", async () => {
    const checkMock = vi.fn()
      .mockResolvedValueOnce(null)
      .mockRejectedValueOnce(new Error("network"));
    const states: UpdateState[] = [];
    const service = createUpdateService(
      { configured: async () => true, check: checkMock },
      (s) => states.push(s),
    );

    await service.start();
    expect(service.state).toEqual({ status: "current" });

    await service.check({ background: true });
    expect(service.state).toEqual({ status: "current" });
    expect(states.some((s) => s.status === "error")).toBe(false);
  });
});

describe("createUpdateNoticeController", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    localStorage.clear();
  });

  afterEach(() => {
    vi.useRealTimers();
    localStorage.clear();
  });

  function makeHarness(initialState: UpdateState = { status: "idle" }) {
    let state: UpdateState = initialState;
    const listeners = new Set<(s: UpdateState) => void>();
    const start = vi.fn(async () => {
      emit({ status: "current" });
    });
    const check = vi.fn(async () => {});
    const offerToast = vi.fn();
    const openUpdates = vi.fn();
    function emit(next: UpdateState) {
      state = next;
      for (const l of listeners) l(next);
    }
    const controller = createUpdateNoticeController({
      start,
      check,
      getState: () => state,
      subscribe: (l) => {
        listeners.add(l);
        l(state);
        return () => listeners.delete(l);
      },
      offerToast,
      openUpdates,
    });
    return { controller, start, check, offerToast, openUpdates, emit };
  }

  it("starts immediately, re-checks every 6 hours, and stops cleanly", async () => {
    const { controller, start, check } = makeHarness();
    const stop = controller.mount();

    await vi.advanceTimersByTimeAsync(0);
    expect(start).toHaveBeenCalledTimes(1);
    expect(check).not.toHaveBeenCalled();

    await vi.advanceTimersByTimeAsync(UPDATE_CHECK_INTERVAL_MS - 1);
    expect(check).not.toHaveBeenCalled();

    await vi.advanceTimersByTimeAsync(1);
    expect(check).toHaveBeenCalledTimes(1);
    expect(check).toHaveBeenCalledWith({ background: true });

    await vi.advanceTimersByTimeAsync(UPDATE_CHECK_INTERVAL_MS);
    expect(check).toHaveBeenCalledTimes(2);

    stop();
    await vi.advanceTimersByTimeAsync(UPDATE_CHECK_INTERVAL_MS);
    expect(check).toHaveBeenCalledTimes(2);
  });

  it("triggers a background check on window focus only when the last check is older than 6 hours", async () => {
    const { controller, check } = makeHarness();
    const stop = controller.mount();

    await vi.advanceTimersByTimeAsync(0);
    window.dispatchEvent(new Event("focus"));
    expect(check).not.toHaveBeenCalled();

    await vi.advanceTimersByTimeAsync(UPDATE_CHECK_INTERVAL_MS - 1000);
    window.dispatchEvent(new Event("focus"));
    expect(check).not.toHaveBeenCalled();

    // Advance past 6h without firing interval? Move clock via setSystemTime to simulate sleep/hibernate.
    vi.setSystemTime(Date.now() + UPDATE_CHECK_INTERVAL_MS + 1000);
    window.dispatchEvent(new Event("focus"));
    await vi.advanceTimersByTimeAsync(0);
    expect(check).toHaveBeenCalledTimes(1);
    expect(check).toHaveBeenCalledWith({ background: true });

    stop();
  });

  it("never overlaps when a check or install is already running", async () => {
    const { controller, check, emit } = makeHarness();
    const stop = controller.mount();
    await vi.advanceTimersByTimeAsync(0);

    emit({ status: "checking" });
    await vi.advanceTimersByTimeAsync(UPDATE_CHECK_INTERVAL_MS);
    expect(check).not.toHaveBeenCalled();

    emit({ status: "installing", progress: { phase: "downloading", downloaded: 10, total: 100 } });
    vi.setSystemTime(Date.now() + UPDATE_CHECK_INTERVAL_MS + 1000);
    window.dispatchEvent(new Event("focus"));
    expect(check).not.toHaveBeenCalled();

    stop();
  });

  it("does not start or schedule checks in non-main windows", async () => {
    const { controller, start, check } = makeHarness();
    const stop = controller.mount("/compose");
    await vi.advanceTimersByTimeAsync(UPDATE_CHECK_INTERVAL_MS * 2);
    window.dispatchEvent(new Event("focus"));
    expect(start).not.toHaveBeenCalled();
    expect(check).not.toHaveBeenCalled();
    stop();
  });

  it("announces a new version with one toast, remembers it in localStorage, and announces again only for a newer version", async () => {
    const { controller, emit, offerToast, openUpdates } = makeHarness();
    const stop = controller.mount();
    await vi.advanceTimersByTimeAsync(0);

    emit({ status: "available", version: "1.7.0" });
    expect(offerToast).toHaveBeenCalledTimes(1);
    expect(offerToast.mock.calls[0][0]).toBe("Mindy 1.7.0 is available.");
    expect(localStorage.getItem(ANNOUNCED_VERSION_KEY)).toBe("1.7.0");

    // Clicking the toast action opens updates settings
    offerToast.mock.calls[0][1].run();
    expect(openUpdates).toHaveBeenCalledTimes(1);

    // Re-emitting same version (e.g. after re-check or restart) does not repeat the toast
    emit({ status: "available", version: "1.7.0" });
    expect(offerToast).toHaveBeenCalledTimes(1);

    // A newer version announces again
    emit({ status: "available", version: "1.8.0" });
    expect(offerToast).toHaveBeenCalledTimes(2);
    expect(offerToast.mock.calls[1][0]).toBe("Mindy 1.8.0 is available.");
    expect(localStorage.getItem(ANNOUNCED_VERSION_KEY)).toBe("1.8.0");

    stop();
  });
});
