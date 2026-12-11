// Deceptive-link detection for the reader. Pure: no DOM, no I/O.

export type LinkAssessment =
  | { safe: true }
  | { safe: false; warn: true; reason: LinkWarnReason; realHost: string; shownHost: string };

export type LinkWarnReason = "mismatch" | "ip" | "userinfo" | "punycode";

// Text such as "informe.pdf" looks like a domain; these suffixes are files, not TLDs.
const FILE_SUFFIXES = new Set([
  "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "csv", "zip", "rar", "png", "jpg", "jpeg", "gif",
  "svg", "html", "htm", "exe", "msi", "mp3", "mp4", "json", "xml", "js", "css", "rtf", "md", "py", "ts",
]);

const URL_TEXT = /^(?:https?:\/\/)?((?:[a-z0-9](?:[a-z0-9-]*[a-z0-9])?\.)+[a-z]{2,})(?::\d+)?(?:[/?#]\S*)?$/i;

/** Host of text that looks like a URL/domain (scheme optional), lowercase, or null. */
export function hostFromText(text: string): string | null {
  const m = URL_TEXT.exec(text.trim());
  if (!m) return null;
  const host = m[1].toLowerCase();
  const tld = host.slice(host.lastIndexOf(".") + 1);
  if (FILE_SUFFIXES.has(tld) && !/^https?:\/\//i.test(text.trim()) && !host.startsWith("www.")) return null;
  return host;
}

/** Registrable part: last two labels, or three under a 2-letter ccTLD with a short SLD (com.ar, co.uk). */
export function registrable(host: string): string {
  const labels = host.toLowerCase().replace(/^www\./, "").split(".");
  const n = labels.length;
  if (n <= 2) return labels.join(".");
  const sld = labels[n - 2];
  const three = labels[n - 1].length === 2 && ["com", "co", "net", "org", "gov", "edu", "ac", "or", "ne", "go"].includes(sld);
  return labels.slice(three ? -3 : -2).join(".");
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
  const realHost = url.hostname.toLowerCase();
  const shown = hostFromText(visibleText);
  const shownHost = shown ?? visibleText.trim().slice(0, 80);
  const warn = (reason: LinkWarnReason): LinkAssessment => ({ safe: false, warn: true, reason, realHost, shownHost });

  if (url.username || url.password) return warn("userinfo");
  if (isIpHost(realHost)) return warn("ip");
  if (realHost.split(".").some((l) => l.startsWith("xn--"))) return warn("punycode");
  if (shown && registrable(shown) !== registrable(realHost)) return warn("mismatch");
  return { safe: true };
}
