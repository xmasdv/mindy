// Typed wrappers for the Tauri command contract (see docs/ARCHITECTURE.md).
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import type { DiscoveredSettings } from "./autodiscover";
import type { DeleteOutcome } from "./delete-confirm";
import type {
  Account,
  Identity,
  FlagName,
  Folder,
  FolderSnapshot,
  FolderStatus,
  GeneralSettings,
  MailChangedEvent,
  MoveResult,
  MessageDetail,
  MessagePage,
  CachedPage,
  NewMailEvent,
  WatcherStatusEvent,
  NewPasswordAccount,
  AccountUpdateInput,
  OpenMessageTarget,
  OutgoingMessage,
  AttachmentFile,
  DraftDetail,
  DraftRef,
  DraftSaved,
  Rule,
  ApplyRuleResult,
  RuleList,
  Signature,
  SavedSignature,
  SignatureImage,
  OptimizeSummary,
  SignaturesData,
  SignatureDefaultKind,
  UnifiedCursor,
  UnifiedPage,
  SearchFilters,
  SearchScope,
  SpecialFolders,
  SpecialFoldersInfo,
} from "./types";

export const PAGE_SIZE = 50;

/** True inside the Tauri webview. */
export const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

/** Backend errors serialize to a readable string; normalize anything else. */
export function errorMessage(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  if (error && typeof error === "object" && "message" in error) {
    return String((error as { message: unknown }).message);
  }
  try {
    return JSON.stringify(error);
  } catch {
    return String(error);
  }
}

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  // Strip Svelte state proxies so the IPC layer receives plain data.
  const plain = args ? (JSON.parse(JSON.stringify(args)) as Record<string, unknown>) : undefined;
  try {
    if (isTauri) return await invoke<T>(command, plain);
    if (import.meta.env.DEV) {
      // Browser-only preview with sample data (`npm run dev` outside Tauri).
      const { mockInvoke } = await import("./mock");
      return (await mockInvoke(command, plain ?? {})) as T;
    }
  } catch (error) {
    throw new Error(errorMessage(error));
  }
  throw new Error("Mindy must run inside its desktop app.");
}

