import type { ComposeMode } from "./format";
import type { ImageReplacement, SignatureDefaultKind } from "./types";

/** Which default applies to a compose mode: new messages, or replies and forwards. */
export function signatureKindFor(mode: ComposeMode): SignatureDefaultKind {
  return mode === "new" ? "new" : "reply";
}

/** Seconds a deleted signature can be restored before it is really removed. */
export const SIGNATURE_UNDO_SECONDS = 6;
/** Quiet time after the last edit before a signature is saved. */
export const SIGNATURE_AUTOSAVE_MS = 800;

const ASCII_SPACE_RE = /^[\t\n\f\r ]+|[\t\n\f\r ]+$/g;
const SAFE_DATA_IMAGE_RE = /^data:image\/(?:png|jpeg|gif|webp);base64,/i;

/**
 * True only for a base64 raster `data:image/...` URI. Strips ASCII whitespace
 * only, matching HTML `<img src>` URL parsing (not Unicode NBSP/BOM).
 */
export function isDataImageUrl(src: unknown): boolean {
  if (typeof src !== "string") return false;
  return SAFE_DATA_IMAGE_RE.test(src.replace(ASCII_SPACE_RE, ""));
}

function isDataImageSrc(img: Element): boolean {
  return isDataImageUrl(img.getAttribute("src"));
}

/**
 * Strips any `<img>` whose `src` does not start with `data:` using the DOM,
 * so previews and editor node views never fetch remote images.
 */
export function stripNonDataImages(html: string): string {
  if (!html) return "";
  const doc = new DOMParser().parseFromString(html, "text/html");
  let changed = false;
  for (const img of doc.body.querySelectorAll("img")) {
    if (!isDataImageSrc(img)) {
      img.remove();
      changed = true;
    }
  }
  return changed ? doc.body.innerHTML : html;
}

/** True when the HTML contains any `<img>` whose `src` does not start with `data:`. */
export function hasNonDataImage(html: string): boolean {
  if (!html.trim()) return false;
  const doc = new DOMParser().parseFromString(html, "text/html");
  for (const img of doc.body.querySelectorAll("img")) {
    if (!isDataImageSrc(img)) return true;
  }
  return false;
}

/**
 * HTML for a card preview: remote images are dropped (a preview must not
 * fetch anything); inline `data:` images stay.
 */
export function previewHtml(html: string): string {
  return stripNonDataImages(html);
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

/**
 * The editor document after a save: only the <img> whose `src` exactly equals
 * a mapped original `src` (as returned by the backend) get the new one. Nothing
 * else is touched, no image is inferred by position, and an image the user
 * deleted meanwhile stays deleted. Null when nothing changes.
 */
export function adoptCanonical(current: string, replacements: readonly ImageReplacement[]): string | null {
  if (replacements.length === 0) return null;
  const map = new Map(replacements.map((r) => [r.src, r.replacement]));
  const doc = new DOMParser().parseFromString(current, "text/html");
  let changed = false;
  for (const img of doc.body.querySelectorAll("img")) {
    const replacement = map.get(img.getAttribute("src") ?? "");
    if (replacement === undefined) continue;
    img.setAttribute("src", replacement);
    changed = true;
  }
  return changed ? doc.body.innerHTML : null;
}

/** Mirrors backend `signature_images::redact_url`: strips userinfo, query, and fragment. */
export function redactImageUrl(raw: string): string | null {
  try {
    const parsed = new URL(raw.replace(ASCII_SPACE_RE, ""));
    parsed.username = "";
    parsed.password = "";
    parsed.search = "";
    parsed.hash = "";
    return parsed.toString();
  } catch {
    return null;
  }
}

/**
 * Replaces every `<img>` whose `src` (trimmed of ASCII whitespace) matches
 * `targetSrc`, or — when `targetSrc` is a query-redacted backend failure URL
 * (no `?` or `#`) — whose redacted URL matches `targetSrc`. Returns the
 * updated HTML, or null when no matching image was found.
 */
export function replaceImageSrc(html: string, targetSrc: string, replacement: string): string | null {
  const target = targetSrc.replace(ASCII_SPACE_RE, "");
  if (!html || !target) return null;
  const doc = new DOMParser().parseFromString(html, "text/html");
  const imgs = [...doc.body.querySelectorAll("img")];
  let matched = imgs.filter((img) => {
    const src = img.getAttribute("src");
    return src !== null && src.replace(ASCII_SPACE_RE, "") === target;
  });
  if (matched.length === 0 && !target.includes("?") && !target.includes("#")) {
    matched = imgs.filter((img) => {
      const src = img.getAttribute("src");
      return src !== null && redactImageUrl(src) === target;
    });
  }
  if (matched.length === 0) return null;
  for (const img of matched) img.setAttribute("src", replacement);
  return doc.body.innerHTML;
}

/**
 * The distinct `http(s)` image sources still in a saved signature. The
 * backend embeds every image it can, so what remains failed (or was skipped).
 */
export function remoteImageUrls(html: string): string[] {
  const urls = new Set<string>();
  for (const tag of html.match(/<img\b[^>]*>/gi) ?? []) {
    const match = /\bsrc\s*=\s*(?:"([^"]*)"|'([^']*)')/i.exec(tag);
    const src = (match?.[1] ?? match?.[2] ?? "").replace(/^[\t\n\f\r ]+|[\t\n\f\r ]+$/g, "").replace(/&(?:amp|quot|#39|lt|gt);/g, (e) => ENTITIES[e]);
    if (/^https?:\/\//i.test(src)) urls.add(src);
  }
  return [...urls];
}

/**
 * True when signature HTML uses structures or inline styles that the
 * visual TipTap editor would flatten or strip (tables, inline styles, custom divs/spans/headings).
 */
export function needsHtmlMode(html: string): boolean {
  if (!html.trim()) return false;
  return /<(?:table|thead|tbody|tfoot|tr|td|th|colgroup|col|div|span|h[1-6]|hr|pre|center|font)\b/i.test(html)
    || /\bstyle\s*=/i.test(html);
}

/**
 * True when plain text pasted into the visual editor looks like raw HTML
 * markup (e.g. a signature table or styled block) rather than ordinary prose.
 */
export function looksLikeHtmlMarkup(text: string): boolean {
  const trimmed = text.trim();
  if (!trimmed.startsWith("<") || !trimmed.includes(">")) return false;
  return /^(?:<!--[\s\S]*?-->\s*)*<(?:!doctype|html|body|table|thead|tbody|tfoot|tr|td|th|div|span|p|a|img|br|hr|ul|ol|li|strong|em|b|i|u|h[1-6]|font|center|style)\b[^>]*>/i.test(trimmed);
}
