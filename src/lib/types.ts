// Mirrors src-tauri/src/model.rs (serde camelCase). Keep in sync with the Rust types.
import type { AppErrorKind } from "./errors";

/** How a mail server connection is secured (Rust `Security`, lowercase). */
export type Security = "tls" | "starttls";

export interface ServerConfig {
  host: string;
  port: number;
  security: Security;
}

/** Rust `AuthMethod`, kebab-case. */
export type AuthMethod = "password" | "google-oauth";

export interface Account {
  id: string;
  displayName: string;
  email: string;
  username: string;
  imap: ServerConfig;
  smtp: ServerConfig;
  auth: AuthMethod;
  /** Minutes between new-mail checks; absent or null keeps a live (IDLE) connection. */
  checkMinutes?: number | null;
  /** Folders the user picked by hand per special role; absent roles are detected automatically. */
  specialFolders?: SpecialFolders;
}

export type SpecialRole = "trash" | "junk" | "drafts" | "sent" | "archive";
/** Full folder paths per role; a missing role means automatic. */
export type SpecialFolders = Partial<Record<SpecialRole, string>>;
/** The saved mapping plus what automatic detection finds without it. */
export interface SpecialFoldersInfo {
  mapping: SpecialFolders;
  detected: SpecialFolders;
}

export interface Identity {
  id: string;
  displayName: string;
  email: string;
  replyTo: string | null;
}

export interface NewPasswordAccount {
  displayName: string;
  email: string;
  username: string | null;
  password: string;
  imap: ServerConfig;
  smtp: ServerConfig;
}

/** Edit of an account; `password` null keeps the stored one. */
export interface AccountUpdateInput {
  id: string;
  displayName: string;
  username: string;
  password: string | null;
  imap: ServerConfig;
  smtp: ServerConfig;
}

export type FolderRole = "inbox" | "sent" | "drafts" | "trash" | "junk" | "archive" | "all";

export interface Folder {
  path: string;
  name: string;
  delimiter: string | null;
  role: FolderRole | string | null;
  selectable: boolean;
}

export interface Address {
  name: string | null;
  email: string;
}

export interface MessageSummary {
  /** Unified-inbox rows only: the account and folder the message lives in. */
  accountId?: string;
  folder?: string;
  /** Client-side row id: the interned `refKey` of `ref` (or of the display-only identity). Set once at ingestion. */
  rowId?: number;
  /** UIDVALIDITY of the folder the row was listed from (unified rows and cached rows carry their own). */
  uidValidity?: number | null;
  /**
   * The message's identity, set once when the row enters the list (see `mail/rows.ts`).
   * A row without a ref is display-only: it never reaches IPC, actions refuse it and ask for a refresh.
   */
  ref?: MessageRef;
  uid: number;
  subject: string;
  from: Address[];
  to: Address[];
  /** RFC 3339 date, when the server reported one. */
  date: string | null;
  seen: boolean;
  flagged: boolean;
  answered: boolean;
  size: number;
  /** Plain-text body snippet (≤ 200 chars); absent when it could not be fetched. */
  preview?: string;
  /** Known only after the message was opened (never stored in the local index). */
  hasAttachments?: boolean;
  /** Client-side: a row from the local header index, display-only until the server list replaces it. */
  cached?: boolean;
}

/** A row of the local header index: only what is persisted (no recipients, no size). */
export type CachedRow = Omit<MessageSummary, "to" | "size" | "accountId" | "folder" | "rowId" | "hasAttachments" | "cached">;

/** Result of `cached_messages`: the rows plus the UIDVALIDITY they were stored under. */
export interface CachedPage {
  uidValidity: number;
  messages: CachedRow[];
}

/** Per-account offsets for "Load more" in the unified inbox (Rust `Cursor`). */
export type UnifiedCursor = Record<string, number>;

export interface UnifiedFailure {
  accountId: string;
  /** English diagnostic for logs; the interface words `kind` and `detail` with `userMessage`. */
  error: string;
  kind: AppErrorKind;
  detail?: string;
}

/** Result of `list_unified_inbox`. Messages carry `accountId` and `folder`. */
export interface UnifiedPage {
  messages: MessageSummary[];
  /** `null` when every reachable account is exhausted. */
  cursor: UnifiedCursor | null;
  failures: UnifiedFailure[];
  total: number;
}

/** Where `search_all` looks in each account (Rust `SearchScope`, lowercase). */
export type SearchScope = "inboxes" | "all";

/** Filters of `search_all` (Rust `SearchFilters`). `since` is `YYYY-MM-DD`. */
export interface SearchFilters {
  from: string | null;
  since: string | null;
  /** Approximation: the message's top-level Content-Type is multipart/mixed. */
  hasAttachments: boolean;
  unread: boolean;
}