export const api = {
  listAccounts: () => call<Account[]>("list_accounts"),
  googleSignInAvailable: () => call<boolean>("google_sign_in_available"),
  discoverMailSettings: (email: string) => call<DiscoveredSettings | null>("discover_mail_settings", { email }),
  addPasswordAccount: (input: NewPasswordAccount) => call<Account>("add_password_account", { input }),
  addGoogleAccount: (loginHint?: string) =>
    call<Account>("add_google_account", { loginHint: loginHint || null }),
  /** Saves an account edit; a changed server, username or password is tested by signing in first. */
  updateAccount: (input: AccountUpdateInput) => call<Account>("update_account", { input }),
  /** `ids` must list every account once, in the new order. */
  reorderAccounts: (ids: string[]) => call<Account[]>("reorder_accounts", { ids }),
  removeAccount: (accountId: string) => call<null>("remove_account", { accountId }),
  listFolders: (accountId: string) => call<Folder[]>("list_folders", { accountId }),
  getSpecialFolders: (accountId: string) => call<SpecialFoldersInfo>("get_special_folders", { accountId }),
  /** Saves the manual special-folder mapping; a role left out is automatic. */
  setSpecialFolders: (accountId: string, mapping: SpecialFolders) => call<null>("set_special_folders", { accountId, mapping }),
  createFolder: (accountId: string, name: string) => call<null>("create_folder", { accountId, name }),
  renameFolder: (accountId: string, folder: string, name: string) => call<null>("rename_folder", { accountId, folder, name }),
  deleteFolder: (accountId: string, folder: string) => call<null>("delete_folder", { accountId, folder }),
  moveFolder: (accountId: string, folder: string, parent: string | null) => call<null>("move_folder", { accountId, folder, parent }),
  /** Permanently deletes every message of a Trash or Junk folder; returns how many. */
  /** The count and UIDVALIDITY the "empty folder" confirmation is bound to. */
  folderSnapshot: (accountId: string, folder: string) => call<FolderSnapshot>("folder_snapshot", { accountId, folder }),
  /** `expectedUidValidity` is required: the server refuses when the folder is not the one confirmed. */
  emptyFolder: (accountId: string, folder: string, expectedUidValidity: number) =>
    call<number>("empty_folder", { accountId, folder, expectedUidValidity }),
  markFolderRead: (accountId: string, folder: string) => call<number>("mark_folder_read", { accountId, folder }),
  listMessages: (accountId: string, folder: string, page: number, pageSize = PAGE_SIZE) =>
    call<MessagePage>("list_messages", { accountId, folder, page, pageSize }),
  /** Headers kept in the encrypted local index; empty when it is off or the folder was never opened. */
  cachedMessages: (accountId: string, folder: string) =>
    call<CachedPage | null>("cached_messages", { accountId, folder }),
  getHeaderCacheEnabled: () => call<boolean>("get_header_cache_enabled"),
  setHeaderCacheEnabled: (enabled: boolean) => call<null>("set_header_cache_enabled", { enabled }),
  clearHeaderCache: () => call<null>("clear_header_cache"),
  folderStatus: (accountId: string, folders: string[]) =>
    call<FolderStatus[]>("folder_status", { accountId, folders }),
  listUnifiedInbox: (cursor: UnifiedCursor | null, pageSize = PAGE_SIZE) =>
    call<UnifiedPage>("list_unified_inbox", { pageSize, cursor }),
  /** Unread or flagged messages across every account's INBOX (server search, never stored). */
  searchUnified: (criterion: "unseen" | "flagged", limit?: number) =>
    call<UnifiedPage>("search_unified", { criterion, limit: limit ?? null }),
  /** Searches every account at once (newest first, at most 200). Server-side each time; failures are per account. */
  searchAll: (query: string, filters: SearchFilters, scope: SearchScope) =>
    call<UnifiedPage>("search_all", { query, filters, scope }),
  /** Windows taskbar overlay badge with the unread total (0 clears it; no-op elsewhere). */
  setTaskbarBadge: (count: number) => call<null>("set_taskbar_badge", { count }),
  getNotificationsEnabled: () => call<boolean>("get_notifications_enabled"),
  setNotificationsEnabled: (enabled: boolean) => call<null>("set_notifications_enabled", { enabled }),
  /** The sender's brand logo as a data URI (null: none, lookups off, or unusable address). */
  getSenderLogo: (email: string) => call<string | null>("get_sender_logo", { email }),
  getBrandLogosEnabled: () => call<boolean>("get_brand_logos_enabled"),
  setBrandLogosEnabled: (enabled: boolean) => call<null>("set_brand_logos_enabled", { enabled }),
  clearBrandLogos: () => call<null>("clear_brand_logos"),
  getNotificationSound: () => call<boolean>("get_notification_sound"),
  setNotificationSound: (enabled: boolean) => call<null>("set_notification_sound", { enabled }),
  /** Sets how often an account looks for new mail (minutes; null = automatic/instant) and restarts its watcher. */
  setCheckInterval: (accountId: string, minutes: number | null) => call<null>("set_check_interval", { accountId, minutes }),
  sendTestNotification: () => call<null>("send_test_notification"),
  getGeneralSettings: () => call<GeneralSettings>("get_general_settings"),
  setKeepInTray: (enabled: boolean) => call<null>("set_keep_in_tray", { enabled }),
  setAutostart: (enabled: boolean) => call<null>("set_autostart", { enabled }),
  setTrayUnread: (count: number) => call<null>("set_tray_unread", { count }),
  searchMessages: (accountId: string, folder: string, query: string) =>
    call<MessagePage>("search_messages", { accountId, folder, query }),
  /** `expectedUidValidity`: the server refuses when the folder was recreated since the list was read. */
  getMessage: (accountId: string, folder: string, uid: number, allowRemoteImages = false, expectedUidValidity: number | null = null) =>
    call<MessageDetail>("get_message", { accountId, folder, uid, allowRemoteImages, expectedUidValidity }),
  getPrintMessage: (accountId: string, folder: string, uid: number) =>
    call<MessageDetail>("get_print_message", { accountId, folder, uid }),
  exportMessage: (accountId: string, folder: string, uid: number) =>
    call<string | null>("export_message", { accountId, folder, uid }),
  listTrustedSenders: () => call<string[]>("list_trusted_senders"),
  trustSender: (email: string) => call<null>("trust_sender", { email }),
  untrustSender: (email: string) => call<null>("untrust_sender", { email }),
  setFlag: (accountId: string, folder: string, uids: number[], flag: FlagName, enabled: boolean) =>
    call<null>("set_flag", { accountId, folder, uids, flag, enabled }),
  /** `expectedUidValidity`: when given, the server refuses the move if the folder generation changed. */
  moveMessages: (accountId: string, folder: string, uids: number[], target: string, expectedUidValidity?: number) =>
    call<null>("move_messages", { accountId, folder, uids, target, ...(expectedUidValidity === undefined ? {} : { expectedUidValidity }) }),
  /** Copies each message to a folder of another account, then removes the original. One result per UID. */
  /** `expectedUidValidity`: the generation of the source list; the server refuses another one. */
  moveAcrossAccounts: (sourceAccountId: string, sourceFolder: string, uids: number[], expectedUidValidity: number, targetAccountId: string, targetFolder: string) =>
    call<MoveResult[]>("move_across_accounts", { sourceAccountId, sourceFolder, uids, expectedUidValidity, targetAccountId, targetFolder }),
  /** Resolves to what the server really did: moved to Trash, or removed for good. */
  /** `allowPermanent` is only true after the user confirmed: without it the server refuses to delete for good. */
  /** A permanent delete also needs `expectedUidValidity` (the generation the UIDs were listed under). */
  deleteMessages: (accountId: string, folder: string, uids: number[], allowPermanent = false, expectedUidValidity: number | null = null) =>
    call<DeleteOutcome | null>("delete_messages", { accountId, folder, uids, allowPermanent, expectedUidValidity }),
  /** Es spam (move to Junk, mark read, $Junk when allowed) or No es spam (back to INBOX, $NotJunk). */
  reportSpam: (accountId: string, folder: string, uids: number[], expectedUidValidity: number, spam: boolean) =>
    call<null>("report_spam", { accountId, folder, uids, expectedUidValidity, spam }),
  sendMessage: (message: OutgoingMessage) => call<null>("send_message", { message }),
  saveAttachment: (accountId: string, folder: string, uid: number, index: number) =>
    call<string | null>("save_attachment", { accountId, folder, uid, index }),
  openAttachment: (accountId: string, folder: string, uid: number, index: number, expectedUidValidity: number | null) =>
    call<null>("open_attachment", { accountId, folder, uid, index, expectedUidValidity }),
  saveDraft: (message: OutgoingMessage, previous: DraftRef | null) =>
    call<DraftSaved>("save_draft", { message, previous }),
  getDraft: (accountId: string, uid: number, allowRemoteImages = false) =>
    call<DraftDetail>("get_draft", { accountId, uid, allowRemoteImages }),
  deleteDraft: (accountId: string, draft: DraftRef) => call<boolean>("delete_draft", { accountId, draft }),
  pickAttachments: () => call<AttachmentFile[]>("pick_attachments"),
  describeAttachments: (paths: string[]) => call<AttachmentFile[]>("describe_attachments", { paths }),
  listIdentities: (accountId: string) => call<Identity[]>("list_identities", { accountId }),
  saveIdentity: (accountId: string, identity: Identity) => call<Identity>("save_identity", { accountId, identity }),
  deleteIdentity: (accountId: string, id: string) => call<null>("delete_identity", { accountId, id }),
  listRules: (accountId: string) => call<RuleList>("list_rules", { accountId }),
  saveRule: (rule: Rule) => call<Rule>("save_rule", { rule }),
  deleteRule: (accountId: string, id: string) => call<null>("delete_rule", { accountId, id }),
  /** `ids` must list every rule of the account once, in the new running order. */
  reorderRules: (accountId: string, ids: string[]) => call<Rule[]>("reorder_rules", { accountId, ids }),
  /** Runs one rule on the messages currently in the INBOX (rules otherwise run on new mail only). */
  applyRuleNow: (ruleId: string) => call<ApplyRuleResult>("apply_rule_now", { ruleId }),
  listSignatures: () => call<SignaturesData>("list_signatures"),
  /** `skipImages`: remote image URLs known to fail; they are not fetched again. */
  saveSignature: (signature: Signature, skipImages?: string[]) => call<SavedSignature>("save_signature", { signature, skipImages }),
  deleteSignature: (id: string) => call<null>("delete_signature", { id }),
  /** Opens the file dialog; null when cancelled. The image comes back optimized. */
  pickSignatureImage: () => call<SignatureImage | null>("pick_signature_image"),
  optimizeSignatures: () => call<OptimizeSummary>("optimize_signatures"),
  setDefaultSignature: (accountId: string, signatureId: string | null, kind: SignatureDefaultKind) =>
    call<null>("set_default_signature", { accountId, signatureId, kind }),
};

