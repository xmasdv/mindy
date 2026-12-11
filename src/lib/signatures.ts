import type { ComposeMode } from "./format";
import type { SignatureDefaultKind } from "./types";

/** Which default applies to a compose mode: new messages, or replies and forwards. */
export function signatureKindFor(mode: ComposeMode): SignatureDefaultKind {
  return mode === "new" ? "new" : "reply";
}

/** Seconds a deleted signature can be restored before it is really removed. */
export const SIGNATURE_UNDO_SECONDS = 6;
/** Quiet time after the last edit before a signature is saved. */
export const SIGNATURE_AUTOSAVE_MS = 800;

/**
 * HTML for a card preview: remote images are dropped (a preview must not
 * fetch anything); inline `data:` images stay.
 */
export function previewHtml(html: string): string {
  return html.replace(/<img\b[^>]*>/gi, (tag) => (/\bsrc\s*=\s*["']?\s*data:/i.test(tag) ? tag : ""));
}

export type AutosaveState = "idle" | "pending" | "saving" | "saved" | "error";

export interface Autosave {
  /** Something changed: save after the quiet period. */
  schedule(): void;
  /** Saves now (if anything is pending) and resolves once nothing is left to save. */
  flush(): Promise<void>;
  /** Forgets a scheduled save. */
  cancel(): void;
}

/**
 * Debounced saver. `save` returns false when there is nothing to save yet
 * (an incomplete form); it throws to report an error. A change made while a
 * save runs is saved right after, so the last edit always wins.
 */
export function createAutosave(options: {
  delay?: number;
  save: () => Promise<boolean>;
  onState: (state: AutosaveState, error?: unknown) => void;
}): Autosave {
  const delay = options.delay ?? SIGNATURE_AUTOSAVE_MS;
  let timer: ReturnType<typeof setTimeout> | null = null;
  let dirty = false;
  let running: Promise<void> | null = null;

  function clear() {
    if (timer !== null) clearTimeout(timer);
    timer = null;
  }

  async function run() {
    while (dirty) {
      dirty = false;
      options.onState("saving");
      try {
        const saved = await options.save();
        // A change during the save keeps the state at "pending" until it is saved.
        if (!dirty) options.onState(saved ? "saved" : "idle");
      } catch (e) {
        dirty = false;
        options.onState("error", e);
        throw e;
      }
    }
  }

  function start(): Promise<void> {
    clear();
    running ??= run().finally(() => {
      running = null;
    });
    return running;
  }

  return {
    schedule() {
      dirty = true;
      options.onState("pending");
      clear();
      timer = setTimeout(() => void start().catch(() => {}), delay);
    },
    async flush() {
      clear();
      if (running) await running.catch(() => {});
      if (dirty) await start();
    },
    cancel() {
      clear();
      dirty = false;
    },
  };
}