/** Message count, UIDVALIDITY and highest UID of a folder at one moment; "empty folder" is bound to it. */
export interface FolderSnapshot {
  count: number;
  uidValidity: number;
  /** Only messages up to this UID are emptied: mail that arrived after the confirmation is kept. */
  maxUid: number;
}

export interface FolderStatus {
  path: string;
  unseen: number;
  total: number;
}

/** Event `mail:new`. */
export interface NewMailEvent {
  accountId: string;
  messages: { uid: number; from: string; email: string; subject: string; preview: string }[];
}

/**
 * Event `shell:open-message`: what a clicked notification opens. A message carries its ref fields
 * (`kind: "message"`); a grouped notice names only the folder (`kind: "folder"`), so no generation is involved.
 */
export type OpenMessageTarget = ({ kind: "message" } & MessageRef) | { kind: "folder"; accountId: string; folder: string };

/** The only preferences of the General settings section. */
export interface GeneralSettings {
  keepInTray: boolean;
  autostart: boolean;
}

/** Event `mail:changed`. */
export interface MailChangedEvent {
  accountId: string;
  folder: string;
}

export interface MessagePage {
  folder: string;
  total: number;
  page: number;
  pageSize: number;
  /** UIDVALIDITY of the folder, when the server reported it. */
  uidValidity?: number | null;
  messages: MessageSummary[];
}

export interface AttachmentInfo {
  index: number;
  filename: string;
  contentType: string;
  size: number;
}

/** Rust `RemoteImages`: whether the message had remote images and what happened to them. */
export type RemoteImages = "none" | "blocked" | "shown";

/**
 * A message read from the server. It carries the identity it was read under (`accountId`, `folder`,
 * `uidValidity`, `uid`, flattened as the backend sends them); every reader action uses `refOf(detail)`.
 */
export interface MessageDetail extends MessageRef {
  subject: string;
  from: Address[];
  to: Address[];
  cc: Address[];
  replyTo: Address[];
  date: string | null;
  messageId: string | null;
  references: string[];
  /** Sanitized HTML, safe to render in the sandboxed reader frame. */
  html: string;
  /** Plain-text body, used for quoting replies. */
  text: string;
  attachments: AttachmentInfo[];
  remoteImages: RemoteImages;
}

export interface OutgoingMessage {
  accountId: string;
  identityId?: string | null;
  to: string[];
  cc: string[];
  bcc: string[];
  subject: string;
  /** Plain-text body; the backend derives the text alternative from `html` when it is set. */
  body: string;
  /** Rich-text body. The message is sent as multipart/alternative. */
  html?: string;
  inReplyTo: string | null;
  references: string[];
  /** Files from disk, read by the backend at send time. */
  attachments?: { path: string }[];
  /** Attachments of the forwarded message, re-fetched from the server at send time. */
  forwardAttachments?: ForwardAttachments;
  /** Server draft removed by the backend after a successful send (only if it belongs to accountId). */
  draft?: DraftRef | null;
}

/** Where a draft lives: a draft is a message, so it is identified by a `MessageRef`. */
export type DraftRef = MessageRef;

/** Outcome of moving one message to another account. */
export interface MoveResult {
  uid: number;
  /**
   * moved; copiedOnly (copied, original kept untouched); markedDeleted (copied, original flagged \Deleted
   * but not removed); removalUnconfirmed (copied, connection lost while removing the original); failed.
   */
  status: "moved" | "copiedOnly" | "markedDeleted" | "removalUnconfirmed" | "failed";
  reason: string | null;
}

/** Outcome of replacing the server draft. */
export interface DraftSaved {
  /** The new draft; null when the server did not let the backend identify it with certainty. */
  draft: DraftRef | null;
  /** False when there was no previous draft or it was kept (no UIDPLUS). */
  previousRemoved: boolean;
}

/** A draft read back from the server for editing. */
export interface DraftDetail {
  draft: DraftRef;
  message: MessageDetail;
  bcc: Address[];
  inReplyTo: string | null;
  identityId: string | null;
}

export interface ForwardAttachments {
  /** The forwarded message; the backend re-fetches its attachments bound to this ref. */
  message: MessageRef;
  indexes: number[];
}

/** A file picked to attach (Rust `AttachmentFile`). */
export interface AttachmentFile {
  path: string;
  name: string;
  size: number;
}

/** A saved HTML signature (Rust `Signature`). `id` is empty when creating. */
export interface Signature {
  id: string;
  name: string;
  html: string;
}

/** Rust `ImageReplacement`: the original `src` of an image and the one saved in its place. */
export interface ImageReplacement {
  src: string;
  replacement: string;
}

