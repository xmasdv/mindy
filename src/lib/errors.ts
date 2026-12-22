// Typed IPC errors. The backend sends `{ kind, detail?, retryAfter?, message }`
// (Rust `AppError`); `message` is an English diagnostic for logs only. This
// file is the ONLY place user-facing error text lives.

import type {
  BackendErrorKind,
  ImageFailure,
  ImageFailureKind,
  RuleProblem,
  RuleProblemKind,
} from "./ipc-types.generated";
import { t } from "./i18n";

export type { ImageFailure, ImageFailureKind, RuleProblem, RuleProblemKind };

/**
 * Generated from Rust `ErrorKind` (`BackendErrorKind`), plus `update_failed`, which only the
 * interface raises (the updater plugin runs in the webview, so its failures never cross IPC)
 * and `unknown` for anything else.
 */
export type AppErrorKind = BackendErrorKind | "update_failed" | "unknown";

/** A typed failure carried as data inside a result (a move of a batch, a rule problem, an image that failed, an updater error). */
export interface ErrorReason {
  kind: AppErrorKind;
  detail?: string;
}

export interface AppErrorPayload extends ErrorReason {
  retryAfter?: number;
  message?: string;
}

const KNOWN_KINDS: Record<Exclude<AppErrorKind, "unknown">, true> = {
  stale_folder: true,
  confirm_permanent_delete: true,
  special_folder_missing: true,
  timeout: true,
  network: true,
  auth: true,
  invalid: true,
  not_found: true,
  blocked_attachment: true,
  too_large: true,
  refused: true,
  host_paused: true,
  host_unresponsive: true,
  storage: true,
  update_failed: true,
};
const KINDS: ReadonlySet<string> = new Set(Object.keys(KNOWN_KINDS));

function payload(e: unknown): AppErrorPayload | null {
  if (e && typeof e === "object" && "kind" in e && typeof (e as { kind: unknown }).kind === "string") {
    const p = e as AppErrorPayload;
    return KINDS.has(p.kind) ? p : { ...p, kind: "unknown" };
  }
  return null;
}

export function errorKind(e: unknown): AppErrorKind {
  return payload(e)?.kind ?? "unknown";
}

export function errorDetail(e: unknown): string | undefined {
  return payload(e)?.detail;
}

/** The typed reason of a thrown error, to carry it as data (e.g. a failed move inside a batch result). */
export function errorReason(e: unknown): ErrorReason {
  const detail = errorDetail(e);
  return detail === undefined ? { kind: errorKind(e) } : { kind: errorKind(e), detail };
}

/** Seconds until Mindy will retry a paused host, when known. */
export function errorRetryAfter(e: unknown): number | undefined {
  return payload(e)?.retryAfter;
}

function roleName(role: string | undefined): string {
  switch (role) {
    case "trash": return t("folder.role.trash");
    case "junk": return t("folder.role.junk");
    case "drafts": return t("folder.role.drafts");
    case "sent": return t("folder.role.sent");
    case "archive": return t("folder.role.archive");
    default: return role ?? "";
  }
}

/** `userMessage` text that ends a sentence already: drops its final period so a sentence can continue after it. */
export function inSentence(message: string): string {
  return message.replace(/[.。]+\s*$/, "");
}

/**
 * The wording of every `invalid` detail code the backend sends (`pub mod invalid` in `src-tauri/src/error.rs`;
 * a test keeps both lists identical). An `invalid` error without a known detail gets the generic message.
 */
