// Sizing helpers for the sandboxed message frame. Pure: no DOM access here.

/** Height changes of this many px or fewer are ignored (sub-pixel rounding, scrollbar jitter). */
export const FRAME_HEIGHT_THRESHOLD = 2;

export interface FrameMetrics {
  /** Rendered height of <body> (getBoundingClientRect). */
  bodyHeight: number;
  /** body.scrollHeight: includes overflowing content. */
  bodyScrollHeight: number;
  /** Frame viewport height (window.innerHeight inside the frame). */
  viewportHeight: number;
  /** documentElement.clientHeight: the viewport minus a horizontal scrollbar. */
  rootClientHeight: number;
}

/**
 * Height the frame needs so it never shows a vertical scrollbar: the full content height plus the
 * horizontal scrollbar (if wide content makes one appear). Returns 0 when nothing is measurable yet.
 */
export function frameHeight(m: FrameMetrics): number {
  const scrollbar = Math.max(0, m.viewportHeight - m.rootClientHeight);
  const content = Math.max(m.bodyHeight, m.bodyScrollHeight);
  if (!Number.isFinite(content) || content <= 0) return 0;
  return Math.ceil(content) + Math.ceil(scrollbar);
}

/** Whether a measured height should replace the current one. */
export function shouldResize(current: number, next: number, threshold = FRAME_HEIGHT_THRESHOLD): boolean {
  return next > 0 && Math.abs(next - current) > threshold;
}

/**
 * Decides the height to apply for each measurement. Besides the threshold it breaks A -> B -> A
 * oscillation (a layout that flips between two heights) by settling on the larger one.
 */
export function createHeightGuard(initial: number, threshold = FRAME_HEIGHT_THRESHOLD) {
  let current = initial;
  let previous: number | null = null;
  return {
    /** Returns the new height to apply, or null to keep the current one. */
    next(measured: number): number | null {
      if (!shouldResize(current, measured, threshold)) return null;
      let target = measured;
      if (previous !== null && Math.abs(measured - previous) <= threshold) {
        target = Math.max(current, measured);
        if (!shouldResize(current, target, threshold)) return null;
      }
      previous = current;
      current = target;
      return target;
    },
    reset(height: number) {
      current = height;
      previous = null;
    },
  };
}

/** Coalesces measure requests into one run per animation frame; a request during a run is deferred to the next frame. */
export function createMeasureScheduler(
  run: () => void,
  raf: (cb: () => void) => number = (cb) => requestAnimationFrame(cb),
  cancelRaf: (id: number) => void = (id) => cancelAnimationFrame(id),
) {
  let pending: number | null = null;
  return {
    schedule() {
      if (pending !== null) return;
      pending = raf(() => {
        pending = null;
        run();
      });
    },
    cancel() {
      if (pending !== null) cancelRaf(pending);
      pending = null;
    },
  };
}
