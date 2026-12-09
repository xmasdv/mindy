// Mirrors src-tauri/src/model.rs (serde camelCase). Keep in sync with the Rust types.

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
}

export interface NewPasswordAccount {
  displayName: string;
  email: string;
  username: string | null;
  password: string;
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
}

export interface MessagePage {
  folder: string;
  total: number;
  page: number;
  pageSize: number;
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

export interface MessageDetail {
  uid: number;
  folder: string;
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
}

export interface ForwardAttachments {
  accountId: string;
  folder: string;
  uid: number;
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

/** Rust `Signatures`: all signatures plus the default signature id per account id. */
export interface SignaturesData {
  signatures: Signature[];
  defaults: Record<string, string>;
}

export type FlagName = "seen" | "flagged" | "answered";
