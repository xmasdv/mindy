import { t } from "#lib/i18n";
import { currentLocale } from "#lib/locale.svelte";
import { refOf, type Account, type Address, type DraftRef, type Folder, type MessageDetail, type MessageRef, type RemoteImages } from "./types";

// ---------- Dates ----------

function parseDate(iso: string | null): Date | null {
  if (!iso) return null;
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? null : d;
}

function startOfDay(d: Date) {
  return new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
}

/** Compact list date: time today, "Yesterday", short date otherwise. */
export function formatListDate(iso: string | null, now = new Date()): string {
  const d = parseDate(iso);
  if (!d) return "";
  const days = Math.round((startOfDay(now) - startOfDay(d)) / 86_400_000);
  if (days <= 0) return d.toLocaleTimeString(currentLocale(), { hour: "numeric", minute: "2-digit" });
  if (days === 1) return t("date.yesterday");
  if (d.getFullYear() === now.getFullYear()) {
    return d.toLocaleDateString(currentLocale(), { month: "short", day: "numeric" });
  }
  return d.toLocaleDateString(currentLocale(), { year: "numeric", month: "short", day: "numeric" });
}

export function formatFullDate(iso: string | null): string {
  const d = parseDate(iso);
  if (!d) return "";
  return d.toLocaleString(currentLocale(), { dateStyle: "medium", timeStyle: "short" });
}

// ---------- Sizes ----------

export function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${(bytes / (1024 * 1024)).toLocaleString(currentLocale(), { minimumFractionDigits: 1, maximumFractionDigits: 1 })} MB`;
}

// ---------- Addresses ----------

export function addressLabel(a: Address | undefined): string {
  if (!a) return "";
  return a.name?.trim() || a.email;
}

/** Sender text for a list row; "" when no address has a name or email. */
export function senderLabel(list: Address[]): string {
  return list.map(addressLabel).filter((l) => l.trim()).join(", ");
}

export function addressListLabel(list: Address[]): string {
  return list.map(addressLabel).join(", ");
}

/** RFC 5322-ish "Name <email>" with the name quoted when needed. */
export function formatAddress(a: Address): string {
  const name = a.name?.trim();
  if (!name) return a.email;
  const safe = /[",;:<>@()[\]\\]/.test(name) ? `"${name.replace(/(["\\])/g, "\\$1")}"` : name;
  return `${safe} <${a.email}>`;
}

export function formatAddressList(list: Address[]): string {
  return list.map(formatAddress).join(", ");
}

/** Split a recipient field on commas/semicolons outside quotes and angle brackets. */
export function parseAddressList(input: string): string[] {
  const out: string[] = [];
  let current = "";
  let quoted = false;
  let angle = false;
  for (const ch of input) {
    if (ch === '"') quoted = !quoted;
    else if (ch === "<" && !quoted) angle = true;
    else if (ch === ">" && !quoted) angle = false;
    if ((ch === "," || ch === ";" || ch === "\n") && !quoted && !angle) {
      if (current.trim()) out.push(current.trim());
      current = "";
      continue;
    }
    current += ch;
  }
  if (current.trim()) out.push(current.trim());
  return out;
}

/** Bare email address from "Name <email>" or "email". */
export function extractEmail(entry: string): string {
  const m = entry.match(/<([^>]*)>\s*$/);
  return (m ? m[1] : entry).trim();
}