const INVALID_MESSAGES: Record<string, () => string> = {
  account_exists: () => t("error.invalid.account_exists"),
  account_changed: () => t("error.invalid.account_changed"),
  account_order: () => t("error.invalid.account_order"),
  display_name_required: () => t("error.invalid.display_name_required"),
  email_invalid: () => t("error.invalid.email_invalid"),
  password_required: () => t("error.invalid.password_required"),
  password_again: () => t("error.invalid.password_again"),
  google_sign_in: () => t("error.invalid.google_sign_in"),
  microsoft_sign_in: () => t("error.invalid.microsoft_sign_in"),
  username_required: () => t("error.invalid.username_required"),
  server_host_required: () => t("error.invalid.server_host_required"),
  server_port_required: () => t("error.invalid.server_port_required"),
  special_folder_duplicate: () => t("error.invalid.special_folder_duplicate"),
  special_folder_unknown: () => t("error.invalid.special_folder_unknown"),
  special_folder_contested: () => t("error.invalid.special_folder_contested"),
  folder_invalid: () => t("error.invalid.folder_invalid"),
  folder_protected: () => t("error.invalid.folder_protected"),
  folder_exists: () => t("error.invalid.folder_exists"),
  folder_server: () => t("error.invalid.folder_server"),
  folder_into_itself: () => t("error.invalid.folder_into_itself"),
  folder_same: () => t("error.invalid.folder_same"),
  messages_one_folder: () => t("error.invalid.messages_one_folder"),
  rule_account: () => t("error.invalid.rule_account"),
  rule_name: () => t("error.invalid.rule_name"),
  rule_conditions: () => t("error.invalid.rule_conditions"),
  rule_condition_value: () => t("error.invalid.rule_condition_value"),
  rule_actions: () => t("error.invalid.rule_actions"),
  rule_move_folder: () => t("error.invalid.rule_move_folder"),
  rule_limit: () => t("error.invalid.rule_limit"),
  rule_order: () => t("error.invalid.rule_order"),
  identity_name: () => t("error.invalid.identity_name"),
  identity_address: () => t("error.invalid.identity_address"),
  identity_reply_to: () => t("error.invalid.identity_reply_to"),
  search_empty: () => t("error.invalid.search_empty"),
  search_date: () => t("error.invalid.search_date"),
  attachments_too_big: () => t("error.invalid.attachments_too_big"),
  signature_too_big: () => t("error.invalid.signature_too_big"),
  check_minutes: () => t("error.invalid.check_minutes"),
  rule_not_found: () => t("error.invalid.rule_not_found"),
  identity_not_found: () => t("error.invalid.identity_not_found"),
  import_format: () => t("error.invalid.import_format"),
  import_empty: () => t("error.invalid.import_empty"),
  import_unreadable: () => t("error.invalid.import_unreadable"),
  import_expired: () => t("error.invalid.import_expired"),
  import_override: () => t("error.invalid.import_override"),
  sender_invalid: () => t("error.invalid.sender_invalid"),
  recipient_invalid: () => t("error.invalid.recipient_invalid"),
  recipient_required: () => t("error.invalid.recipient_required"),
  server_name_invalid: () => t("error.invalid.server_name_invalid"),
  folder_not_emptyable: () => t("error.invalid.folder_not_emptyable"),
  message_in_trash: () => t("error.invalid.message_in_trash"),
  attachment_not_found: () => t("error.invalid.attachment_not_found"),
  attachment_unreadable: () => t("error.invalid.attachment_unreadable"),
  browser_open: () => t("error.invalid.browser_open"),
  draft_foreign_account: () => t("error.invalid.draft_foreign_account"),
  draft_not_in_folder: () => t("error.invalid.draft_not_in_folder"),
  signature_name_required: () => t("error.invalid.signature_name_required"),
  signature_name_too_long: () => t("error.invalid.signature_name_too_long"),
  image_unreadable: () => t("error.invalid.image_unreadable"),
  image_too_big: () => t("error.invalid.image_too_big"),
  image_unsupported: () => t("error.invalid.image_unsupported"),
  save_location: () => t("error.invalid.save_location"),
  open_failed: () => t("error.invalid.open_failed"),
  notification_failed: () => t("error.invalid.notification_failed"),
  signature_not_found: () => t("error.invalid.signature_not_found"),
  signature_default_kind: () => t("error.invalid.signature_default_kind"),
  language_unsupported: () => t("error.invalid.language_unsupported"),
};

/** Why a connection failed (`network` details, from `io::ErrorKind` or a timeout in the backend). */
export const NETWORK_MESSAGES: Record<string, () => string> = {
  no_answer: () => t("error.network.no_answer"),
  refused: () => t("error.network.refused"),
  reset: () => t("error.network.reset"),
  tls: () => t("error.network.tls"),
};

/**
 * Why a sign-in failed (`auth` details, from `sign_in` in `src-tauri/src/error.rs`; a test keeps both lists identical).
 * A cancelled sign-in and a refused consent screen share one wording.
 */
export const AUTH_MESSAGES: Record<string, () => string> = {
  expired: () => t("error.auth.expired"),
  cancelled: () => t("error.auth.denied"),
  access_denied: () => t("error.auth.denied"),
  missing_scope: () => t("error.auth.missing_scope"),
  account_mismatch: () => t("error.auth.account_mismatch"),
  admin_consent: () => t("signin.microsoft.work.adminConsent"),
  conditional_access: () => t("signin.microsoft.work.conditionalAccess"),
  auth_disabled: () => t("signin.microsoft.work.authDisabled"),
};

/** What a server refusal needs (`refused` details: the capability the server lacks). */
export const REFUSED_MESSAGES: Record<string, () => string> = {
  needs_uidplus: () => t("error.refused.needs_uidplus"),
  needs_move: () => t("error.refused.needs_move"),
  needs_move_or_uidplus: () => t("error.refused.needs_move_or_uidplus"),
  needs_special_use: () => t("error.refused.needs_special_use"),
  server_busy: () => t("error.refused.server_busy"),
};

/** What no longer exists (`not_found` details). */
export const NOT_FOUND_MESSAGES: Record<string, () => string> = {
  message: () => t("error.notFound.message"),
  identity: () => t("error.notFound.identity"),
};

/** Why an attachment was blocked (`blocked_attachment` details). */
export const BLOCKED_MESSAGES: Record<string, () => string> = {
  antivirus: () => t("error.blocked.antivirus"),
  policy: () => t("error.blocked.policy"),
  windows: () => t("error.blocked.windows"),
  unverified: () => t("error.blocked.unverified"),
  undeletable: () => t("error.blocked.undeletable"),
  dangerous_type: () => t("error.blocked.dangerous_type"),
};