/** What `save_signature` returns: the canonical saved signature plus the images that could not be embedded. */
export interface SavedSignature extends Signature {
  imageFailures?: { url: string; reason: string }[];
  /** Every image `src` the save changed (remote embedded, local re-encoded), by exact original string. */
  replacements?: ImageReplacement[];
}

/** A local image prepared for a signature (Rust `LocalImage`): optimized, as a data: URI. */
export interface SignatureImage {
  src: string;
  width: number;
  height: number;
  name: string;
}

/** Rust `OptimizeSummary`: what "Optimize signatures" did. */
export interface OptimizeSummary {
  updated: number;
  embedded: number;
  optimized: number;
  failed: { signature: string; url: string; reason: string }[];
}

/** Rust `Signatures`: all signatures plus the default signature id per account id. */
export interface SignaturesData {
  signatures: Signature[];
  /** Default for new messages. */
  defaults: Record<string, string>;
  /** Default for replies and forwards (older files: same as `defaults`). */
  replyDefaults: Record<string, string>;
}

/** Which messages a default signature applies to. */
export type SignatureDefaultKind = "new" | "reply";

export type FlagName = "seen" | "flagged" | "answered";

/** Event `watcher:status`: the health of an account's background mail watcher. */
export interface WatcherStatusEvent {
  accountId: string;
  state: "connected" | "idle" | "error";
  error?: string;
}

/** The per-account watcher errors after `event`: set on error, cleared otherwise. */
export function applyWatcherStatus(
  errors: Record<string, string>,
  event: WatcherStatusEvent,
): Record<string, string> {
  const next = { ...errors };
  if (event.state === "error") next[event.accountId] = event.error || "Unknown error";
  else delete next[event.accountId];
  return next;
}

// ---- Mail rules (mirrors src-tauri/src/rules.rs) ----
/** "fromAddress" / "toAddress" are exact mailbox-address matches (never the display name). */
export type RuleField = "from" | "to" | "subject" | "fromAddress" | "toAddress";
export type RuleOp = "contains" | "equals";
export type RuleMatch = "all" | "any";

export interface RuleCondition {
  field: RuleField;
  op: RuleOp;
  value: string;
}

export type RuleAction = { type: "move"; folder: string } | { type: "markRead" } | { type: "flag" } | { type: "junk" };

export interface Rule {
  /** Empty for a rule that was not saved yet. */
  id: string;
  accountId: string;
  enabled: boolean;
  name: string;
  conditions: RuleCondition[];
  match: RuleMatch;
  actions: RuleAction[];
  stopProcessing: boolean;
}

/** Result of running one rule on the current INBOX. */
export interface ApplyRuleResult {
  matched: number;
  moved: number;
  /** Copied elsewhere but only marked deleted in the INBOX (the expunge failed). */
  markedDeleted: number;
  /** What failed for the rest; the run is partial when not empty. */
  errors: string[];
}

/** A rule in rules.json that is skipped (never run) because it is malformed. */
export interface InvalidRule {
  id: string;
  accountId: string;
  name: string;
  reason: string;
}

export interface RuleList {
  rules: Rule[];
  invalid: InvalidRule[];
}

/** A folder at one UIDVALIDITY generation (Rust `FolderRef`). `uidValidity` is REQUIRED. */
export interface FolderRef {
  accountId: string;
  folder: string;
  uidValidity: number;
}

/**
 * The single identity of a message across IPC (Rust `MessageRef`). Never pass
 * a bare UID: every read or mutation takes a ref, and the backend rejects a
 * stale `uidValidity` with the `stale_folder` error.
 */
export interface MessageRef extends FolderRef {
  uid: number;
}

/** Stable string identity of a message: use it as the row id and cache key. */
export function refKey(ref: MessageRef): string {
  return JSON.stringify([ref.accountId, ref.folder, ref.uidValidity, ref.uid]);
}

export function sameRef(a: MessageRef | null | undefined, b: MessageRef | null | undefined): boolean {
  return !!a && !!b && refKey(a) === refKey(b);
}

/** Same account, folder and UIDVALIDITY generation (the UID may differ). */
export function sameFolder(a: FolderRef | null | undefined, b: FolderRef | null | undefined): boolean {
  return !!a && !!b && a.accountId === b.accountId && a.folder === b.folder && a.uidValidity === b.uidValidity;
}

/** The folder generation a message ref belongs to. */
export function folderRef(ref: MessageRef): FolderRef {
  return { accountId: ref.accountId, folder: ref.folder, uidValidity: ref.uidValidity };
}

/** The pure identity of anything that carries it flattened (a message detail, a toast event). */
export function refOf(source: MessageRef): MessageRef {
  return { accountId: source.accountId, folder: source.folder, uidValidity: source.uidValidity, uid: source.uid };
}
