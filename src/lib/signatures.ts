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

/** Mirrors the backend's `MAX_HTML_BYTES`: the largest signature HTML it keeps. */
export const SIGNATURE_MAX_HTML_BYTES = 1536 * 1024;
/** Room kept for what the backend adds when it sanitizes and sizes images. */
const SIGNATURE_HTML_MARGIN = 1024;

/** Whether an image with this `src` still fits next to the current HTML. */
export function imageFitsBudget(currentHtml: string, src: string, limit = SIGNATURE_MAX_HTML_BYTES): boolean {
  const encoder = new TextEncoder();
  const tag = `<img src="${src}" alt="">`;
  return encoder.encode(currentHtml).length + encoder.encode(tag).length + SIGNATURE_HTML_MARGIN <= limit;
}

const ENTITIES: Record<string, string> = { "&amp;": "&", "&quot;": '"', "&#39;": "'", "&lt;": "<", "&gt;": ">" };

function decode(value: string): string {
  return value.replace(/&(?:amp|quot|#39|lt|gt);/g, (e) => ENTITIES[e]);
}

function attr(tag: string, name: string): string | null {
  const match = new RegExp(`\\b${name}\\s*=\\s*(?:"([^"]*)"|'([^']*)')`, "i").exec(tag);
  return match ? (match[1] ?? match[2] ?? "") : null;
}

interface Replacement {
  src: string;
  width: string | null;
  height: string | null;
}

/**
 * The remote images that the saved HTML holds embedded, by their exact
 * original `src`. Both lists keep document order: an image the backend
 * dropped is skipped, so the next saved image is compared with the same one.
 */
function replacements(sent: string, canonical: string): Map<string, Replacement> {
  const result = new Map<string, Replacement>();
  const saved = (canonical.match(/<img\b[^>]*>/gi) ?? []).map((tag) => ({ tag, src: decode((attr(tag, "src") ?? "").trim()) }));
  let next = 0;
  for (const tag of sent.match(/<img\b[^>]*>/gi) ?? []) {
    const src = decode((attr(tag, "src") ?? "").trim());
    const candidate = saved[next];
    if (!candidate) break;
    if (candidate.src === src) {
      next++;
    } else if (/^https:\/\//i.test(src) && /^data:image\//i.test(candidate.src)) {
      result.set(src, { src: candidate.src, width: attr(candidate.tag, "width"), height: attr(candidate.tag, "height") });
      next++;
    }
  }
  return result;
}

/**
 * The saved (canonical) HTML to put back in the editor after a save, or null
 * to leave the editor alone. When the editor still holds exactly what was sent,
 * that is the canonical HTML. When the user typed meanwhile, only the images
 * that were embedded are swapped into the CURRENT document, by exact `src`:
 * nothing typed is undone and an image deleted meanwhile does not come back.
 */
export function adoptCanonical(sent: string, current: string, canonical: string): string | null {
  if (current === sent) return canonical !== sent ? canonical : null;
  const swaps = replacements(sent, canonical);
  if (swaps.size === 0) return null;
  const merged = current.replace(/<img\b[^>]*>/gi, (tag) => {
    const swap = swaps.get(decode((attr(tag, "src") ?? "").trim()));
    if (!swap) return tag;
    let out = tag.replace(/\bsrc\s*=\s*(?:"[^"]*"|'[^']*')/i, `src="${swap.src.replace(/&/g, "&amp;").replace(/"/g, "&quot;")}"`);
    for (const [name, value] of [["width", swap.width], ["height", swap.height]] as const) {
      if (value !== null && attr(out, name) === null) out = out.replace(/\s*\/?>$/, (end) => ` ${name}="${value}"${end}`);
    }
    return out;
  });
  return merged !== current ? merged : null;
}


/**
 * The distinct `http(s)` image sources still in a saved signature. The
 * backend embeds every image it can, so what remains failed (or was skipped).
 */
export function remoteImageUrls(html: string): string[] {
  const urls = new Set<string>();
  for (const tag of html.match(/<img\b[^>]*>/gi) ?? []) {
    const match = /\bsrc\s*=\s*(?:"([^"]*)"|'([^']*)')/i.exec(tag);
    const src = (match?.[1] ?? match?.[2] ?? "").trim().replace(/&(?:amp|quot|#39|lt|gt);/g, (e) => ENTITIES[e]);
    if (/^https?:\/\//i.test(src)) urls.add(src);
  }
  return [...urls];
}