const IMAGE_FAILURES: Record<ImageFailureKind, (detail?: string) => string> = {
  not_supported: (d) => (d ? t("error.image.not_supported_detail", { detail: d }) : t("error.image.not_supported")),
  content_mismatch: () => t("error.image.content_mismatch"),
  unreadable: () => t("error.image.unreadable"),
  dimensions: () => t("error.image.dimensions"),
  optimize_failed: () => t("error.image.optimize_failed"),
  malformed: () => t("error.image.malformed"),
  timeout: () => t("error.image.timeout"),
  network: () => t("error.image.network"),
  refused: () => t("error.image.refused"),
  too_large: () => t("error.image.too_large"),
  size_limit: () => t("error.image.size_limit"),
  tag_too_large: () => t("error.image.tag_too_large"),
  too_many_images: (d) => (d ? t("error.image.too_many_images_detail", { detail: d }) : t("error.image.too_many_images")),
};

/** The text of a failed signature image; an http:// image is also reported as removed on save. */
export function imageFailureMessage(f: ImageFailure): string {
  const why = (Object.hasOwn(IMAGE_FAILURES, f.kind) ? IMAGE_FAILURES[f.kind](f.detail) : t("error.unknown"));
  return /^http:\/\//i.test(f.url.trim()) ? `${why} ${t("error.image.httpRemoved")}` : why;
}

/** Qualifiers of a failure inside a batch result, whatever its kind. */
export const QUALIFIER_MESSAGES: Record<string, () => string> = {
  not_attempted: () => t("error.qualifier.not_attempted"),
  copy_unconfirmed: () => t("error.qualifier.copy_unconfirmed"),
};

/** The `invalid` detail codes that have a wording (for the test that compares them with the backend's list). */
export const INVALID_CODES: readonly string[] = Object.keys(INVALID_MESSAGES);

/** The wording of each rule problem; `detail` is the folder or flag it names. */
export const RULE_PROBLEMS: Record<Exclude<RuleProblemKind, "invalid">, (detail?: string) => string> = {
  set_flag: () => t("error.rule.set_flag"),
  no_junk_folder: () => t("error.rule.no_junk_folder"),
  find_junk_folder: () => t("error.rule.find_junk_folder"),
  move: (d) => (d ? t("error.rule.move_detail", { detail: d }) : t("error.rule.move")),
  marked_deleted: (d) => (d ? t("error.rule.marked_deleted_detail", { detail: d }) : t("error.rule.marked_deleted")),
  read_new: () => t("error.rule.read_new"),
  no_uid_validity: () => t("error.rule.no_uid_validity"),
  unreadable: () => t("error.rule.unreadable"),
  no_id: () => t("error.rule.no_id"),
  duplicate_id: () => t("error.rule.duplicate_id"),
};

/** A rule problem's text: its own wording, followed by the failure it came from when it names one. */
export function problemMessage(p: RuleProblem): string {
  const own = p.kind === "invalid" ? userMessage({ kind: "invalid", detail: p.detail }) : RULE_PROBLEMS[p.kind](p.detail);
  return p.cause ? `${inSentence(own)}: ${userMessage(p.cause)}` : own;
}

function worded(map: Record<string, () => string>, detail: string | undefined): string | null {
  return detail !== undefined && Object.hasOwn(map, detail) ? map[detail]() : null;
}

/** The text shown to the user for any error. */
export function userMessage(e: unknown): string {
  const detail = errorDetail(e);
  const qualified = worded(QUALIFIER_MESSAGES, detail);
  if (qualified) return qualified;
  switch (errorKind(e)) {
    case "stale_folder":
      return t("error.stale_folder");
    case "confirm_permanent_delete":
      return t("error.confirm_permanent_delete");
    case "special_folder_missing":
      return t("error.special_folder_missing", { role: roleName(detail) });
    case "timeout":
      return t("error.timeout");
    case "network":
      return worded(NETWORK_MESSAGES, detail) ?? t("error.network");
    case "auth":
      return worded(AUTH_MESSAGES, detail) ?? t("error.auth");
    case "invalid":
      return worded(INVALID_MESSAGES, detail) ?? t("error.invalid");
    case "not_found":
      return worded(NOT_FOUND_MESSAGES, detail) ?? t("error.not_found");
    case "blocked_attachment":
      return worded(BLOCKED_MESSAGES, detail) ?? t("error.blocked_attachment");
    case "too_large":
      return t("error.too_large");
    case "refused":
      return worded(REFUSED_MESSAGES, detail) ?? t("error.refused");
    case "host_paused":
      return t("error.host_paused", { host: detail ?? t("error.host_paused_default_host") });
    case "host_unresponsive":
      return t("error.host_unresponsive");
    case "storage":
      return t("error.storage");
    case "update_failed":
      return detail === "install"
        ? t("error.update_failed.install")
        : t("error.update_failed.check");
    default:
      return t("error.unknown");
  }
}