/** Subscribes to backend mail events (IDLE watchers). A no-op outside Tauri. */
export async function onMailEvents(handlers: {
  changed: (event: MailChangedEvent) => void;
  fresh: (event: NewMailEvent) => void;
  status?: (event: WatcherStatusEvent) => void;
}): Promise<() => void> {
  if (!isTauri) return () => {};
  const offs = await Promise.all([
    listen<MailChangedEvent>("mail:changed", (e) => handlers.changed(e.payload)),
    listen<NewMailEvent>("mail:new", (e) => handlers.fresh(e.payload)),
    listen<WatcherStatusEvent>("watcher:status", (e) => handlers.status?.(e.payload)),
  ]);
  return () => offs.forEach((off) => off());
}

/** Subscribes to tray and notification-click events. A no-op outside Tauri. */
export async function onShellEvents(handlers: {
  openMessage: (target: OpenMessageTarget) => void;
  compose: () => void;
}): Promise<() => void> {
  if (!isTauri) return () => {};
  const offs = await Promise.all([
    listen<OpenMessageTarget>("shell:open-message", (e) => handlers.openMessage(e.payload)),
    listen<null>("shell:compose", () => handlers.compose()),
  ]);
  return () => offs.forEach((off) => off());
}

const EXTERNAL_PROTOCOLS = new Set(["http:", "https:", "mailto:"]);

/** Open an http(s)/mailto link in the system handler. Other schemes are ignored. */
export async function openExternal(href: string): Promise<boolean> {
  let url: URL;
  try {
    url = new URL(href);
  } catch {
    return false;
  }
  if (!EXTERNAL_PROTOCOLS.has(url.protocol)) return false;
  if (isTauri) {
    await openUrl(url.href);
  } else {
    window.open(url.href, "_blank", "noopener,noreferrer");
  }
  return true;
}
