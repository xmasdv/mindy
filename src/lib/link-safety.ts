// Deceptive-link detection for the reader. Pure: no DOM, no I/O.

export type LinkWarnReason = "mismatch" | "ip" | "userinfo" | "punycode" | "hidden";

export type LinkAssessment =
  | { safe: true }
  | { safe: false; warn: true; reason: LinkWarnReason; realHost: string; shownHost: string };

// Text such as "informe.pdf" looks like a domain; these suffixes are files, not TLDs.
const FILE_SUFFIXES = new Set([
  "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "csv", "zip", "rar", "png", "jpg", "jpeg", "gif",
  "svg", "html", "htm", "exe", "msi", "mp3", "mp4", "json", "xml", "js", "css", "rtf", "md", "py", "ts",
]);

// All Unicode format characters (zero-width, bidi controls, U+206A-206F, BOM...) plus the soft hyphen.
const HIDDEN_CHARS = /[\p{Cf}\u00AD]/gu;

const URL_TEXT =
  /^(?:https?:\/\/)?((?:[\p{L}\p{N}\p{M}](?:[\p{L}\p{N}\p{M}-]*[\p{L}\p{N}\p{M}])?\.)+\p{L}[\p{L}\p{M}]+\.?)(?::\d+)?(?:[/?#]\S*)?$/iu;

export interface ShownHost {
  /** Lowercase ASCII (punycode) host without trailing dot. */
  host: string;
  /** The token contained invisible/format characters. */
  hidden: boolean;
}

/** Host of text that looks like a URL/domain (scheme optional), or null. */
export function shownHostFromText(text: string): ShownHost | null {
  const trimmed = text.trim();
  const cleaned = trimmed.replace(HIDDEN_CHARS, "").trim().normalize("NFC");
  const hidden = text.replace(HIDDEN_CHARS, "").length !== text.length;
  const m = URL_TEXT.exec(cleaned);
  if (!m) return null;
  let host = m[1].toLowerCase().replace(/\.$/, "");
  const tld = host.slice(host.lastIndexOf(".") + 1);
  if (FILE_SUFFIXES.has(tld) && !/^https?:\/\//i.test(cleaned) && !host.startsWith("www.")) return null;
  try {
    host = new URL("http://" + host.normalize("NFC")).hostname;
  } catch {
    return null;
  }
  return { host, hidden };
}

/** Back-compat helper: ASCII host of URL-like text, or null. */
export function hostFromText(text: string): string | null {
  return shownHostFromText(text)?.host ?? null;
}

const stripWww = (h: string) => h.replace(/^www\./, "");

/** Same host, or `real` is a subdomain of `shown` (leading "www." ignored on both). */
export function hostsCompatible(shown: string, real: string): boolean {
  const s = stripWww(shown.toLowerCase().replace(/\.$/, ""));
  const r = stripWww(real.toLowerCase().replace(/\.$/, ""));
  return r === s || r.endsWith("." + s);
}

function isIpHost(hostname: string): boolean {
  // The URL parser already normalizes decimal/hex/octal IPv4 (http://3232235777/) to dotted form.
  return hostname.startsWith("[") || /^\d{1,3}(\.\d{1,3}){3}$/.test(hostname);
}

export function assessLink(href: string, visibleText: string): LinkAssessment {
  let url: URL;
  try {
    url = new URL(href);
  } catch {
    return { safe: true };
  }
  if (url.protocol !== "http:" && url.protocol !== "https:") return { safe: true };
  const realHost = url.hostname.toLowerCase().replace(/\.$/, "");
  const shown = shownHostFromText(visibleText);
  const shownHost = shown?.host ?? visibleText.replace(HIDDEN_CHARS, "").trim().slice(0, 80);
  const warn = (reason: LinkWarnReason): LinkAssessment => ({ safe: false, warn: true, reason, realHost, shownHost });

  if (url.username || url.password) return warn("userinfo");
  if (isIpHost(realHost)) return warn("ip");
  if (realHost.split(".").some((l) => l.startsWith("xn--"))) return warn("punycode");
  if (shown?.hidden) return warn("hidden");
  if (shown && !hostsCompatible(shown.host, realHost)) return warn("mismatch");
  return { safe: true };
}

export interface LabelImage {
  getAttribute(name: string): string | null;
}

export interface LabelSource {
  innerText?: string;
  textContent?: string | null;
  querySelectorAll(selector: string): ArrayLike<LabelImage>;
}

/**
 * Rendered label of an anchor: its rendered text when there is any; otherwise the alt text of the
 * images actually rendered (isRendered rejects display:none, visibility:hidden, zero-size images).
 */
export function labelOf(a: LabelSource, isRendered?: (img: LabelImage) => boolean): string {
  const text = (a.innerText ?? a.textContent ?? "").trim();
  if (text) return text;
  return Array.from(a.querySelectorAll("img"))
    .filter((i) => isRendered?.(i) ?? true)
    .map((i) => (i.getAttribute("alt") ?? "").trim())
    .filter(Boolean)
    .join(" ");
}

/** Click gate: opens safe links at once; deceptive ones wait for confirm(). */
export function createLinkGate(open: (href: string) => void) {
  let pending: { href: string; shownHost: string; realHost: string } | null = null;
  return {
    get pending() {
      return pending;
    },
    handle(href: string, label: string) {
      const v = assessLink(href, label);
      if (v.safe) {
        pending = null;
        open(href);
      } else pending = { href, shownHost: v.shownHost, realHost: v.realHost };
    },
    confirm() {
      const p = pending;
      pending = null;
      if (p) open(p.href);
    },
    cancel() {
      pending = null;
    },
  };
}