const EMAIL_RE = /^[^\s@<>"]+@[^\s@<>"]+\.[^\s@<>"]+$/;

export function isValidEmail(email: string): boolean {
  return EMAIL_RE.test(email.trim());
}

export function invalidRecipients(input: string): string[] {
  return parseAddressList(input).filter((e) => !isValidEmail(extractEmail(e)));
}

// ---------- Folders ----------

export interface FolderNode {
  key: string;
  name: string;
  folder: Folder | null;
  children: FolderNode[];
}

const ROLE_ORDER: Record<string, number> = {
  inbox: 0,
  drafts: 1,
  sent: 2,
  archive: 3,
  all: 4,
  junk: 5,
  trash: 6,
};

export function isInbox(f: Folder): boolean {
  return f.role === "inbox" || f.path.toUpperCase() === "INBOX";
}

export function folderLabel(f: Folder): string {
  switch (folderRole(f)) {
    case "inbox": return t("folder.role.inbox");
    case "drafts": return t("folder.role.drafts");
    case "sent": return t("folder.role.sent");
    case "archive": return t("folder.role.archive");
    case "all": return t("folder.role.all");
    case "junk": return t("folder.role.spam");
    case "trash": return t("folder.role.trash");
    default: return f.name || f.path;
  }
}

export function folderRole(f: Folder): string | null {
  return isInbox(f) ? "inbox" : (f.role ?? null);
}

/** Build a tree from full mailbox paths and their hierarchy delimiter. */
export function buildFolderTree(folders: Folder[]): FolderNode[] {
  const roots: FolderNode[] = [];
  const byKey = new Map<string, FolderNode>();
  const sortedFolders = [...folders].sort((a, b) => a.path.length - b.path.length);
  for (const folder of sortedFolders) {
    const delimiter = folder.delimiter || null;
    const parts = delimiter ? folder.path.split(delimiter).filter(Boolean) : [folder.path];
    let siblings = roots;
    let prefix = "";
    parts.forEach((part, i) => {
      prefix = i === 0 ? part : `${prefix}${delimiter}${part}`;
      let node = byKey.get(prefix);
      if (!node) {
        node = { key: prefix, name: part, folder: null, children: [] };
        byKey.set(prefix, node);
        siblings.push(node);
      }
      if (i === parts.length - 1) {
        node.folder = folder;
        node.name = folderLabel(folder);
      }
      siblings = node.children;
    });
  }
  const sortNodes = (nodes: FolderNode[], top: boolean) => {
    nodes.sort((a, b) => {
      if (top) {
        const ra = a.folder ? (ROLE_ORDER[folderRole(a.folder) ?? ""] ?? 99) : 99;
        const rb = b.folder ? (ROLE_ORDER[folderRole(b.folder) ?? ""] ?? 99) : 99;
        if (ra !== rb) return ra - rb;
      }
      return a.name.localeCompare(b.name, undefined, { sensitivity: "base" });
    });
    for (const n of nodes) sortNodes(n.children, false);
  };
  sortNodes(roots, true);
  return roots;
}

// ---------- Compose prefill ----------

export type ComposeMode = "new" | "reply" | "replyAll" | "forward";

/** An attachment of the forwarded message, shown as a removable chip. */
export interface ForwardChip {
  /** Index reported by `get_message`. */
  index: number;
  filename: string;
  size: number;
}

export interface ComposeDraft {
  mode: ComposeMode;
  accountId: string;
  to: string;
  cc: string;
  bcc: string;
  subject: string;
  /** HTML of the quoted original (reply) or forwarded message; goes below the signature. */
  quote: string;
  inReplyTo: string | null;
  references: string[];
  /** The forwarded message and its attachments; null unless forwarding. */
  forward: { ref: MessageRef; attachments: ForwardChip[] } | null;
  /** The message being answered (reply and reply all); its answered flag is set after sending. */
  source?: MessageRef | null;
  /** Optional plain-text initial body (used when pre-filling from a `mailto:` link). */
  initialBody?: string;
  /** Set when the composer resumes a server draft: where it lives, its HTML body, identity and image state. */
  resume?: { draft: DraftRef; html: string; identityId: string | null; remoteImages: RemoteImages } | null;
}

export function escapeHtml(text: string): string {
  return text
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

export function emptyDraft(accountId: string): ComposeDraft {
  return {
    mode: "new",
    accountId,
    to: "",
    cc: "",
    bcc: "",
    subject: "",
    quote: "",
    inReplyTo: null,
    references: [],
    forward: null,
  };
}

function prefixed(subject: string, prefix: "Re" | "Fwd"): string {
  const s = subject.trim();
  const re = prefix === "Re" ? /^re:/i : /^(fwd?|fw):/i;
  return re.test(s) ? s : `${prefix}: ${s}`;
}


function dedupe(list: Address[], exclude: Set<string>): Address[] {
  const seen = new Set(exclude);
  const out: Address[] = [];
  for (const a of list) {
    const key = a.email.trim().toLowerCase();
    if (!key || seen.has(key)) continue;
    seen.add(key);
    out.push(a);
  }
  return out;
}

export function replyDraft(account: Account, msg: MessageDetail, all: boolean): ComposeDraft {
  const own = new Set([account.email.toLowerCase(), account.username.toLowerCase()]);
  const primary = msg.replyTo.length ? msg.replyTo : msg.from;
  let to = dedupe(primary, own);
  let cc: Address[] = [];
  if (all) {
    const toKeys = new Set([...own, ...to.map((a) => a.email.toLowerCase())]);
    const extraTo = dedupe(msg.to, toKeys);
    to = [...to, ...extraTo];
    cc = dedupe(msg.cc, new Set([...toKeys, ...extraTo.map((a) => a.email.toLowerCase())]));
  }
  // Replying to your own sent message: fall back to its recipients.
  if (!to.length) to = dedupe(msg.to, own);
  const sender = addressLabel(msg.from[0]) || t("compose.quote.someone");
  const when = formatFullDate(msg.date);
  const header = when ? t("compose.quote.headerWithDate", { when, sender }) : t("compose.quote.header", { sender });
  return {
    mode: all ? "replyAll" : "reply",
    accountId: account.id,
    to: formatAddressList(to),
    cc: formatAddressList(cc),
    bcc: "",
    subject: prefixed(msg.subject, "Re"),
    quote: `<p>${escapeHtml(header)}</p><blockquote>${msg.html}</blockquote>`,
    inReplyTo: msg.messageId,
    references: msg.messageId ? [...msg.references, msg.messageId] : [...msg.references],
    forward: null,
    source: refOf(msg),
  };
}

export function forwardDraft(account: Account, msg: MessageDetail): ComposeDraft {
  const lines = [
    `${t("compose.forward.from")}: ${formatAddressList(msg.from)}`,
    msg.date ? `${t("compose.forward.date")}: ${formatFullDate(msg.date)}` : null,
    `${t("compose.forward.subject")}: ${msg.subject}`,
    msg.to.length ? `${t("compose.forward.to")}: ${formatAddressList(msg.to)}` : null,
    msg.cc.length ? `Cc: ${formatAddressList(msg.cc)}` : null,
  ].filter((l): l is string => l !== null);
  return {
    mode: "forward",
    accountId: account.id,
    to: "",
    cc: "",
    bcc: "",
    subject: prefixed(msg.subject, "Fwd"),
    quote:
      `<p>---------- ${t("compose.forward.banner")} ----------</p>` +
      `<p>${lines.map(escapeHtml).join("<br>")}</p>` +
      `<blockquote>${msg.html}</blockquote>`,
    inReplyTo: null,
    references: [],
    forward: {
      ref: refOf(msg),
      attachments: msg.attachments.map((a) => ({ index: a.index, filename: a.filename, size: a.size })),
    },
  };
}
